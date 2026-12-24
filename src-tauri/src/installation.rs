//! Le dossier d'une application : une version par sous-dossier, et une fiche qui dit laquelle sert.
//!
//! La fiche est la seule vérité, et elle change d'un seul coup (donnees.rs). Un dossier dont elle ne parle pas est un reste d'installation
//! coupée : il est effacé. Couper le courant à n'importe quel moment laisse donc l'ancienne version ou la nouvelle, entière.

use crate::archive::{self, chemin_sur, nom_sur};
use crate::contrat::{Phase, Problem, Progress};
use crate::donnees;
use crate::fichiers::Format;
use crate::github::{Erreur, Fichier, Github};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::sync::watch;

#[derive(Debug, PartialEq)]
pub enum Echec {
    /// L'utilisateur l'a demandé : rien à lui dire.
    Annule,
    Probleme(Problem),
}

impl Echec {
    pub fn dire(message: impl Into<String>) -> Self {
        Self::Probleme(Problem::dire(message))
    }

    pub fn avec(message: impl Into<String>, detail: impl ToString) -> Self {
        Self::Probleme(Problem::avec(message, detail))
    }
}

impl From<Erreur> for Echec {
    fn from(erreur: Erreur) -> Self {
        Self::Probleme(erreur.into())
    }
}

impl From<io::Error> for Echec {
    fn from(erreur: io::Error) -> Self {
        let message = match erreur.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "Il n’y a plus assez de place sur le disque. Libères-en, puis réessaie.",
            io::ErrorKind::PermissionDenied => "Le launcher n’a pas le droit d’écrire dans son dossier. Vérifie les droits du dossier d’installation.",
            _ => "Un fichier n’a pas pu être lu ou écrit. Réessaie.",
        };
        Self::avec(message, erreur)
    }
}

/// Une version posée sur le disque.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Posee {
    pub version: String,
    pub at: String,
    pub bytes: u64,
    /// Nom du sous-dossier
    pub dossier: String,
    /// Ce qu'on lance (ou compose.yaml), relatif au sous-dossier
    pub programme: String,
    /// Docker : les images avec lesquelles elle tournait, notées avant d'en télécharger d'autres sous les mêmes noms.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Image>,
}

/// « ghcr.io/xenaris/app:latest » change de contenu à chaque version ; son empreinte, jamais.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub nom: String,
    pub empreinte: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fiche {
    pub actuelle: Posee,
    /// Gardée tant que l'actuelle n'a pas démarré une fois.
    #[serde(default)]
    pub precedente: Option<Posee>,
    #[serde(default)]
    pub refusee: Option<Refusee>,
    /// Docker : une mise à jour coupée en route, à finir dès que possible.
    #[serde(default)]
    pub chantier: Option<Chantier>,
}

/// Une version qui n'a pas démarré : elle n'est pas réinstallée toute seule, et l'explication reste tant que c'est la dernière publiée.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refusee {
    pub version: String,
    pub probleme: Problem,
    /// Docker : la précédente n'est pas revenue non plus. Ce n'est pas l'utilisateur qui a éteint : la prochaine version démarrera seule.
    #[serde(default)]
    pub eteinte: bool,
}

/// Où en était la mise à jour d'une application Docker (serveur.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Chantier {
    /// Images en cours de téléchargement : certains noms désignent peut-être déjà les nouvelles.
    Images,
    /// La nouvelle version démarre, personne ne sait encore si elle marche.
    Essai,
    /// Elle ne marche pas, la précédente revient.
    Retour,
}

const FICHE: &str = "installation.json";
const RECEPTION: &str = "reception";
/// Dossier de projet Docker : un `.env` ou des données montées en `./…` y survivent aux mises à jour et à la désinstallation.
const PROJET: &str = "projet";

/// Le dossier d'une application. Son nom est un identifiant vérifié (bibliotheque.rs).
#[derive(Clone)]
pub struct Place(PathBuf);

