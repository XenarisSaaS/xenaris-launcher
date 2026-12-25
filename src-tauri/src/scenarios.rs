use super::*;
use crate::essais::{Serveur, attendre, reponse, sha256};
use serde_json::json;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::async_runtime::block_on;

const APP: &str = "xensecure";
pub const SERVEUR: &str = "xensecure-serveur";
const JETON: &str = "github_pat_0123456789abcdefSECRET";
/// Reste ouverte. Le commentaire change la taille et l'empreinte d'une version à l'autre.
const BONNE: &str = "#!/bin/sh\n# version bonne\nexec sleep 60\n";
const CASSEE: &str = "#!/bin/sh\necho 'bibliothèque introuvable' >&2\nexit 3\n";

/// Ce que publie le faux dépôt.
#[derive(Clone, Default)]
pub struct Publie {
    pub tag: String,
    pub fichiers: Vec<(String, Vec<u8>)>,
    /// Remplace l'empreinte annoncée ; vide : aucune.
    empreinte: Option<String>,
    /// Ce que le stockage envoie à la place du vrai contenu.
    envoye: Option<Vec<u8>>,
    /// Le stockage s'arrête à la moitié et garde la connexion ouverte.
    lent: bool,
    /// Le jeton sans lequel le dépôt « n'existe pas ».
    prive: bool,
}

pub struct Monde {
    pub dossier: tempfile::TempDir,
    api: Serveur,
    stockage: Serveur,
    pub publie: Arc<Mutex<Publie>>,
    pub etats: Arc<Mutex<Vec<AppState>>>,
    pub visites: Arc<Mutex<Vec<String>>>,
    coffre: Arc<Coffre>,
}

fn appimage() -> String {
    format!("xensecure-linux-{}.AppImage", std::env::consts::ARCH)
}

impl Monde {
    pub fn new() -> Self {
        let publie = Arc::new(Mutex::new(Publie::default()));
        let source = publie.clone();
        let stockage = Serveur::new(move |demande, vers| {
            let publie = source.lock().unwrap().clone();
            let numero: usize = demande.split(['/', '?']).nth(1).unwrap().parse().unwrap();
            let contenu = publie.envoye.as_ref().unwrap_or(&publie.fichiers[numero].1);
            if publie.lent {
                let _ = write!(vers, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", contenu.len());
                let _ = vers.write_all(&contenu[..contenu.len() / 2]);
                std::thread::sleep(Duration::from_secs(30));
            } else {
                reponse(vers, "200 OK", "", contenu);
            }
        });
        let (source, ailleurs) = (publie.clone(), stockage.adresse.clone());
        let api = Serveur::new(move |demande, vers| {
            let publie = source.lock().unwrap().clone();
            let chemin = demande.split(' ').nth(1).unwrap();
            if publie.prive && !demande.contains(&format!("authorization: bearer {}", JETON.to_lowercase())) {
                return reponse(vers, "404 Not Found", "", b"{}");
            }
            if chemin == "/user" {
                return reponse(vers, "200 OK", "", br#"{"login":"gabin"}"#);
            }
            let etag = format!("\"{}\"", publie.tag);
            match chemin.strip_prefix("/repos/XenarisSaaS/XenSecure") {
                Some("/releases/latest") if publie.tag.is_empty() => reponse(vers, "404 Not Found", "", b"{}"),
                Some("/releases/latest") if demande.contains(&format!("if-none-match: {etag}")) => reponse(vers, "304 Not Modified", "", b""),
                Some("/releases/latest") => {
                    let fichiers = publie.fichiers.iter().enumerate().map(|(id, (nom, contenu))| {
                        let digest = publie.empreinte.clone().unwrap_or_else(|| format!("sha256:{}", sha256(contenu)));
                        json!({ "id": id, "name": nom, "size": contenu.len(), "digest": Some(digest).filter(|d| !d.is_empty()) })
                    });
                    let version =
                        json!({ "tag_name": publie.tag, "published_at": "2026-12-24T08:00:00Z", "body": "Nouveautés", "assets": fichiers.collect::<Vec<_>>() });
                    reponse(vers, "200 OK", &format!("ETag: {etag}\r\n"), version.to_string().as_bytes());
                }
                Some("") => reponse(vers, "200 OK", "", b"{}"),
                Some(fichier) if fichier.starts_with("/releases/assets/") => {
                    let numero = fichier.rsplit('/').next().unwrap();
                    reponse(vers, "302 Found", &format!("Location: {ailleurs}{numero}?signature=secrete\r\n"), b"");
                }
                _ => reponse(vers, "404 Not Found", "", b"{}"),
            }
        });
        let coffre = coffre_en_memoire(crate::coffre::JETON);
        Self { dossier: tempfile::tempdir().unwrap(), api, stockage, publie, etats: Arc::default(), visites: Arc::default(), coffre }
    }

    pub fn publier(&self, tag: &str, contenu: &str) {
        let fichiers = vec![("SHA256SUMS".to_owned(), b"x".to_vec()), (appimage(), format!("{contenu}# {tag}\n").into_bytes())];
        *self.publie.lock().unwrap() = Publie { tag: tag.into(), fichiers, ..Publie::default() };
    }

    pub fn donnees(&self) -> PathBuf {
        self.dossier.path().join("donnees")
    }

    pub fn moteur(&self) -> Arc<Moteur> {
        let (etats, visites) = (self.etats.clone(), self.visites.clone());
        ouvrir(
            &self.donnees(),
            &self.api.adresse,
            self.coffre.clone(),
            Box::new(move |evenement| {
                if let Evenement::Etat(etat) = evenement {
                    etats.lock().unwrap().push(*etat);
                }
            }),
            Box::new(move |adresse| visites.lock().unwrap().push(adresse.to_owned())),
        )
    }

    /// Une version 1 installée, et qui a déjà démarré une fois.
    fn avec_la_1(&self) -> Arc<Moteur> {
        self.publier("v1.0.0", BONNE);
        let moteur = self.moteur();
        moteur.installer(APP).unwrap();
        fini(&moteur, APP);
        demarrer_puis_arreter(&moteur);
        moteur
    }

    /// Refait tout dans un second programme, coupé net à l'étape voulue.
    fn couper(&self, action: &str, etape: &str) {
        self.couper_app(APP, "", action, etape);
    }

    pub fn couper_app(&self, id: &str, site: &str, action: &str, etape: &str) {
        let fin = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "moteur::scenarios::programme_coupe", "--ignored"])
            .envs([("COUPURE", etape), ("ACTION", action), ("API", &self.api.adresse), ("ID", id), ("SITE", site)])
            .env("DONNEES", self.donnees())
            .output()
            .unwrap();
        assert_eq!(fin.status.signal(), Some(libc::SIGABRT), "{action} n’est pas passée par {etape} : {}", String::from_utf8_lossy(&fin.stdout));
    }

