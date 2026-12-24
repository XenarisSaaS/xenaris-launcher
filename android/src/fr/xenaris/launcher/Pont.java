package fr.xenaris.launcher;

import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.webkit.JavascriptInterface;
import android.webkit.WebView;
import java.io.File;
import java.io.IOException;
import java.net.URI;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Ce que la page peut demander à Android, et rien de plus. Son jumeau : ui/src/mobile/natif.ts, avec les mêmes noms. Les deux changent ensemble.
 * La page donne des identifiants et des adresses de GitHub, jamais un chemin ni un fichier ; tout est vérifié ici ou dans {@link Regles}.
 * Le jeton n'en sort jamais.
 */
final class Pont {
    private final Principale ecran;
    private final WebView page;
    private final PackageManager android;
    private final CoffreAndroid coffre;
    private final Reseau reseau;
    private final Installateur installateur;
    private final File dossier;
    private final String version;
    private final ExecutorService fils = Executors.newCachedThreadPool();
    /** De quoi arrêter chaque demande qui peut l'être */
    private final Map<Integer, Runnable> arrets = new ConcurrentHashMap<>();
    /** Les fichiers reçus dont l'empreinte est la bonne : les seuls qu'on installe */
    private final Map<Integer, File> recus = new ConcurrentHashMap<>();
    private volatile boolean fermee;

    Pont(Principale ecran, WebView page) {
        this.ecran = ecran;
        this.page = page;
        android = ecran.getPackageManager();
        version = numero();
        coffre = new CoffreAndroid(ecran);
        reseau = new Reseau(URI.create("https://api.github.com/"), URI.create("https://github.com/"), "XenarisLauncher/" + version + " (Android)", coffre);
        installateur = new Installateur(ecran.getApplicationContext());
        dossier = new File(ecran.getCacheDir(), "recus");
        dossier.mkdirs();
        File[] restes = dossier.listFiles(); // d'un launcher fermé en plein travail
        for (File reste : restes == null ? new File[0] : restes) {
            reste.delete();
        }
    }

    private String numero() {
        try {
            return android.getPackageInfo(ecran.getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e); // le launcher est installé, puisqu'il tourne
        }
    }

    /** L'écran s'en va : ce qui restait à dire n'a plus personne à qui parler. */
    void fermer() {
        fermee = true;
        fils.execute(() -> arrets.values().forEach(Runnable::run)); // ferme des connexions : pas sur le fil de l'écran
        fils.shutdown();
    }

    // ---------------------------------------------------------------- Ce que la page appelle

    /** Lu avant la première image de la page : voir Principale.ouverture. */
    @JavascriptInterface
    public String ouverture() {
        return ecran.ouverture();
    }

    @JavascriptInterface
    public String infos() throws JSONException {
        return objet("depot", ecran.getString(R.string.depot), "paquet", ecran.getPackageName(), "version", version, "abis", new JSONArray(Build.SUPPORTED_ABIS)).toString();
    }

    @JavascriptInterface
    public boolean connecte() {
        return reseau.connecte();
    }

    /** Données mobiles, le plus souvent : rien de lourd n'y part sans qu'on le demande. */
    @JavascriptInterface
    public boolean connexionLimitee() {
        return ecran.getSystemService(ConnectivityManager.class).isActiveNetworkMetered();
    }

    @JavascriptInterface
    public void annuler(int numero) {
        Runnable arret = arrets.get(numero);
        if (arret != null) {
            arret.run();
        }
    }

    /** La réponse revient plus tard, par un événement qui porte ce numéro. */
    @JavascriptInterface
    public void appeler(int numero, String nom, String demande) {
        if (fermee) {
            return;
        }
        fils.execute(() -> {
            try {
                repondre(numero, nom, new JSONObject(demande));
            } catch (IOException e) {
                Panne panne = Panne.reseau(e);
                rater(numero, panne.code, panne.getMessage());
            } catch (ActivityNotFoundException e) {
                rater(numero, "absent", "");
            } catch (JSONException | RuntimeException e) {
                arrets.remove(numero);
                rater(numero, "interne", e.getClass().getSimpleName()); // son message pourrait citer la demande, donc un jeton collé
            }
        });
    }