impl Place {
    pub fn new(applications: &Path, id: &str) -> Self {
        Self(applications.join(id))
    }

    /// Absente, abîmée, ou dont les fichiers ont disparu : l'application n'est pas installée.
    pub fn fiche(&self) -> Option<Fiche> {
        let mut fiche = donnees::lire::<Option<Fiche>>(&self.0.join(FICHE))?;
        let entiere = |posee: &Posee| nom_sur(&posee.dossier) && chemin_sur(&posee.programme).is_some() && self.programme(posee).is_file();
        fiche.precedente = fiche.precedente.filter(entiere);
        if entiere(&fiche.actuelle) {
            return Some(fiche);
        }
        fiche.precedente.map(|actuelle| Fiche { actuelle, precedente: None, refusee: None, chantier: None })
    }

    pub fn enregistrer(&self, fiche: &Fiche) -> io::Result<()> {
        donnees::ecrire(&self.0.join(FICHE), fiche)
    }

    pub fn oublier(&self) -> io::Result<()> {
        match fs::remove_file(self.0.join(FICHE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn chemin(&self, dossier: &str) -> PathBuf {
        self.0.join(dossier)
    }

    pub fn programme(&self, posee: &Posee) -> PathBuf {
        self.chemin(&posee.dossier).join(&posee.programme)
    }

    pub fn projet(&self) -> io::Result<PathBuf> {
        let projet = self.0.join(PROJET);
        fs::create_dir_all(&projet).map(|()| projet)
    }

    /// Efface tout ce dont la fiche ne parle pas. Un fichier encore tenu par Windows sera repris la prochaine fois.
    pub fn menage(&self, fiche: Option<&Fiche>) {
        let gardes: Vec<_> = fiche.iter().flat_map(|f| [Some(&f.actuelle), f.precedente.as_ref()]).flatten().map(|p| p.dossier.as_str()).collect();
        for entree in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let nom = entree.file_name();
            if nom == FICHE && fiche.is_some() || nom.to_str().is_some_and(|n| gardes.contains(&n)) {
                continue;
            }
            let _ = if nom == PROJET {
                fs::remove_dir(entree.path()) // ne réussit que s'il est vide : ce qu'il contient est à l'utilisateur
            } else if entree.file_type().is_ok_and(|t| t.is_dir()) {
                fs::remove_dir_all(entree.path())
            } else {
                fs::remove_file(entree.path())
            };
        }
        let _ = fs::remove_dir(&self.0);
    }

    /// Un sous-dossier neuf pour cette version. Le tag vient de GitHub : seuls ses caractères simples sont gardés.
    pub fn nouveau(&self, version: &str) -> io::Result<String> {
        let simple: String = version.chars().take(60).map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
        let base = format!("v{}", simple.trim_end_matches('.'));
        fs::create_dir_all(&self.0)?;
        for n in 1.. {
            let nom = if n == 1 { base.clone() } else { format!("{base}-{n}") };
            match fs::create_dir(self.0.join(&nom)) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                fin => return fin.map(|()| nom),
            }
        }
        unreachable!("il y a toujours un nombre plus grand")
    }

    /// Télécharge dans `*.part`, vérifie, puis donne au fichier son vrai nom.
    pub async fn recevoir(
        &self,
        github: &Github,
        depot: &str,
        fichier: &Fichier,
        annule: &mut watch::Receiver<bool>,
        dire: impl Fn(Progress) + Send + Sync + 'static,
    ) -> Result<PathBuf, Echec> {
        let empreinte = fichier.empreinte().ok_or_else(|| {
            Echec::avec("GitHub ne donne pas l’empreinte de ce fichier : impossible de vérifier que c’est le bon. Il n’a pas été installé.", &fichier.name)
        })?;
        if !nom_sur(&fichier.name) {
            return Err(Echec::avec("Le nom du fichier publié n’est pas utilisable ici.", &fichier.name));
        }
        let reception = self.0.join(RECEPTION);
        fs::create_dir_all(&reception)?;
        let partiel = reception.join(format!("{}.part", fichier.name));
        dire(Progress { phase: Phase::Download, done: 0, total: Some(fichier.size) });

        let mut reponse = tokio::select! {
            reponse = github.contenu(depot, fichier) => reponse?,
            () = demande(annule) => return Err(Echec::Annule),
        };
        let mut sortie = File::create(&partiel)?;
        let mut cadence = Cadence::default();
        let mut recus = 0;
        loop {
            let morceau = tokio::select! {
                morceau = reponse.chunk() => morceau.map_err(|e| coupe(Problem::from(Erreur::from(e)).detail))?,
                () = demande(annule) => return Err(Echec::Annule),
            };
            let Some(morceau) = morceau else { break };
            recus += morceau.len() as u64;
            if recus > fichier.size {
                break; // plus long qu'annoncé : inutile de remplir le disque, la vérification le refusera
            }
            sortie.write_all(&morceau)?;
            etape!("telechargement");
            if cadence.passe(Instant::now()) {
                dire(Progress { phase: Phase::Download, done: recus, total: Some(fichier.size) });
            }
        }
        if recus < fichier.size {
            return Err(coupe(Some(format!("{recus} octets sur {}", fichier.size))));
        }
        etape!("recu");

        let (taille, definitif, annule) = (fichier.size, reception.join(&fichier.name), annule.clone());
        a_part(move || {
            sortie.sync_all()?;
            drop(sortie);
            verifier(&partiel, &empreinte, taille, &annule, dire)?;
            fs::rename(&partiel, &definitif)?;
            etape!("verifie");
            Ok(definitif)
        })
        .await
    }

    /// Remplit le dossier d'une version avec le fichier reçu et vérifié. Rend le chemin du programme à lancer, relatif au dossier.
    pub fn remplir(&self, format: Format, recu: &Path, dossier: &str, noms: &[&str], annule: &watch::Receiver<bool>) -> Result<String, Echec> {
        let cible = self.chemin(dossier);
        match format {
            Format::AppImage => {
                let programme = format!("{}.AppImage", noms.first().copied().unwrap_or("application"));
                fs::rename(recu, cible.join(&programme))?;
                #[cfg(unix)]
                fs::set_permissions(cible.join(&programme), std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
                return Ok(programme);
            }
            Format::Zip => archive::extraire(recu, &cible, &archive::BORNES, |_| !*annule.borrow())?,
            Format::Nsis => installateur(recu, &cible)?,
            Format::Msi => {
                extraire_msi(recu, &cible)?;
                return programme_en_profondeur(&cible, noms);
            }
            #[cfg(target_os = "macos")]
            Format::Dmg | Format::AppTar | Format::ZipMac => return mac::poser(format, recu, &cible, noms, annule),
            #[cfg(not(target_os = "macos"))]
            Format::Dmg | Format::AppTar | Format::ZipMac => return Err(io::Error::from(io::ErrorKind::Unsupported).into()),
        }
        programme_principal(&cible, noms)
    }
}

/// Exécute hors du fil des demandes ce qui lit, écrit ou attend un programme.
pub async fn a_part<T: Send + 'static>(travail: impl FnOnce() -> Result<T, Echec> + Send + 'static) -> Result<T, Echec> {
    tauri::async_runtime::spawn_blocking(travail).await.unwrap_or_else(|e| Err(Echec::avec("Le launcher a rencontré une erreur. Réessaie.", e)))
}

fn coupe(detail: Option<String>) -> Echec {
    Echec::avec("Le téléchargement a été coupé. Vérifie ta connexion à Internet, puis réessaie.", detail.unwrap_or_default())
}

/// Attend que l'annulation soit demandée (ou que plus personne ne puisse la demander).
pub async fn demande(annule: &mut watch::Receiver<bool>) {
    let _ = annule.wait_for(|a| *a).await;
}

/// La progression : dix fois par seconde au plus.
#[derive(Default)]
struct Cadence(Option<Instant>);

impl Cadence {
    fn passe(&mut self, maintenant: Instant) -> bool {
        let passe = self.0.is_none_or(|avant| maintenant.duration_since(avant) >= Duration::from_millis(100));
        if passe {
            self.0 = Some(maintenant);
        }
        passe
    }
}

/// Relit le fichier écrit sur le disque : c'est lui qui sera lancé, pas ce qui est passé par le réseau.
fn verifier(chemin: &Path, empreinte: &[u8; 32], taille: u64, annule: &watch::Receiver<bool>, dire: impl Fn(Progress)) -> Result<(), Echec> {
    let mut entree = File::open(chemin)?;
    let mut calcul = ring::digest::Context::new(&ring::digest::SHA256);
    let mut tampon = vec![0; 1 << 20];
    let mut cadence = Cadence::default();
    let mut lus = 0;
    loop {
        if cadence.passe(Instant::now()) {
            dire(Progress { phase: Phase::Verify, done: lus, total: Some(taille) });
        }
        let n = entree.read(&mut tampon)?;
        if n == 0 {
            break;
        }
        if *annule.borrow() {
            return Err(Echec::Annule);
        }
        calcul.update(&tampon[..n]);
        lus += n as u64;
    }
    if lus != taille || calcul.finish().as_ref() != empreinte {
        return Err(Echec::dire(
            "Le fichier reçu n’est pas celui qui a été publié : il a été jeté, rien n’a changé. Réessaie, et si ça continue, préviens l’auteur.",
        ));
    }
    Ok(())
}

/// Installateur NSIS, en silence et dans notre dossier.
fn installateur(recu: &Path, cible: &Path) -> Result<(), Echec> {
    // « -setup.exe » est aussi le nom que donne Inno Setup, qui ignorerait /S et ouvrirait ses fenêtres.
    if !est_nsis(recu)? {
        return Err(Echec::dire("Cet installateur n’est pas d’un type que le launcher sait utiliser. Installe-le à la main depuis la page des versions."));
    }
    let refus =
        |detail: String| Echec::avec("L’installateur n’a pas réussi. Réessaie, ou installe l’application à la main depuis la page des versions.", detail);
    match nsis(recu, "/S /D=", cible) {
        Ok(fin) if fin.success() => Ok(()),
        Ok(fin) => Err(refus(fin.to_string())),
        Err(e) if e.raw_os_error() == Some(740) => {
            Err(Echec::avec("Cet installateur demande les droits d’administrateur, que le launcher n’utilise pas. Installe-le à la main.", e))
        }
        Err(e) => Err(refus(e.to_string())),
    }
}

/// « /a » : Windows range les fichiers du paquet dans notre dossier, sans rien installer (ni registre, ni raccourci, ni droits d'administrateur).
/// L'application y tourne comme une version portable, et la version d'avant reste à côté.
fn extraire_msi(recu: &Path, cible: &Path) -> Result<(), Echec> {
    let refus =
        |detail: String| Echec::avec("Windows n’a pas pu ouvrir ce paquet. Réessaie, ou installe l’application à la main depuis la page des versions.", detail);
    match msiexec(recu, cible) {
        Ok(fin) if fin.success() => {
            // Une copie allégée du paquet, laissée à la racine : elle ne sert qu'à une installation en réseau.
            if let Some(nom) = recu.file_name() {
                let _ = fs::remove_file(cible.join(nom));
            }
            Ok(())
        }
        Ok(fin) => Err(refus(fin.to_string())),
        Err(e) => Err(refus(e.to_string())),
    }
}

/// msiexec lit ses guillemets à sa façon : autour de la valeur, pas de « TARGETDIR=… » en entier.
#[cfg(windows)]
fn msiexec(recu: &Path, cible: &Path) -> io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;
    let mut ligne = std::ffi::OsString::from("/a \"");
    ligne.push(recu);
    ligne.push("\" /qn TARGETDIR=\"");
    ligne.push(cible);
    ligne.push("\"");
    std::process::Command::new("msiexec").raw_arg(ligne).status()
}