    fn versions_sur_le_disque(&self) -> Vec<String> {
        let mut noms: Vec<_> = fs::read_dir(self.donnees().join("apps").join(APP))
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|nom| nom != "installation.json")
            .collect();
        noms.sort();
        noms
    }
}

fn ouvrir(
    donnees: &Path,
    api: &str,
    coffre: Arc<Coffre>,
    prevenir: Box<dyn Fn(Evenement) + Send + Sync>,
    navigateur: Box<dyn Fn(&str) + Send + Sync>,
) -> Arc<Moteur> {
    Moteur::ouvrir(donnees.to_owned(), dehors(donnees, api, coffre, prevenir, navigateur)).unwrap()
}

pub fn coffre_en_memoire(compte: &'static str) -> Arc<Coffre> {
    let magasin: Arc<keyring_core::CredentialStore> = keyring_core::mock::Store::new().unwrap();
    Arc::new(Coffre::avec(compte, move || Ok(magasin.clone())))
}

pub fn dehors(
    donnees: &Path,
    api: &str,
    coffre: Arc<Coffre>,
    prevenir: Box<dyn Fn(Evenement) + Send + Sync>,
    navigateur: Box<dyn Fn(&str) + Send + Sync>,
) -> Dehors {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let docker = Docker { programme: donnees.with_file_name("docker") };
    // De vrais conteneurs mettent plus de temps qu'un script à répondre.
    let reponse = Duration::from_secs(if std::env::var_os("COMPOSE_ESSAI").is_some() { 120 } else { 3 });
    let essai = Duration::from_millis(400);
    let (gh, suite) = (donnees.with_file_name("gh"), coffre_en_memoire(crate::coffre::SUITE));
    let (site, api) = (api.parse().unwrap(), api.parse().unwrap());
    Dehors { api, site, coffre, suite, catalogue: None, gh, docker, navigateur, prevenir, essai, reponse }
}

pub fn etat(moteur: &Moteur, id: &str) -> AppState {
    let etat = moteur.liste().into_iter().find(|a| a.info.id == id).unwrap().state;
    assert!(etat.problem.as_ref().is_none_or(|p| !p.message.contains('\'')), "apostrophe droite : {etat:?}");
    etat
}

pub fn fini(moteur: &Moteur, id: &str) -> AppState {
    attendre(|| etat(moteur, id).status != Status::Working);
    etat(moteur, id)
}

/// Le programme s'est arrêté aussitôt ouvert : l'explication est là, et le launcher a constaté sa fin (l'une arrive juste avant l'autre).
fn panne(moteur: &Moteur) {
    attendre(|| matches!(etat(moteur, APP), AppState { problem: Some(_), status: Status::Ready, .. }));
}

fn version(moteur: &Moteur) -> Option<String> {
    etat(moteur, APP).installed.map(|i| i.version)
}

/// Assez longtemps pour que la version soit confirmée.
fn demarrer_puis_arreter(moteur: &Arc<Moteur>) {
    block_on(moteur.lancer(APP)).unwrap();
    assert_eq!(etat(moteur, APP).status, Status::Running, "{:?}", etat(moteur, APP));
    attendre(|| moteur.fiche(APP).is_some_and(|f| f.precedente.is_none()));
    std::thread::sleep(Duration::from_millis(500));
    block_on(moteur.arreter(APP)).unwrap();
    // Une mise à jour connue s'installe à la fermeture.
    assert_eq!(fini(moteur, APP).status, Status::Ready);
    assert_eq!(moteur.memoire.lock().unwrap().trouver(APP).unwrap().1.probleme, None);
}

