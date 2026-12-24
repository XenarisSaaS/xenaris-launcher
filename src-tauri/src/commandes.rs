//! Les commandes de l'interface (contrat.ts). Une erreur rendue ici veut dire « refusé, rien n'a commencé » ; ce qui rate ensuite arrive
//! dans `problem`, avec l'état de l'application.

use crate::contrat::{App, Connection, GithubReply, Settings};
use crate::moteur::Moteur;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

type Commun<'a> = State<'a, Arc<Moteur>>;

#[tauri::command]
pub async fn list(moteur: Commun<'_>) -> Result<Vec<App>, String> {
    Ok(moteur.liste())
}

#[tauri::command]
pub async fn refresh(moteur: Commun<'_>) -> Result<(), String> {
    moteur.rafraichir().await
}

#[tauri::command]
pub async fn install(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.installer(&id)
}

#[tauri::command]
pub async fn update(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.mettre_a_jour(&id)
}

#[tauri::command]
pub async fn cancel(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.annuler(&id)
}

#[tauri::command]
pub async fn open(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.lancer(&id).await
}

#[tauri::command]
pub async fn stop(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.arreter(&id).await
}

#[tauri::command]
pub async fn uninstall(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.desinstaller(&id).await
}

#[tauri::command]
pub async fn add(moteur: Commun<'_>, address: String) -> Result<App, String> {
    moteur.ajouter(&address).await
}

#[tauri::command]
pub async fn remove(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.retirer(&id)
}

#[tauri::command]
pub async fn open_page(moteur: Commun<'_>, id: String) -> Result<(), String> {
    moteur.page(&id)
}

#[tauri::command]
pub async fn settings(app: AppHandle, moteur: Commun<'_>) -> Result<Settings, String> {
    Ok(Settings {
        auto_update: moteur.mises_a_jour_seules(),
        start_with_computer: app.autolaunch().is_enabled().unwrap_or(false), // le système fait foi, pas un souvenir
        account: moteur.compte(),
        catalogue: moteur.depot_du_catalogue().map(str::to_owned),
        folder: moteur.dossier_des_applications().to_string_lossy().into_owned(),
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, moteur: Commun<'_>, auto_update: Option<bool>, start_with_computer: Option<bool>) -> Result<Settings, String> {
    if let Some(seules) = auto_update {
        moteur.regler_mises_a_jour(seules)?;
    }
    if let Some(oui) = start_with_computer {
        let demarrage = app.autolaunch();
        let fin = if oui { demarrage.enable() } else { demarrage.disable() };
        fin.map_err(|_| "Le système a refusé de changer le démarrage automatique. Règle-le dans ses paramètres.")?;
    }
    settings(app, moteur).await
}

#[tauri::command]
pub async fn save_token(app: AppHandle, moteur: Commun<'_>, token: String) -> Result<Settings, String> {
    moteur.enregistrer_jeton(token).await?;
    settings(app, moteur).await
}

#[tauri::command]
pub async fn connect(moteur: Commun<'_>) -> Result<Connection, String> {
    moteur.connecter().await
}

#[tauri::command]
pub async fn open_github(moteur: Commun<'_>, path: String) -> Result<(), String> {
    moteur.page_github(&path)
}

#[tauri::command]
pub async fn github(moteur: Commun<'_>, method: String, path: String, body: Option<serde_json::Value>) -> Result<GithubReply, String> {
    moteur.demander_a_github(&method, &path, body).await
}

#[tauri::command]
pub async fn reload_catalogue(moteur: Commun<'_>) -> Result<(), String> {
    moteur.actualiser_catalogue().await
}