#[cfg(not(windows))]
fn msiexec(_: &Path, _: &Path) -> io::Result<std::process::ExitStatus> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Un paquet range le programme sous « LocalAppData/Nom » ou « Program Files/Éditeur/Nom », souvent à côté d'outils : on regarde partout.
fn programme_en_profondeur(dossier: &Path, noms: &[&str]) -> Result<String, Echec> {
    let (mut fichiers, mut a_voir) = (Vec::new(), vec![(String::new(), 0)]);
    while let Some((prefixe, profondeur)) = a_voir.pop() {
        for (nom, est_dossier) in contenu(&dossier.join(&prefixe)) {
            if !est_dossier {
                fichiers.push(prefixe.clone() + &nom);
            } else if profondeur < 8 {
                a_voir.push((format!("{prefixe}{nom}/"), profondeur + 1));
            }
        }
    }
    fichiers.sort_by_key(|chemin| (chemin.matches('/').count(), chemin.clone()));
    choisir_programme(&fichiers, ".exe", noms)
}

/// L'en-tête que NSIS place après son programme, sur une limite de 512 octets.
fn est_nsis(recu: &Path) -> io::Result<bool> {
    let mut debut = Vec::new();
    File::open(recu)?.take(4 << 20).read_to_end(&mut debut)?;
    Ok(debut.chunks(512).any(|bloc| bloc.get(4..20) == Some(b"\xEF\xBE\xAD\xDENullsoftInst")))
}