#[test]
fn installer_ouvrir_arreter_desinstaller() {
    let monde = Monde::new();
    monde.publier("v1.2.0", BONNE);
    let moteur = monde.moteur();
    assert_eq!((etat(&moteur, APP).status, etat(&moteur, APP).latest), (Status::Absent, None));
    moteur.installer(APP).unwrap();
    assert!(moteur.installer(APP).unwrap_err().contains("déjà en cours"));
    assert!(block_on(moteur.lancer(APP)).unwrap_err().contains("déjà en cours"));

    let pret = fini(&moteur, APP);
    let contenu = format!("{BONNE}# v1.2.0\n");
    let (installee, derniere) = (pret.installed.unwrap(), pret.latest.unwrap());
    assert_eq!((pret.status, pret.updatable, pret.problem), (Status::Ready, false, None));
    assert_eq!((installee.version.as_str(), installee.bytes), ("1.2.0", contenu.len() as u64));
    assert_eq!((derniere.version.as_str(), derniere.bytes, derniere.notes.as_str()), ("1.2.0", Some(contenu.len() as u64), "Nouveautés"));
    assert_eq!(derniere.page, "https://github.com/XenarisSaaS/XenSecure/releases/tag/v1.2.0");
    assert_eq!(monde.versions_sur_le_disque(), ["v1.2.0"]);

    // Les phases, dans l'ordre, et la progression seulement pendant le travail.
    let etats = monde.etats.lock().unwrap().clone();
    let mut phases: Vec<_> = etats.iter().filter(|e| e.id == APP).filter_map(|e| e.progress.map(|p| p.phase)).collect();
    phases.dedup();
    assert_eq!(phases, [Phase::Download, Phase::Verify, Phase::Install]);
    assert!(etats.iter().all(|e| e.progress.is_none() || e.status == Status::Working));

    demarrer_puis_arreter(&moteur);
    assert!(moteur.installer(APP).unwrap_err().contains("déjà installée"));
    block_on(moteur.lancer(APP)).unwrap();
    assert!(block_on(moteur.lancer(APP)).unwrap_err().contains("déjà ouverte"));
    assert!(block_on(moteur.desinstaller(APP)).unwrap_err().contains("ouverte"));
    block_on(moteur.arreter(APP)).unwrap();
    block_on(moteur.desinstaller(APP)).unwrap();
    assert_eq!((etat(&moteur, APP).status, etat(&moteur, APP).problem), (Status::Absent, None));
    assert!(!monde.donnees().join("apps").join(APP).exists());
    assert!(block_on(moteur.lancer(APP)).unwrap_err().contains("n’est pas installée"));
}

#[test]
fn fichier_faux_jamais_installe() {
    let vrai = format!("{BONNE}# v1.0.0\n").into_bytes();
    let mut change = vrai.clone();
    *change.last_mut().unwrap() = b'!';
    let cas = [
        ("un octet changé", None, Some(change), "n’est pas celui qui a été publié"),
        ("plus long", None, Some([vrai.clone(), b"plus".to_vec()].concat()), "n’est pas celui"),
        ("plus court", None, Some(vrai[..10].to_vec()), "coupé"),
        ("autre empreinte", Some(format!("sha256:{}", "0".repeat(64))), None, "n’est pas celui"),
        ("sans empreinte", Some(String::new()), None, "impossible de vérifier"),
        ("empreinte trop faible", Some(format!("md5:{}", "0".repeat(32))), None, "impossible de vérifier"),
    ];
    for (nom, empreinte, envoye, attendu) in cas {
        let monde = Monde::new();
        monde.publier("v1.0.0", BONNE);
        (monde.publie.lock().unwrap().empreinte, monde.publie.lock().unwrap().envoye) = (empreinte, envoye);
        let moteur = monde.moteur();
        moteur.installer(APP).unwrap();
        let etat = fini(&moteur, APP);
        let message = etat.problem.unwrap_or_else(|| panic!("{nom} : accepté")).message;
        assert!(message.contains(attendu), "{nom} : {message}");
        assert_eq!((etat.status, etat.installed), (Status::Absent, None), "{nom}");
        assert_eq!(monde.versions_sur_le_disque(), [""; 0], "{nom}");
    }
}

#[test]
fn annuler_au_milieu() {
    let monde = Monde::new();
    monde.publier("v1.0.0", BONNE);
    monde.publie.lock().unwrap().lent = true;
    let moteur = monde.moteur();
    moteur.installer(APP).unwrap();
    attendre(|| etat(&moteur, APP).progress.is_some_and(|p| p.done > 0));
    let debut = Instant::now();
    moteur.annuler(APP).unwrap();
    let etat = fini(&moteur, APP);
    assert!(debut.elapsed() < Duration::from_secs(2), "une connexion muette ne retient pas l’annulation");
    assert_eq!((etat.status, etat.problem), (Status::Absent, None));
    assert_eq!(monde.versions_sur_le_disque(), [""; 0]);
    moteur.annuler(APP).unwrap(); // rien en cours : sans effet

    monde.publie.lock().unwrap().lent = false;
    moteur.installer(APP).unwrap();
    assert_eq!(fini(&moteur, APP).status, Status::Ready);
}

