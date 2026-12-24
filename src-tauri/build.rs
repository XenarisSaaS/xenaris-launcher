/// Commandes déclarées : chacune est fermée tant qu'un fichier de capabilities/ ne l'ouvre pas.
#[rustfmt::skip]
const COMMANDES: &[&str] = &[
    "list", "refresh", "install", "update", "cancel", "open", "stop", "uninstall", "add", "remove", "open_page",
    "settings", "save_settings", "save_token", "connect", "open_github", "github", "reload_catalogue",
];

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // Fonctions facultatives de glibc 2.39, dont Rust se passe très bien : sans ceci, un paquet construit sur un système récent
        // refuserait de s'ouvrir sur Debian 12 ou Ubuntu 22.04.
        println!("cargo:rustc-link-arg=-Wl,--wrap=pidfd_spawnp,--wrap=pidfd_getpid");
    }
    let commandes = tauri_build::AppManifest::new().commands(COMMANDES);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commandes)).expect("configuration Tauri invalide");
}