/// NSIS lit `/D=` (et `_?=`) lui-même : en dernier, et sans guillemets, même si le chemin a des espaces.
#[cfg(windows)]
fn nsis(programme: &Path, arguments: &str, dossier: &Path) -> io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;
    let mut ligne = std::ffi::OsString::from(arguments);
    ligne.push(dossier);
    std::process::Command::new(programme).raw_arg(ligne).status()
}

#[cfg(not(windows))]
fn nsis(_: &Path, _: &str, _: &Path) -> io::Result<std::process::ExitStatus> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Avant d'effacer le dossier : laisse le désinstallateur NSIS, s'il y en a un, retirer ses raccourcis et son entrée dans Windows.
pub fn desinstallateur(dossier: &Path) {
    let programme = dossier.join("uninstall.exe");
    if cfg!(windows) && programme.is_file() {
        let _ = nsis(&programme, "/S _?=", dossier); // « _?= » : il travaille sur place, et on peut l'attendre
    }
}

pub fn taille(dossier: &Path) -> u64 {
    let entrees = fs::read_dir(dossier).into_iter().flatten().flatten();
    entrees.map(|e| e.metadata().map_or(0, |m| if m.is_dir() { taille(&e.path()) } else { m.len() })).sum()
}

fn contenu(dossier: &Path) -> Vec<(String, bool)> {
    let entrees = fs::read_dir(dossier).into_iter().flatten().flatten();
    entrees.filter_map(|e| Some((e.file_name().into_string().ok()?, e.file_type().ok()?.is_dir()))).collect()
}