#[test]
fn mise_a_jour_retour_arriere_puis_reparation() {
    let monde = Monde::new();
    let moteur = monde.avec_la_1();

    // La 2 est cassée : installée à côté, elle s'arrête aussitôt et la 1 revient.
    monde.publier("v2.0.0", CASSEE);
    block_on(moteur.chercher()).unwrap();
    assert!(etat(&moteur, APP).updatable);
    moteur.mettre_a_jour(APP).unwrap();
    assert_eq!(fini(&moteur, APP).installed.unwrap().version, "2.0.0");
    assert_eq!(monde.versions_sur_le_disque(), ["v1.0.0", "v2.0.0"]);
    block_on(moteur.lancer(APP)).unwrap();
    panne(&moteur);
    let revenu = etat(&moteur, APP);
    let probleme = revenu.problem.unwrap();
    assert!(probleme.message.contains("2.0.0") && probleme.message.contains("1.0.0 a été remise"), "{probleme:?}");
    assert!(probleme.detail.as_ref().unwrap().contains("bibliothèque introuvable"));
    assert_eq!((revenu.status, revenu.installed.unwrap().version.as_str(), revenu.updatable), (Status::Ready, "1.0.0", false));
    assert_eq!(monde.versions_sur_le_disque(), ["v1.0.0"]);

    // Elle n'est ni proposée ni réinstallée toute seule, même après un redémarrage du launcher et une nouvelle recherche.
    // L'explication reste elle aussi.
    let moteur = monde.moteur();
    assert_eq!(etat(&moteur, APP).problem, Some(probleme));
    block_on(moteur.chercher()).unwrap();
    block_on(moteur.mettre_a_jour_seul());
    assert_eq!((version(&moteur).as_deref(), etat(&moteur, APP).updatable), (Some("1.0.0"), false));
    demarrer_puis_arreter(&moteur);
    assert_eq!(version(&moteur).as_deref(), Some("1.0.0"));

    // Demandée exprès, elle est réessayée, et refusée de nouveau.
    moteur.mettre_a_jour(APP).unwrap();
    let essai = fini(&moteur, APP);
    assert_eq!((essai.installed.unwrap().version.as_str(), essai.problem), ("2.0.0", None));
    block_on(moteur.lancer(APP)).unwrap();
    panne(&moteur);
    assert_eq!((version(&moteur).as_deref(), etat(&moteur, APP).updatable), (Some("1.0.0"), false));

    // La 3 marche : prise toute seule, et la 1 part quand la 3 a démarré.
    monde.publier("v3.0.0", BONNE);
    block_on(moteur.chercher()).unwrap();
    assert_eq!((etat(&moteur, APP).updatable, etat(&moteur, APP).problem), (true, None));
    block_on(moteur.mettre_a_jour_seul());
    assert_eq!((version(&moteur).as_deref(), monde.versions_sur_le_disque().len()), (Some("3.0.0"), 2));
    demarrer_puis_arreter(&moteur);
    assert_eq!(monde.versions_sur_le_disque(), ["v3.0.0"]);
}

/// Deux mises à jour de suite sans ouvrir : le secours reste la dernière version qui a marché, pas celle qui n'a jamais servi.
#[test]
fn le_secours_est_une_version_qui_a_marche() {
    let monde = Monde::new();
    let moteur = monde.avec_la_1();
    for tag in ["v2.0.0", "v3.0.0"] {
        monde.publier(tag, CASSEE);
        moteur.mettre_a_jour(APP).unwrap();
        fini(&moteur, APP);
    }
    assert_eq!(monde.versions_sur_le_disque(), ["v1.0.0", "v3.0.0"]);
    block_on(moteur.lancer(APP)).unwrap();
    panne(&moteur);
    assert_eq!(version(&moteur).as_deref(), Some("1.0.0"));
}

#[test]
fn jamais_pendant_qu_elle_tourne() {
    let monde = Monde::new();
    let moteur = monde.avec_la_1();
    block_on(moteur.lancer(APP)).unwrap();
    monde.publier("v2.0.0", BONNE);
    block_on(moteur.chercher()).unwrap();
    assert!(etat(&moteur, APP).updatable);
    assert!(moteur.mettre_a_jour(APP).unwrap_err().contains("arrête-la"));
    block_on(moteur.mettre_a_jour_seul());
    assert_eq!((version(&moteur).as_deref(), etat(&moteur, APP).status), (Some("1.0.0"), Status::Running));

    // Fermée avec le réglage désactivé : rien ne bouge.
    moteur.regler_mises_a_jour(false).unwrap();
    assert!(!monde.moteur().mises_a_jour_seules(), "le réglage est gardé");
    block_on(moteur.arreter(APP)).unwrap();
    block_on(moteur.mettre_a_jour_seul());
    assert_eq!(version(&moteur).as_deref(), Some("1.0.0"));

    // Fermée avec le réglage actif : la mise à jour qui attendait s'installe aussitôt.
    moteur.regler_mises_a_jour(true).unwrap();
    block_on(moteur.lancer(APP)).unwrap();
    block_on(moteur.arreter(APP)).unwrap();
    attendre(|| version(&moteur).as_deref() == Some("2.0.0"));
    fini(&moteur, APP);
}

