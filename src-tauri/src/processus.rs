//! Lancer un programme, savoir s'il tourne encore (même après un redémarrage du launcher), l'arrêter avec tout ce qu'il a lancé.

use crate::systeme::hors_appimage;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_millis(100);

/// Un numéro de processus est réutilisé par le système : la marque (heure de départ, ou nom du programme sous Windows) dit si c'est
/// toujours le même.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Processus {
    pid: u32,
    marque: String,
    /// macOS : le dossier `.app` ouvert par `open`, que l'on suit à sa place. Ses programmes sont lancés par le système, pas par
    /// nous : pour les arrêter, on les retrouve par leur chemin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paquet: Option<PathBuf>,
}

impl Processus {
    pub fn de(pid: u32) -> Option<Self> {
        marque(pid).map(|marque| Self { pid, marque, paquet: None })
    }

    /// Le processus que `lancer` a rendu pour ce programme.
    pub fn ouvert(self, programme: &Path) -> Self {
        Self { paquet: paquet(programme).filter(|_| cfg!(target_os = "macos")).map(Path::to_owned), ..self }
    }

    pub fn vivant(&self) -> bool {
        marque(self.pid).as_ref() == Some(&self.marque)
    }

    /// Demande poliment, attend, puis force ce qui reste.
    pub fn arreter(&self, patience: Duration) {
        if !self.vivant() {
            return;
        }
        let mut arbre = arbre(self);
        demander(self, &arbre);
        let debut = Instant::now();
        while arbre.iter().any(Self::vivant) && debut.elapsed() < patience {
            sleep(PAUSE);
        }
        // Ce qu'ils ont lancé entre-temps part avec eux.
        arbre = arbre.iter().filter(|p| p.vivant()).flat_map(self::arbre).collect();
        forcer(&arbre);
        let debut = Instant::now();
        while arbre.iter().any(Self::vivant) && debut.elapsed() < Duration::from_secs(5) {
            sleep(PAUSE);
        }
    }
}

/// Le dossier `.app` d'un programme rangé comme le veut macOS : `Nom.app/Contents/MacOS/programme`.
pub fn paquet(programme: &Path) -> Option<&Path> {
    let paquet = programme.ancestors().nth(3)?;
    (programme.parent()?.ends_with("Contents/MacOS") && paquet.extension().is_some_and(|e| e == "app")).then_some(paquet)
}