/// Une archive a son programme à la racine, ou dans son unique dossier.
fn programme_principal(dossier: &Path, noms: &[&str]) -> Result<String, Echec> {
    let (mut prefixe, mut entrees) = (String::new(), contenu(dossier));
    if let [(seul, true)] = &entrees[..] {
        prefixe = format!("{seul}/");
        entrees = contenu(&dossier.join(seul));
    }
    let fichiers: Vec<_> = entrees.into_iter().filter(|(_, est_dossier)| !est_dossier).map(|(nom, _)| format!("{prefixe}{nom}")).collect();
    choisir_programme(&fichiers, ".exe", noms)
}

/// Le `.exe` à lancer (ou, sous macOS, le dossier `.app`) : le premier qui porte le nom de l'application, sinon le seul qui ne soit pas un outil.
fn choisir_programme(fichiers: &[String], suffixe: &str, noms: &[&str]) -> Result<String, Echec> {
    let simple = |nom: &str| nom.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let base = |chemin: &str| Some(chemin.rsplit('/').next()?.to_lowercase().strip_suffix(suffixe)?.to_owned());
    let programmes: Vec<_> = fichiers.iter().filter_map(|chemin| Some((chemin, simple(&base(chemin)?)))).collect();
    let outil = |nom: &str| ["unins", "setup", "install", "vcredist", "crash", "update"].iter().any(|mot| nom.contains(mot));
    let homonyme = programmes.iter().find(|(_, base)| noms.iter().any(|nom| simple(nom) == *base));
    let mut autres = programmes.iter().filter(|(_, base)| !outil(base));
    match (homonyme, autres.next(), autres.next()) {
        (Some((chemin, _)), ..) | (None, Some((chemin, _)), None) => Ok((*chemin).clone()),
        (None, None, _) => Err(Echec::dire("Aucun programme n’a été trouvé dans cette version. Installe-la à la main depuis la page des versions.")),
        _ => Err(Echec::avec(
            "Cette version contient plusieurs programmes, et aucun ne porte le nom de l’application. Installe-la à la main depuis la page des versions.",
            programmes.iter().map(|(chemin, _)| chemin.as_str()).collect::<Vec<_>>().join(", "),
        )),
    }
}

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
pub mod mac;