/// Pareil quand l'utilisateur ferme l'application lui-même, sans passer par le launcher.
#[test]
fn mise_a_jour_des_la_fermeture() {
    let monde = Monde::new();
    monde.publier("v1.0.0", "#!/bin/sh\nsleep 1\n");
    let moteur = monde.moteur();
    moteur.installer(APP).unwrap();
    fini(&moteur, APP);
    block_on(moteur.lancer(APP)).unwrap();
    monde.publier("v2.0.0", BONNE);
    block_on(moteur.chercher()).unwrap();
    assert_eq!((etat(&moteur, APP).status, version(&moteur).as_deref()), (Status::Running, Some("1.0.0")));
    attendre(|| version(&moteur).as_deref() == Some("2.0.0"));
    assert_eq!((fini(&moteur, APP).status, etat(&moteur, APP).problem), (Status::Ready, None));
}

/// Trop tard pour annuler : c'est dit, et l'action va au bout. Acceptée juste avant : elle est honorée.
#[test]
fn annuler_trop_tard() {
    let monde = Monde::new();
    let moteur = monde.avec_la_1();
    let (_, reservation) = moteur.reserver_mise_a_jour(APP).unwrap();
    moteur.sceller(APP).unwrap();
    assert!(moteur.annuler(APP).unwrap_err().contains("trop tard"));
    assert!(!*reservation.annule.borrow());
    drop(reservation);
    let (_, reservation) = moteur.reserver_mise_a_jour(APP).unwrap();
    moteur.annuler(APP).unwrap();
    assert_eq!(moteur.sceller(APP), Err(Echec::Annule));
    reservation.finir(Err(Echec::Annule));
    assert_eq!((etat(&moteur, APP).status, etat(&moteur, APP).problem), (Status::Ready, None));
}

/// Un programme qui s'arrête aussitôt sans rien à remettre ; un autre qui finit normalement, tout de suite.
#[test]
fn fins_rapides() {
    let monde = Monde::new();
    monde.publier("v1.0.0", CASSEE);
    let moteur = monde.moteur();
    moteur.installer(APP).unwrap();
    fini(&moteur, APP);
    block_on(moteur.lancer(APP)).unwrap();
    panne(&moteur);
    assert!(etat(&moteur, APP).problem.unwrap().message.contains("aussitôt ouverte"));
    assert_eq!((etat(&moteur, APP).status, version(&moteur).as_deref()), (Status::Ready, Some("1.0.0")));

    monde.publier("v2.0.0", "#!/bin/sh\nexit 0\n");
    moteur.mettre_a_jour(APP).unwrap();
    fini(&moteur, APP);
    block_on(moteur.lancer(APP)).unwrap();
    attendre(|| etat(&moteur, APP).status == Status::Ready);
    assert_eq!((etat(&moteur, APP).problem, version(&moteur).as_deref()), (None, Some("2.0.0")));
    assert_eq!(monde.versions_sur_le_disque(), ["v1.0.0", "v2.0.0"], "ni panne, ni preuve qu’elle marche : l’ancienne reste");
}

#[test]
fn launcher_ferme_puis_rouvert() {
    let monde = Monde::new();
    let ancien = monde.avec_la_1();
    block_on(ancien.lancer(APP)).unwrap();
    let nouveau = monde.moteur();
    assert_eq!(etat(&nouveau, APP).status, Status::Running);
    assert!(nouveau.mettre_a_jour(APP).is_err());
    block_on(nouveau.arreter(APP)).unwrap();
    assert_eq!((etat(&nouveau, APP).status, etat(&nouveau, APP).problem), (Status::Ready, None));
    attendre(|| etat(&ancien, APP).status == Status::Ready);
}

/// Le programme coupé : une action, dans un autre processus, qui s'arrête où `COUPURE` le dit. Lancé seulement par `couper`.
#[test]
#[ignore = "lancé par les tests de coupure"]
fn programme_coupe() {
    let Ok(donnees) = std::env::var("DONNEES") else { return };
    let coffre = Arc::new(Coffre::avec(crate::coffre::JETON, || Err(keyring_core::Error::NoDefaultStore)));
    let moteur = ouvrir(Path::new(&donnees), &std::env::var("API").unwrap(), coffre, Box::new(|_| {}), Box::new(|_| {}));
    let id = &std::env::var("ID").unwrap();
    if id == SERVEUR {
        moteur.memoire.lock().unwrap().trouver(id).unwrap().0.url = std::env::var("SITE").ok();
    }
    match std::env::var("ACTION").unwrap().as_str() {
        "installer" => moteur.installer(id).unwrap(),
        "mettre à jour" => moteur.mettre_a_jour(id).unwrap(),
        "ouvrir" => block_on(moteur.lancer(id)).unwrap(),
        "désinstaller" => block_on(moteur.desinstaller(id)).unwrap(),
        autre => panic!("{autre}"),
    }
    fini(&moteur, id);
    std::thread::sleep(Duration::from_secs(2));
}

#[test]
fn coupures_pendant_une_installation() {
    for (etape, apres) in [("telechargement", None), ("recu", None), ("verifie", None), ("remplie", None), ("json-ecrit:2", None), ("basculee", Some("1.0.0"))]
    {
        let monde = Monde::new();
        monde.publier("v1.0.0", BONNE);
        monde.couper("installer", etape);
        let moteur = monde.moteur();
        assert_eq!(version(&moteur).as_deref(), apres, "{etape}");
        assert_eq!(monde.versions_sur_le_disque().len(), usize::from(apres.is_some()), "{etape} : des restes");
        if apres.is_none() {
            moteur.installer(APP).unwrap();
            assert_eq!(fini(&moteur, APP).status, Status::Ready, "{etape}");
        }
        demarrer_puis_arreter(&moteur);
    }
}

