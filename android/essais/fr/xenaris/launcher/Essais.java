package fr.xenaris.launcher;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.File;
import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Random;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.locks.LockSupport;

/** Les règles et le réseau de la coquille, essayés sur un ordinateur contre un faux GitHub. Lancé par android/essais.sh. */
final class Essais {
    private static final String JETON = "ghu_" + "a".repeat(36);
    private static final String SUITE = "ghr_" + "b".repeat(76);
    private static final byte[] APK = octets(3_000_000);

    /** Un serveur, et ce qu'il a reçu : « méthode chemin | autorisation | etag | corps ». */
    private record Serveur(HttpServer http, List<String> recues) implements AutoCloseable {
        interface Reponse {
            void repondre(HttpExchange e, String corps) throws IOException;
        }

        static Serveur ouvrir(Reponse reponse) throws IOException {
            HttpServer http = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
            Serveur serveur = new Serveur(http, new ArrayList<>());
            http.setExecutor(Executors.newCachedThreadPool(tache -> {
                Thread fil = new Thread(tache);
                fil.setDaemon(true);
                return fil;
            }));
            http.createContext("/", e -> {
                String corps = new String(e.getRequestBody().readAllBytes(), StandardCharsets.UTF_8);
                var h = e.getRequestHeaders();
                synchronized (serveur.recues) {
                    serveur.recues.add(String.join(" | ", e.getRequestMethod() + " " + e.getRequestURI(), "" + h.getFirst("Authorization"), "" + h.getFirst("If-None-Match"), corps));
                }
                try (e) {
                    reponse.repondre(e, corps);
                }
            });
            http.start();
            return serveur;
        }

        URI adresse() {
            return URI.create("http://127.0.0.1:" + http.getAddress().getPort() + "/");
        }

        @Override
        public void close() {
            http.stop(0);
        }
    }

    private static final class Memoire implements Reseau.Coffre {
        String jeton = "";
        String suite = "";

        @Override
        public String jeton() {
            return jeton;
        }

        @Override
        public String suite() {
            return suite;
        }

        @Override
        public void ranger(String jeton, String suite) {
            this.jeton = jeton;
            this.suite = suite;
        }
    }

    public static void main(String[] args) throws Exception {
        regles();
        lire();
        redirections();
        administrer();
        connexion();
        telecharger();
        annuler();
        System.out.println("Essais de la coquille Android : tout va bien.");
    }

    // ---------------------------------------------------------------- Les règles

