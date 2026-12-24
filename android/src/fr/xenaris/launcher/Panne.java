package fr.xenaris.launcher;

import java.io.IOException;

/** Ce qui a empêché de répondre : un mot que l'interface sait traduire (« Code » dans natif.ts), et un détail sans adresse ni secret. */
final class Panne extends IOException {
    private static final long serialVersionUID = 1;

    final String code;

    Panne(String code, String detail) {
        super(detail);
        this.code = code;
    }

    /** L'adresse d'un fichier privé contient une signature qui vaut un mot de passe : aucune ne sort d'ici. */
    static Panne reseau(IOException cause) {
        if (cause instanceof Panne panne) {
            return panne;
        }
        return new Panne("reseau", (cause.getClass().getSimpleName() + " : " + cause.getMessage()).replaceAll("https?://\\S+", "…"));
    }
}
