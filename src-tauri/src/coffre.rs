//! La connexion à GitHub, dans le coffre du système (Secret Service, Gestionnaire d'identification Windows, trousseau de macOS).
//! Jamais dans un fichier.

use crate::contrat::Problem;
use keyring_core::{CredentialStore, Entry, Error};
use std::sync::{Arc, Mutex};

const SERVICE: &str = "fr.xenaris.launcher";
/// Le jeton, et celui qui sert à le renouveler (connexion par code : le premier ne vit que huit heures).
pub const JETON: &str = "github";
pub const SUITE: &str = "github-suite";

enum Lu {
    PasEncore,
    Oui(Option<String>),
    /// Coffre fermé ou refusé. On ne redemande pas de nous-mêmes : le système rouvrirait sa fenêtre de mot de passe à chaque fois.
    Refuse,
}

pub struct Coffre {
    magasin: Box<dyn Fn() -> Result<Arc<CredentialStore>, Error> + Send + Sync>,
    compte: &'static str,
    lu: Mutex<Lu>,
}

impl Coffre {
    pub fn du_systeme(compte: &'static str) -> Self {
        Self::avec(compte, || {
            #[cfg(target_os = "linux")]
            return Ok(zbus_secret_service_keyring_store::Store::new()?);
            #[cfg(windows)]
            return Ok(windows_native_keyring_store::Store::new()?);
            #[cfg(target_os = "macos")]
            return Ok(apple_native_keyring_store::keychain::Store::new()?);
            #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
            return Err(Error::NoDefaultStore);
        })
    }

    pub fn avec(compte: &'static str, magasin: impl Fn() -> Result<Arc<CredentialStore>, Error> + Send + Sync + 'static) -> Self {
        Self { magasin: Box::new(magasin), compte, lu: Mutex::new(Lu::PasEncore) }
    }

    fn entree(&self) -> Result<Entry, Error> {
        (self.magasin)()?.build(SERVICE, self.compte, None)
    }

    /// Lu une fois, puis gardé en mémoire. La première lecture peut attendre que l'utilisateur ouvre son coffre.
    pub fn jeton(&self) -> Option<String> {
        let mut lu = self.lu.lock().unwrap();
        if matches!(*lu, Lu::PasEncore) {
            *lu = match self.entree().and_then(|e| e.get_password()) {
                Ok(jeton) => Lu::Oui(Some(jeton)),
                Err(Error::NoEntry) => Lu::Oui(None),
                Err(_) => Lu::Refuse,
            };
        }
        if let Lu::Oui(jeton) = &*lu { jeton.clone() } else { None }
    }

    /// L'utilisateur est là et demande : un coffre refusé peut être redemandé.
    pub fn reessayer(&self) {
        let mut lu = self.lu.lock().unwrap();
        if matches!(*lu, Lu::Refuse) {
            *lu = Lu::PasEncore;
        }
    }

    /// Chaîne vide : oublie le jeton.
    pub fn enregistrer(&self, jeton: &str) -> Result<(), Problem> {
        let jeton = jeton.trim();
        // Ce que GitHub fabrique (ghp_…, github_pat_…, bientôt avec des points). Un collage raté ne doit pas finir dans un en-tête.
        if !jeton.is_empty() && !((20..=1024).contains(&jeton.len()) && jeton.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))) {
            return Err(Problem::dire("Ce n’est pas un jeton GitHub. Il commence par « github_pat_ » ou « ghp_ » : copie-le en entier."));
        }
        let ecrit = self.entree().and_then(|e| if jeton.is_empty() { e.delete_credential() } else { e.set_password(jeton) });
        match ecrit {
            Ok(()) | Err(Error::NoEntry) => {
                *self.lu.lock().unwrap() = Lu::Oui(Some(jeton.to_owned()).filter(|j| !j.is_empty()));
                Ok(())
            }
            Err(erreur) => Err(Problem::avec(
                "Le coffre de mots de passe du système n’a pas répondu : le jeton n’a pas été enregistré. Ouvre ta session avec un trousseau (GNOME Keyring, KWallet), puis réessaie.",
                erreur,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en_memoire() -> (Coffre, Coffre) {
        let magasin: Arc<CredentialStore> = keyring_core::mock::Store::new().unwrap();
        let autre = magasin.clone();
        (Coffre::avec(JETON, move || Ok(magasin.clone())), Coffre::avec(JETON, move || Ok(autre.clone())))
    }

    #[test]
    fn garde_puis_oublie() {
        let jeton = "github_pat_0123456789abcdef";
        let (coffre, relu) = en_memoire();
        assert_eq!(coffre.jeton(), None);
        coffre.enregistrer(&format!("  {jeton}\n")).unwrap();
        assert_eq!((coffre.jeton().as_deref(), relu.jeton().as_deref()), (Some(jeton), Some(jeton)));
        coffre.enregistrer("").unwrap();
        coffre.enregistrer("").unwrap();
        assert_eq!(coffre.jeton(), None);
    }

    #[test]
    fn colle_de_travers() {
        let (coffre, _) = en_memoire();
        for faux in ["ghp_court", "ghp_0123456789abcdef0123\r\nX-Autre: 1", "mot de passe avec des espaces", &"a".repeat(1100), "ghp_éééééééééééééééééé"]
        {
            assert!(coffre.enregistrer(faux).is_err());
        }
        assert_eq!(coffre.jeton(), None);
    }

    #[test]
    fn coffre_absent_dit_sans_bloquer_ni_insister() {
        let demandes = Arc::new(Mutex::new(0));
        let compteur = demandes.clone();
        let coffre = Coffre::avec(JETON, move || {
            *compteur.lock().unwrap() += 1;
            Err(Error::NoDefaultStore)
        });
        assert_eq!((coffre.jeton(), coffre.jeton()), (None, None));
        assert_eq!(*demandes.lock().unwrap(), 1);
        coffre.reessayer();
        assert_eq!(coffre.jeton(), None);
        assert_eq!(*demandes.lock().unwrap(), 2);
        let probleme = coffre.enregistrer("github_pat_0123456789abcdef").unwrap_err();
        assert!(probleme.message.contains("coffre") && !format!("{probleme:?}").contains("0123456789abcdef"));
    }
}
