//! Xenaris Launcher : installe, ouvre et met à jour les applications de Xenaris. Ici, la fenêtre et les commandes de l'interface ;
//! ce qu'elles font est dans moteur.rs, qui ne connaît ni l'une ni les autres.

/// Dans les tests seulement : un endroit où le programme peut être coupé net, comme par une panne de courant (scenarios.rs).
macro_rules! etape {
    ($nom:literal) => {
        #[cfg(all(test, target_os = "linux"))]
        crate::essais::coupure($nom);
    };
}

mod archive;
mod bibliotheque;
mod coffre;
mod commandes;
mod contrat;
mod docker;
mod donnees;
#[cfg(all(test, target_os = "linux"))]
mod essais;
mod fichiers;
mod github;
mod installation;
mod moteur;
mod processus;
mod systeme;

use moteur::{Dehors, Evenement, Moteur, soi};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder, WindowEvent};

/// Donné par le démarrage avec le PC : rester dans la zone de notification.
const DISCRET: &str = "--discret";

/// Ramène la fenêtre devant.
fn montrer(app: &AppHandle) {
    if let Some(fenetre) = app.get_webview_window("principale") {
        let _ = fenetre.show().and(fenetre.unminimize()).and(fenetre.set_focus());
    }
}

/// La première page a été montrée, ou le délai de secours est passé.
static PREMIERE_PAGE: AtomicBool = AtomicBool::new(false);

/// La fenêtre ne montre que l'interface livrée : aucune page distante, aucune autre fenêtre, aucune permission.
fn creer_fenetre(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let embarquee = |url: &tauri::Url| url.scheme() == "tauri" || (cfg!(windows) && url.host_str() == Some("tauri.localhost"));
    // Cachée jusqu'à sa première page : jamais de rectangle vide à l'écran, l'ouverture animée commence sur une fenêtre pleine.
    let fenetre = WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
        .visible(false)
        .on_navigation(embarquee)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .on_download(|_, _| false)
        .on_page_load(move |fenetre, page| {
            if visible && page.event() == tauri::webview::PageLoadEvent::Finished && !PREMIERE_PAGE.swap(true, Ordering::Relaxed) {
                let _ = fenetre.show();
            }
        })
        .build()?;
    // Le fond de la config est celui du thème clair.
    if fenetre.theme().is_ok_and(|theme| theme == tauri::Theme::Dark) {
        let _ = fenetre.set_background_color(Some(tauri::window::Color(0, 0, 0, 255)));
    }
    if visible {
        // Une page qui tarde ne doit pas laisser le launcher invisible.
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !PREMIERE_PAGE.swap(true, Ordering::Relaxed) {
                let _ = fenetre.show();
            }
        });
    }
    Ok(())
}

fn creer_icone(app: &AppHandle) -> tauri::Result<()> {
    let entree = |id, texte| MenuItem::with_id(app, id, texte, true, None::<&str>);
    let menu = Menu::with_items(app, &[&entree("ouvrir", "Ouvrir Xenaris Launcher")?, &entree("quitter", "Quitter")?])?;
    let icone = TrayIconBuilder::with_id("launcher").icon(app.default_window_icon().cloned().ok_or(tauri::Error::WindowNotFound)?);
    // Sous macOS, le titre s'écrirait en toutes lettres dans la barre des menus, à côté de l'icône.
    #[cfg(not(target_os = "macos"))]
    let icone = icone.title("Xenaris Launcher");
    icone
        .tooltip("Xenaris Launcher")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, evenement| if evenement.id.as_ref() == "quitter" { app.exit(0) } else { montrer(app) })
        .on_tray_icon_event(|icone, evenement| {
            if let TrayIconEvent::Click { button: MouseButton::Left, .. } = evenement {
                montrer(icone.app_handle());
            }
        })
        .build(app)
        .map(drop)
}

/// Le bureau montre-t-il les icônes ? GNOME, par exemple, non : le launcher y serait introuvable une fois sa fenêtre fermée.
fn zone_de_notification() -> bool {
    let question = || Command::new("busctl").args(["--user", "status", "org.kde.StatusNotifierWatcher"]).output();
    cfg!(not(target_os = "linux")) || question().is_ok_and(|reponse| reponse.status.success())
}

/// Jamais sous les yeux de quelqu'un : une fenêtre ouverte garde sa version. Seul l'installateur Windows doit fermer le launcher pour
/// travailler ; il le fait à l'ouverture, ou quand la fenêtre est cachée. Ailleurs, le fichier AppImage (Linux) ou le dossier `.app`
/// (macOS) est remplacé sur place.
async fn se_mettre_a_jour(app: &AppHandle, moteur: &Moteur, ouverture: bool) -> Option<()> {
    let depot = soi::DEPOT.filter(|_| moteur.mises_a_jour_seules())?;
    let cachee = || app.get_webview_window("principale").is_none_or(|f| !f.is_visible().unwrap_or(true));
    let sur_place = if cfg!(target_os = "macos") { systeme::paquet() } else { systeme::appimage() };
    // Installé par un paquet .deb ou .rpm : remplacer ses fichiers demanderait un mot de passe.
    let possible = if cfg!(windows) { ouverture || cachee() } else { sur_place.is_some() };
    if !possible {
        return None;
    }
    let recu = moteur.launcher_suivant(depot, &app.package_info().version).await.ok()??;
    if cfg!(windows) {
        let mut installateur = Command::new(recu);
        installateur.args(["/S", "/UPDATE", "/R"]); // /R : il rouvre le launcher à la fin
        if cachee() {
            installateur.args(["/ARGS", DISCRET]);
        }
        installateur.spawn().ok()?;
        app.exit(0);
    } else {
        #[cfg(target_os = "macos")]
        installation::mac::remplacer_launcher(&recu, &sur_place?).ok()?;
        #[cfg(not(target_os = "macos"))]
        soi::remplacer(&recu, &sur_place?).ok()?;
        if demarre_discret() && cachee() {
            app.restart(); // avec les mêmes arguments : il reste caché
        }
    }
    None
}

