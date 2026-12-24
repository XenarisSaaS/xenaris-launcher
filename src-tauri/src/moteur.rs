//! Ce que le launcher sait et fait : l'état de chaque application, et une seule action à la fois sur chacune.
//!
//! Rien ici ne connaît la fenêtre : les changements partent par `prevenir`, et l'interface ne donne que des identifiants.

use crate::bibliotheque::{ajoutees, lire_adresse};
use crate::coffre::Coffre;
use crate::contrat::{Account, App, AppInfo, AppState, Installed, Kind, Latest, Phase, Problem, Progress, Status};
use crate::docker::Docker;
use crate::donnees;
use crate::fichiers::{Format, Ordinateur, choisir};
use crate::github::{Erreur, Fichier, Github, Version, page_des_versions};
use crate::installation::{self, Chantier, Echec, Fiche, Image, Place, Posee, Refusee, a_part, demande};
use crate::processus::{self, Processus};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::async_runtime::spawn;
use tokio::sync::watch;

/// Entre deux recherches de nouvelles versions.
pub const PERIODE: Duration = Duration::from_secs(30 * 60);
/// Le temps qu'on laisse à une application pour se fermer d'elle-même : XenSecure finit ses écritures.
const PATIENCE: Duration = Duration::from_secs(12);
/// Le fichier attendu dans une version, pour une application Docker.
const COMPOSE: &str = "compose.yaml";

pub enum Evenement {
    Etat(Box<AppState>),
    Liste,
    /// Le compte connecté a changé ; ou une phrase, si la connexion demandée a échoué.
    Compte(Option<String>),
}

/// Ce que les tests remplacent : les adresses de GitHub, les programmes docker et gh, le navigateur et les attentes.
pub struct Dehors {
    pub api: Url,
    pub site: Url,
    pub coffre: Arc<Coffre>,
    /// De quoi renouveler ce que `coffre` garde, après une connexion par code.
    pub suite: Arc<Coffre>,
    /// Le dépôt qui tient le catalogue commun.
    pub catalogue: Option<String>,
    /// GitHub CLI : s'il est connecté, le launcher l'est d'un clic.
    pub gh: PathBuf,
    pub docker: Docker,
    pub navigateur: Box<dyn Fn(&str) + Send + Sync>,
    pub prevenir: Box<dyn Fn(Evenement) + Send + Sync>,
    /// Une application encore ouverte après ce délai a démarré pour de bon.
    pub essai: Duration,
    /// Le temps laissé à une application Docker pour répondre à son adresse.
    pub reponse: Duration,
}

struct Action {
    annuler: watch::Sender<bool>,
    /// Montrée comme « en cours ». Ouvrir un programme ne prend qu'un instant : inutile de faire clignoter la page.
    visible: bool,
    /// Faux dès qu'il est trop tard : l'étape en cours ira au bout.
    annulable: bool,
    progres: Option<Progress>,
}

#[derive(Default)]
struct Suivi {
    fiche: Option<Fiche>,
    derniere: Option<Version>,
    action: Option<Action>,
    tourne: bool,
    processus: Option<Processus>,
    /// L'utilisateur l'a arrêtée : ce n'est pas une panne.
    arret: bool,
    probleme: Option<Problem>,
    /// Le problème vient de la recherche de versions : la prochaine qui réussit l'efface.
    de_recherche: bool,
}

impl Suivi {
    /// Installée, ou en train de l'être : même retirée du catalogue, elle reste dans la bibliothèque.
    fn sert(&self) -> bool {
        self.fiche.is_some() || self.action.is_some() || self.tourne
    }
}

struct Memoire {
    apps: Vec<(AppInfo, Suivi)>,
    copie: Copie,
    compte: Option<Account>,
    reglages: Reglages,
}