    private static void regles() {
        // Les mêmes cas que « administration_bornee » dans github.rs. Après la barre : un champ du corps de la demande.
        for (String cas : List.of(
                "GET repos/a/b",
                "GET repos/a/launcher/contents/catalogue.json",
                "GET repos/a/b/contents/.github/workflows/xenaris.yml?ref=xenaris/publication",
                "GET repos/a/b/git/trees/main?recursive=1",
                "GET repos/a/b/git/ref/heads/main",
                "GET repos/a/b/pulls?state=open&head=a:xenaris/publication",
                "PUT repos/a/launcher/contents/catalogue.json",
                "PUT repos/a/b/contents/.github/workflows/xenaris.yml | branch=xenaris/publication",
                "POST repos/a/b/git/refs | ref=refs/heads/xenaris/publication",
                "POST repos/a/b/pulls | head=xenaris/publication",
                "POST graphql | query=query { viewer { login } }")) {
            vrai(permis(cas), cas);
        }
        for (String cas : List.of(
                "DELETE repos/a/b",
                "PATCH repos/a/b",
                "PUT repos/a/b/collaborators/x",
                "PUT repos/a/b/pulls/1/merge",
                "PUT repos/a/b/contents",
                "PUT repos/a/b/contents/catalogue.json",
                "PUT repos/a/launcher/contents/catalogue.json | branch=autre",
                "PUT repos/a/launcher/contents/src-tauri/src/lib.rs",
                "PUT repos/a/b/contents/.github/workflows/xenaris.yml",
                "PUT repos/a/b/contents/.github/workflows/ci.yml | branch=xenaris/publication",
                "POST repos/a/launcher/git/refs | ref=refs/tags/v99.0.0",
                "POST repos/a/b/git/refs | ref=refs/heads/main",
                "POST repos/a/b/pulls | head=pirate:main",
                "POST repos/a/b/hooks",
                "GET repos/a/b/actions/secrets",
                "GET repos/a/../../user",
                "GET repos/a/b/contents/%2e%2e/%2E%2e/hooks",
                "GET repos/a/b/contents/..%2Fhooks",
                "GET repos/a/b/contents/../hooks",
                "GET repos/a/b/",
                "GET user",
                "GET user/emails",
                "GET https://pirate.example/repos/a/b",
                "GET //pirate.example/repos/a/b",
                "GET /repos/a/b",
                "GET graphql",
                "POST graphql",
                "POST graphql | query=mutation { deleteRef }",
                "POST graphql | query=query { a } mutation { b }",
                "POST graphql | query=  { viewer { login } }",
                "GET repos/a/b c",
                "GET repos/a/b\nX: y",
                "GET ")) {
            vrai(!permis(cas), cas);
        }

        for (String chemin : List.of("user", "repos/a/b", "repos/a/b/releases/latest", "repos/a/b/contents/catalogue.json")) {
            vrai(Regles.lecture(chemin), chemin);
        }
        for (String chemin : List.of("", "users", "user/emails", "repos/a", "repos/a/b/", "repos/a/b/contents/secret", "repos/a/../releases/latest", "repos/a/b?x=y", "//pirate/user", "https://pirate.example/", "repos/a/b/releases/latest/x")) {
            vrai(!Regles.lecture(chemin), chemin);
        }

        for (String adresse : List.of("https://exemple.fr", "http://192.168.1.4:8080/a?b=c#d", "https://xn--t-9ja6b.fr/x|y", "https://github.com/a/b/releases")) {
            vrai(Regles.adresse(adresse), adresse);
        }
        for (String adresse : List.of("", "https://", "javascript:alert(1)", "intent://x#Intent;end", "file:///etc/passwd", "https://github.com@ailleurs.fr/", "https://a\\@b.fr", "https://a b", "https://a.fr/\n", " https://a.fr", "tel:15")) {
            vrai(!Regles.adresse(adresse), adresse);
        }
        vrai(Regles.jeton(JETON) && !Regles.jeton("ghp_court") && !Regles.jeton(JETON + "\r\nX: y") && !Regles.jeton(JETON + "é"), "jeton");
        vrai(Regles.paquet("fr.exemple.App_2") && !Regles.paquet("fr") && !Regles.paquet("fr..a") && !Regles.paquet("fr.a/b") && !Regles.paquet("fr.2a"), "paquet");

        egal("fait", Regles.issue(0, ""));
        egal("refuse", Regles.issue(3, "INSTALL_FAILED_ABORTED: User rejected permissions"));
        egal("bloque", Regles.issue(3, "INSTALL_FAILED_VERIFICATION_FAILURE: Install not allowed"));
        egal("signature", Regles.issue(5, "INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package fr.a signatures do not match newer version; ignoring!"));
        egal("echec", Regles.issue(5, "INSTALL_FAILED_CONFLICTING_PROVIDER"));
        egal("place", Regles.issue(6, ""));
        egal("incompatible", Regles.issue(7, ""));
        egal("echec", Regles.issue(1, ""));
    }

    // ---------------------------------------------------------------- Lire et écrire