/// macOS : un clic sur l'icône du Dock, alors que la fenêtre est fermée.
#[cfg(target_os = "macos")]
fn redemande(evenement: &tauri::RunEvent) -> bool {
    matches!(evenement, tauri::RunEvent::Reopen { .. })
}

#[cfg(not(target_os = "macos"))]
fn redemande(_: &tauri::RunEvent) -> bool {
    false
}

fn demarre_discret() -> bool {
    // nosemgrep: rust.lang.security.args.args -- choisit seulement si la fenêtre se montre
    std::env::args().any(|a| a == DISCRET)
}

fn creer_moteur(app: &AppHandle) -> Result<Arc<Moteur>, Box<dyn std::error::Error>> {
    let interface = app.clone();
    let dehors = Dehors {
        api: github::API.parse()?,
        site: github::SITE.parse()?,
        coffre: Arc::new(coffre::Coffre::du_systeme(coffre::JETON)),
        suite: Arc::new(coffre::Coffre::du_systeme(coffre::SUITE)),
        catalogue: soi::DEPOT.map(str::to_owned),
        gh: "gh".into(),
        docker: docker::Docker { programme: "docker".into() },
        navigateur: Box::new(systeme::ouvrir),
        prevenir: Box::new(move |evenement| {
            let _ = match evenement {
                Evenement::Etat(etat) => interface.emit(contrat::APP_STATE, etat),
                Evenement::Liste => interface.emit(contrat::APPS, ()),
                Evenement::Compte(echec) => interface.emit(contrat::ACCOUNT, echec),
            };
        }),
        essai: Duration::from_secs(10),
        reponse: Duration::from_secs(180), // comme le metteur à jour de XenSecure : sa santé se vérifie toutes les 30 secondes
    };
    // Dossier local : sous Windows, l'autre suit l'utilisateur d'un ordinateur à l'autre, applications comprises.
    Moteur::ouvrir(app.path().app_local_data_dir()?, dehors)
}

pub fn run() {
    // Pilote NVIDIA : sans ces deux réglages, WebKitGTK peut n'afficher qu'une fenêtre blanche. Ceux déjà posés sont gardés.
    #[cfg(target_os = "linux")]
    if std::path::Path::new("/proc/driver/nvidia/version").exists() {
        for nom in ["WEBKIT_DISABLE_DMABUF_RENDERER", "__NV_DISABLE_EXPLICIT_SYNC"].into_iter().filter(|nom| std::env::var_os(nom).is_none()) {
            // SAFETY : début du programme, aucun autre fil ne lit encore l'environnement.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage -- voir la ligne au-dessus
            unsafe { std::env::set_var(nom, "1") };
        }
    }
    #[allow(deprecated)] // « ring » calcule déjà les empreintes : un seul chiffrement dans le programme
    let _ = rustls::crypto::ring::default_provider().install_default();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| montrer(app)))
        .plugin(tauri_plugin_autostart::Builder::new().arg(DISCRET).build())
        .invoke_handler(tauri::generate_handler![
            commandes::list,
            commandes::refresh,
            commandes::install,
            commandes::update,
            commandes::cancel,
            commandes::open,
            commandes::stop,
            commandes::uninstall,
            commandes::add,
            commandes::remove,
            commandes::settings,
            commandes::save_settings,
            commandes::save_token,
            commandes::open_page,
            commandes::connect,
            commandes::open_github,
            commandes::github,
            commandes::reload_catalogue,
        ])
        .setup(|app| {
            let app = app.handle().clone();
            let moteur = creer_moteur(&app)?;
            app.manage(moteur.clone());
            let icone = creer_icone(&app).is_ok(); // bureau sans zone de notification : la fenêtre suffit
            let discret = demarre_discret() && icone && zone_de_notification();
            creer_fenetre(&app, !discret)?;
            tauri::async_runtime::spawn(async move {
                se_mettre_a_jour(&app, &moteur, true).await;
                tauri::async_runtime::spawn(moteur.clone().boucle());
                loop {
                    tokio::time::sleep(moteur::PERIODE).await;
                    se_mettre_a_jour(&app, &moteur, false).await;
                }
            });
            Ok(())
        })
        .on_window_event(|fenetre, evenement| {
            if let WindowEvent::CloseRequested { api, .. } = evenement {
                // Les mises à jour continuent, mais seulement s'il reste une icône pour retrouver la fenêtre.
                if zone_de_notification() {
                    api.prevent_close();
                    let _ = fenetre.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("Xenaris Launcher n’a pas pu démarrer")
        .run(|app, evenement| {
            if redemande(&evenement) {
                montrer(app);
            }
        });
}