#[test]
fn coupures_pendant_une_mise_a_jour() {
    for (etape, apres) in
        [("telechargement", "1.0.0"), ("recu", "1.0.0"), ("verifie", "1.0.0"), ("remplie", "1.0.0"), ("json-ecrit:2", "1.0.0"), ("basculee", "2.0.0")]
    {
        let monde = Monde::new();
        drop(monde.avec_la_1());
        monde.publier("v2.0.0", BONNE);
        monde.couper("mettre à jour", etape);
        let moteur = monde.moteur();
        assert_eq!(version(&moteur).as_deref(), Some(apres), "{etape}");
        assert_eq!(monde.versions_sur_le_disque(), if apres == "1.0.0" { vec!["v1.0.0"] } else { vec!["v1.0.0", "v2.0.0"] }, "{etape}");
        demarrer_puis_arreter(&moteur); // celle qui est là marche, quelle qu'elle soit
        block_on(moteur.chercher()).unwrap();
        block_on(moteur.mettre_a_jour_seul());
        demarrer_puis_arreter(&moteur);
        assert_eq!((version(&moteur).as_deref(), monde.versions_sur_le_disque()), (Some("2.0.0"), vec!["v2.0.0".to_owned()]), "{etape}");
    }
}

#[test]
fn coupures_au_premier_lancement() {
    // json-ecrit:1 est le processus noté, :2 la fiche confirmée ou remise.
    for (contenu, etape, actuelle, precedente) in [
        (BONNE, "json-ecrit:2", "2.0.0", true),
        (BONNE, "confirmee", "2.0.0", false),
        (CASSEE, "json-ecrit:2", "2.0.0", true),
        (CASSEE, "revenue", "1.0.0", false),
    ] {
        let monde = Monde::new();
        let moteur = monde.avec_la_1();
        monde.publier("v2.0.0", contenu);
        moteur.mettre_a_jour(APP).unwrap();
        fini(&moteur, APP);
        monde.couper("ouvrir", etape);
        let moteur = monde.moteur();
        let fiche = moteur.fiche(APP).unwrap();
        assert_eq!((fiche.actuelle.version.as_str(), fiche.precedente.is_some()), (actuelle, precedente), "{etape}");
        assert_eq!(monde.versions_sur_le_disque().len(), 1 + usize::from(precedente), "{etape}");
        // Le launcher est mort, pas l'application : elle est retrouvée, et s'arrête.
        assert_eq!(etat(&moteur, APP).status == Status::Running, contenu == BONNE, "{etape}");
        if contenu == BONNE {
            block_on(moteur.arreter(APP)).unwrap();
        }
    }
}

#[test]
fn coupure_pendant_une_desinstallation() {
    let monde = Monde::new();
    drop(monde.avec_la_1());
    monde.couper("désinstaller", "oubliee");
    let moteur = monde.moteur();
    assert_eq!((version(&moteur), monde.versions_sur_le_disque().len()), (None, 0));
}

#[test]
fn le_jeton_ne_part_que_vers_l_api() {
    let monde = Monde::new();
    monde.publier("v1.0.0", BONNE);
    monde.publie.lock().unwrap().prive = true;
    let moteur = monde.moteur();
    block_on(moteur.chercher()).unwrap();
    assert!(etat(&moteur, APP).problem.unwrap().message.contains("Connecte-toi"));

    block_on(moteur.enregistrer_jeton(format!(" {JETON}\n"))).unwrap();
    attendre(|| etat(&moteur, APP).latest.is_some());
    assert_eq!(etat(&moteur, APP).problem, None);
    assert!(block_on(moteur.a_un_jeton()));
    moteur.installer(APP).unwrap();
    assert_eq!(fini(&moteur, APP).status, Status::Ready);

    let avec = |s: &Serveur| s.recues.lock().unwrap().iter().filter(|d| d.contains("authorization") || d.contains("secret_")).count();
    assert!(avec(&monde.api) >= 3);
    assert_eq!(monde.stockage.recues.lock().unwrap().len(), 1);
    let recue = monde.stockage.recues.lock().unwrap()[0].clone();
    assert!(!recue.contains("authorization") && !recue.to_lowercase().contains(&JETON.to_lowercase()) && !recue.contains("x-github"), "{recue}");

    // Ni sur le disque, ni dans ce que reçoit l'interface. L'adresse signée du stockage non plus.
    fn fouiller(dossier: &Path, mot: &[u8]) -> bool {
        fs::read_dir(dossier).unwrap().any(|e| {
            let chemin = e.unwrap().path();
            if chemin.is_dir() { fouiller(&chemin, mot) } else { fs::read(chemin).unwrap().windows(mot.len()).any(|f| f == mot) }
        })
    }
    assert!(!fouiller(&monde.donnees(), JETON.as_bytes()) && !fouiller(&monde.donnees(), b"signature"));
    let vus = serde_json::to_string(&*monde.etats.lock().unwrap()).unwrap();
    assert!(!vus.contains(JETON) && !vus.contains("signature"));

    block_on(moteur.enregistrer_jeton(String::new())).unwrap();
    assert!(!block_on(moteur.a_un_jeton()));
}

