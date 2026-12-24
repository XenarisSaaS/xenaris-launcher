//! Lancer un programme, savoir s'il tourne encore (même après un redémarrage du launcher), l'arrêter avec tout ce qu'il a lancé.

use crate::systeme::hors_appimage;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io;
use std::path::Path;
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
}

impl Processus {
    pub fn de(pid: u32) -> Option<Self> {
        marque(pid).map(|marque| Self { pid, marque })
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

/// `/proc/<pid>/stat` : état, parent et heure de départ. Le nom, entre parenthèses, peut contenir n'importe quoi : on lit après lui.
#[cfg(not(windows))]
fn stat(pid: u32) -> Option<(u32, String)> {
    let ligne = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let champs: Vec<_> = ligne[ligne.rfind(')')? + 1..].split_whitespace().collect();
    // Z : il a fini, son parent ne l'a pas encore constaté.
    (!matches!(*champs.first()?, "Z" | "X")).then_some((champs.get(1)?.parse().ok()?, (*champs.get(19)?).to_owned()))
}

#[cfg(not(windows))]
fn marque(pid: u32) -> Option<String> {
    stat(pid).map(|(_, depart)| depart)
}

/// Lui, ses enfants, leurs enfants…
#[cfg(not(windows))]
fn arbre(racine: &Processus) -> Vec<Processus> {
    let numeros = fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
    let tous: Vec<_> = numeros.filter_map(|pid| stat(pid).map(|(parent, marque)| (parent, Processus { pid, marque }))).collect();
    let mut arbre = vec![racine.clone()];
    let mut i = 0;
    while let Some(parent) = arbre.get(i).map(|p| p.pid) {
        arbre.extend(tous.iter().filter(|(p, _)| *p == parent).map(|(_, enfant)| enfant.clone()));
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
    let mut commande = Command::new(programme);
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
