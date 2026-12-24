package fr.xenaris.launcher;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.WindowInsets;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Map;

/** L'écran du launcher : l'interface livrée dans le paquet, et elle seule. */
public final class Principale extends Activity {
    /** Une adresse qui n'existe pas sur Internet : tout ce qu'elle sert vient du paquet. */
    private static final String HOTE = "launcher.xenaris";

    /** Celle de tauri.conf.json, sans aucune connexion : la page ne parle qu'au pont. */
    private static final String CSP = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

    private static final Map<String, String> TYPES = Map.of("html", "text/html", "js", "text/javascript", "css", "text/css", "svg", "image/svg+xml", "png", "image/png", "woff2", "font/woff2");

    /** Le bouton retour ferme d'abord ce qui est posé sur la page : menu, fenêtre, puis tiroir. Vrai s'il y avait quelque chose. */
    private static final String FERMER =
            """
            (() => {
              const pose = document.querySelector(':popover-open') ?? document.querySelector('dialog[open]');
              if (pose) pose.matches('dialog') ? pose.close() : pose.hidePopover();
              else if (document.querySelector('[aria-expanded="true"]')) document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
              else return false;
              return true;
            })()
            """;

    private WebView page;
    private Pont pont;
    private boolean devant;
    /** Questions d'Android arrivées pendant que le launcher n'était pas devant : il refuserait de les montrer. */
    private final Deque<Intent> questions = new ArrayDeque<>();

    @Override
    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"}) // seule l'interface livrée est chargée, voir Interface
    protected void onCreate(Bundle etat) {
        super.onCreate(etat);
        // Ouvert depuis l'installateur puis depuis l'accueil, Android en empile deux : le premier suffit.
        if (!isTaskRoot() && Intent.ACTION_MAIN.equals(getIntent().getAction())) {
            finish();
            return;
        }
        int fond = getColor(R.color.fond);
        page = new WebView(this);
        page.setBackgroundColor(fond);
        FrameLayout cadre = new FrameLayout(this);
        cadre.setBackgroundColor(fond);
        cadre.addView(page);
        if (Build.VERSION.SDK_INT >= 30) {
            // Depuis Android 15, l'écran va d'un bord à l'autre : barres, encoche et clavier prennent leur place ici.
            cadre.setOnApplyWindowInsetsListener((vue, bords) -> {
                Insets marges = bords.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                vue.setPadding(marges.left, marges.top, marges.right, marges.bottom);
                return WindowInsets.CONSUMED;
            });
        }
        setContentView(cadre);

        WebView.setWebContentsDebuggingEnabled(false);
        WebSettings reglages = page.getSettings();
        reglages.setJavaScriptEnabled(true);
        reglages.setDomStorageEnabled(true);
        reglages.setAllowFileAccess(false);
        reglages.setAllowContentAccess(false);
        reglages.setGeolocationEnabled(false);
        reglages.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        page.setWebViewClient(new Interface());
        pont = new Pont(this, page);
        page.addJavascriptInterface(pont, "XenarisAndroid");
        if (etat == null || page.restoreState(etat) == null) {
            page.loadUrl("https://" + HOTE + "/");
        }
    }

    /** Montre une question d'Android, maintenant ou au retour de l'utilisateur. */
    void demander(Intent question) {
        questions.add(question);
        if (devant) {
            poserLesQuestions();
        }
    }

    private void poserLesQuestions() {
        while (!questions.isEmpty()) {
            startActivity(questions.remove());
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (pont != null) {
            devant = true;
            poserLesQuestions();
            pont.signaler("retour");
        }
    }

    @Override
    protected void onPause() {
        devant = false;
        super.onPause();
    }

    @Override
    protected void onStop() {
        super.onStop();
        if (pont != null && !isChangingConfigurations()) {
            pont.signaler("depart");
        }
    }

    @Override
    protected void onSaveInstanceState(Bundle etat) {
        super.onSaveInstanceState(etat);
        if (page != null) {
            page.saveState(etat);
        }
    }

    @Override
    protected void onDestroy() {
        if (pont != null) {
            pont.fermer();
            ((FrameLayout) page.getParent()).removeView(page);
            page.destroy();
        }
        super.onDestroy();
    }

    @Override
    @SuppressWarnings("deprecation") // le manifeste garde ce chemin-là, le même sur toutes les versions
    public void onBackPressed() {
        page.evaluateJavascript(FERMER, ferme -> {
            if ("true".equals(ferme)) {
                return;
            }
            if (page.canGoBack()) {
                page.goBack();
            } else {
                super.onBackPressed();
            }
        });
    }

    /** Sert l'interface depuis le paquet. Toute autre adresse est refusée : rien ne vient du réseau, et le pont n'a qu'une page. */
    private final class Interface extends WebViewClient {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebView vue, WebResourceRequest demande) {
            Uri adresse = demande.getUrl();
            if (!interne(adresse)) {
                return refus(403, "Forbidden");
            }
            String chemin = "/".equals(adresse.getPath()) ? "/index.html" : String.valueOf(adresse.getPath());
            String type = TYPES.get(chemin.substring(chemin.lastIndexOf('.') + 1));
            if (type == null || chemin.contains("..")) {
                return refus(404, "Not Found");
            }
            try {
                Map<String, String> entetes = Map.of("Content-Security-Policy", CSP, "X-Content-Type-Options", "nosniff", "Referrer-Policy", "no-referrer", "Cache-Control", "no-store");
                return new WebResourceResponse(type, "utf-8", 200, "OK", entetes, getAssets().open("interface" + chemin));
            } catch (IOException e) {
                return refus(404, "Not Found");
            }
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView vue, WebResourceRequest demande) {
            if (interne(demande.getUrl())) {
                return false;
            }
            if (demande.hasGesture()) {
                try {
                    pont.naviguer(demande.getUrl().toString());
                } catch (Panne | ActivityNotFoundException e) {
                    // Pas une adresse de navigateur, ou pas de navigateur : la page ne bouge pas.
                }
            }
            return true;
        }

        private boolean interne(Uri adresse) {
            return "https".equals(adresse.getScheme()) && HOTE.equals(adresse.getAuthority());
        }

        private WebResourceResponse refus(int code, String raison) {
            return new WebResourceResponse("text/plain", "utf-8", code, raison, Map.of(), new ByteArrayInputStream(new byte[0]));
        }
    }
}