/// `/proc/<pid>/stat` : état, parent et heure de départ. Le nom, entre parenthèses, peut contenir n'importe quoi : on lit après lui.
#[cfg(not(any(windows, target_os = "macos")))]
fn stat(pid: u32) -> Option<(u32, String)> {
    let ligne = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let champs: Vec<_> = ligne[ligne.rfind(')')? + 1..].split_whitespace().collect();
    // Z : il a fini, son parent ne l'a pas encore constaté.
    (!matches!(*champs.first()?, "Z" | "X")).then_some((champs.get(1)?.parse().ok()?, (*champs.get(19)?).to_owned()))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn marque(pid: u32) -> Option<String> {
    stat(pid).map(|(_, depart)| depart)
}

/// Lui, ses enfants, leurs enfants…
#[cfg(not(any(windows, target_os = "macos")))]
fn arbre(racine: &Processus) -> Vec<Processus> {
    let numeros = fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
    let tous: Vec<_> = numeros.filter_map(|pid| stat(pid).map(|(parent, marque)| (parent, Processus { pid, marque, paquet: None }))).collect();
    let mut arbre = vec![racine.clone()];
    let mut i = 0;
    while let Some(parent) = arbre.get(i).map(|p| p.pid) {
        arbre.extend(tous.iter().filter(|(p, _)| *p == parent).map(|(_, enfant)| enfant.clone()));
        i += 1;
    }
    arbre
}

/// macOS n'a pas de `/proc` : `ps` dit la même chose. Sans traduction ni fuseau horaire, pour que l'heure de départ s'écrive toujours
/// pareil, même après un voyage. « -ww » : sans terminal, `ps` couperait chaque ligne à 79 caractères, donc le chemin du programme.
#[cfg(target_os = "macos")]
fn ps(lesquels: &[&str]) -> String {
    let sortie = Command::new("/bin/ps").args(lesquels).args(["-ww", "-o", "pid=,ppid=,stat=,lstart=,comm="]).env("LC_ALL", "C").env("TZ", "UTC").output();
    sortie.map(|sortie| String::from_utf8_lossy(&sortie.stdout).into_owned()).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn marque(pid: u32) -> Option<String> {
    ps(&["-p", &pid.to_string()]).lines().find_map(ligne_de_ps).map(|ligne| ligne.marque)
}

#[cfg(target_os = "macos")]
fn arbre(racine: &Processus) -> Vec<Processus> {
    // Le chemin que montre `ps` est le vrai : sans les liens de `/var` ou `/tmp`.
    let dossiers: Vec<_> = racine.paquet.iter().flat_map(|paquet| [paquet.canonicalize().ok(), Some(paquet.clone())]).flatten().collect();
    descendance(racine, &ps(&["-ax"]).lines().filter_map(ligne_de_ps).collect::<Vec<_>>(), &dossiers)
}

/// Un processus vu par `ps`.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq)]
struct Ligne {
    pid: u32,
    parent: u32,
    /// L'heure de départ, à la seconde.
    marque: String,
    /// Le chemin entier du programme.
    programme: String,
}

/// « 412 1 S Thu Dec 24 22:37:00 2026 /Applications/Mon App.app/Contents/MacOS/Mon App » : numéro, parent, état, heure de départ en
/// cinq mots, puis le programme, qui peut contenir des espaces. Un processus fini que son parent n'a pas encore constaté (Z) ne compte pas.
#[cfg(any(target_os = "macos", test))]
fn ligne_de_ps(ligne: &str) -> Option<Ligne> {
    let mut reste = ligne.trim();
    let mut champs = Vec::new();
    for _ in 0..8 {
        let (champ, suite) = reste.split_once(char::is_whitespace)?;
        champs.push(champ);
        reste = suite.trim_start();
    }
    let vivant = !champs[2].starts_with('Z') && !reste.is_empty();
    vivant.then_some(Ligne { pid: champs[0].parse().ok()?, parent: champs[1].parse().ok()?, marque: champs[3..].join(" "), programme: reste.to_owned() })
}

/// La racine et ses descendants ; et, pour une application ouverte par `open`, tout ce qui tourne depuis son dossier `.app`, avec ses
/// descendants.
#[cfg(any(target_os = "macos", test))]
fn descendance(racine: &Processus, tous: &[Ligne], dossiers: &[PathBuf]) -> Vec<Processus> {
    let processus = |ligne: &Ligne| Processus { pid: ligne.pid, marque: ligne.marque.clone(), paquet: None };
    let du_paquet = |ligne: &&Ligne| ligne.pid != racine.pid && dossiers.iter().any(|dossier| Path::new(&ligne.programme).starts_with(dossier));
    let mut arbre = vec![racine.clone()];
    arbre.extend(tous.iter().filter(du_paquet).map(processus));
    let mut i = 0;
    while let Some(parent) = arbre.get(i).map(|p| p.pid) {
        let enfants: Vec<_> = tous.iter().filter(|ligne| ligne.parent == parent && arbre.iter().all(|p| p.pid != ligne.pid)).map(processus).collect();
        arbre.extend(enfants);
        i += 1;
    }
    arbre
}

#[cfg(not(windows))]
fn signal(arbre: &[Processus], signal: i32) {
    for processus in arbre.iter().filter(|p| p.vivant()) {
        if let Ok(pid) = i32::try_from(processus.pid) {
            // SAFETY : kill ne touche pas à notre mémoire ; le numéro vient d'être vérifié.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage -- voir la ligne au-dessus
            unsafe { libc::kill(pid, signal) };
        }
    }
}

#[cfg(not(windows))]
fn demander(_: &Processus, arbre: &[Processus]) {
    signal(arbre, libc::SIGTERM);
}

#[cfg(not(windows))]
fn forcer(arbre: &[Processus]) {
    signal(arbre, libc::SIGKILL);
}

/// `"XenSecure.exe","1234",…`, ou une phrase traduite quand il n'y a rien.
#[cfg(windows)]
fn marque(pid: u32) -> Option<String> {
    let mut commande = Command::new("tasklist");
    commande.args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]);
    let sortie = crate::systeme::sans_console(&mut commande).output().ok()?;
    String::from_utf8_lossy(&sortie.stdout).trim_start().strip_prefix('"')?.split('"').next().map(str::to_owned)
}

