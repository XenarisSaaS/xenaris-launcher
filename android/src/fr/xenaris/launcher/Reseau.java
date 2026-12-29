package fr.xenaris.launcher;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.net.URLDecoder;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.function.LongConsumer;

/**
 * GitHub, et rien d'autre. Le jeton ne part que vers l'API, jamais vers une redirection, et jamais vers la page.
 * Rien d'Android dans cette classe, elle est essayée sur un ordinateur (essais/).
 */
final class Reseau {
    /** Où dorment les jetons. */
    interface Coffre {
        /** Vide : personne n'est connecté */
        String jeton();

        /** De quoi renouveler le jeton d'une connexion par code */
        String suite();

        /** Vides : oublie tout */
        void ranger(String jeton, String suite) throws IOException;
    }

    record Reponse(int code, Map<String, String> entetes, String corps) {}

    /** Partagée entre une demande et celui qui peut l'arrêter, depuis un autre fil. */
    static final class Arret {
        private volatile boolean demande;
        private volatile HttpURLConnection ouverte;

        void demander() {
            demande = true;
            HttpURLConnection connexion = ouverte;
            if (connexion != null) {
                connexion.disconnect(); // réveille une lecture qui attend
            }
        }

        private void verifier() throws Panne {
            if (demande) {
                throw new Panne("annule", "");
            }
        }
    }

    static final String JSON = "application/vnd.github+json";
    static final String BRUT = "application/vnd.github.raw+json";
    static final String FICHIER = "application/octet-stream";
    /** Une réponse de l'API plus grosse que ça n'en est pas une. */
    static final int REPONSE_MAX = 8 << 20;
    /** Entre deux nouvelles d'un téléchargement : dix par seconde au plus. */
    private static final long CADENCE = 100_000_000;
    private static final List<String> UTILES = List.of("etag", "retry-after", "x-ratelimit-remaining", "x-ratelimit-reset");
    /** Ce que la page voit d'une connexion par code. Les jetons n'y sont pas. */
    private static final List<String> VISIBLES = List.of("device_code", "user_code", "verification_uri", "expires_in", "interval", "error");

    private final URI api;
    private final URI site;
    private final String agent;
    private final Coffre coffre;
    /** Le jeton dont GitHub ne veut plus. Il ne part plus : ce qui est public reste lisible. */
    private volatile String refuse = "";

    Reseau(URI api, URI site, String agent, Coffre coffre) {
        this.api = api;
        this.site = site;
        this.agent = agent;
        this.coffre = coffre;
    }

    // ---------------------------------------------------------------- Lire et écrire

    Reponse lire(String chemin, String etag) throws IOException {
        if (!Regles.lecture(chemin)) {
            throw new Panne("interdit", chemin);
        }
        return reponse(suivre(chemin, chemin.endsWith("/contents/catalogue.json") ? BRUT : JSON, etag, new Arret()));
    }

    /** Une demande de la page Administration, faite avec le compte connecté. `corps` : du JSON, ou null. */
    Reponse administrer(String methode, String chemin, String corps, Map<String, String> champs, String catalogue) throws IOException {
        if (!Regles.permis(methode, chemin, champs, catalogue)) {
            throw new Panne("interdit", "demande refusée par le launcher : " + methode + " " + chemin);
        }
        if (methode.equals("GET")) {
            return reponse(suivre(chemin, JSON, "", new Arret()));
        }
        URI adresse = api.resolve(chemin);
        HttpURLConnection connexion = ouvrir(adresse, entetes(adresse, JSON, ""));
        envoyer(connexion, methode, "application/json", corps == null ? "null" : corps);
        return reponse(connexion);
    }

    /** Ce qui accompagne une demande. Le jeton et l'ETag, seulement vers l'API elle-même. */
    Map<String, String> entetes(URI adresse, String format, String etag) {
        Map<String, String> entetes = new LinkedHashMap<>();
        entetes.put("User-Agent", agent);
        entetes.put("Accept", format);
        if (origine(adresse).equals(origine(api))) {
            entetes.put("X-GitHub-Api-Version", "2022-11-28");
            if (connecte()) {
                entetes.put("Authorization", "Bearer " + coffre.jeton());
            }
            if (!etag.isEmpty()) {
                entetes.put("If-None-Match", etag);
            }
        }
        return entetes;
    }

    private static String origine(URI adresse) {
        int port = adresse.getPort() >= 0 ? adresse.getPort() : "https".equals(adresse.getScheme()) ? 443 : 80;
        return (adresse.getScheme() + "://" + adresse.getHost() + ":" + port).toLowerCase(Locale.ROOT);
    }

