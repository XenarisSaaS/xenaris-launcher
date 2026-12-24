package fr.xenaris.launcher;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.Key;
import java.security.KeyStore;
import java.security.ProviderException;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.spec.GCMParameterSpec;

/** Les jetons de GitHub, chiffrés avec une clé qui ne sort jamais du téléphone (Android Keystore). Rien ici n'écrit dans un journal. */
final class CoffreAndroid implements Reseau.Coffre {
    private static final String NOM = "github";
    private static final String CHIFFRE = "AES/GCM/NoPadding";
    private static final int SEL = 12;

    private final SharedPreferences fichier;
    /** Le jeton et sa suite, une fois lus */
    private String[] lus;

    CoffreAndroid(Context contexte) {
        fichier = contexte.getSharedPreferences("coffre", Context.MODE_PRIVATE);
    }

    @Override
    public synchronized String jeton() {
        return lire()[0];
    }

    @Override
    public synchronized String suite() {
        return lire()[1];
    }

    private String[] lire() {
        if (lus == null) {
            lus = new String[] {"", ""};
            try {
                byte[] range = Base64.decode(fichier.getString(NOM, ""), Base64.NO_WRAP);
                if (range.length > SEL) {
                    Cipher chiffre = Cipher.getInstance(CHIFFRE);
                    chiffre.init(Cipher.DECRYPT_MODE, cle(), new GCMParameterSpec(128, range, 0, SEL));
                    String[] clairs = new String(chiffre.doFinal(range, SEL, range.length - SEL), StandardCharsets.UTF_8).split("\n", -1);
                    lus = clairs.length == 2 ? clairs : lus;
                }
            } catch (GeneralSecurityException | IOException | ProviderException | IllegalArgumentException e) {
                // Clé perdue (téléphone remplacé) ou coffre muet : pas connecté, il suffira de se reconnecter.
            }
        }
        return lus;
    }

    @Override
    public synchronized void ranger(String jeton, String suite) throws Panne {
        SharedPreferences.Editor ecriture = fichier.edit().remove(NOM);
        if (!jeton.isEmpty()) {
            try {
                Cipher chiffre = Cipher.getInstance(CHIFFRE);
                chiffre.init(Cipher.ENCRYPT_MODE, cle());
                byte[] secret = chiffre.doFinal((jeton + "\n" + suite).getBytes(StandardCharsets.UTF_8));
                byte[] range = new byte[SEL + secret.length];
                System.arraycopy(chiffre.getIV(), 0, range, 0, SEL);
                System.arraycopy(secret, 0, range, SEL, secret.length);
                ecriture.putString(NOM, Base64.encodeToString(range, Base64.NO_WRAP));
            } catch (GeneralSecurityException | IOException | ProviderException e) {
                throw new Panne("coffre", e.getClass().getSimpleName());
            }
        }
        if (!ecriture.commit()) {
            throw new Panne("coffre", "pas écrit");
        }
        lus = new String[] {jeton, suite};
    }

    private static Key cle() throws GeneralSecurityException, IOException {
        KeyStore magasin = KeyStore.getInstance("AndroidKeyStore");
        magasin.load(null);
        Key cle = magasin.getKey(NOM, null);
        if (cle != null) {
            return cle;
        }
        KeyGenerator fabrique = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        fabrique.init(
                new KeyGenParameterSpec.Builder(NOM, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .setKeySize(256)
                        .build());
        return fabrique.generateKey();
    }
}
