//! GitHub : la dernière version d'un dépôt, et ses fichiers. Le jeton ne part que vers l'API, jamais vers une redirection.

use crate::coffre::Coffre;
use crate::contrat::Problem;
use crate::donnees;
use reqwest::header::{ACCEPT, ETAG, HeaderMap, IF_NONE_MATCH, LOCATION};
use reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const API: &str = "https://api.github.com/";
/// Une réponse de l'API plus grosse que ça n'en est pas une.
const REPONSE_MAX: usize = 8 << 20;
/// Les nouveautés sont affichées, pas archivées.
const NOTES_MAX: usize = 20_000;

/// Une version publiée, avec les noms de champs de l'API : c'est aussi ce qui est gardé sur le disque.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub tag_name: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Fichier>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fichier {
    pub id: u64,
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

impl Version {
    /// « v1.4.0 » → « 1.4.0 ».
    pub fn numero(&self) -> String {
        let sans_v = self.tag_name.strip_prefix('v').filter(|reste| reste.starts_with(|c: char| c.is_ascii_digit()));
        sans_v.unwrap_or(&self.tag_name).to_owned()
    }

    /// Sa page sur GitHub, construite ici : rien ne vient de la réponse, sauf le nom du tag, encodé.
    pub fn page(&self, depot: &str) -> String {
        let mut page = Url::parse(&page_des_versions(depot)).expect("le dépôt a été vérifié");
        page.path_segments_mut().expect("https a un chemin").extend(["tag", &self.tag_name]);
        page.into()
    }
}

pub fn page_des_versions(depot: &str) -> String {
    format!("https://github.com/{depot}/releases")
}

