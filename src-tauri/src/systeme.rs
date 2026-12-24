//! Ce que le launcher demande au système : ouvrir le navigateur, lancer un programme sans rien lui léguer de travers.

use std::path::PathBuf;
use std::process::Command;

/// Ouvre une adresse avec le navigateur du système. Elle vient du catalogue ou de la bibliothèque, déjà vérifiée ; jamais de l'interface.
pub fn ouvrir(adresse: &str) {
    if cfg!(target_os = "linux") {
        let programmes = open::commands(adresse);
        std::thread::spawn(|| programmes.into_iter().any(|mut p| hors_appimage(&mut p).status().is_ok_and(|fin| fin.success())));
    } else {
        let _ = open::that_detached(adresse);
    }
}

/// Une AppImage fait pointer l'environnement vers ses bibliothèques. Ce qu'on lance (application, navigateur, docker) doit retrouver
/// celles du système.
pub fn hors_appimage(commande: &mut Command) -> &mut Command {
    let Ok(racine) = std::env::var("APPDIR") else { return commande };
    for (nom, valeur) in std::env::vars_os() {
        let Some(valeur) = valeur.to_str().filter(|v| v.contains(&racine)) else { continue };
        let reste: Vec<_> = valeur.split(':').filter(|v| !v.is_empty() && !v.contains(&racine)).collect();
        commande.env_remove(&nom);
        if !reste.is_empty() {
            commande.env(nom, reste.join(":"));
        }
    }
    commande.env_remove("GTK_THEME")
}

/// Le fichier AppImage de ce launcher. Ouvert depuis une autre AppImage, il hérite de ses variables : son programme doit être dans le
/// dossier qu'elles donnent, sinon c'est l'autre application qui serait remplacée.
pub fn appimage() -> Option<PathBuf> {
    let racine = PathBuf::from(std::env::var_os("APPDIR")?).canonicalize().ok()?;
    // nosemgrep: rust.lang.security.current-exe.current-exe -- comparé à un dossier, jamais lancé
    let programme = std::env::current_exe().ok()?.canonicalize().ok()?;
    std::env::var_os("APPIMAGE").filter(|_| programme.starts_with(racine)).map(PathBuf::from)
}

/// macOS : le dossier `.app` de ce launcher, s'il peut être remplacé sur place. Ouvert depuis son image disque, ou depuis les
/// téléchargements sans avoir été déplacé (macOS le lance alors d'une copie où rien ne s'écrit), il ne le peut pas.
pub fn paquet() -> Option<PathBuf> {
    // nosemgrep: rust.lang.security.current-exe.current-exe -- dit où écrire, jamais quoi lancer
    let programme = std::env::current_exe().ok()?.canonicalize().ok()?;
    let paquet = crate::processus::paquet(&programme).filter(|_| cfg!(target_os = "macos"))?.to_owned();
    let essai = paquet.with_extension("essai");
    std::fs::create_dir(&essai).and_then(|()| std::fs::remove_dir(&essai)).ok()?;
    Some(paquet)
}

/// Un outil en ligne de commande : sans la fenêtre noire que Windows ouvrirait.
pub fn sans_console(commande: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(commande, 0x0800_0000);
    commande
}

/// Le jeton de GitHub CLI, si l'ordinateur l'a et qu'il est connecté.
pub fn jeton_de_gh(gh: &std::path::Path) -> Option<String> {
    let mut commande = Command::new(gh);
    let lu = sans_console(hors_appimage(commande.args(["auth", "token", "--hostname", "github.com"]))).output().ok()?;
    String::from_utf8(lu.stdout).ok().filter(|jeton| lu.status.success() && !jeton.trim().is_empty())
}