#[cfg(test)]
mod tests {
    use super::*;

    /// Une image disque ou une archive pour Mac : le dossier `.app` au nom de l'application, sinon le seul.
    #[test]
    fn application_d_un_mac() {
        let choix =
            |dossiers: &[&str]| choisir_programme(&dossiers.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>(), ".app", &["xensecure", "XenSecure"]).ok();
        assert_eq!(choix(&["XenSecure.app"]).as_deref(), Some("XenSecure.app"));
        assert_eq!(choix(&["Autre.app", "documentation"]).as_deref(), Some("Autre.app"));
        assert_eq!(choix(&["Aide.app", "Xen Secure.app", "Autre.app"]).as_deref(), Some("Xen Secure.app"));
        assert_eq!(choix(&["XenSecure-1.4/XenSecure.app"]).as_deref(), Some("XenSecure-1.4/XenSecure.app"));
        assert_eq!(choix(&["Uninstall XenSecure.app", "Xen.app"]).as_deref(), Some("Xen.app"));
        assert_eq!(choix(&["A.app", "B.app"]), None);
        assert_eq!(choix(&["XenSecure.exe", "XenSecure"]), None);
    }

    /// Ce que laisse un paquet .msi fait par jpackage (FastStage) : le programme est deux dossiers plus bas, à côté de ses outils.
    #[test]
    fn programme_d_un_paquet_windows() {
        let dossier = tempfile::tempdir().unwrap();
        let poser = |chemin: &str| {
            let chemin = dossier.path().join(chemin);
            fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            fs::write(chemin, b"MZ").unwrap();
        };
        assert!(programme_en_profondeur(dossier.path(), &["FastStage"]).is_err());
        poser("LocalAppData/FastStage-Appli/FastStage.exe");
        poser("LocalAppData/FastStage-Appli/app/faststage.jar");
        poser("LocalAppData/FastStage-Appli/runtime/bin/java.exe");
        poser("LocalAppData/FastStage-Appli/runtime/bin/keytool.exe");
        assert_eq!(programme_en_profondeur(dossier.path(), &["faststage", "FastStage"]).unwrap(), "LocalAppData/FastStage-Appli/FastStage.exe");
        poser("Common Files/service.exe"); // moins profond, mais ce n'est pas lui
        assert_eq!(programme_en_profondeur(dossier.path(), &["FastStage"]).unwrap(), "LocalAppData/FastStage-Appli/FastStage.exe");
        assert!(programme_en_profondeur(dossier.path(), &["Autre"]).is_err(), "plusieurs, sans homonyme : on ne devine pas");
    }

