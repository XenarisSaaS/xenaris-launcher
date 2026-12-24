//! Le launcher se met à jour comme une application : la dernière version du dépôt qui l'a fabriqué, vérifiée par l'empreinte de GitHub.

use super::*;
use semver::Version;

/// Posé par la CI (application.yml). Fabriqué à la main, le launcher n'a pas de dépôt : il ne se met pas à jour.
pub const DEPOT: Option<&str> = option_env!("LAUNCHER_DEPOT");

impl Moteur {
    /// La version suivante du launcher, reçue et vérifiée. Donnée une seule fois : si elle ne s'installe pas, ou se trompe de numéro,
    /// le launcher ne redémarre pas en boucle.
    pub async fn launcher_suivant(&self, depot: &str, actuelle: &Version) -> Result<Option<PathBuf>, Echec> {
        let place = Place::new(&self.dossier, "launcher");
        let essayee = self.dossier.join("launcher.json");
        place.menage(None); // ce qui a servi la dernière fois
        let version = self.github.derniere(depot).await?;
        let numero = version.numero();
        if !Version::parse(&numero).is_ok_and(|n| n > *actuelle) || donnees::lire::<String>(&essayee) == numero {
            return Ok(None);
        }
        let Some((Format::AppImage | Format::Nsis | Format::Dmg, fichier)) = choisir(self.ordinateur, &version.assets) else { return Ok(None) };
        let (_garde, mut annule) = watch::channel(false);
        let recu = place.recevoir(&self.github, depot, fichier, &mut annule, |_| {}).await?;
        if self.occupe() {
            return Ok(None); // une installation a commencé entre-temps : ce sera pour la prochaine fois
        }
        donnees::ecrire(&essayee, &numero)?;
        Ok(Some(recu))
    }
}

/// Met l'AppImage reçue à la place de celle qui tourne, d'un seul coup. Le launcher ouvert garde l'ancienne jusqu'à sa fermeture.
#[cfg(not(target_os = "macos"))] // sous macOS : `installation::mac::remplacer_launcher`
pub fn remplacer(recu: &Path, appimage: &Path) -> std::io::Result<()> {
    let appimage = appimage.canonicalize()?; // un lien reste un lien
    let nouvelle = appimage.with_extension("nouveau"); // à côté : un renommage ne change pas de disque
    let copie = fs::copy(recu, &nouvelle).and_then(|_| {
        fs::set_permissions(&nouvelle, fs::metadata(&appimage)?.permissions())?;
        fs::File::open(&nouvelle)?.sync_all()?;
        fs::rename(&nouvelle, &appimage)
    });
    let _ = fs::remove_file(if copie.is_ok() { recu } else { &nouvelle }); // plus rien à en faire
    copie
}