/// taskkill suit l'arbre lui-même (/T) : la racine suffit.
#[cfg(windows)]
fn arbre(racine: &Processus) -> Vec<Processus> {
    vec![racine.clone()]
}

#[cfg(windows)]
fn taskkill(pid: u32, force: bool) {
    let mut commande = Command::new("taskkill");
    commande.args(["/PID", &pid.to_string(), "/T"]).args(force.then_some("/F"));
    let _ = crate::systeme::sans_console(&mut commande).output();
}

#[cfg(windows)]
fn demander(racine: &Processus, _: &[Processus]) {
    taskkill(racine.pid, false);
}

#[cfg(windows)]
fn forcer(arbre: &[Processus]) {
    arbre.iter().for_each(|p| taskkill(p.pid, true));
}

/// Lance un programme installé. Ce qu'il écrit dans son journal d'erreurs aide à dire pourquoi il s'est arrêté.
pub fn lancer(programme: &Path, journal: &Path) -> io::Result<Child> {
    if let Some(dossier) = journal.parent() {
        fs::create_dir_all(dossier)?;
    }
    drop(File::create(journal)?); // repart de zéro
    let erreurs = File::options().append(true).open(journal)?;
    let mut commande = match paquet(programme).filter(|_| cfg!(target_os = "macos")) {
        // macOS ouvre lui-même une application : elle demande ses permissions (micro, dossiers…) en son nom, pas au nom du launcher.
        // « -W » : `open` reste là tant qu'elle est ouverte ; c'est lui qu'on suit. Son environnement ne passe pas : d'où « --env ».
        Some(paquet) => {
            let mut ouvrir = Command::new("/usr/bin/open");
            ouvrir.arg("-W").arg("--stderr").arg(journal).args(["--env", "XENARIS_LAUNCHER=1"]).arg(paquet);
            ouvrir
        }
        None => Command::new(programme),
    };
    commande.current_dir(programme.parent().unwrap_or(Path::new("."))).stdin(Stdio::null()).stdout(Stdio::null()).stderr(erreurs);
    // Son propre groupe : un Ctrl+C dans le terminal du launcher ne le ferme pas.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut commande, 0);
    hors_appimage(&mut commande).env("XENARIS_LAUNCHER", "1"); // l'application peut savoir que ses mises à jour viennent d'ici
    if programme.extension().is_some_and(|e| e == "AppImage") && !fuse() {
        commande.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    let mut essais = 0;
    loop {
        match commande.spawn() {
            // Un autre fil lançait un programme pendant qu'on écrivait celui-ci : il le tient encore ouvert, le temps de démarrer.
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && essais < 20 => {
                essais += 1;
                sleep(PAUSE);
            }
            fin => return fin,
        }
    }
}

/// Une AppImage se monte avec FUSE. Sans lui, elle sait se déplier dans un dossier temporaire : plus lent, mais elle s'ouvre.
fn fuse() -> bool {
    let chemins = std::env::var_os("PATH").unwrap_or_default();
    let outil = |nom: &str| std::env::split_paths(&chemins).any(|dossier| dossier.join(nom).exists());
    Path::new("/dev/fuse").exists() && (outil("fusermount3") || outil("fusermount"))
}

/// La fin du journal, pour le détail d'un problème.
pub fn fin_du_journal(journal: &Path) -> String {
    let contenu = fs::read(journal).unwrap_or_default();
    String::from_utf8_lossy(&contenu[contenu.len().saturating_sub(2000)..]).trim().to_owned()
}

/// Un programme bavard ne remplit pas le disque. Ouvert en ajout, il continue d'écrire au début.
pub fn alleger(journal: &Path) {
    if fs::metadata(journal).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = File::options().write(true).open(journal).and_then(|f| f.set_len(0));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::essais::script;

    #[test]
    fn arrete_tout_l_arbre() {
        let dossier = tempfile::tempdir().unwrap();
        // Le petit-enfant ignore la demande polie.
        let programme = script(dossier.path(), "app", "sh -c 'trap \"\" TERM; echo $$ > petit; while :; do sleep 0.1; done' & echo $! > enfant; wait");
        let mut enfant = lancer(&programme, &dossier.path().join("journal")).unwrap();
        let racine = Processus::de(enfant.id()).unwrap();
        let petit = dossier.path().join("petit");
        crate::essais::attendre(|| fs::read_to_string(&petit).is_ok_and(|p| p.ends_with('\n')));
        let petit = Processus::de(fs::read_to_string(&petit).unwrap().trim().parse().unwrap()).unwrap();
        assert!(racine.vivant() && petit.vivant());

        racine.arreter(Duration::from_millis(500));
        assert!(!racine.vivant() && !petit.vivant());
        enfant.wait().unwrap();
        racine.arreter(Duration::from_secs(60)); // déjà arrêté : ne fait rien, et n'attend pas
    }

    #[test]
    fn numero_reutilise_reconnu() {
        let moi = Processus::de(std::process::id()).unwrap();
        assert!(moi.vivant());
        assert!(!Processus { marque: "1".into(), ..moi }.vivant());
        assert_eq!(Processus::de(u32::MAX), None);
    }

    #[test]
    fn journal_borne() {
        let dossier = tempfile::tempdir().unwrap();
        let journal = dossier.path().join("journal");
        let programme = script(dossier.path(), "app", "echo début >&2; head -c 2000000 /dev/zero | tr '\\0' x >&2; echo fin >&2");
        assert!(lancer(&programme, &journal).unwrap().wait().unwrap().success());
        assert!(fin_du_journal(&journal).ends_with("xfin"));
        alleger(&journal);
        assert_eq!(fs::metadata(&journal).unwrap().len(), 0);
    }
}

/// Ce qui ne demande pas de Mac : lire `ps`, et retrouver les programmes d'un dossier `.app`.
#[cfg(test)]
mod tests_mac {
    use super::*;

    const PS: &str = "    1     0 Ss   Mon Dec 21 08:00:01 2026 /sbin/launchd
  400     1 S    Thu Dec 24 22:36:59 2026 /usr/bin/open
  412     1 S    Thu Dec 24 22:37:00 2026 /Users/moi/apps/essai/v1/Mon App.app/Contents/MacOS/Mon App
  413   412 S    Thu Dec 24 22:37:01 2026 /Users/moi/apps/essai/v1/Mon App.app/Contents/Frameworks/Aide.app/Contents/MacOS/Aide
  414   413 S    Thu Dec 24 22:37:02 2026 /bin/sleep
  415   412 Z    Thu Dec 24 22:37:02 2026 (Mon App)
  500     1 S    Fri Dec  4 09:00:00 2026 /Users/moi/apps/essai/v1/Mon App.app.autre/Contents/MacOS/Autre
  501     1 S    Fri Dec  4 09:00:00 2026 /Applications/Mon App.app/Contents/MacOS/Mon App
pas une ligne
";

    #[test]
    fn lit_ps() {
        let lignes: Vec<_> = PS.lines().filter_map(ligne_de_ps).collect();
        assert_eq!(lignes.iter().map(|l| l.pid).collect::<Vec<_>>(), [1, 400, 412, 413, 414, 500, 501], "ni le processus fini, ni la ligne abîmée");
        let app = Ligne {
            pid: 412,
            parent: 1,
            marque: "Thu Dec 24 22:37:00 2026".into(),
            programme: "/Users/moi/apps/essai/v1/Mon App.app/Contents/MacOS/Mon App".into(),
        };
        assert_eq!(lignes[2], app);
        assert_eq!(lignes[5].marque, "Fri Dec 4 09:00:00 2026", "un jour à un chiffre s'écrit avec deux espaces");
    }

    #[test]
    fn retrouve_l_application_ouverte_par_open() {
        let tous: Vec<_> = PS.lines().filter_map(ligne_de_ps).collect();
        let numeros = |racine: &Processus, dossiers: &[PathBuf]| descendance(racine, &tous, dossiers).iter().map(|p| p.pid).collect::<Vec<_>>();
        let open = Processus { pid: 400, marque: "Thu Dec 24 22:36:59 2026".into(), paquet: None };
        // `open` n'a pas d'enfant : l'application est celle du système. Seul son dossier la désigne, et pas un dossier au nom voisin.
        assert_eq!(numeros(&open, &[]), [400]);
        assert_eq!(numeros(&open, &["/Users/moi/apps/essai/v1/Mon App.app".into()]), [400, 412, 413, 414]);
        assert_eq!(numeros(&Processus { pid: 412, ..open.clone() }, &[]), [412, 413, 414]);
    }

    #[test]
    fn dossier_d_une_application() {
        let paquet = |chemin: &str| paquet(Path::new(chemin)).map(|p| p.to_str().unwrap().to_owned());
        assert_eq!(paquet("/a/v1/Mon App.app/Contents/MacOS/Mon App").as_deref(), Some("/a/v1/Mon App.app"));
        assert_eq!(paquet("Mon App.app/Contents/MacOS/Mon App").as_deref(), Some("Mon App.app"));
        for autre in ["/a/v1/App.AppImage", "/a/v1/App.app/Contents/Resources/outil", "/a/v1/App/Contents/MacOS/App", "App.app", ""] {
            assert_eq!(paquet(autre), None, "{autre}");
        }
        // Ailleurs que sous macOS, un tel chemin reste un programme ordinaire.
        let ouvert = Processus { pid: 1, marque: String::new(), paquet: None }.ouvert(Path::new("/a/Mon App.app/Contents/MacOS/Mon App"));
        assert_eq!(ouvert.paquet.is_some(), cfg!(target_os = "macos"));
    }
}

/// Avec de vrais programmes : la CI macOS le passe.
#[cfg(all(test, target_os = "macos"))]
mod tests_sur_mac {
    use super::*;

    #[test]
    fn arrete_tout_l_arbre() {
        let mut enfant = Command::new("/bin/sh").args(["-c", "/bin/sleep 60 & wait"]).spawn().unwrap();
        let racine = Processus::de(enfant.id()).unwrap();
        let debut = Instant::now();
        while arbre(&racine).len() < 2 && debut.elapsed() < Duration::from_secs(20) {
            sleep(PAUSE);
        }
        let tous = arbre(&racine);
        assert!(tous.len() == 2 && tous.iter().all(Processus::vivant), "{tous:?}");
        racine.arreter(Duration::from_millis(500));
        assert!(tous.iter().all(|p| !p.vivant()), "{tous:?}");
        enfant.wait().unwrap();
        racine.arreter(Duration::from_secs(60)); // déjà arrêté : ne fait rien, et n'attend pas
    }

    #[test]
    fn numero_reutilise_reconnu() {
        let moi = Processus::de(std::process::id()).unwrap();
        assert!(moi.vivant());
        assert!(!Processus { marque: "1".into(), ..moi }.vivant());
        assert_eq!(Processus::de(u32::MAX), None);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn arrete_un_programme() {
        let mut enfant = Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let processus = Processus::de(enfant.id()).unwrap();
        assert!(processus.vivant() && processus.marque.eq_ignore_ascii_case("ping.exe"), "{processus:?}");
        processus.arreter(Duration::from_millis(500));
        assert!(!processus.vivant());
        enfant.wait().unwrap();
        assert_eq!(Processus::de(u32::MAX), None);
    }
}
