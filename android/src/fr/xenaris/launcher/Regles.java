package fr.xenaris.launcher;

import java.util.Arrays;
import java.util.List;
import java.util.regex.Pattern;

/**
 * Ce que la page a le droit de demander. Tout est vérifié ici, même si l'interface l'a déjà fait : c'est la frontière.
 * Rien d'Android dans cette classe, elle est essayée sur un ordinateur (essais/).
 */
final class Regles {
    private static final Pattern DEPOT = Pattern.compile("[A-Za-z0-9-]{1,39}/(?!\\.{1,2}$)[A-Za-z0-9._-]{1,100}");
    private static final Pattern SIMPLE = Pattern.compile("[A-Za-z0-9_./?=&%,:-]+");
    private static final Pattern JETON = Pattern.compile("[A-Za-z0-9_]{20,255}");
    private static final Pattern PAQUET = Pattern.compile("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+");
    /** L'hôte ne contient ni « @ » ni barre oblique inversée : « https://github.com@ailleurs.fr » trompe l'œil. */
    private static final Pattern ADRESSE = Pattern.compile("https?://[^/?#@\\\\\\s\\p{Cntrl}]+([/?#][^\\s\\p{Cntrl}]*)?");

    private Regles() {}

    static boolean depot(String depot) {
        return DEPOT.matcher(depot).matches();
    }

    /** Ce que GitHub fabrique (ghp_…, github_pat_…). Un collage raté ne doit pas finir dans un en-tête. */
    static boolean jeton(String jeton) {
        return JETON.matcher(jeton).matches();
    }

    static boolean paquet(String nom) {
        return nom.length() <= 255 && PAQUET.matcher(nom).matches();
    }

    /** Seulement ce qu'un navigateur ouvre. */
    static boolean adresse(String adresse) {
        return adresse.length() <= 4000 && ADRESSE.matcher(adresse).matches();
    }

    /** Ce que lit le moteur : le compte, la dernière version d'un dépôt, le catalogue. */
    static boolean lecture(String chemin) {
        if (chemin.equals("user")) {
            return true;
        }
        String[] morceaux = chemin.split("/");
        if (morceaux.length < 3) {
            return false;
        }
        String depot = morceaux[1] + "/" + morceaux[2];
        String page = "repos/" + depot;
        return depot(depot) && List.of(page, page + "/releases/latest", page + "/contents/catalogue.json").contains(chemin);
    }

    /**
     * Ce que la page Administration a le droit de demander : lire, écrire un fichier, ouvrir une branche et une pull request. Rien d'autre (ni
     * effacer un dépôt, ni toucher à ses réglages). La même règle que « permis » dans github.rs.
     *
     * @param question le champ « query » du corps, pour graphql
     */
    static boolean permis(String methode, String chemin, String question) {
        String route = chemin.split("\\?", 2)[0];
        List<String> morceaux = Arrays.asList(route.split("/", -1));
        if (!SIMPLE.matcher(chemin).matches() || morceaux.stream().anyMatch(m -> m.isEmpty() || m.equals(".") || m.equals("..") || m.toLowerCase(java.util.Locale.ROOT).contains("%2"))) {
            return false;
        }
        if (chemin.equals("graphql")) {
            return methode.equals("POST") && question.trim().startsWith("query") && !question.contains("mutation");
        }
        if (morceaux.size() < 3 || !morceaux.get(0).equals("repos") || !depot(morceaux.get(1) + "/" + morceaux.get(2))) {
            return false;
        }
        List<String> suite = morceaux.subList(3, morceaux.size());
        return switch (methode) {
            case "GET" -> suite.isEmpty() || List.of("contents", "git", "pulls").contains(suite.get(0));
            case "PUT" -> suite.size() >= 2 && suite.get(0).equals("contents");
            case "POST" -> suite.equals(List.of("git", "refs")) || suite.equals(List.of("pulls"));
            default -> false;
        };
    }

    /**
     * Comment finit une installation (« Issue » dans natif.ts), d'après PackageInstaller.STATUS_* et son message. Android range sous « abandonnée »
     * aussi bien un refus de l'utilisateur que celui de ses propres vérifications : seul le message les distingue.
     */
    static String issue(int statut, String message) {
        return switch (statut) {
            case 0 -> "fait";
            case 2 -> "bloque";
            case 3 -> message.contains("VERIFICATION") ? "bloque" : "refuse";
            case 5 -> message.contains("INCOMPATIBLE") ? "signature" : "echec";
            case 6 -> "place";
            case 7 -> "incompatible";
            default -> message.contains("VERIFICATION") ? "bloque" : "echec";
        };
    }
}