    private static void lire() throws Exception {
        try (Serveur s = Serveur.ouvrir((e, corps) -> {
            e.getResponseHeaders().add("ETag", "\"v1\"");
            e.getResponseHeaders().add("X-RateLimit-Remaining", "12");
            e.getResponseHeaders().add("Set-Cookie", "secret=1");
            boolean connu = "\"v1\"".equals(e.getRequestHeaders().getFirst("If-None-Match"));
            String accept = e.getRequestHeaders().getFirst("Accept");
            texte(e, connu ? 304 : e.getRequestURI().getPath().endsWith("latest") ? 404 : 200, connu ? "" : accept + " é");
        })) {
            Memoire coffre = new Memoire();
            Reseau reseau = reseau(s, coffre);
            Reseau.Reponse un = reseau.lire("repos/a/b", "");
            egal(200, un.code());
            egal(Reseau.JSON + " é", un.corps());
            egal(Map.of("etag", "\"v1\"", "x-ratelimit-remaining", "12"), un.entetes());
            egal(Reseau.BRUT + " é", reseau.lire("repos/a/b/contents/catalogue.json", "").corps());
            egal(404, reseau.lire("repos/a/b/releases/latest", "").code());
            coffre.jeton = JETON;
            egal(304, reseau.lire("repos/a/b", "\"v1\"").code());
            egal("GET /repos/a/b | Bearer " + JETON + " | \"v1\" | ", s.recues.get(3));
            egal("GET /repos/a/b | null | null | ", s.recues.get(0));
            panne("interdit", () -> reseau.lire("user/emails", ""));
            egal(4, s.recues.size());
        }
        // Une réponse sans fin n'emplit pas la mémoire.
        try (Serveur s = Serveur.ouvrir((e, corps) -> {
            e.sendResponseHeaders(200, 0);
            for (int i = 0; i < 200; i++) {
                e.getResponseBody().write(new byte[1 << 16]);
            }
        })) {
            panne("reseau", () -> reseau(s, new Memoire()).lire("repos/a/b", ""));
        }
        // Personne au bout.
        Serveur ferme = Serveur.ouvrir((e, corps) -> {});
        ferme.close();
        panne("reseau", () -> reseau(ferme, new Memoire()).lire("user", ""));
    }

    /** Le jeton ne suit jamais une redirection qui sort de l'API. */
    private static void redirections() throws Exception {
        String empreinte = empreinte(APK);
        try (Serveur stockage = Serveur.ouvrir((e, corps) -> {
                    e.sendResponseHeaders(200, APK.length);
                    e.getResponseBody().write(APK);
                });
                Serveur api = Serveur.ouvrir((e, corps) -> {
                    String chemin = e.getRequestURI().getPath();
                    e.getResponseHeaders().add("Location", switch (chemin) {
                        case "/repos/a/ancien/releases/assets/1" -> "/repositories/7/releases/assets/1";
                        case "/repositories/7/releases/assets/1" -> stockage.adresse() + "fichier?signature=secrete";
                        case "/repos/a/pirate/releases/assets/1" -> "ftp://pirate.example/";
                        case "/repos/a/perdu/releases/assets/1" -> "https://autre.example/";
                        default -> chemin;
                    });
                    e.sendResponseHeaders(302, -1);
                })) {
            Memoire coffre = new Memoire();
            coffre.jeton = JETON;
            Reseau reseau = reseau(api, coffre);
            File cible = File.createTempFile("essai", ".apk");
            egal(200, reseau.telecharger("a/ancien", 1, APK.length, empreinte, cible, n -> {}, new Reseau.Arret()).code());
            egal(APK.length, (int) cible.length());
            vrai(api.recues.stream().allMatch(r -> r.contains("Bearer " + JETON)), "l’API reçoit le jeton");
            egal(List.of("GET /fichier?signature=secrete | null | null | "), stockage.recues);
            // Un autre protocole que celui de l'API est refusé, dans les deux sens ; une boucle aussi.
            for (String depot : List.of("a/pirate", "a/perdu", "a/boucle")) {
                panne("reseau", () -> reseau.telecharger(depot, 1, APK.length, empreinte, cible, n -> {}, new Reseau.Arret()));
            }
            vrai(!cible.exists(), "effacé");
        }
        Memoire coffre = new Memoire();
        coffre.jeton = JETON;
        Reseau github = new Reseau(URI.create("https://api.github.com/"), URI.create("https://github.com/"), "essai", coffre);
        vrai(github.entetes(URI.create("https://API.github.com:443/user"), "x", "e").containsKey("Authorization"), "la même adresse");
        for (String ailleurs : List.of("http://api.github.com/user", "https://api.github.com.pirate.example/", "https://api.github.com:8443/", "https://github.com/", "https://objects.githubusercontent.com/")) {
            egal(List.of("User-Agent", "Accept"), List.copyOf(github.entetes(URI.create(ailleurs), "x", "e").keySet()));
        }
    }