    /// Un vrai paquet (essais/paquet.msi, fait avec « wixl -o paquet.msi paquet.wxs ») et le vrai msiexec : la CI Windows le passe.
    #[cfg(windows)]
    #[test]
    fn vrai_paquet_windows() {
        let dossier = tempfile::tempdir().unwrap();
        let (recu, cible) = (dossier.path().join("Fast Stage.msi"), dossier.path().join("v 1.0.0"));
        fs::write(&recu, include_bytes!("../essais/paquet.msi")).unwrap();
        fs::create_dir(&cible).unwrap();
        assert!(extraire_msi(&recu, &cible).is_ok());
        let programme = programme_en_profondeur(&cible, &["faststage"]);
        assert!(programme.is_ok_and(|p| p.ends_with("FastStage-Appli/FastStage.exe")) && !cible.join("Fast Stage.msi").exists());
        fs::write(&recu, b"pas un paquet").unwrap();
        assert!(extraire_msi(&recu, &cible).is_err());
    }

    #[test]
    fn dix_fois_par_seconde_au_plus() {
        let debut = Instant::now();
        let mut cadence = Cadence::default();
        let passes = (0..1000).filter(|ms| cadence.passe(debut + Duration::from_millis(*ms))).count();
        assert_eq!(passes, 10);
    }

    #[test]
    fn programme_d_une_archive() {
        let essayer = |fichiers: &[&str], noms: &[&str]| {
            let dossier = tempfile::tempdir().unwrap();
            for fichier in fichiers {
                let chemin = dossier.path().join(fichier);
                fs::create_dir_all(chemin.parent().unwrap()).unwrap();
                fs::write(chemin, "").unwrap();
            }
            programme_principal(dossier.path(), noms).ok()
        };
        let noms = &["xensecure", "XenSecure"];
        assert_eq!(essayer(&["XenSecure.exe", "uninstall.exe", "serveur/xensecure-serveur.exe"], noms).as_deref(), Some("XenSecure.exe"));
        assert_eq!(essayer(&["Appli-1.0/Autre.EXE", "Appli-1.0/a.dll", "Appli-1.0/unins000.exe"], noms).as_deref(), Some("Appli-1.0/Autre.EXE"));
        assert_eq!(essayer(&["a.exe", "b.exe"], noms), None);
        assert_eq!(essayer(&["a.exe", "b.exe", "Xen Secure.exe"], noms).as_deref(), Some("Xen Secure.exe"));
        assert_eq!(essayer(&["lisez-moi.txt"], noms), None);
        assert_eq!(essayer(&[], noms), None);
    }

    #[test]
    fn dossier_neuf_meme_avec_un_tag_bizarre() {
        let racine = tempfile::tempdir().unwrap();
        let place = Place::new(racine.path(), "essai");
        let noms: Vec<_> = ["1.0", "1.0", "../../x/é", "...", ""].iter().map(|v| place.nouveau(v).unwrap()).collect();
        assert_eq!(noms, ["v1.0", "v1.0-2", "v..-..-x--", "v", "v-2"]);
        assert!(noms.iter().all(|n| nom_sur(n) && racine.path().join("essai").join(n).is_dir()));
    }

    fn posee(version: &str) -> Posee {
        Posee { version: version.into(), at: String::new(), bytes: 1, dossier: format!("v{version}"), programme: "app".into(), images: Vec::new() }
    }