impl Fichier {
    /// L'empreinte annoncée par GitHub (« sha256:… »). Absente ou d'un autre type : le fichier ne sera pas installé.
    pub fn empreinte(&self) -> Option<[u8; 32]> {
        let hexa = self.digest.as_deref()?.strip_prefix("sha256:").filter(|h| h.len() == 64 && h.is_ascii())?;
        let mut octets = [0; 32];
        for (i, octet) in octets.iter_mut().enumerate() {
            *octet = u8::from_str_radix(&hexa[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(octets)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Erreur {
    HorsLigne(String),
    /// Privé, supprimé ou mal écrit : GitHub ne fait pas la différence, exprès.
    Introuvable {
        jeton: bool,
    },
    SansVersion,
    JetonRefuse,
    /// Minutes à attendre
    Limite(u64),
    Reponse(String),
}

impl Erreur {
    /// Concerne ce dépôt, et pas GitHub en entier : inutile d'arrêter de chercher les autres.
    pub fn du_depot(&self) -> bool {
        matches!(self, Self::Introuvable { .. } | Self::SansVersion)
    }
}

impl From<Erreur> for Problem {
    fn from(erreur: Erreur) -> Self {
        match erreur {
            Erreur::HorsLigne(detail) => Self::avec("GitHub est injoignable. Vérifie ta connexion à Internet, puis réessaie.", detail),
            Erreur::Introuvable { jeton: false } => Self::dire("Ce dépôt est privé ou n'existe pas. S'il est privé, ajoute un jeton GitHub dans les réglages."),
            Erreur::Introuvable { jeton: true } => {
                Self::dire("Ce dépôt n'existe pas, ou ton jeton GitHub n'y donne pas accès. Vérifie l'adresse et les droits du jeton (lecture du contenu).")
            }
            Erreur::SansVersion => Self::dire("Aucune version n'est encore publiée. Il n'y a rien à installer pour l'instant."),
            Erreur::JetonRefuse => Self::dire("GitHub n'accepte plus ton jeton : il a expiré ou a été retiré. Mets-en un nouveau dans les réglages."),
            Erreur::Limite(minutes) => {
                Self::dire(format!("GitHub limite le nombre de demandes. Réessaie dans {minutes} min, ou ajoute un jeton GitHub dans les réglages."))
            }
            Erreur::Reponse(detail) => Self::avec("GitHub a répondu de travers. Réessaie dans quelques minutes.", detail),
        }
    }
}

impl From<reqwest::Error> for Erreur {
    /// Sans l'adresse : celle d'un fichier privé contient une signature qui vaut un mot de passe.
    fn from(erreur: reqwest::Error) -> Self {
        let erreur = erreur.without_url();
        let mut detail = erreur.to_string();
        let mut source = std::error::Error::source(&erreur);
        while let Some(cause) = source {
            detail += &format!(" : {cause}");
            source = cause.source();
        }
        Self::HorsLigne(detail)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Connue {
    etag: String,
    version: Version,
}

pub struct Github {
    http: Client,
    api: Url,
    coffre: Arc<Coffre>,
    /// Les dernières réponses, avec leur ETag : redemander ce qui n'a pas changé ne coûte rien avec un jeton, et la bibliothèque
    /// s'affiche tout de suite, même hors ligne.
    connues: Mutex<HashMap<String, Connue>>,
    fichier: PathBuf,
}

impl Github {
    pub fn new(api: Url, coffre: Arc<Coffre>, fichier: PathBuf) -> reqwest::Result<Self> {
        let http = Client::builder()
            .user_agent(concat!("XenarisLauncher/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            // Suivies à la main : c'est là que se décide qui reçoit le jeton.
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { http, api, coffre, connues: Mutex::new(donnees::lire(&fichier)), fichier })
    }

    /// Ce qu'on savait à la dernière recherche.
    pub fn connue(&self, depot: &str) -> Option<Version> {
        self.connues.lock().unwrap().get(depot).map(|c| c.version.clone())
    }

    /// La dernière version publiée. `depot` a été vérifié (bibliotheque.rs).
    pub async fn derniere(&self, depot: &str) -> Result<Version, Erreur> {
        let connue = self.connues.lock().unwrap().get(depot).cloned();
        let adresse = self.adresse(&format!("repos/{depot}/releases/latest"))?;
        let reponse = self.demander(adresse, "application/vnd.github+json", connue.as_ref().map(|c| c.etag.as_str())).await?;
        match (reponse.status(), connue) {
            (StatusCode::NOT_MODIFIED, Some(connue)) => Ok(connue.version),
            (StatusCode::OK, _) => {
                let etag = reponse.headers().get(ETAG).and_then(|e| e.to_str().ok()).unwrap_or_default().to_owned();
                let mut version: Version = serde_json::from_slice(&lire(reponse).await?).map_err(|e| Erreur::Reponse(e.to_string()))?;
                if let Some((fin, _)) = version.body.as_ref().and_then(|notes| notes.char_indices().nth(NOTES_MAX)) {
                    version.body.as_mut().expect("présent à la ligne d'avant").truncate(fin);
                }
                self.retenir(depot, Some(Connue { etag, version: version.clone() }));
                Ok(version)
            }
            (StatusCode::NOT_FOUND, _) => {
                self.retenir(depot, None);
                // La même réponse pour « pas de version » et « pas de dépôt » : la page du dépôt tranche.
                let depot = self.demander(self.adresse(&format!("repos/{depot}"))?, "application/vnd.github+json", None).await?;
                Err(if depot.status().is_success() { Erreur::SansVersion } else { self.refus(depot.status(), depot.headers()) })
            }
            (code, _) => Err(self.refus(code, reponse.headers())),
        }
    }

    /// Le contenu d'un fichier publié, à lire au fil de l'eau. Par l'API : la même adresse sert aux dépôts publics et privés.
    pub async fn contenu(&self, depot: &str, fichier: &Fichier) -> Result<Response, Erreur> {
        let adresse = self.adresse(&format!("repos/{depot}/releases/assets/{}", fichier.id))?;
        let reponse = self.demander(adresse, "application/octet-stream", None).await?;
        if reponse.status() == StatusCode::OK { Ok(reponse) } else { Err(self.refus(reponse.status(), reponse.headers())) }
    }

    fn adresse(&self, chemin: &str) -> Result<Url, Erreur> {
        self.api.join(chemin).map_err(|e| Erreur::Reponse(e.to_string()))
    }

    /// Suit les redirections. Le jeton (et l'ETag) n'accompagnent que les demandes faites à l'API elle-même.
    async fn demander(&self, mut adresse: Url, format: &str, etag: Option<&str>) -> Result<Response, Erreur> {
        for _ in 0..5 {
            let mut demande = self.http.get(adresse.clone()).header(ACCEPT, format);
            if adresse.origin() == self.api.origin() {
                demande = demande.header("X-GitHub-Api-Version", "2022-11-28");
                if let Some(jeton) = self.coffre.jeton() {
                    demande = demande.bearer_auth(jeton);
                }
                if let Some(etag) = etag.filter(|e| !e.is_empty()) {
                    demande = demande.header(IF_NONE_MATCH, etag);
                }
            }
            let reponse = demande.send().await?;
            if !reponse.status().is_redirection() || reponse.status() == StatusCode::NOT_MODIFIED {
                return Ok(reponse);
            }
            let suite = reponse.headers().get(LOCATION).and_then(|l| l.to_str().ok()).and_then(|l| adresse.join(l).ok());
            // Jamais de https vers http.
            adresse = suite.filter(|s| s.scheme() == self.api.scheme()).ok_or_else(|| Erreur::Reponse("redirection refusée".into()))?;
        }
        Err(Erreur::Reponse("trop de redirections".into()))
    }

    fn refus(&self, code: StatusCode, en_tetes: &HeaderMap) -> Erreur {
        let nombre = |nom| en_tetes.get(nom).and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
        let limite = nombre("retry-after").or_else(|| {
            let maintenant = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            nombre("x-ratelimit-remaining").filter(|reste| *reste == 0).and_then(|_| nombre("x-ratelimit-reset")).map(|fin| fin.saturating_sub(maintenant))
        });
        match (code.as_u16(), limite) {
            (403 | 429, Some(secondes)) => Erreur::Limite(secondes.div_ceil(60).max(1)),
            (401, _) => Erreur::JetonRefuse,
            (403 | 404, _) => Erreur::Introuvable { jeton: self.coffre.jeton().is_some() },
            _ => Erreur::Reponse(format!("code {code}")),
        }
    }

    fn retenir(&self, depot: &str, connue: Option<Connue>) {
        let mut connues = self.connues.lock().unwrap();
        match connue {
            Some(connue) => connues.insert(depot.to_owned(), connue),
            None => connues.remove(depot),
        };
        let _ = donnees::ecrire(&self.fichier, &*connues); // un cache : sans lui, on redemande
    }
}

async fn lire(mut reponse: Response) -> Result<Vec<u8>, Erreur> {
    let mut contenu = Vec::new();
    while let Some(morceau) = reponse.chunk().await? {
        if contenu.len() + morceau.len() > REPONSE_MAX {
            return Err(Erreur::Reponse("réponse trop longue".into()));
        }
        contenu.extend_from_slice(&morceau);
    }
    Ok(contenu)
}