    private static boolean permis(String cas) {
        String[] demande = cas.split(" \\| ", 2);
        String[] route = demande[0].split(" ", 2);
        String[] champ = demande.length == 2 ? demande[1].split("=", 2) : new String[] {"message", "essai"};
        return Regles.permis(route[0], route[1], Map.of(champ[0], champ[1]), "a/launcher");
    }

    private static void administrer() throws Exception {
        try (Serveur s = Serveur.ouvrir((e, corps) -> texte(e, e.getRequestMethod().equals("PUT") ? 409 : 200, "{}"))) {
            Memoire coffre = new Memoire();
            coffre.jeton = JETON;
            Reseau reseau = reseau(s, coffre);
            egal(409, reseau.administrer("PUT", "repos/a/b/contents/catalogue.json", "{\"message\":\"é\"}", Map.of(), "a/b").code());
            egal(200, reseau.administrer("GET", "repos/a/b/git/trees/main?recursive=1", null, Map.of(), "a/b").code());
            egal(200, reseau.administrer("POST", "graphql", "{\"query\":\"query { a }\"}", Map.of("query", "query { a }"), "a/b").code());
            panne("interdit", () -> reseau.administrer("DELETE", "repos/a/b", null, Map.of(), "a/b"));
            panne("interdit", () -> reseau.administrer("POST", "graphql", "{}", Map.of("query", "mutation { a }"), "a/b"));
            egal("PUT /repos/a/b/contents/catalogue.json | Bearer " + JETON + " | null | {\"message\":\"é\"}", s.recues.get(0));
            egal(3, s.recues.size());
        }
        try (Serveur s = Serveur.ouvrir((e, corps) -> texte(e, 401, "{}"))) {
            egal(401, reseau(s, new Memoire()).administrer("POST", "repos/a/b/pulls", "{}", Map.of("head", "xenaris/publication"), "a/b").code());
            Memoire refuse = new Memoire();
            refuse.jeton = JETON;
            Reseau reseau = reseau(s, refuse);
            reseau.lire("user", "");
            vrai(reseau.connecte() && s.recues.get(1).contains("Bearer"), "essayé");
            reseau.taire();
            reseau.lire("user", "");
            vrai(!reseau.connecte() && !s.recues.get(2).contains("Bearer"), "un jeton refusé ne part plus");
            reseau.garderJeton(JETON);
            vrai(reseau.connecte(), "recollé, il est essayé de nouveau");
        }
    }

    // ---------------------------------------------------------------- Le compte