impl Memoire {
    fn trouver(&mut self, id: &str) -> Result<&mut (AppInfo, Suivi), String> {
        self.apps.iter_mut().find(|(info, _)| info.id == id).ok_or_else(|| "Cette application n’est pas dans la bibliothèque.".into())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Reglages {
    auto_update: bool,
}

impl Default for Reglages {
    fn default() -> Self {
        Self { auto_update: true }
    }
}

pub struct Moteur {
    dossier: PathBuf,
    ordinateur: Ordinateur,
    github: Github,
    dehors: Dehors,
    memoire: Mutex<Memoire>,
    /// Un événement à la fois : le dernier envoyé dit toujours le dernier état.
    tour: Mutex<()>,
    recherche: tokio::sync::Mutex<()>,
    /// Un code GitHub est affiché : on attend qu'il soit tapé. Lâché, on n'attend plus.
    attente: Mutex<Option<watch::Sender<bool>>>,
}

/// Le fichier d'une version qui sert ici, et comment l'installer (`None` : compose.yaml).
fn utile(kind: Kind, ordinateur: Ordinateur, version: &Version) -> Option<(Option<Format>, &Fichier)> {
    match kind {
        Kind::Release => choisir(ordinateur, &version.assets).map(|(format, fichier)| (Some(format), fichier)),
        Kind::Docker => version.assets.iter().find(|f| f.name == COMPOSE).map(|f| (None, f)),
        Kind::Web => None,
    }
}

fn decrire(info: &AppInfo, suivi: &Suivi, ordinateur: Ordinateur) -> AppState {
    let fichier = suivi.derniere.as_ref().map(|v| utile(info.kind, ordinateur, v).map(|(_, f)| f));
    let numero = suivi.derniere.as_ref().map(Version::numero);
    let action = suivi.action.as_ref().filter(|a| a.visible);
    // Un serveur à l'essai : tant que la nouvelle version n'a pas fait ses preuves, l'installée reste celle d'avant.
    let installee = suivi.fiche.as_ref().map(|f| match f.chantier {
        Some(Chantier::Essai | Chantier::Retour) => f.precedente.as_ref().unwrap_or(&f.actuelle),
        _ => &f.actuelle,
    });
    // La dernière version publiée est celle qui n'a pas démarré : elle n'est plus proposée, et l'explication reste jusqu'à la suivante.
    let refusee = suivi.fiche.as_ref().and_then(|f| f.refusee.as_ref()).filter(|r| numero.as_ref().is_none_or(|n| *n == r.version));
    AppState {
        id: info.id.clone(),
        status: if action.is_some() {
            Status::Working
        } else if suivi.tourne {
            Status::Running
        } else if suivi.fiche.is_some() || info.kind == Kind::Web {
            Status::Ready
        } else if matches!(fichier, Some(None)) {
            Status::Unavailable
        } else {
            Status::Absent
        },
        installed: installee.map(|p| Installed { version: p.version.clone(), at: p.at.clone(), bytes: p.bytes }),
        updatable: matches!(fichier, Some(Some(_))) && refusee.is_none() && installee.is_some_and(|p| Some(&p.version) != numero.as_ref()),
        latest: suivi.derniere.as_ref().map(|v| Latest {
            version: v.numero(),
            at: v.published_at.clone().unwrap_or_default(),
            bytes: fichier.flatten().map(|f| f.size),
            notes: v.body.clone().unwrap_or_default(),
            page: info.repo.as_deref().map(|depot| v.page(depot)).unwrap_or_default(),
        }),
        progress: action.and_then(|a| a.progres),
        problem: suivi.probleme.as_ref().or(refusee.map(|r| &r.probleme)).cloned(),
    }
}

/// Une action en cours sur une application. Tant qu'elle existe, aucune autre ne commence ; elle disparaît toujours, même après une erreur.
struct Reservation {
    moteur: Arc<Moteur>,
    id: String,
    annule: watch::Receiver<bool>,
}

impl Reservation {
    fn finir(self, resultat: Result<(), Echec>) {
        if let Err(Echec::Probleme(probleme)) = resultat {
            self.moteur.changer(&self.id, |s| s.probleme = Some(probleme));
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.moteur.changer(&self.id, |s| s.action = None);
    }
}

impl Moteur {
    /// Relit ce qui est installé, efface les restes d'une action coupée et retrouve les applications encore ouvertes.
    pub fn ouvrir(dossier: PathBuf, dehors: Dehors) -> Result<Arc<Self>, Box<dyn std::error::Error>> {
        fs::create_dir_all(dossier.join("apps"))?;
        let github = Github::new(dehors.api.clone(), dehors.site.clone(), dehors.coffre.clone(), dehors.suite.clone(), dossier.join("versions.json"))?;
        let copie = Copie::lire(&dossier);
        github.connexion_par_code(&copie.catalogue.connexion);
        let mut infos = copie.apps(|id| Place::new(&dossier.join("apps"), id).fiche().is_some());
        for ajoutee in ajoutees(donnees::lire(&dossier.join("bibliotheque.json"))) {
            if infos.iter().all(|i| i.id != ajoutee.id) {
                infos.push(ajoutee);
            }
        }
        let moteur = Arc::new(Self {
            memoire: Mutex::new(Memoire {
                apps: Vec::new(),
                copie,
                compte: donnees::lire(&dossier.join("compte.json")),
                reglages: donnees::lire(&dossier.join("reglages.json")),
            }),
            ordinateur: Ordinateur::celui_ci(),
            github,
            dehors,
            dossier,
            tour: Mutex::new(()),
            recherche: tokio::sync::Mutex::new(()),
            attente: Mutex::default(),
        });
        let suivre = |info: AppInfo| {
            let place = moteur.place(&info.id);
            let fiche = place.fiche();
            place.menage(fiche.as_ref());
            let processus = donnees::lire::<Option<Processus>>(&moteur.suivi(&info.id, "json")).filter(|p| fiche.is_some() && p.vivant());
            let derniere = info.repo.as_deref().and_then(|depot| moteur.github.connue(depot));
            (info, Suivi { fiche, derniere, tourne: processus.is_some(), processus, ..Suivi::default() })
        };
        let apps: Vec<_> = infos.into_iter().map(suivre).collect();
        let ouvertes: Vec<_> = apps.iter().filter(|(_, s)| s.tourne).map(|(info, s)| (info.id.clone(), s.processus.clone())).collect();
        moteur.memoire.lock().unwrap().apps = apps;
        for (id, processus) in ouvertes {
            moteur.surveiller(id, None, processus);
        }
        Ok(moteur)
    }

    pub fn dossier_des_applications(&self) -> PathBuf {
        self.dossier.join("apps")
    }

    fn place(&self, id: &str) -> Place {
        Place::new(&self.dossier_des_applications(), id)
    }

    /// Ce qu'on garde sur un programme ouvert : son processus (json) et son journal d'erreurs (log).
    fn suivi(&self, id: &str, extension: &str) -> PathBuf {
        self.dossier.join("suivi").join(format!("{id}.{extension}"))
    }

    pub fn liste(&self) -> Vec<App> {
        let memoire = self.memoire.lock().unwrap();
        memoire.apps.iter().map(|(info, suivi)| App { info: info.clone(), state: decrire(info, suivi, self.ordinateur) }).collect()
    }

    fn changer(&self, id: &str, changement: impl FnOnce(&mut Suivi)) {
        if let Ok((_, suivi)) = self.memoire.lock().unwrap().trouver(id) {
            changement(suivi);
        }
        self.signaler(id);
    }

    fn signaler(&self, id: &str) {
        let _tour = self.tour.lock().unwrap();
        let etat = self.memoire.lock().unwrap().trouver(id).map(|(info, suivi)| decrire(info, suivi, self.ordinateur));
        if let Ok(etat) = etat {
            (self.dehors.prevenir)(Evenement::Etat(Box::new(etat)));
        }
    }

    /// Commence une action, si elle est permise et qu'aucune autre n'est en cours.
    fn reserver(
        self: &Arc<Self>,
        id: &str,
        visible: bool,
        permis: impl FnOnce(&AppInfo, &Suivi) -> Result<(), String>,
    ) -> Result<(AppInfo, Reservation), String> {
        let (annuler, annule) = watch::channel(false);
        let info = {
            let mut memoire = self.memoire.lock().unwrap();
            let (info, suivi) = memoire.trouver(id)?;
            if suivi.action.is_some() {
                return Err(format!("Une action est déjà en cours pour {}. Attends qu’elle finisse.", info.name));
            }
            permis(info, suivi)?;
            suivi.action = Some(Action { annuler, visible, annulable: true, progres: None });
            (suivi.probleme, suivi.de_recherche) = (None, false);
            info.clone()
        };
        let reservation = Reservation { moteur: self.clone(), id: id.to_owned(), annule };
        self.signaler(id);
        Ok((info, reservation))
    }

    // ---------------------------------------------------------------- Chercher

    /// À l'ouverture, puis toutes les 30 minutes.
    pub async fn boucle(self: Arc<Self>) {
        loop {
            let _ = self.chercher().await; // hors ligne : on réessaiera
            self.mettre_a_jour_seul().await;
            tokio::time::sleep(PERIODE).await;
        }
    }

    /// Demandé par l'utilisateur : contrairement à la boucle, un échec général lui est dit.
    pub async fn rafraichir(self: &Arc<Self>) -> Result<(), String> {
        self.dehors.coffre.reessayer();
        let fin = self.chercher().await.map_err(|e| Problem::from(e).message);
        let moteur = self.clone();
        spawn(async move { moteur.mettre_a_jour_seul().await });
        fin
    }

    async fn chercher(self: &Arc<Self>) -> Result<(), Erreur> {
        let _seule = self.recherche.lock().await;
        self.regarder_docker().await;
        // Demande le jeton, ce qui peut attendre l'ouverture du coffre : pas sur le fil des demandes.
        let _ = self.reconnaitre().await;
        let _ = self.relire_catalogue().await;
        // Deux applications du même dépôt : une seule demande.
        let depots: BTreeSet<_> = self.memoire.lock().unwrap().apps.iter().filter_map(|(info, _)| info.repo.clone()).collect();
        for depot in depots {
            let reponse = self.github.derniere(&depot).await;
            self.noter(&depot, &reponse);
            reponse.map(drop).or_else(|e| if e.du_depot() { Ok(()) } else { Err(e) })?;
        }
        Ok(())
    }

    /// Range la réponse de GitHub dans toutes les applications de ce dépôt.
    fn noter(&self, depot: &str, reponse: &Result<Version, Erreur>) {
        let concernees: Vec<_> = {
            let mut memoire = self.memoire.lock().unwrap();
            let concernees = memoire.apps.iter_mut().filter(|(info, _)| info.repo.as_deref() == Some(depot));
            let noter = |(info, suivi): &mut (AppInfo, Suivi)| {
                match reponse {
                    Ok(version) => {
                        suivi.derniere = Some(version.clone());
                        if std::mem::take(&mut suivi.de_recherche) {
                            suivi.probleme = None;
                        }
                    }
                    // Hors ligne ou limite atteinte : ce qu'on savait reste vrai, et installer le dira mieux.
                    Err(erreur) if erreur.du_depot() || *erreur == Erreur::JetonRefuse => {
                        if erreur.du_depot() {
                            suivi.derniere = None;
                        }
                        suivi.probleme = Some(erreur.clone().into());
                        suivi.de_recherche = true;
                    }
                    Err(_) => {}
                }
                info.id.clone()
            };
            concernees.map(noter).collect()
        };
        concernees.iter().for_each(|id| self.signaler(id));
    }

    /// Les conteneurs vivent sans le launcher : leur état se demande à Docker.
    async fn regarder_docker(self: &Arc<Self>) {
        let installees: Vec<_> = {
            let memoire = self.memoire.lock().unwrap();
            memoire
                .apps
                .iter()
                .filter(|(info, s)| info.kind == Kind::Docker && s.fiche.is_some() && s.action.is_none())
                .map(|(info, _)| info.id.clone())
                .collect()
        };
        for id in installees {
            let (docker, projet) = (self.dehors.docker.clone(), id.clone());
            if let Ok(tourne) = a_part(move || Ok(docker.tourne(&projet))).await {
                self.changer(&id, |s| s.tourne = if s.action.is_none() { tourne } else { s.tourne });
            }
            self.reprendre_a_part(&id);
        }
    }

    /// Une par une : elles se partageraient la même connexion.
    async fn mettre_a_jour_seul(self: &Arc<Self>) {
        let ids: Vec<_> = self.memoire.lock().unwrap().apps.iter().map(|(info, _)| info.id.clone()).collect();
        for id in ids {
            if let Some((info, reservation)) = self.mise_a_jour_voulue(&id) {
                self.poser(info, reservation).await;
            }
        }
    }

    /// Sans qu'on la demande : seulement si le réglage est actif, et si `reserver_mise_a_jour` le permet. Sinon, ce sera pour la prochaine fois.
    fn mise_a_jour_voulue(self: &Arc<Self>, id: &str) -> Option<(AppInfo, Reservation)> {
        let voulue = {
            let mut memoire = self.memoire.lock().unwrap();
            memoire.reglages.auto_update && memoire.trouver(id).is_ok_and(|(info, suivi)| decrire(info, suivi, self.ordinateur).updatable)
        };
        if voulue { self.reserver_mise_a_jour(id).ok() } else { None }
    }

    /// Elle vient de se fermer : la mise à jour qui attendait n'attend pas la prochaine recherche.
    fn apres_fermeture(self: &Arc<Self>, id: &str) {
        if let Some((info, reservation)) = self.mise_a_jour_voulue(id) {
            let moteur = self.clone();
            spawn(async move { moteur.poser(info, reservation).await });
        }
    }

    // ---------------------------------------------------------------- Installer

    pub fn installer(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let (info, reservation) = self.reserver(id, true, |info, suivi| match info.kind {
            Kind::Web => Err(format!("{} s’ouvre dans le navigateur : il n’y a rien à installer.", info.name)),
            _ if suivi.fiche.is_some() => Err(format!("{} est déjà installée.", info.name)),
            _ => Ok(()),
        })?;
        let moteur = self.clone();
        spawn(async move { moteur.poser(info, reservation).await });
        Ok(())
    }

    pub fn mettre_a_jour(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let (info, reservation) = self.reserver_mise_a_jour(id)?;
        let moteur = self.clone();
        spawn(async move { moteur.poser(info, reservation).await });
        Ok(())
    }

    fn reserver_mise_a_jour(self: &Arc<Self>, id: &str) -> Result<(AppInfo, Reservation), String> {
        self.reserver(id, true, |info, suivi| match suivi {
            Suivi { fiche: None, .. } => Err(format!("{} n’est pas installée.", info.name)),
            // Un serveur tourne en continu : lui se met à jour allumé (serveur.rs).
            Suivi { tourne: true, .. } if info.kind != Kind::Docker => Err(format!("{} est ouverte : arrête-la avant de la mettre à jour.", info.name)),
            _ => Ok(()),
        })
    }

    pub fn annuler(&self, id: &str) -> Result<(), String> {
        match &self.memoire.lock().unwrap().trouver(id)?.1.action {
            Some(action) if !action.annulable => Err("C’est trop tard pour annuler : l’étape en cours doit aller au bout. Attends qu’elle finisse.".into()),
            Some(action) => {
                let _ = action.annuler.send(true);
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Passé ce point, l'action ira au bout. Une annulation déjà acceptée est honorée ; les suivantes seront refusées, en le disant.
    fn sceller(&self, id: &str) -> Result<(), Echec> {
        if let Ok((_, Suivi { action: Some(action), .. })) = self.memoire.lock().unwrap().trouver(id) {
            if *action.annuler.borrow() {
                return Err(Echec::Annule);
            }
            action.annulable = false;
        }
        Ok(())
    }

    async fn poser(self: &Arc<Self>, info: AppInfo, mut reservation: Reservation) {
        let fin = self.poser_version(&info, &mut reservation.annule).await;
        self.ranger_la_place(&info.id).await;
        reservation.finir(fin);
        self.oublier_les_gardees(); // retirée du catalogue pendant une installation qui rate
    }

    /// Action réussie ou non : ce dont la fiche ne parle pas s'en va.
    async fn ranger_la_place(&self, id: &str) {
        let (place, fiche) = (self.place(id), self.fiche(id));
        let _ = a_part(move || {
            place.menage(fiche.as_ref());
            Ok(())
        })
        .await;
    }

    fn fiche(&self, id: &str) -> Option<Fiche> {
        self.memoire.lock().unwrap().trouver(id).ok()?.1.fiche.clone()
    }

    /// Écrite sur le disque d'abord : la mémoire ne doit pas promettre ce qu'une coupure effacerait.
    fn enregistrer(&self, id: &str, fiche: Fiche) -> Result<(), Echec> {
        self.place(id).enregistrer(&fiche)?;
        self.changer(id, |s| s.fiche = Some(fiche));
        Ok(())
    }

    fn avancer(self: &Arc<Self>, id: &str) -> impl Fn(Progress) + Send + Sync + 'static {
        let (moteur, id) = (self.clone(), id.to_owned());
        move |progres| {
            moteur.changer(&id, |s| {
                if let Some(action) = &mut s.action {
                    action.progres = Some(progres);
                }
            })
        }
    }

    async fn poser_version(self: &Arc<Self>, info: &AppInfo, annule: &mut watch::Receiver<bool>) -> Result<(), Echec> {
        let depot = info.repo.as_deref().unwrap_or_default();
        if info.kind == Kind::Docker {
            let docker = self.dehors.docker.clone();
            a_part(move || docker.pret()).await?; // avant de télécharger : rien ne sert de commencer sans lui
        }
        if info.kind == Kind::Docker {
            self.reprendre_serveur(info).await?;
        }
        let reponse = tokio::select! {
            reponse = self.github.derniere(depot) => reponse,
            () = demande(annule) => return Err(Echec::Annule),
        };
        self.noter(depot, &reponse);
        let version = reponse?;
        let ancienne = self.fiche(&info.id);
        if ancienne.as_ref().is_some_and(|f| f.actuelle.version == version.numero()) {
            return Ok(()); // déjà la dernière
        }
        let Some((format, fichier)) = utile(info.kind, self.ordinateur, &version) else {
            return Err(Echec::dire(format!("La version {} de {} n’est pas disponible sur ce système.", version.numero(), info.name)));
        };

        let (place, numero) = (self.place(&info.id), version.numero());
        let recu = place.recevoir(&self.github, depot, fichier, annule, self.avancer(&info.id)).await?;
        self.avancer(&info.id)(Progress { phase: Phase::Install, done: 0, total: None });
        let Some(format) = format else {
            return match ancienne {
                Some(ancienne) => self.remplacer_serveur(info, numero, recu, ancienne, annule).await,
                None => self.installer_serveur(info, numero, recu, annule).await,
            };
        };
        let (annulation, app, moteur) = (annule.clone(), info.clone(), self.clone());
        let posee = a_part(move || {
            let dossier = place.nouveau(&numero)?;
            let nom = app.repo.as_deref().and_then(|d| d.split('/').nth(1)).unwrap_or_default();
            if format == Format::Nsis {
                moteur.sceller(&app.id)?; // un installateur Windows ne s'interrompt pas sans laisser de traces
            }
            let programme = place.remplir(format, &recu, &dossier, &[&app.id, &app.name, nom], &annulation)?;
            moteur.sceller(&app.id)?;
            etape!("remplie");
            let bytes = installation::taille(&place.chemin(&dossier));
            Ok(Posee { version: numero, at: donnees::maintenant(), bytes, dossier, programme, images: Vec::new() })
        })
        .await?;

        // La seule bascule : avant, l'ancienne version ; après, la nouvelle.
        // Une version jamais ouverte ne vaut rien comme secours : on garde celle d'avant, qui a marché.
        let precedente = ancienne.and_then(|f| f.precedente.or(Some(f.actuelle)));
        self.enregistrer(&info.id, Fiche { actuelle: posee, precedente, refusee: None, chantier: None })?;
        etape!("basculee");
        Ok(())
    }

    pub async fn desinstaller(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let (info, reservation) = self.reserver(id, true, |info, suivi| match suivi {
            Suivi { fiche: None, .. } => Err(format!("{} n’est pas installée.", info.name)),
            Suivi { tourne: true, .. } if info.kind == Kind::Release => Err(format!("{} est ouverte : arrête-la avant de la désinstaller.", info.name)),
            _ => Ok(()),
        })?;
        let _ = self.sceller(id); // à moitié désinstallée, elle ne marcherait plus
        let (place, fiche, docker, journal, processus) =
            (self.place(id), self.fiche(id), self.dehors.docker.clone(), self.suivi(id, "log"), self.suivi(id, "json"));
        let retiree = a_part(move || {
            if info.kind == Kind::Docker {
                docker.pret()?;
                docker.retirer(&info.id)?;
            } else if let Some(fiche) = &fiche {
                installation::desinstallateur(&place.chemin(&fiche.actuelle.dossier));
            }
            place.oublier()?;
            etape!("oubliee");
            place.menage(None);
            let _ = fs::remove_file(journal).and(fs::remove_file(processus));
            Ok(())
        })
        .await;
        if retiree.is_ok() {
            self.changer(id, |s| (s.fiche, s.tourne) = (None, false));
        }
        reservation.finir(retiree);
        self.oublier_les_gardees();
        Ok(())
    }

    // ---------------------------------------------------------------- Ouvrir et arrêter

    pub async fn lancer(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let info = self.memoire.lock().unwrap().trouver(id)?.0.clone();
        if info.kind == Kind::Web {
            (self.dehors.navigateur)(info.url.as_deref().unwrap_or_default());
            return Ok(());
        }
        let docker = info.kind == Kind::Docker;
        let (info, mut reservation) = self.reserver(id, docker, |info, suivi| match suivi {
            Suivi { fiche: None, .. } => Err(format!("{} n’est pas installée.", info.name)),
            Suivi { tourne: true, .. } if !docker => Err(format!("{} est déjà ouverte.", info.name)),
            _ => Ok(()),
        })?;
        let fin = if docker { self.ouvrir_serveur(&info, &mut reservation.annule).await } else { self.lancer_programme(&info).await };
        reservation.finir(fin);
        Ok(())
    }

    async fn lancer_programme(self: &Arc<Self>, info: &AppInfo) -> Result<(), Echec> {
        let fiche = self.fiche(&info.id).ok_or_else(|| Echec::dire(format!("{} n’est pas installée.", info.name)))?;
        let (programme, journal) = (self.place(&info.id).programme(&fiche.actuelle), self.suivi(&info.id, "log"));
        let ouvert = programme.clone();
        let lance = a_part(move || Ok(processus::lancer(&programme, &journal))).await?;
        let enfant = match lance {
            Ok(enfant) => enfant,
            Err(erreur) => return self.revenir(&info.id, &erreur.to_string()).map_or(Ok(()), |probleme| Err(Echec::Probleme(probleme))),
        };
        let processus = Processus::de(enfant.id()).map(|processus| processus.ouvert(&ouvert));
        let _ = donnees::ecrire(&self.suivi(&info.id, "json"), &processus);
        self.changer(&info.id, |s| (s.tourne, s.processus, s.arret) = (true, processus.clone(), false));
        self.surveiller(info.id.clone(), Some(enfant), processus);
        Ok(())
    }

    /// Suit un programme jusqu'à sa fin. Sans `enfant` : il a été lancé par un launcher fermé depuis.
    fn surveiller(self: &Arc<Self>, id: String, mut enfant: Option<Child>, processus: Option<Processus>) {
        let (moteur, debut) = (self.clone(), Instant::now());
        std::thread::spawn(move || {
            let journal = moteur.suivi(&id, "log");
            let pause = Duration::from_millis(if enfant.is_some() { 100 } else { 2000 });
            let mut confirmee = false;
            let fin = loop {
                match &mut enfant {
                    Some(enfant) => match enfant.try_wait() {
                        Ok(None) => {}
                        fin => break fin.ok().flatten(),
                    },
                    None if processus.as_ref().is_some_and(Processus::vivant) => {}
                    None => break None,
                }
                if !confirmee && debut.elapsed() >= moteur.dehors.essai {
                    confirmee = true;
                    moteur.confirmer(&id);
                }
                processus::alleger(&journal);
                std::thread::sleep(pause);
            };
            let voulu = moteur.memoire.lock().unwrap().trouver(&id).is_ok_and(|(_, s)| s.arret);
            // Une fin normale, même rapide, n'est pas une panne : l'application était peut-être déjà ouverte ailleurs.
            let panne = fin.filter(|fin| !confirmee && !voulu && !fin.success());
            let probleme = panne.and_then(|fin| moteur.revenir(&id, &format!("{fin}\n{}", processus::fin_du_journal(&journal))));
            let _ = fs::remove_file(moteur.suivi(&id, "json"));
            moteur.changer(&id, |s| {
                (s.tourne, s.processus) = (false, None);
                if probleme.is_some() {
                    (s.probleme, s.de_recherche) = (probleme, false);
                }
            });
            if !voulu {
                moteur.apres_fermeture(&id); // sinon « arrêter » s'en charge, une fois son action finie
            }
        });
    }

    /// La nouvelle version a démarré : l'ancienne peut partir.
    fn confirmer(&self, id: &str) {
        let Some(fiche) = self.fiche(id).filter(|f| f.precedente.is_some()) else { return };
        let fiche = Fiche { precedente: None, ..fiche };
        if self.enregistrer(id, fiche.clone()).is_ok() {
            etape!("confirmee");
            self.place(id).menage(Some(&fiche));
        }
    }

    /// Elle ne démarre pas : remet la précédente s'il y en a une, et garde l'explication dans la fiche. Sinon, rend le problème à montrer.
    fn revenir(&self, id: &str, detail: &str) -> Option<Problem> {
        let nom = self.memoire.lock().unwrap().trouver(id).map(|(info, _)| info.name.clone()).unwrap_or_default();
        if let Some(Fiche { actuelle, precedente: Some(ancienne), .. }) = self.fiche(id) {
            let message =
                format!("La version {} de {nom} s’est arrêtée aussitôt : la version {} a été remise. Tu peux l’ouvrir.", actuelle.version, ancienne.version);
            let refusee = Refusee { version: actuelle.version, probleme: Problem::avec(message, detail), eteinte: false };
            let fiche = Fiche { actuelle: ancienne, precedente: None, refusee: Some(refusee), chantier: None };
            if self.enregistrer(id, fiche.clone()).is_ok() {
                etape!("revenue");
                self.place(id).menage(Some(&fiche));
                return None;
            }
        }
        Some(Problem::avec(format!("{nom} s’est arrêtée aussitôt ouverte. Réessaie ; si ça continue, désinstalle-la puis réinstalle-la."), detail))
    }

    pub async fn arreter(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let (info, reservation) =
            self.reserver(id, false, |info, suivi| if suivi.tourne { Ok(()) } else { Err(format!("{} n’est pas ouverte.", info.name)) })?;
        let _ = self.sceller(id);
        let fin = if info.kind == Kind::Docker {
            let (docker, projet) = (self.dehors.docker.clone(), info.id.clone());
            let fin = a_part(move || docker.pret().and_then(|()| docker.arreter(&projet))).await;
            if fin.is_ok() {
                self.changer(id, |s| s.tourne = false);
            }
            fin
        } else {
            self.arreter_programme(&info).await
        };
        reservation.finir(fin);
        self.apres_fermeture(id);
        Ok(())
    }

    async fn arreter_programme(&self, info: &AppInfo) -> Result<(), Echec> {
        let processus = self.memoire.lock().unwrap().trouver(&info.id).ok().and_then(|(_, s)| {
            s.arret = true;
            s.processus.clone()
        });
        a_part(move || {
            if let Some(processus) = processus {
                processus.arreter(PATIENCE);
            }
            Ok(())
        })
        .await?;
        // `surveiller` constate la fin et change l'état : on ne rend la main qu'après.
        for _ in 0..60 {
            if self.memoire.lock().unwrap().trouver(&info.id).is_ok_and(|(_, s)| !s.tourne) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err(Echec::dire(format!("{} ne s’est pas arrêtée. Ferme-la depuis sa fenêtre.", info.name)))
    }

    // ---------------------------------------------------------------- Bibliothèque et réglages

    pub async fn ajouter(&self, adresse: &str) -> Result<App, String> {
        let lire = |memoire: &Memoire| lire_adresse(adresse, &memoire.apps.iter().map(|(info, _)| info.clone()).collect::<Vec<_>>());
        let depot = lire(&self.memoire.lock().unwrap())?.repo;
        let mut suivi = Suivi::default();
        if let Some(depot) = &depot {
            match self.github.derniere(depot).await {
                Ok(version) => suivi.derniere = Some(version),
                Err(erreur @ (Erreur::Introuvable { .. } | Erreur::JetonRefuse)) => return Err(Problem::from(erreur).message),
                // Pas encore de version, ou hors ligne : l'adresse est peut-être bonne, la prochaine recherche le dira.
                Err(erreur) => (suivi.probleme, suivi.de_recherche) = (Some(erreur.into()), true),
            }
        }
        let app = {
            let mut memoire = self.memoire.lock().unwrap();
            let info = lire(&memoire)?; // relue : une autre a pu être ajoutée pendant la demande
            self.ecrire_liste(memoire.apps.iter().map(|(info, _)| info).chain([&info]))?;
            let app = App { state: decrire(&info, &suivi, self.ordinateur), info: info.clone() };
            memoire.apps.push((info, suivi));
            app
        };
        (self.dehors.prevenir)(Evenement::Liste);
        Ok(app)
    }

    pub fn retirer(&self, id: &str) -> Result<(), String> {
        {
            let mut memoire = self.memoire.lock().unwrap();
            let (info, suivi) = memoire.trouver(id)?;
            if !info.added {
                return Err(format!("{} fait partie du catalogue : elle ne peut pas être retirée.", info.name));
            }
            if suivi.action.is_some() {
                return Err(format!("Une action est en cours pour {}. Attends qu’elle finisse.", info.name));
            }
            if suivi.fiche.is_some() {
                return Err(format!("{} est installée : désinstalle-la avant de la retirer.", info.name));
            }
            self.ecrire_liste(memoire.apps.iter().map(|(info, _)| info).filter(|info| info.id != id))?;
            memoire.apps.retain(|(info, _)| info.id != id);
        }
        (self.dehors.prevenir)(Evenement::Liste);
        Ok(())
    }

    /// Écrite avant de changer la mémoire : si le disque refuse, rien n'a bougé.
    fn ecrire_liste<'a>(&self, infos: impl Iterator<Item = &'a AppInfo>) -> Result<(), String> {
        let ajoutees: Vec<_> = infos.filter(|info| info.added).collect();
        donnees::ecrire(&self.dossier.join("bibliotheque.json"), &ajoutees).map_err(|e| message(e.into()))
    }

    pub fn page(&self, id: &str) -> Result<(), String> {
        let info = self.memoire.lock().unwrap().trouver(id)?.0.clone();
        let page = info.repo.as_deref().map(page_des_versions).or(info.url).unwrap_or_default();
        (self.dehors.navigateur)(&page);
        Ok(())
    }

    pub fn mises_a_jour_seules(&self) -> bool {
        self.memoire.lock().unwrap().reglages.auto_update
    }

    pub fn regler_mises_a_jour(&self, seules: bool) -> Result<(), String> {
        let mut memoire = self.memoire.lock().unwrap();
        let reglages = Reglages { auto_update: seules };
        donnees::ecrire(&self.dossier.join("reglages.json"), &reglages).map_err(|e| message(e.into()))?;
        memoire.reglages = reglages;
        Ok(())
    }

    async fn a_un_jeton(&self) -> bool {
        let coffre = self.dehors.coffre.clone();
        a_part(move || Ok(coffre.jeton().is_some())).await.unwrap_or(false)
    }

    /// Une action est en cours : ce n'est pas le moment de redémarrer.
    pub fn occupe(&self) -> bool {
        self.memoire.lock().unwrap().apps.iter().any(|(_, s)| s.action.is_some())
    }
}

fn message(echec: Echec) -> String {
    match echec {
        Echec::Annule => "Annulé.".into(),
        Echec::Probleme(probleme) => probleme.message,
    }
}

#[path = "commun.rs"]
mod commun;
use commun::Copie;

#[path = "serveur.rs"]
mod serveur;

#[path = "soi.rs"]
pub mod soi;

/// Des histoires entières, avec un faux GitHub local et de vrais programmes.
#[cfg(all(test, target_os = "linux"))]
#[path = "scenarios.rs"]
mod scenarios;

#[cfg(all(test, target_os = "linux"))]
#[path = "scenarios_serveur.rs"]
mod scenarios_serveur;

#[cfg(all(test, target_os = "linux"))]
#[path = "scenarios_commun.rs"]
mod scenarios_commun;
