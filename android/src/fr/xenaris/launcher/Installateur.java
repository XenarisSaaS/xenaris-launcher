package fr.xenaris.launcher;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentSender;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.os.Build;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.SecureRandom;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

/** Installer et désinstaller : Android fait le travail, demande souvent confirmation, puis répond à {@link Reception}. */
final class Installateur {
    /** Ce qui suit une demande. Toujours sur le fil de l'écran. */
    interface Suite {
        /** Android a une question à poser à l'utilisateur. */
        void demander(Intent question);

        void finir(String issue, String detail);
    }

    /** `renoncer` : présent si aucune question ne doit être posée. */
    private record Attente(Suite suite, Runnable renoncer) {}

    /** Demandes sans réponse. Le numéro part au hasard : une réponse à un launcher fermé depuis ne tombe sur personne. */
    private static final Map<Integer, Attente> ATTENTES = new ConcurrentHashMap<>();
    private static final AtomicInteger NUMERO = new AtomicInteger(new SecureRandom().nextInt(1 << 30));
    private static final String CLE = "numero";

    private final Context contexte;
    private final PackageInstaller android;

    Installateur(Context contexte) {
        this.contexte = contexte;
        android = contexte.getPackageManager().getPackageInstaller();
    }

    /** Rend de quoi y renoncer tant qu'Android n'a pas commencé. `silencieux` : renoncer plutôt que poser une question. */
    Runnable installer(File apk, String paquet, boolean silencieux, Suite suite) throws IOException {
        PackageInstaller.SessionParams reglages = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        reglages.setAppPackageName(paquet);
        reglages.setSize(apk.length());
        reglages.setInstallReason(PackageManager.INSTALL_REASON_USER);
        if (Build.VERSION.SDK_INT >= 31) {
            reglages.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED); // une mise à jour, si Android le veut bien
        }
        int numero = android.createSession(reglages);
        Runnable renoncer = () -> {
            try {
                android.abandonSession(numero);
            } catch (SecurityException e) {
                // Déjà finie.
            }
        };
        try (PackageInstaller.Session session = android.openSession(numero)) {
            try (InputStream entree = new FileInputStream(apk);
                    OutputStream sortie = session.openWrite("base.apk", 0, apk.length())) {
                byte[] tampon = new byte[1 << 16];
                for (int n; (n = entree.read(tampon)) >= 0; ) {
                    sortie.write(tampon, 0, n);
                }
                session.fsync(sortie);
            }
            session.commit(reponse(suite, silencieux ? renoncer : null));
        } catch (IOException | RuntimeException e) {
            renoncer.run();
            throw e;
        }
        return renoncer;
    }

    void desinstaller(String paquet, Suite suite) {
        android.uninstall(paquet, reponse(suite, null));
    }

    private IntentSender reponse(Suite suite, Runnable renoncer) {
        int numero = NUMERO.incrementAndGet();
        ATTENTES.put(numero, new Attente(suite, renoncer));
        Intent retour = new Intent(contexte, Reception.class).putExtra(CLE, numero);
        // Modifiable : c'est Android qui y écrit sa réponse. Adressée à notre classe, elle ne peut aller nulle part ailleurs.
        int droits = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
        return PendingIntent.getBroadcast(contexte, numero, retour, droits).getIntentSender();
    }

    /** Déclarée non exportée : aucune autre application ne peut lui parler. */
    public static final class Reception extends BroadcastReceiver {
        @Override
        public void onReceive(Context contexte, Intent reponse) {
            int numero = reponse.getIntExtra(CLE, 0);
            int statut = reponse.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            Attente attente = ATTENTES.get(numero);
            if (attente == null) {
                return;
            }
            Intent question = statut == PackageInstaller.STATUS_PENDING_USER_ACTION ? question(reponse) : null;
            if (question != null && attente.renoncer == null) {
                attente.suite.demander(question);
                return;
            }
            ATTENTES.remove(numero);
            if (question != null) {
                attente.renoncer.run();
                attente.suite.finir("demande", "");
                return;
            }
            String message = String.valueOf(reponse.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
            attente.suite.finir(Regles.issue(statut, message), message);
        }

        @SuppressWarnings("deprecation") // la forme typée n'existe qu'à partir d'Android 13
        private static Intent question(Intent reponse) {
            return reponse.getParcelableExtra(Intent.EXTRA_INTENT);
        }
    }
}