    private static void connexion() throws Exception {
        List<String> suites = new ArrayList<>(List.of(
                "error=authorization_pending&error_description=encore",
                "access_token=" + JETON + "&expires_in=28800&refresh_token=" + SUITE + "&scope=&token_type=bearer",
                "access_token=" + JETON.replace('a', 'c') + "&refresh_token=" + SUITE.replace('b', 'd'),
                "error=bad_refresh_token",
                "token_type=bearer",
                "%%%=a"));
        try (Serveur s = Serveur.ouvrir((e, corps) -> texte(e, 200, e.getRequestURI().getPath().endsWith("code") ? "device_code=dc&expires_in=900&interval=5&user_code=AB-CD&verification_uri=https%3A%2F%2Fgithub.com%2Flogin%2Fdevice" : suites.remove(0)))) {
            Memoire coffre = new Memoire();
            Reseau reseau = new Reseau(URI.create("http://127.0.0.1:1/"), s.adresse(), "essai", coffre);
            egal(Map.of("device_code", "dc", "expires_in", "900", "interval", "5", "user_code", "AB-CD", "verification_uri", "https://github.com/login/device"), reseau.connexion("login/device/code", Map.of("client_id", "Iv1.é&")));
            egal("POST /login/device/code | null | null | client_id=Iv1.%C3%A9%26", s.recues.get(0));
            Map<String, String> echange = Map.of("client_id", "Iv1", "device_code", "dc");
            egal(Map.of("error", "authorization_pending"), reseau.connexion("login/oauth/access_token", echange));
            egal("", coffre.jeton);

            // Les jetons vont au coffre, jamais dans la réponse.
            egal(Map.of("expires_in", "28800"), reseau.connexion("login/oauth/access_token", echange));
            egal(List.of(JETON, SUITE), List.of(coffre.jeton, coffre.suite));
            Map<String, String> renouveler = Map.of("client_id", "Iv1", "grant_type", "refresh_token");
            egal(Map.of(), reseau.connexion("login/oauth/access_token", renouveler));
            vrai(s.recues.get(3).contains("refresh_token=" + SUITE) && !s.recues.get(3).contains("Bearer"), "renouvelé avec la suite");
            egal(JETON.replace('a', 'c'), coffre.jeton);
            egal(Map.of("error", "bad_refresh_token"), reseau.connexion("login/oauth/access_token", renouveler));
            egal(Map.of("error", "réponse sans jeton"), reseau.connexion("login/oauth/access_token", echange));
            egal(Map.of("error", "réponse illisible"), reseau.connexion("login/oauth/access_token", echange));
            egal(JETON.replace('a', 'c'), coffre.jeton);

            panne("interdit", () -> reseau.connexion("login/oauth/authorize", Map.of()));
            panne("jeton", () -> reseau.garderJeton("pas un jeton"));
            reseau.garderJeton(JETON);
            egal(List.of(JETON, ""), List.of(coffre.jeton, coffre.suite));
            panne("coffre", () -> reseau.connexion("login/oauth/access_token", renouveler));
            reseau.garderJeton("");
            egal("", coffre.jeton);
        }
        // Déconnecté pendant que GitHub répondait : le jeton en retard ne revient pas.
        Memoire quitte = new Memoire();
        quitte.ranger(JETON, SUITE);
        try (Serveur s = Serveur.ouvrir((e, corps) -> {
            quitte.ranger("", "");
            texte(e, 200, "access_token=" + JETON.replace('a', 'c') + "&refresh_token=" + SUITE);
        })) {
            Reseau reseau = new Reseau(URI.create("http://127.0.0.1:1/"), s.adresse(), "essai", quitte);
            egal(Map.of("error", "remplacée"), reseau.connexion("login/oauth/access_token", Map.of("client_id", "Iv1", "grant_type", "refresh_token")));
            egal("", quitte.jeton);
        }
        try (Serveur s = Serveur.ouvrir((e, corps) -> texte(e, 503, "panne"))) {
            egal(Map.of("error", "code 503"), reseau(s, new Memoire()).connexion("login/device/code", Map.of()));
        }
    }

    // ---------------------------------------------------------------- Recevoir un fichier

    private static void telecharger() throws Exception {
        try (Serveur s = Serveur.ouvrir((e, corps) -> {
            String fichier = e.getRequestURI().getPath().replaceAll(".*/", "");
            if (fichier.equals("404")) {
                texte(e, 404, "{}");
                return;
            }
            int longueur = fichier.equals("2") ? APK.length / 2 : APK.length;
            e.sendResponseHeaders(200, fichier.equals("3") ? APK.length : 0); // 0 : longueur non dite
            for (int i = 0; i < longueur; i += 100_000) {
                e.getResponseBody().write(APK, i, Math.min(100_000, longueur - i));
                e.getResponseBody().flush();
                pause(fichier.equals("4") ? 20 : 0);
            }
        })) {
            Reseau reseau = reseau(s, new Memoire());
            File cible = File.createTempFile("essai", ".apk");
            List<Long> avance = new ArrayList<>();
            long debut = System.nanoTime();
            egal(200, reseau.telecharger("a/b", 4, APK.length, empreinte(APK), cible, avance::add, new Reseau.Arret()).code());
            egal(empreinte(APK), empreinte(Files.readAllBytes(cible.toPath())));
            egal((long) APK.length, avance.get(avance.size() - 1));
            vrai(avance.size() >= 3 && avance.size() <= 2 + (System.nanoTime() - debut) / 100_000_000, "dix nouvelles par seconde au plus : " + avance.size());

            egal(404, reseau.telecharger("a/b", 404, 1, empreinte(APK), cible, n -> {}, new Reseau.Arret()).code());
            refuse(reseau, "empreinte", 1, APK.length, empreinte(octets(5)), cible);
            refuse(reseau, "empreinte", 1, APK.length - 1, empreinte(APK), cible);
            refuse(reseau, "coupe", 2, APK.length, empreinte(APK), cible);
            refuse(reseau, "interdit", 1, APK.length, "", cible);
            refuse(reseau, "interdit", -1, APK.length, empreinte(APK), cible);
            refuse(reseau, "place", 1, APK.length, empreinte(APK), new File(cible, "impossible"));
        }
    }