    /** Suit les redirections à la main : c'est là que se décide qui reçoit le jeton. */
    private HttpURLConnection suivre(String chemin, String format, String etag, Arret arret) throws IOException {
        URI adresse = api.resolve(chemin);
        for (int i = 0; i < 6; i++) {
            arret.verifier();
            HttpURLConnection connexion = ouvrir(adresse, entetes(adresse, format, etag));
            arret.ouverte = connexion;
            int code = connexion.getResponseCode();
            if (code / 100 != 3 || code == HttpURLConnection.HTTP_NOT_MODIFIED) {
                return connexion;
            }
            adresse = suite(adresse, connexion.getHeaderField("Location"));
            connexion.disconnect();
        }
        throw new Panne("reseau", "trop de redirections");
    }

    /** Jamais de https vers http, ni vers autre chose. */
    private URI suite(URI adresse, String location) throws Panne {
        try {
            URI suite = adresse.resolve(location);
            if (api.getScheme().equals(suite.getScheme()) && suite.getHost() != null) {
                return suite;
            }
        } catch (IllegalArgumentException | NullPointerException e) {
            // Absente ou illisible : refusée aussi.
        }
        throw new Panne("reseau", "redirection refusée");
    }

    private static HttpURLConnection ouvrir(URI adresse, Map<String, String> entetes) throws IOException {
        HttpURLConnection connexion = (HttpURLConnection) adresse.toURL().openConnection();
        connexion.setInstanceFollowRedirects(false);
        connexion.setConnectTimeout(10_000);
        connexion.setReadTimeout(30_000);
        connexion.setUseCaches(false);
        entetes.forEach(connexion::setRequestProperty);
        return connexion;
    }

    private static void envoyer(HttpURLConnection connexion, String methode, String type, String corps) throws IOException {
        connexion.setRequestMethod(methode);
        connexion.setRequestProperty("Content-Type", type);
        connexion.setDoOutput(true);
        connexion.getOutputStream().write(corps.getBytes(StandardCharsets.UTF_8));
    }

    private static Reponse reponse(HttpURLConnection connexion) throws IOException {
        try {
            int code = connexion.getResponseCode();
            Map<String, String> entetes = new HashMap<>();
            for (String nom : UTILES) {
                String valeur = connexion.getHeaderField(nom);
                if (valeur != null) {
                    entetes.put(nom, valeur);
                }
            }
            return new Reponse(code, entetes, texte(code < 400 ? connexion.getInputStream() : connexion.getErrorStream()));
        } finally {
            connexion.disconnect();
        }
    }

    private static String texte(InputStream entree) throws IOException {
        if (entree == null) {
            return "";
        }
        try (entree) {
            ByteArrayOutputStream contenu = new ByteArrayOutputStream();
            byte[] tampon = new byte[1 << 16];
            for (int n; (n = entree.read(tampon)) >= 0; ) {
                if (contenu.size() + n > REPONSE_MAX) {
                    throw new Panne("reseau", "réponse trop longue");
                }
                contenu.write(tampon, 0, n);
            }
            return contenu.toString("UTF-8");
        }
    }

    // ---------------------------------------------------------------- Le compte

    /**
     * Connexion par code, sur github.com. Les jetons reçus vont au coffre ; la page n'a que le reste. Pour renouveler, c'est ici que s'ajoute le
     * jeton qui sert à ça.
     */
    Map<String, String> connexion(String chemin, Map<String, String> champs) throws IOException {
        boolean echange = chemin.equals("login/oauth/access_token");
        if (!echange && !chemin.equals("login/device/code")) {
            throw new Panne("interdit", chemin);
        }
        String avant = coffre.jeton();
        Map<String, String> envoyes = new LinkedHashMap<>(champs);
        if ("refresh_token".equals(champs.get("grant_type"))) {
            if (coffre.suite().isEmpty()) {
                throw new Panne("coffre", "rien pour renouveler la connexion");
            }
            envoyes.put("refresh_token", coffre.suite());
        }
        URI adresse = site.resolve(chemin);
        HttpURLConnection connexion = ouvrir(adresse, entetes(adresse, "*/*", "")); // sans format demandé, GitHub répond « a=b&c=d »
        envoyer(connexion, "POST", "application/x-www-form-urlencoded", formulaire(envoyes));
        Reponse reponse = reponse(connexion);
        if (reponse.code != 200) {
            return Map.of("error", "code " + reponse.code);
        }
        Map<String, String> recus = lireFormulaire(reponse.corps);
        if (echange && !recus.containsKey("error")) {
            if (!Regles.jeton(recus.getOrDefault("access_token", ""))) {
                return Map.of("error", "réponse sans jeton");
            }
            synchronized (coffre) {
                if (!coffre.jeton().equals(avant)) {
                    return Map.of("error", "remplacée"); // déconnecté, ou un autre jeton collé, pendant que GitHub répondait
                }
                coffre.ranger(recus.get("access_token"), recus.getOrDefault("refresh_token", ""));
            }
        }
        recus.keySet().retainAll(VISIBLES);
        return recus;
    }

