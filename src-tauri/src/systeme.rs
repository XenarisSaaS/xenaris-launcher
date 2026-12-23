//! Ce que le launcher demande au système : ouvrir le navigateur, lancer un programme sans rien lui léguer de travers.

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

/// Un outil en ligne de commande : sans la fenêtre noire que Windows ouvrirait.
pub fn sans_console(commande: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(commande, 0x0800_0000);
    commande
}
