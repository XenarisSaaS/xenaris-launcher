//! Les applications Docker : `docker compose`, toujours avec des arguments séparés, jamais par un shell.

use crate::contrat::Problem;
use crate::installation::{Echec, Image};
use crate::processus::Processus;
use crate::systeme::{hors_appimage, sans_console};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Une question à Docker ; il répond tout de suite, ou il est bloqué.
const QUESTION: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub struct Docker {
    pub programme: PathBuf,
}

impl Docker {
    /// Installé, démarré, avec Compose, et permis à cet utilisateur ? Sinon, quoi faire.
    pub fn pret(&self) -> Result<(), Echec> {
        let version = self.lancer(None, &["version", "--format", "{{.Server.Version}}"], Some(QUESTION), None);
        match version {
            Err(Fin::Impossible(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Err(Echec::dire("Docker n’est pas installé sur cet ordinateur. Installe-le depuis docker.com, puis réessaie."));
            }
            Err(Fin::Rate(sortie)) if sortie.to_lowercase().contains("permission denied") => {
                return Err(Echec::avec("Ton compte n’a pas le droit d’utiliser Docker. Ajoute-le au groupe « docker », puis rouvre ta session.", sortie));
            }
            Err(Fin::Rate(sortie)) => return Err(Echec::avec("Docker est installé, mais éteint. Démarre-le, puis réessaie.", sortie)),
            fin => fin?,
        };
        match self.lancer(None, &["compose", "version"], Some(QUESTION), None) {
            Err(Fin::Rate(sortie)) => Err(Echec::avec("Docker est là, mais il lui manque Docker Compose. Installe-le, puis réessaie.", sortie)),
            fin => fin.map(drop).map_err(Echec::from),
        }
    }

    /// Au moins un conteneur tourne. Docker absent ou éteint : non.
    pub fn tourne(&self, id: &str) -> bool {
        self.lancer(None, &["compose", "-p", id, "ps", "-q", "--status", "running"], Some(QUESTION), None).is_ok_and(|sortie| !sortie.trim().is_empty())
    }

    pub fn arreter(&self, id: &str) -> Result<(), Echec> {
        self.lancer(None, &["compose", "-p", id, "stop"], None, None)?;
        Ok(())
    }

    /// Enlève les conteneurs et leur réseau. Les volumes, donc les données, restent : il faudrait `-v` pour les effacer.
    pub fn retirer(&self, id: &str) -> Result<(), Echec> {
        self.lancer(None, &["compose", "-p", id, "down"], None, None)?;
        Ok(())
    }

    /// Tous les conteneurs du projet, arrêtés compris, avec l'empreinte de l'image de chacun.
    pub fn conteneurs(&self, id: &str) -> Result<Vec<Conteneur>, Echec> {
        let projet = format!("label=com.docker.compose.project={id}");
        let filtres = ["--filter", &projet, "--filter", "label=com.docker.compose.oneoff=False"];
        let numeros = self.lancer(None, &[&["ps", "-aq", "--no-trunc"], &filtres[..]].concat(), Some(QUESTION), None)?;
        // Un avertissement de Docker peut se glisser dans la réponse.
        let numeros: Vec<_> = numeros.split_whitespace().filter(|n| n.len() == 64 && n.bytes().all(|c| c.is_ascii_hexdigit())).collect();
        if numeros.is_empty() {
            return Ok(Vec::new());
        }
        let reponse = self.lancer(None, &[&["container", "inspect", "--format", CONTENEUR], &numeros[..]].concat(), Some(QUESTION), None)?;
        Ok(reponse.lines().filter_map(Conteneur::lire).collect())
    }

    /// Rend à chaque image d'avant le nom que la nouvelle lui a pris. Une image nommée par son empreinte (« @sha256: ») n'a pas bougé.
    pub fn nommer(&self, images: &[Image]) -> Result<(), Echec> {
        for image in images.iter().filter(|i| !i.nom.contains('@')) {
            self.lancer(None, &["tag", &image.empreinte, &image.nom], Some(QUESTION), None)?;
        }
        Ok(())
    }

    /// Efface celles qui ne servent plus à personne : plus de nom, plus de conteneur (Docker refuserait). Sans gravité si l'une reste.
    pub fn oublier(&self, images: &[Image]) {
        for image in images {
            let noms = self.lancer(None, &["image", "inspect", "--format", "{{len .RepoTags}}", &image.empreinte], Some(QUESTION), None);
            if noms.is_ok_and(|n| n.trim() == "0") {
                let _ = self.lancer(None, &["image", "rm", &image.empreinte], None, None);
            }
        }
    }

    fn lancer(&self, dossier: Option<&Path>, arguments: &[&str], limite: Option<Duration>, annule: Option<&watch::Receiver<bool>>) -> Result<String, Fin> {
        let (mut lecture, ecriture) = io::pipe().map_err(Fin::Impossible)?;
        let mut commande = Command::new(&self.programme);
        // Loin de tout compose.yaml de passage : hors d'un projet, Docker lirait celui du dossier courant.
        commande.current_dir(dossier.map_or_else(std::env::temp_dir, Path::to_path_buf));
        commande.args(arguments).stdin(Stdio::null()).stdout(ecriture.try_clone().map_err(Fin::Impossible)?).stderr(ecriture);
        let mut enfant = sans_console(hors_appimage(&mut commande)).spawn().map_err(Fin::Impossible)?;
        drop(commande); // il ne reste que l'enfant pour écrire : la lecture finit avec lui
        let lecteur = std::thread::spawn(move || {
            let mut sortie = Vec::new();
            let _ = lecture.read_to_end(&mut sortie);
            String::from_utf8_lossy(&sortie).into_owned()
        });

        let debut = Instant::now();
        let mut coupe = None;
        let fin = loop {
            if let Some(fin) = enfant.try_wait().map_err(Fin::Impossible)? {
                break fin;
            }
            if coupe.is_none() {
                coupe = match (limite, annule) {
                    (Some(limite), _) if debut.elapsed() > limite => Some(Fin::Muet),
                    (_, Some(annule)) if *annule.borrow() => Some(Fin::Annulee),
                    _ => None,
                };
                // Avec son arbre : « docker compose » est un second programme, lancé par le premier.
                if let Some(processus) = coupe.as_ref().and_then(|_| Processus::de(enfant.id())) {
                    processus.arreter(Duration::from_secs(5));
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let sortie = lecteur.join().unwrap_or_default();
        match coupe {
            Some(coupe) => Err(coupe),
            None if fin.success() => Ok(sortie),
            None => Err(Fin::Rate(sortie)),
        }
    }
}

/// Un projet Compose : son nom, son fichier, et le dossier où vivent ses réglages.
#[derive(Clone)]
pub struct Projet {
    pub docker: Docker,
    pub id: String,
    pub dossier: PathBuf,
    pub compose: PathBuf,
}

impl Projet {
    /// Première fois : prend les images les plus récentes, puis démarre.
    pub fn installer(&self, annule: &watch::Receiver<bool>) -> Result<(), Echec> {
        self.compose(&["up", "-d", "--pull", "always"], None, Some(annule)).map(drop)
    }

    /// Télécharge les images, sans toucher aux conteneurs.
    pub fn telecharger(&self, annule: &watch::Receiver<bool>) -> Result<(), Echec> {
        self.compose(&["pull"], None, Some(annule)).map(drop)
    }

    /// Démarre ou remplace les conteneurs, sans chercher de nouvelles images : ouvrir doit marcher hors ligne, et ne pas changer de version.
    pub fn demarrer(&self, limite: Option<Duration>, annule: Option<&watch::Receiver<bool>>) -> Result<(), Echec> {
        self.compose(&["up", "-d"], limite, annule).map(drop)
    }

    /// Avec les images qui sont là, et aucune autre : une image absente ne doit pas être remplacée par la nouvelle.
    pub fn redemarrer(&self, limite: Duration) -> Result<(), Echec> {
        self.compose(&["up", "-d", "--pull", "never"], Some(limite), None).map(drop)
    }

    /// Lance une commande dans un conteneur à part, avec les mêmes volumes. `commande` : le service, puis ce qu'il exécute.
    pub fn executer(&self, commande: &[String]) -> Result<(), Echec> {
        let suite: Vec<_> = ["run", "--rm", "--no-deps", "-T"].into_iter().chain(commande.iter().map(String::as_str)).collect();
        self.compose(&suite, None, None).map(drop)
    }

    /// Ce que les conteneurs ont écrit en dernier.
    pub fn journal(&self) -> String {
        fin(&self.compose(&["logs", "--no-color", "--tail", "20"], Some(QUESTION), None).unwrap_or_default()).to_owned()
    }

    fn compose(&self, suite: &[&str], limite: Option<Duration>, annule: Option<&watch::Receiver<bool>>) -> Result<String, Echec> {
        let (compose, dossier) = (self.compose.to_string_lossy(), self.dossier.to_string_lossy());
        let debut = ["compose", "-p", &self.id, "-f", &compose, "--project-directory", &dossier];
        Ok(self.docker.lancer(Some(&self.dossier), &[&debut, suite].concat(), limite, annule)?)
    }
}

const CONTENEUR: &str =
    "{{.Image}}|{{.Config.Image}}|{{.State.Status}}|{{if .State.Health}}{{.State.Health.Status}}{{end}}|{{.State.ExitCode}}|{{.RestartCount}}";

#[derive(Debug, PartialEq)]
pub struct Conteneur {
    pub image: Image,
    etat: String,
    /// Vide : l'image ne dit pas comment vérifier sa santé.
    sante: String,
    code: i32,
    relances: u32,
}

impl Conteneur {
    fn lire(ligne: &str) -> Option<Self> {
        let [empreinte, nom, etat, sante, code, relances] = ligne.split('|').collect::<Vec<_>>()[..] else { return None };
        let image = Image { nom: nom.into(), empreinte: empreinte.into() };
        Some(Self { image, etat: etat.into(), sante: sante.into(), code: code.parse().ok()?, relances: relances.parse().ok()? })
    }

    pub fn tourne(&self) -> bool {
        self.etat == "running"
    }

    /// En marche et en bonne santé, ou fini sans erreur (un service qui prépare les autres, puis s'arrête).
    pub fn va_bien(&self) -> bool {
        self.tourne() && matches!(self.sante.as_str(), "" | "healthy") || self.etat == "exited" && self.code == 0
    }

    /// Inutile d'attendre plus longtemps.
    pub fn en_panne(&self) -> bool {
        !self.va_bien() && (matches!(self.etat.as_str(), "exited" | "dead") || self.sante == "unhealthy" || self.relances >= 3)
    }
}

impl std::fmt::Display for Conteneur {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} ({}, code {}, relancé {} fois) {}", self.image.nom, self.etat, self.code, self.relances, self.sante)
    }
}

/// La fin d'une sortie : c'est là que se trouve l'erreur.
fn fin(sortie: &str) -> &str {
    &sortie[sortie.char_indices().rev().nth(2000).map_or(0, |(i, _)| i)..]
}

enum Fin {
    Impossible(io::Error),
    Rate(String),
    Muet,
    Annulee,
}

impl From<Fin> for Echec {
    fn from(fin: Fin) -> Self {
        match fin {
            Fin::Annulee => Self::Annule,
            Fin::Muet => Self::avec("Docker ne répond pas. Redémarre-le, puis réessaie.", "Rien dans le temps prévu."),
            Fin::Impossible(erreur) => Self::avec("Docker n’a pas pu être lancé. Vérifie son installation, puis réessaie.", erreur),
            Fin::Rate(sortie) => {
                let message = if sortie.contains("port is already allocated") || sortie.contains("address already in use") {
                    "Un autre programme occupe déjà l’adresse de cette application. Ferme-le, puis réessaie."
                } else {
                    "Docker n’a pas réussi. Le détail dit pourquoi."
                };
                Self::Probleme(Problem::avec(message, self::fin(&sortie)))
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::essais::script;

    fn message(fin: Result<(), Echec>) -> String {
        match fin {
            Err(Echec::Probleme(p)) => p.message,
            autre => panic!("{autre:?}"),
        }
    }

    #[test]
    fn dit_ce_qui_manque() {
        let dossier = tempfile::tempdir().unwrap();
        let docker = |corps: &str| Docker { programme: script(dossier.path(), &format!("d{}", corps.len()), corps) };
        assert!(message(Docker { programme: dossier.path().join("rien") }.pret()).contains("n’est pas installé"));
        assert!(message(docker("echo 'Cannot connect to the Docker daemon' >&2; exit 1").pret()).contains("éteint"));
        assert!(message(docker("echo 'permission denied while trying to connect' >&2; exit 1").pret()).contains("groupe"));
        assert!(message(docker("[ $1 = version ] || { echo \"unknown command\"; exit 1; }").pret()).contains("Compose"));
        assert_eq!(docker("exit 0").pret(), Ok(()));
        let (_garde, annule) = watch::channel(false);
        let pris = docker("echo 'Bind for 127.0.0.1:3000 failed: port is already allocated' >&2; exit 1");
        let projet = Projet { docker: pris, id: "x".into(), dossier: dossier.path().into(), compose: "c".into() };
        assert!(message(projet.installer(&annule)).contains("occupe"));
    }

    #[test]
    fn arguments_separes_et_annulation() {
        let dossier = tempfile::tempdir().unwrap();
        let projet = dossier.path().join("un projet; touch piege");
        std::fs::create_dir(&projet).unwrap();
        let docker = Docker { programme: script(dossier.path(), "docker", "for a in \"$@\"; do echo \"$a\"; done > recus; sleep 30 & wait") };
        let (couper, annule) = watch::channel(false);
        let recus = projet.join("recus");
        std::thread::scope(|s| {
            let compose = Projet { docker, id: "essai".into(), dossier: projet.clone(), compose: projet.join("compose.yaml") };
            let fil = s.spawn(move || compose.installer(&annule));
            crate::essais::attendre(|| std::fs::read_to_string(&recus).is_ok_and(|r| r.contains("always")));
            let debut = Instant::now();
            couper.send(true).unwrap();
            assert_eq!(fil.join().unwrap(), Err(Echec::Annule));
            assert!(debut.elapsed() < Duration::from_secs(5));
        });
        let projet = projet.display();
        let attendu = format!("compose\n-p\nessai\n-f\n{projet}/compose.yaml\n--project-directory\n{projet}\nup\n-d\n--pull\nalways\n");
        assert_eq!(std::fs::read_to_string(&recus).unwrap(), attendu);
    }

    #[test]
    fn sante_des_conteneurs() {
        let lire = |suite: &str| Conteneur::lire(&format!("sha256:ab|app:latest|{suite}")).unwrap();
        for bon in ["running||0|0", "running|healthy|0|7", "exited||0|0"] {
            assert!(lire(bon).va_bien() && !lire(bon).en_panne(), "{bon}");
        }
        for mauvais in ["exited||1|0", "dead||0|0", "running|unhealthy|0|0", "restarting||1|3"] {
            assert!(!lire(mauvais).va_bien() && lire(mauvais).en_panne(), "{mauvais}");
        }
        for attendre in ["running|starting|0|0", "created||0|0", "restarting||1|1"] {
            assert!(!lire(attendre).va_bien() && !lire(attendre).en_panne(), "{attendre}");
        }
        assert_eq!(Conteneur::lire("WARNING: Error loading config file"), None);
    }
}