    boolean connecte() {
        String jeton = coffre.jeton();
        return !jeton.isEmpty() && !jeton.equals(refuse);
    }

    /** GitHub ne veut plus de ce jeton, et rien ne le renouvelle. */
    void taire() {
        refuse = coffre.jeton();
    }

    /** Un jeton collé. Vide : déconnecte. */
    void garderJeton(String jeton) throws IOException {
        if (!jeton.isEmpty() && !Regles.jeton(jeton)) {
            throw new Panne("jeton", "");
        }
        refuse = "";
        coffre.ranger(jeton, "");
    }

    private static String formulaire(Map<String, String> champs) throws IOException {
        StringBuilder texte = new StringBuilder();
        for (Map.Entry<String, String> champ : champs.entrySet()) {
            texte.append(texte.length() == 0 ? "" : "&").append(URLEncoder.encode(champ.getKey(), "UTF-8")).append('=').append(URLEncoder.encode(champ.getValue(), "UTF-8"));
        }
        return texte.toString();
    }

    private static Map<String, String> lireFormulaire(String texte) throws IOException {
        Map<String, String> champs = new HashMap<>();
        try {
            for (String champ : texte.split("&")) {
                String[] parts = champ.split("=", 2);
                if (parts.length == 2) {
                    champs.put(URLDecoder.decode(parts[0], "UTF-8"), URLDecoder.decode(parts[1], "UTF-8"));
                }
            }
        } catch (IllegalArgumentException e) {
            return new HashMap<>(Map.of("error", "réponse illisible"));
        }
        return champs;
    }

    // ---------------------------------------------------------------- Recevoir un fichier

    /**
     * Le fichier d'une version, dans `cible`. Par l'API : la même adresse sert aux dépôts publics et privés. L'empreinte se calcule en écrivant ;
     * si elle n'est pas celle que GitHub annonce, le fichier est jeté. Une réponse autre que 200 est rendue telle quelle, sans fichier.
     */
    Reponse telecharger(String depot, long fichier, long octets, String empreinte, File cible, LongConsumer avance, Arret arret) throws IOException {
        if (!Regles.depot(depot) || fichier < 0 || octets <= 0 || !empreinte.matches("[0-9a-f]{64}")) {
            throw new Panne("interdit", depot);
        }
        try {
            HttpURLConnection connexion = suivre("repos/" + depot + "/releases/assets/" + fichier, FICHIER, "", arret);
            if (connexion.getResponseCode() != 200) {
                return reponse(connexion);
            }
            try {
                recevoir(connexion.getInputStream(), octets, empreinte, cible, avance, arret);
            } finally {
                connexion.disconnect();
            }
            return new Reponse(200, Map.of(), "");
        } catch (IOException | RuntimeException e) {
            cible.delete();
            arret.verifier(); // la connexion fermée exprès n'est pas une panne ; fermée pendant qu'elle s'ouvre, Java en perd même ses pointeurs
            throw e;
        }
    }

    private static void recevoir(InputStream reseau, long octets, String empreinte, File cible, LongConsumer avance, Arret arret) throws IOException {
        MessageDigest calcul = sha256();
        long recus = 0;
        try (InputStream entree = reseau; FileOutputStream sortie = new FileOutputStream(cible)) {
            byte[] tampon = new byte[1 << 16];
            long dite = System.nanoTime();
            while (recus <= octets) { // plus long qu'annoncé : inutile de remplir le téléphone, la vérification le refusera
                arret.verifier();
                int n;
                try {
                    n = entree.read(tampon);
                } catch (IOException e) {
                    throw new Panne("coupe", Panne.reseau(e).getMessage());
                }
                if (n < 0) {
                    break;
                }
                sortie.write(tampon, 0, n);
                calcul.update(tampon, 0, n);
                recus += n;
                if (System.nanoTime() - dite >= CADENCE && recus < octets) {
                    dite = System.nanoTime();
                    avance.accept(recus);
                }
            }
            sortie.getFD().sync();
        } catch (Panne e) {
            throw e;
        } catch (IOException e) {
            throw new Panne("place", String.valueOf(e.getMessage())); // le réseau a sa panne à lui : reste l'écriture
        }
        if (recus < octets) {
            throw new Panne("coupe", recus + " octets sur " + octets);
        }
        avance.accept(octets);
        if (recus != octets || !hexa(calcul.digest()).equals(empreinte)) {
            throw new Panne("empreinte", "");
        }
    }

    private static MessageDigest sha256() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    private static String hexa(byte[] octets) {
        StringBuilder texte = new StringBuilder();
        for (byte octet : octets) {
            texte.append(Character.forDigit(octet >> 4 & 15, 16)).append(Character.forDigit(octet & 15, 16));
        }
        return texte.toString();
    }
}
