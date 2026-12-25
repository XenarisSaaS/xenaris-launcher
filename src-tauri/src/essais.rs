//! De quoi essayer pour de vrai sans Internet ni application : un serveur HTTP local, des programmes en trois lignes, et des coupures.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Arrête net le programme à l'étape nommée par l'environnement, sans rien ranger. `COUPURE=nom` ou `COUPURE=nom:3` (la troisième fois).
pub fn coupure(nom: &str) {
    static PASSAGES: Mutex<u32> = Mutex::new(0);
    let Ok(voulue) = std::env::var("COUPURE") else { return };
    let (etape, fois) = voulue.split_once(':').unwrap_or((&voulue, "1"));
    if etape == nom {
        let mut passages = PASSAGES.lock().unwrap();
        *passages += 1;
        if passages.to_string() == fois {
            std::process::abort();
        }
    }
}

pub fn attendre(mut condition: impl FnMut() -> bool) {
    let debut = Instant::now();
    while !condition() {
        assert!(debut.elapsed() < Duration::from_secs(20), "attendu en vain");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Un programme exécutable : un script de quelques lignes. Écrit par un autre programme : ouvert ici, un essai voisin qui lance le sien au
/// même instant le tiendrait encore ouvert, et Linux refuserait de l'exécuter (« Text file busy »).
pub fn script(dossier: &Path, nom: &str, corps: &str) -> PathBuf {
    let chemin = dossier.join(nom);
    let ecrire = r#"printf '#!/bin/sh\n%s\n' "$1" >"$0" && chmod 755 "$0""#;
    assert!(std::process::Command::new("/bin/sh").args(["-c", ecrire]).arg(&chemin).arg(corps).status().unwrap().success());
    chemin
}

/// Répond à chaque demande avec la fonction donnée, et garde ce qu'il a reçu : ligne, en-têtes en minuscules, puis le corps s'il y en a un.
pub struct Serveur {
    pub adresse: String,
    pub recues: Arc<Mutex<Vec<String>>>,
}

impl Serveur {
    pub fn new(repondre: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> Self {
        let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
        let adresse = format!("http://{}/", ecoute.local_addr().unwrap());
        let recues = Arc::new(Mutex::new(Vec::new()));
        let (journal, repondre) = (recues.clone(), Arc::new(repondre));
        std::thread::spawn(move || {
            for connexion in ecoute.incoming().flatten() {
                let (journal, repondre) = (journal.clone(), repondre.clone());
                std::thread::spawn(move || {
                    let mut connexion = connexion;
                    let mut lecteur = BufReader::new(connexion.try_clone().unwrap());
                    let lignes = lecteur.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty());
                    let mut demande = lignes.enumerate().map(|(i, l)| if i == 0 { l } else { l.to_lowercase() }).collect::<Vec<_>>().join("\n");
                    let taille = demande.lines().find_map(|l| l.strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
                    if taille > 0 {
                        demande.push('\n');
                        let _ = lecteur.take(taille).read_to_string(&mut demande);
                    }
                    journal.lock().unwrap().push(demande.clone());
                    repondre(&demande, &mut connexion);
                });
            }
        });
        Self { adresse, recues }
    }
}

pub fn reponse(vers: &mut TcpStream, code: &str, en_tetes: &str, corps: &[u8]) {
    let tete = format!("HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n{en_tetes}\r\n", corps.len());
    let _ = vers.write_all(tete.as_bytes()).and_then(|()| vers.write_all(corps));
}

pub fn sha256(contenu: &[u8]) -> String {
    let empreinte = ring::digest::digest(&ring::digest::SHA256, contenu);
    empreinte.as_ref().iter().map(|o| format!("{o:02x}")).collect()
}