    private void repondre(int numero, String nom, JSONObject d) throws IOException, JSONException {
        switch (nom) {
            case "lire" -> dire(numero, reponse(reseau.lire(d.getString("chemin"), d.optString("etag"))));
            case "administrer" -> {
                // Relu puis réécrit : ce qui part est exactement ce qui a été vérifié.
                JSONObject corps = d.optJSONObject("corps");
                Map<String, String> champs = new HashMap<>();
                for (String nomDuChamp : List.of("query", "branch", "ref", "head")) {
                    if (corps != null && corps.has(nomDuChamp)) {
                        champs.put(nomDuChamp, corps.getString(nomDuChamp));
                    }
                }
                String envoi = corps == null ? null : corps.toString();
                dire(numero, reponse(reseau.administrer(d.getString("methode"), d.getString("chemin"), envoi, champs, ecran.getString(R.string.depot))));
            }
            case "connexion" -> dire(numero, new JSONObject(reseau.connexion(d.getString("chemin"), textes(d.getJSONObject("champs")))));
            case "garderJeton" -> {
                reseau.garderJeton(d.getString("jeton"));
                dire(numero, null);
            }
            case "taire" -> {
                reseau.taire();
                dire(numero, null);
            }
            case "telecharger" -> telecharger(numero, d);
            case "jeter" -> {
                File apk = recus.remove(d.getInt("recu"));
                dire(numero, apk != null && apk.delete());
            }
            case "autorisation" -> {
                boolean permise = android.canRequestPackageInstalls();
                if (!permise && d.getBoolean("demander")) {
                    ecran.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + ecran.getPackageName())));
                }
                dire(numero, permise);
            }
            case "installer" -> installer(numero, d.getInt("recu"), d.getBoolean("silencieux"));
            case "desinstaller" -> {
                String paquet = paquet(d.getString("paquet"));
                arrets.put(numero, () -> finir(numero, "refuse", "")); // la question a été quittée sans réponse
                installateur.desinstaller(paquet, suite(numero));
            }
            case "ouvrir" -> {
                Intent ouverture = android.getLaunchIntentForPackage(paquet(d.getString("paquet")));
                if (ouverture == null) {
                    throw new Panne("absent", "");
                }
                ecran.startActivity(ouverture);
                dire(numero, null);
            }
            case "navigateur" -> {
                naviguer(d.getString("adresse"));
                dire(numero, null);
            }
            case "paquets" -> dire(numero, paquets(d.getJSONArray("noms")));
            default -> throw new Panne("interdit", nom);
        }
    }

    /** Une adresse, dans le navigateur du téléphone. */
    void naviguer(String adresse) throws Panne {
        if (!Regles.adresse(adresse)) {
            throw new Panne("interdit", "adresse");
        }
        ecran.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(adresse)).addCategory(Intent.CATEGORY_BROWSABLE));
    }

    // ---------------------------------------------------------------- Les applications

    private void telecharger(int numero, JSONObject d) throws IOException, JSONException {
        Reseau.Arret arret = new Reseau.Arret();
        arrets.put(numero, arret::demander);
        try {
            File apk = File.createTempFile("recu", ".apk", dossier);
            Reseau.Reponse reponse =
                    reseau.telecharger(d.getString("depot"), d.getLong("fichier"), d.getLong("octets"), d.getString("empreinte"), apk, fait -> envoyer("numero", numero, "avance", fait), arret);
            JSONObject rendue = reponse(reponse);
            PackageInfo manifeste = reponse.code() == 200 ? android.getPackageArchiveInfo(apk.getPath(), 0) : null;
            if (manifeste != null) {
                recus.put(numero, apk);
                rendue.put("recu", objet("recu", numero, "paquet", manifeste.packageName, "code", code(manifeste)));
            } else {
                apk.delete();
                if (reponse.code() == 200) {
                    throw new Panne("illisible", "");
                }
            }
            dire(numero, rendue);
        } finally {
            arrets.remove(numero);
        }
    }

    private void installer(int numero, int recu, boolean silencieux) throws IOException {
        File apk = recus.remove(recu);
        PackageInfo manifeste = apk == null ? null : android.getPackageArchiveInfo(apk.getPath(), 0);
        if (manifeste == null) {
            throw new Panne("interdit", "aucun fichier reçu sous ce numéro");
        }
        try {
            arrets.put(numero, () -> {});
            Runnable renoncer = installateur.installer(apk, manifeste.packageName, silencieux, suite(numero));
            arrets.computeIfPresent(numero, (cle, rien) -> () -> {
                renoncer.run();
                finir(numero, "refuse", "");
            });
        } catch (IOException e) {
            arrets.remove(numero);
            throw new Panne("place", String.valueOf(e.getMessage()));
        } finally {
            apk.delete(); // Android a sa copie
        }
    }

    private Installateur.Suite suite(int numero) {
        return new Installateur.Suite() {
            @Override
            public void demander(Intent question) {
                ecran.demander(question);
            }

            @Override
            public void finir(String issue, String detail) {
                Pont.this.finir(numero, issue, detail);
            }
        };
    }

    /** Une seule réponse par demande. Celle d'Android arrive après qu'on y a renoncé : la page regarde de nouveau ce qui est installé. */
    private void finir(int numero, String issue, String detail) {
        if (arrets.remove(numero) == null) {
            signaler("retour");
        } else {
            envoyer("numero", numero, "valeur", new JSONObject(Map.of("issue", issue, "detail", detail)));
        }
    }

    /** Seulement celles que la page connaît déjà : elle n'apprend pas ce qu'il y a d'autre sur le téléphone. */
    private JSONArray paquets(JSONArray noms) throws JSONException {
        boolean permise = Build.VERSION.SDK_INT >= 31 && android.canRequestPackageInstalls();
        String moi = ecran.getPackageName();
        JSONArray trouves = new JSONArray();
        for (int i = 0; i < noms.length(); i++) {
            try {
                PackageInfo app = android.getPackageInfo(noms.getString(i), 0);
                String nom = app.packageName;
                long octets = new File(app.applicationInfo.sourceDir).length();
                // Android remplace sans rien demander ce que le launcher a installé, et le launcher lui-même.
                boolean silencieux = permise && (moi.equals(nom) || moi.equals(android.getInstallSourceInfo(nom).getInstallingPackageName()));
                String numero = app.versionName == null ? "" : app.versionName;
                trouves.put(objet("paquet", nom, "version", numero, "code", code(app), "modifie", app.lastUpdateTime, "octets", octets, "silencieux", silencieux));
            } catch (PackageManager.NameNotFoundException e) {
                // Pas installée.
            }
        }
        return trouves;
    }

    /** Avant Android 9, le numéro tient dans un int. */
    private static long code(PackageInfo app) {
        return Build.VERSION.SDK_INT >= 28 ? app.getLongVersionCode() : app.versionCode;
    }

    private static String paquet(String nom) throws Panne {
        if (!Regles.paquet(nom)) {
            throw new Panne("interdit", "nom de paquet");
        }
        return nom;
    }

    // ---------------------------------------------------------------- Parler à la page

    /** « retour » : devant de nouveau ; « depart » : plus à l'écran. */
    void signaler(String evenement) {
        envoyer("evenement", evenement);
    }

    private void dire(int numero, Object valeur) {
        envoyer("numero", numero, "valeur", valeur == null ? JSONObject.NULL : valeur);
    }

    private void rater(int numero, String code, String detail) {
        envoyer("numero", numero, "panne", code, "detail", detail);
    }

    private void envoyer(Object... champs) {
        String message;
        try {
            message = objet(champs).toString();
        } catch (JSONException e) {
            throw new IllegalStateException(e); // seuls des nombres infinis sont refusés
        }
        ecran.runOnUiThread(() -> {
            if (!fermee) {
                page.evaluateJavascript("window.dispatchEvent(new CustomEvent('xenaris-android',{detail:" + message + "}))", null);
            }
        });
    }

    private static JSONObject reponse(Reseau.Reponse reponse) throws JSONException {
        return objet("status", reponse.code(), "entetes", new JSONObject(reponse.entetes()), "corps", reponse.corps());
    }

    private static Map<String, String> textes(JSONObject champs) throws JSONException {
        Map<String, String> textes = new HashMap<>();
        for (Iterator<String> noms = champs.keys(); noms.hasNext(); ) {
            String nom = noms.next();
            textes.put(nom, champs.getString(nom));
        }
        return textes;
    }

    private static JSONObject objet(Object... champs) throws JSONException {
        JSONObject objet = new JSONObject();
        for (int i = 0; i < champs.length; i += 2) {
            objet.put((String) champs[i], champs[i + 1]);
        }
        return objet;
    }
}