    #[test]
    fn menage_sans_toucher_au_reste() {
        let racine = tempfile::tempdir().unwrap();
        let place = Place::new(racine.path(), "essai");
        let creer = |chemin: &str| {
            let chemin = racine.path().join("essai").join(chemin);
            fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            fs::write(chemin, "x").unwrap();
        };
        for chemin in ["v1/app", "v2/app", "v3/app", "reception/x.part", "installation.tmp", "projet/.env"] {
            creer(chemin);
        }
        let fiche = Fiche { actuelle: posee("2"), precedente: Some(posee("1")), refusee: None, chantier: None };
        place.enregistrer(&fiche).unwrap();
        place.menage(place.fiche().as_ref());
        let reste = || {
            let mut noms: Vec<_> = fs::read_dir(racine.path().join("essai")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            noms.sort();
            noms
        };
        assert_eq!(reste(), ["installation.json", "projet", "v1", "v2"]);
        assert_eq!(place.fiche(), Some(fiche));

        // L'actuelle a disparu : la précédente reprend sa place.
        fs::remove_dir_all(racine.path().join("essai/v2")).unwrap();
        assert_eq!(place.fiche().unwrap().actuelle.version, "1");
        // Tout désinstaller garde les données du projet.
        place.oublier().unwrap();
        place.menage(None);
        assert_eq!(reste(), ["projet"]);
        fs::remove_file(racine.path().join("essai/projet/.env")).unwrap();
        place.menage(None);
        assert!(!racine.path().join("essai").exists());
    }

    #[test]
    fn fiche_modifiee_pour_sortir_du_dossier() {
        let racine = tempfile::tempdir().unwrap();
        fs::write(racine.path().join("programme"), "x").unwrap();
        let place = Place::new(racine.path(), "essai");
        for (dossier, programme) in [("..", "programme"), ("v1", "../../programme"), ("v1", "/bin/sh"), ("", "../programme")] {
            place
                .enregistrer(&Fiche {
                    actuelle: Posee { dossier: dossier.into(), programme: programme.into(), ..posee("1") },
                    precedente: None,
                    refusee: None,
                    chantier: None,
                })
                .unwrap();
            assert_eq!(place.fiche(), None, "{dossier} {programme}");
        }
    }

    #[test]
    fn seul_nsis_est_lance() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("a-setup.exe");
        let mut contenu = vec![0; 1024];
        contenu.extend(b"\0\0\0\0\xEF\xBE\xAD\xDENullsoftInst");
        fs::write(&chemin, &contenu).unwrap();
        assert!(est_nsis(&chemin).unwrap());
        fs::write(&chemin, [b"MZ Inno Setup NullsoftInst".as_slice(), &[0; 600]].concat()).unwrap();
        assert!(!est_nsis(&chemin).unwrap());
        assert!(matches!(installateur(&chemin, dossier.path()), Err(Echec::Probleme(_))));
    }

    /// Avec un vrai installateur : `INSTALLATEUR=…-setup.exe cargo test -- --ignored vrai_installateur`.
    #[cfg(windows)]
    #[test]
    #[ignore = "demande un installateur NSIS"]
    fn vrai_installateur() {
        let racine = tempfile::tempdir().unwrap();
        let place = Place::new(&racine.path().join("un dossier"), "essai");
        let dossier = place.nouveau("1.0").unwrap();
        let recu = PathBuf::from(std::env::var("INSTALLATEUR").unwrap());
        let (_garde, annule) = watch::channel(false);
        let programme = place.remplir(Format::Nsis, &recu, &dossier, &["XenSecure"], &annule).unwrap();
        println!("{programme} : {} octets", taille(&place.chemin(&dossier)));
        assert!(place.chemin(&dossier).join(&programme).is_file());
        desinstallateur(&place.chemin(&dossier));
        assert!(!place.chemin(&dossier).join(&programme).exists());
    }
}
