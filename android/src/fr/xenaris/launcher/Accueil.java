package fr.xenaris.launcher;

import android.annotation.TargetApi;
import android.app.Activity;
import android.window.SplashScreenView;
import java.time.Duration;
import java.time.Instant;

/**
 * L'écran de démarrage d'Android 12 et plus (thème, res/values-v31) : il montre le logo qui s'assemble, et la page reprend ce logo au
 * même endroit. Il reste donc en place jusqu'à la première image de la page : sans cela, on verrait le fond nu entre les deux.
 * À part de Principale : cette classe n'est chargée que là où ces écrans existent.
 */
@TargetApi(31)
final class Accueil {
    /** La page n'arrive pas : l'écran de démarrage s'en va quand même, il ne cache jamais une panne. */
    private static final long PATIENCE = 2000;

    /** Le logo finit de s'assembler avant de céder la place ; jamais plus que ce que dure l'animation du thème. */
    private static final long ANIMATION = 560;

    private SplashScreenView vue;
    private boolean pagePrete;
    private boolean retire;

    Accueil(Activity ecran) {
        // Android donne l'écran de démarrage à la première image de l'application, et attend qu'on le retire.
        ecran.getSplashScreen().setOnExitAnimationListener(recue -> {
            vue = recue;
            recue.postDelayed(this::retirer, PATIENCE);
            ceder();
        });
    }

    /** La page a dessiné sa première image : le fond et le logo, au même endroit. */
    void pagePrete() {
        pagePrete = true;
        ceder();
    }

    private void ceder() {
        if (vue == null || !pagePrete) {
            return;
        }
        Instant debut = vue.getIconAnimationStart();
        Duration duree = vue.getIconAnimationDuration();
        long reste = debut == null || duree == null ? 0 : Duration.between(Instant.now(), debut.plus(duree)).toMillis();
        vue.postDelayed(this::retirer, Math.max(0, Math.min(reste, ANIMATION)));
    }

    private void retirer() {
        if (!retire) {
            retire = true;
            vue.remove();
        }
    }
}
