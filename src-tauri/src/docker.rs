//! Les applications Docker : `docker compose`, toujours avec des arguments séparés, jamais par un shell.

use crate::contrat::Problem;
use crate::installation::Echec;
use crate::processus::Processus;
use crate::systeme::{hors_appimage, sans_console};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Une question à Docker ; il répond tout de suite, ou il est bloqué.
const QUESTION: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
pub enum Compose {
    /// Prend les images les plus récentes et démarre.
    Installer,
    /// Pareil, sans démarrer : une application arrêtée se met à jour sans se rallumer.
    Preparer,
    /// Démarre ce qui est là, sans rien chercher : ouvrir doit marcher hors ligne, et ne pas changer de version.
    Ouvrir,
}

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

    /// Crée, remplace ou démarre les conteneurs. S'il manque une image, ceux qui existent ne sont pas touchés.
    pub fn composer(&self, comment: Compose, id: &str, projet: &Path, compose: &Path, annule: &watch::Receiver<bool>) -> Result<(), Echec> {
        let (compose, dossier) = (compose.to_string_lossy(), projet.to_string_lossy());
        let mut arguments = vec!["compose", "-p", id, "-f", &compose, "--project-directory", &dossier];
        arguments.extend(match comment {
            Compose::Installer => &["up", "-d", "--pull", "always"][..],
            Compose::Preparer => &["create", "--pull", "always"],
            Compose::Ouvrir => &["up", "-d"],
        });
        self.lancer(Some(projet), &arguments, None, Some(annule))?;
        Ok(())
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
            Fin::Muet => Self::dire("Docker ne répond pas. Redémarre-le, puis réessaie."),
            Fin::Impossible(erreur) => Self::avec("Docker n’a pas pu être lancé. Vérifie son installation, puis réessaie.", erreur),
            Fin::Rate(sortie) => {
                let message = if sortie.contains("port is already allocated") || sortie.contains("address already in use") {
                    "Un autre programme occupe déjà l’adresse de cette application. Ferme-le, puis réessaie."
                } else {
                    "Docker n’a pas réussi. Le détail dit pourquoi."
                };
                // La fin suffit, et c'est là que se trouve l'erreur.
                let debut = sortie.char_indices().rev().nth(2000).map_or(0, |(i, _)| i);
                Self::Probleme(Problem::avec(message, &sortie[debut..]))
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
        assert!(message(pris.composer(Compose::Installer, "x", dossier.path(), Path::new("c"), &annule)).contains("occupe"));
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
            let fil = s.spawn(|| docker.composer(Compose::Installer, "essai", &projet, &projet.join("compose.yaml"), &annule));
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
}