#[test]
fn rien_de_neuf_ne_coute_rien() {
    let monde = Monde::new();
    monde.publier("v1.0.0", BONNE);
    let moteur = monde.moteur();
    block_on(moteur.chercher()).unwrap();
    // Le catalogue a deux applications de ce dépôt : une seule demande.
    let demandes = || monde.api.recues.lock().unwrap().iter().filter(|d| d.contains("/XenSecure/")).cloned().collect::<Vec<_>>();
    assert_eq!(demandes().len(), 1);
    block_on(monde.moteur().chercher()).unwrap();
    let recues = demandes();
    assert!(!recues[0].contains("if-none-match") && recues[1].contains("if-none-match: \"v1.0.0\""));

    // Rouvert hors ligne, la bibliothèque sait encore ce qu'elle savait, et ne se plaint que si on le lui demande.
    let mort = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let seul = ouvrir(&monde.donnees(), &format!("http://{mort}/"), monde.coffre.clone(), Box::new(|_| {}), Box::new(|_| {}));
    let message = block_on(seul.rafraichir()).unwrap_err();
    assert!(message.contains("injoignable"), "{message}");
    let etat = etat(&seul, APP);
    assert_eq!((etat.latest.unwrap().version.as_str(), etat.problem), ("1.0.0", None));
    seul.installer(APP).unwrap();
    assert!(fini(&seul, APP).problem.unwrap().message.contains("injoignable"));
}

#[test]
fn reponses_de_github_traduites() {
    let dans_dix_minutes = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 590;
    let limite = format!("X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: {dans_dix_minutes}\r\n");
    let cas = [
        ("401 Unauthorized", String::new(), "{}", "Reconnecte-toi"),
        ("403 Forbidden", limite.clone(), "{}", "Réessaie dans 10 min, ou connecte-toi avec GitHub dans les réglages."),
        ("429 Too Many Requests", "Retry-After: 61\r\n".into(), "{}", "Réessaie dans 2 min"),
        ("403 Forbidden", "X-RateLimit-Remaining: 40\r\n".into(), "{}", "Connecte-toi"),
        ("404 Not Found", String::new(), "{}", "réservée aux invités"),
        ("500 Internal Server Error", String::new(), "{}", "de travers"),
        ("200 OK", String::new(), "<html>portail wifi</html>", "de travers"),
        ("302 Found", "Location: file:///etc/passwd\r\n".into(), "", "de travers"),
    ];
    for (code, en_tetes, corps, attendu) in cas {
        let serveur = Serveur::new(move |_, vers| reponse(vers, code, &en_tetes, corps.as_bytes()));
        let dossier = tempfile::tempdir().unwrap();
        let coffre = Arc::new(Coffre::avec(crate::coffre::JETON, || Err(keyring_core::Error::NoDefaultStore)));
        let moteur = ouvrir(&dossier.path().join("donnees"), &serveur.adresse, coffre, Box::new(|_| {}), Box::new(|_| {}));
        moteur.installer(APP).unwrap();
        let message = fini(&moteur, APP).problem.unwrap().message;
        assert!(message.contains(attendu), "{code} : {message}");
    }

    // Déjà connecté : se connecter n'y changerait rien, la phrase ne le propose pas.
    let serveur = Serveur::new(move |_, vers| reponse(vers, "403 Forbidden", &limite, b"{}"));
    let (dossier, coffre) = (tempfile::tempdir().unwrap(), coffre_en_memoire(crate::coffre::JETON));
    coffre.enregistrer(JETON).unwrap();
    let moteur = ouvrir(&dossier.path().join("donnees"), &serveur.adresse, coffre, Box::new(|_| {}), Box::new(|_| {}));
    moteur.installer(APP).unwrap();
    assert_eq!(fini(&moteur, APP).problem.unwrap().message, "GitHub limite le nombre de demandes. Réessaie dans 10 min.");

    let monde = Monde::new(); // le dépôt existe, sans version
    let moteur = monde.moteur();
    block_on(moteur.chercher()).unwrap();
    assert!(etat(&moteur, APP).problem.unwrap().message.contains("Aucune version"));
    monde.publier("v1.0.0", BONNE);
    block_on(moteur.chercher()).unwrap();
    assert_eq!(etat(&moteur, APP).problem, None);
}

#[test]
fn rien_pour_ce_systeme() {
    let monde = Monde::new();
    monde.publier("v1.0.0", BONNE);
    monde.publie.lock().unwrap().fichiers[1].0 = "XenSecure_1.0.0_x64-setup.exe".into();
    let moteur = monde.moteur();
    block_on(moteur.chercher()).unwrap();
    let vu = etat(&moteur, APP);
    assert_eq!((vu.status, vu.updatable, vu.latest.unwrap().bytes), (Status::Unavailable, false, None));
    moteur.installer(APP).unwrap();
    assert!(fini(&moteur, APP).problem.unwrap().message.contains("n’est pas disponible sur ce système"));
    moteur.page(APP).unwrap();
    assert_eq!(*monde.visites.lock().unwrap(), ["https://github.com/XenarisSaaS/XenSecure/releases"]);
}