    private static void refuse(Reseau reseau, String code, long fichier, long octets, String empreinte, File cible) throws Exception {
        panne(code, () -> reseau.telecharger("a/b", fichier, octets, empreinte, cible, n -> {}, new Reseau.Arret()));
        vrai(code.equals("interdit") || !cible.exists(), code + " : le fichier est jeté");
    }

    /**
     * Annuler pendant que le fichier arrive, goutte à goutte. Une lecture où plus rien n'arrive n'est pas essayée ici : seul Android la réveille
     * quand on ferme la connexion ; un ordinateur attend la fin du délai.
     */
    private static void annuler() throws Exception {
        CountDownLatch commence = new CountDownLatch(1);
        try (Serveur s = Serveur.ouvrir((e, corps) -> {
            e.sendResponseHeaders(200, APK.length);
            for (int i = 0; i < 1000; i++) {
                e.getResponseBody().write(APK, i, 1);
                e.getResponseBody().flush();
                commence.countDown();
                pause(20);
            }
        })) {
            File cible = File.createTempFile("essai", ".apk");
            Reseau.Arret arret = new Reseau.Arret();
            new Thread(() -> {
                attendre(commence);
                arret.demander();
            }).start();
            long debut = System.nanoTime();
            panne("annule", () -> reseau(s, new Memoire()).telecharger("a/b", 1, APK.length, empreinte(APK), cible, n -> {}, arret));
            vrai(System.nanoTime() - debut < 5_000_000_000L, "tout de suite");
            vrai(!cible.exists(), "effacé");

            // À n'importe quel instant, même pendant que la connexion s'ouvre : toujours « annulé », jamais une erreur de Java.
            for (int i = 0; i < 60; i++) {
                Reseau.Arret autre = new Reseau.Arret();
                long attente = i * 100_000L;
                new Thread(() -> {
                    LockSupport.parkNanos(attente);
                    autre.demander();
                }).start();
                panne("annule", () -> reseau(s, new Memoire()).telecharger("a/b", 1, APK.length, empreinte(APK), cible, n -> {}, autre));
            }
        }
    }

    // ---------------------------------------------------------------- Outils

    private interface Geste {
        void faire() throws Exception;
    }

    private static Reseau reseau(Serveur s, Reseau.Coffre coffre) {
        return new Reseau(s.adresse(), s.adresse(), "essai", coffre);
    }

    private static void texte(HttpExchange e, int code, String texte) throws IOException {
        byte[] octets = texte.getBytes(StandardCharsets.UTF_8);
        e.sendResponseHeaders(code, octets.length == 0 ? -1 : octets.length);
        if (octets.length > 0) {
            e.getResponseBody().write(octets);
        }
    }

    private static byte[] octets(int taille) {
        byte[] octets = new byte[taille];
        new Random(taille).nextBytes(octets);
        return octets;
    }

    private static String empreinte(byte[] octets) {
        try {
            return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(octets));
        } catch (Exception e) {
            throw new AssertionError(e);
        }
    }

    private static void attendre(CountDownLatch signal) {
        try {
            signal.await(10, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            throw new AssertionError(e);
        }
    }

    private static void pause(long ms) {
        try {
            Thread.sleep(ms);
        } catch (InterruptedException e) {
            throw new AssertionError(e);
        }
    }

    private static void vrai(boolean condition, String quoi) {
        if (!condition) {
            throw new AssertionError(quoi);
        }
    }

    private static void egal(Object attendu, Object obtenu) {
        vrai(Objects.equals(attendu, obtenu), "attendu : " + attendu + "\n obtenu : " + obtenu);
    }

    private static void panne(String code, Geste geste) throws Exception {
        try {
            geste.faire();
        } catch (IOException e) {
            Panne panne = Panne.reseau(e);
            egal(code, panne.code);
            vrai(!panne.getMessage().contains("://") && !panne.getMessage().contains("ghu_"), "ni adresse ni jeton : " + panne.getMessage());
            return;
        }
        throw new AssertionError("« " + code + " » attendu");
    }
}