#[test]
fn ajouter_et_retirer() {
    let monde = Monde::new();
    monde.publier("v1.0.0", BONNE);
    let moteur = monde.moteur();
    assert!(block_on(moteur.ajouter("https://github.com/inconnu/projet")).unwrap_err().contains("Introuvable"));
    assert!(block_on(moteur.ajouter("javascript:alert(1)")).is_err());
    assert!(block_on(moteur.ajouter("https://github.com/XenarisSaaS/XenSecure")).unwrap_err().contains("déjà"));
    let site = block_on(moteur.ajouter("http://192.168.1.10:8123/accueil")).unwrap();
    assert_eq!((site.info.kind, site.info.added, site.state.status), (Kind::Web, true, Status::Ready));

    let relu = monde.moteur();
    assert_eq!(relu.liste().last().unwrap().info, site.info);
    block_on(relu.lancer(&site.info.id)).unwrap();
    assert_eq!(*monde.visites.lock().unwrap(), ["http://192.168.1.10:8123/accueil"]);
    assert!(relu.installer(&site.info.id).unwrap_err().contains("navigateur"));
    relu.retirer(&site.info.id).unwrap();
    assert!(relu.retirer(&site.info.id).is_err());
    assert!(relu.retirer(APP).unwrap_err().contains("catalogue"));
    assert_eq!(monde.moteur().liste().len(), 3);

    for inconnu in ["", "..", "../xensecure", "xensecure/../x", "XENSECURE"] {
        assert!(relu.installer(inconnu).is_err() && relu.annuler(inconnu).is_err() && relu.page(inconnu).is_err() && relu.retirer(inconnu).is_err());
        assert!(block_on(relu.lancer(inconnu)).is_err() && block_on(relu.arreter(inconnu)).is_err() && block_on(relu.desinstaller(inconnu)).is_err());
    }
}

/// Avec une vraie AppImage, qui ouvre une vraie fenêtre : `APPIMAGE_ESSAI=… xvfb-run cargo test -- --ignored vraie_appimage`.
#[test]
#[ignore = "demande une AppImage et un écran"]
fn vraie_appimage() {
    let monde = Monde::new();
    monde.publier("v1.0.0", "");
    monde.publie.lock().unwrap().fichiers[1].1 = fs::read(std::env::var("APPIMAGE_ESSAI").unwrap()).unwrap();
    let moteur = monde.moteur();
    moteur.installer(APP).unwrap();
    assert_eq!((fini(&moteur, APP).status, etat(&moteur, APP).problem), (Status::Ready, None));
    block_on(moteur.lancer(APP)).unwrap();
    std::thread::sleep(Duration::from_secs(8));
    assert_eq!((etat(&moteur, APP).status, etat(&moteur, APP).problem), (Status::Running, None));
    let debut = Instant::now();
    block_on(moteur.arreter(APP)).unwrap();
    println!("arrêtée en {:?}", debut.elapsed());
    assert_eq!((etat(&moteur, APP).status, etat(&moteur, APP).problem), (Status::Ready, None));
}

const DEPOT: &str = "XenarisSaaS/XenSecure";

#[test]
fn launcher_suivant_recu_une_seule_fois() {
    let monde = Monde::new();
    let moteur = monde.moteur();
    let suivant = |actuelle| block_on(moteur.launcher_suivant(DEPOT, &semver::Version::parse(actuelle).unwrap()));

    monde.publier("v1.2.0", BONNE);
    for pas_plus_vieille in ["1.2.0", "1.10.0"] {
        assert_eq!(suivant(pas_plus_vieille), Ok(None));
    }
    let recu = suivant("1.1.9").unwrap().expect("1.2.0 est plus récente");
    assert!(fs::read_to_string(&recu).unwrap().ends_with("# v1.2.0\n"));
    assert_eq!(suivant("1.1.9"), Ok(None), "déjà donnée : pas de boucle");
    assert!(!recu.exists(), "le fichier de la dernière fois est effacé");

    monde.publier("nouvelle", BONNE);
    assert_eq!(suivant("1.1.9"), Ok(None), "un tag sans numéro ne dit pas s’il est plus récent");

    monde.publier("v1.3.0", BONNE);
    monde.publie.lock().unwrap().envoye = Some(b"autre chose".to_vec());
    assert!(suivant("1.1.9").is_err());
    monde.publier("v1.3.0", BONNE);
    assert!(suivant("1.1.9").unwrap().is_some(), "un fichier refusé ne compte pas pour un essai");
}

#[test]
fn launcher_remplace_d_un_seul_coup() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dossier = tempfile::tempdir().unwrap();
    let programme = crate::essais::script(dossier.path(), "Launcher.AppImage", "ancien");
    let lien = dossier.path().join("lien");
    symlink(&programme, &lien).unwrap();
    let recu = dossier.path().join("recu");
    fs::write(&recu, "nouveau").unwrap();

    soi::remplacer(&recu, &lien).unwrap();
    assert_eq!(fs::read_to_string(&programme).unwrap(), "nouveau");
    assert_eq!(fs::metadata(&programme).unwrap().permissions().mode() & 0o777, 0o755);
    assert!(lien.is_symlink());

    assert!(soi::remplacer(&dossier.path().join("absent"), &programme).is_err());
    assert_eq!(fs::read_to_string(&programme).unwrap(), "nouveau");
    assert_eq!(fs::read_dir(dossier.path()).unwrap().count(), 2, "aucun reste");
}
