//! GitHub : la dernière version d'un dépôt et ses fichiers, la connexion d'un compte, et ce que l'administrateur y écrit.
//! Le jeton ne part que vers l'API, jamais vers une redirection, et jamais vers l'interface.

use crate::coffre::Coffre;
use crate::contrat::{Account, Problem};
use crate::donnees;
use reqwest::header::{ACCEPT, ETAG, HeaderMap, IF_NONE_MATCH, LOCATION};
use reqwest::{Client, Method, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const API: &str = "https://api.github.com/";
pub const SITE: &str = "https://github.com/";
/// La page qui crée un jeton avec les droits d'un administrateur, quand la connexion par code n'est pas réglée.
pub const PAGE_DU_JETON: &str = "settings/tokens/new?scopes=repo,workflow&description=Xenaris%20Launcher";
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
    /// Minutes à attendre. Sans compte, la limite est bien plus basse : se connecter aide.
    Limite {
        minutes: u64,
        jeton: bool,
    },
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
            Erreur::Introuvable { jeton: false } => Self::dire("Introuvable, ou réservée aux invités. Connecte-toi avec GitHub dans les réglages."),
            Erreur::Introuvable { jeton: true } => Self::dire("Introuvable, ou ton compte GitHub n’y est pas invité. Demande à son auteur."),
            Erreur::SansVersion => Self::dire("Aucune version n’est encore publiée. Il n’y a rien à installer pour l’instant."),
            Erreur::JetonRefuse => Self::dire("GitHub t’a déconnecté. Reconnecte-toi dans les réglages."),
            Erreur::Limite { minutes, jeton: false } => {
                Self::dire(format!("GitHub limite le nombre de demandes. Réessaie dans {minutes} min, ou connecte-toi avec GitHub dans les réglages."))
            }
            Erreur::Limite { minutes, jeton: true } => Self::dire(format!("GitHub limite le nombre de demandes. Réessaie dans {minutes} min.")),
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

/// Ce qu'il faut taper sur github.com pour se connecter.
#[derive(Clone, Debug, Deserialize)]
pub struct Code {
    device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Jetons {
    access_token: String,
    refresh_token: String,
    error: String,
}

pub struct Github {
    http: Client,
    api: Url,
    site: Url,
    coffre: Arc<Coffre>,
    suite: Arc<Coffre>,
    /// L'identifiant public de l'application GitHub (catalogue). Vide : pas de connexion par code, donc rien à renouveler.
    client: Mutex<String>,
    renouvellement: tokio::sync::Mutex<()>,
    /// Tenu le temps d'écrire dans les coffres : une réponse en retard ne défait pas une déconnexion.
    ecriture: Mutex<()>,
    /// Le jeton dont GitHub ne veut plus. Il ne part plus : ce qui est public reste lisible, mises à jour du launcher comprises.
    refuse: Mutex<Option<String>>,
    /// Les dernières réponses, avec leur ETag : redemander ce qui n'a pas changé ne coûte rien avec un jeton, et la bibliothèque
    /// s'affiche tout de suite, même hors ligne.
    connues: Mutex<HashMap<String, Connue>>,
    fichier: PathBuf,
}

impl Github {
    pub fn new(api: Url, site: Url, coffre: Arc<Coffre>, suite: Arc<Coffre>, fichier: PathBuf) -> reqwest::Result<Self> {
        let http = Client::builder()
            .user_agent(concat!("XenarisLauncher/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            // Suivies à la main : c'est là que se décide qui reçoit le jeton.
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let connues = Mutex::new(donnees::lire(&fichier));
        let (client, renouvellement, ecriture, refuse) = Default::default();
        Ok(Self { http, api, site, coffre, suite, client, renouvellement, ecriture, refuse, connues, fichier })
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
                    version.body.as_mut().expect("présent à la ligne d’avant").truncate(fin);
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

    /// Un petit fichier de la branche principale. `None` : pas changé depuis `etag`.
    pub async fn fichier(&self, depot: &str, chemin: &str, etag: &str) -> Result<Option<(String, Vec<u8>)>, Erreur> {
        let reponse = self.demander(self.adresse(&format!("repos/{depot}/contents/{chemin}"))?, "application/vnd.github.raw+json", Some(etag)).await?;
        match reponse.status() {
            StatusCode::NOT_MODIFIED => Ok(None),
            StatusCode::OK => {
                let etag = reponse.headers().get(ETAG).and_then(|e| e.to_str().ok()).unwrap_or_default().to_owned();
                Ok(Some((etag, lire(reponse).await?)))
            }
            code => Err(self.refus(code, reponse.headers())),
        }
    }

    // ---------------------------------------------------------------- Le compte

    pub fn connexion_par_code(&self, client: &str) {
        client.clone_into(&mut self.client.lock().unwrap());
    }

    /// Qui est connecté, et s'il administre le catalogue de `depot`.
    pub async fn compte(&self, depot: Option<&str>) -> Result<Account, Erreur> {
        let lu = async |chemin: &str| -> Result<Option<Value>, Erreur> {
            let reponse = self.demander(self.adresse(chemin)?, "application/vnd.github+json", None).await?;
            match reponse.status() {
                StatusCode::OK => serde_json::from_slice(&lire(reponse).await?).map(Some).map_err(|e| Erreur::Reponse(e.to_string())),
                code => match self.refus(code, reponse.headers()) {
                    Erreur::Introuvable { .. } => Ok(None),
                    refus => Err(refus), // une limite de demandes n'est pas une réponse sur le compte
                },
            }
        };
        let login = lu("user").await?.and_then(|u| Some(u["login"].as_str()?.to_owned())).ok_or(Erreur::JetonRefuse)?;
        let admin = match depot {
            Some(depot) => lu(&format!("repos/{depot}")).await?.is_some_and(|d| d["permissions"]["push"] == true),
            None => false,
        };
        Ok(Account { login, admin })
    }

    /// Le code à taper sur github.com.
    pub async fn demander_code(&self) -> Result<Code, Erreur> {
        let client = self.client.lock().unwrap().clone();
        let code: Code = self.poster("login/device/code", json!({ "client_id": client })).await?;
        // Ouverte dans le navigateur : seulement une page de GitHub.
        let page = code.verification_uri.strip_prefix(self.site.as_str()).ok_or_else(|| Erreur::Reponse("adresse inattendue".into()))?.to_owned();
        Ok(Code { verification_uri: page, ..code })
    }

    /// Attend que le code soit tapé, puis range la connexion dans le coffre.
    pub async fn attendre_le_code(&self, code: &Code) -> Result<(), Problem> {
        let (client, avant) = (self.client.lock().unwrap().clone(), self.coffre.jeton());
        let demande = json!({ "client_id": client, "device_code": code.device_code, "grant_type": "urn:ietf:params:oauth:grant-type:device_code" });
        let (fin, mut pause) = (Instant::now() + Duration::from_secs(code.expires_in), Duration::from_secs(code.interval));
        while Instant::now() < fin {
            tokio::time::sleep(pause).await;
            let jetons = match self.poster::<Jetons>("login/oauth/access_token", demande.clone()).await {
                Ok(jetons) => jetons,
                Err(Erreur::HorsLigne(_)) => continue, // le code reste bon : la connexion va revenir
                Err(erreur) => return Err(erreur.into()),
            };
            match jetons.error.as_str() {
                "" if !jetons.access_token.is_empty() => return self.ranger(&jetons, avant.as_deref()),
                "authorization_pending" => {}
                "slow_down" => pause += Duration::from_secs(5),
                "access_denied" => return Err(Problem::dire("Tu as refusé la connexion sur GitHub.")),
                "expired_token" => break,
                autre => return Err(Problem::avec("GitHub a refusé la connexion. Réessaie.", autre)),
            }
        }
        Err(Problem::dire("Le code a expiré. Recommence pour en avoir un nouveau."))
    }

    /// Le jeton qui part avec les demandes.
    fn jeton(&self) -> Option<String> {
        self.coffre.jeton().filter(|jeton| self.refuse.lock().unwrap().as_ref() != Some(jeton))
    }

    /// Un jeton collé, ou rien pour se déconnecter.
    pub fn garder(&self, jeton: &str) -> Result<(), Problem> {
        let _ecriture = self.ecriture.lock().unwrap();
        *self.refuse.lock().unwrap() = None;
        self.suite.enregistrer("")?;
        self.coffre.enregistrer(jeton)
    }

    /// Range une connexion par code, si le jeton est encore celui d'`avant` : sinon, l'utilisateur en a décidé autrement entre-temps.
    fn ranger(&self, jetons: &Jetons, avant: Option<&str>) -> Result<(), Problem> {
        let _ecriture = self.ecriture.lock().unwrap();
        if self.coffre.jeton().as_deref() != avant {
            return Ok(());
        }
        self.suite.enregistrer(&jetons.refresh_token)?;
        self.coffre.enregistrer(&jetons.access_token)
    }

    /// GitHub refuse ce jeton. S'il venait d'un code, il a sans doute fini ses huit heures : on le renouvelle. Sinon, il ne partira plus.
    async fn remplacer(&self, refuse: String, deja_renouvele: bool) -> Result<(), Erreur> {
        let _un_seul = self.renouvellement.lock().await;
        if self.coffre.jeton().as_ref() != Some(&refuse) {
            return Ok(()); // une autre demande, ou l'utilisateur, vient de le faire
        }
        let client = self.client.lock().unwrap().clone();
        if let Some(suite) = self.suite.jeton().filter(|_| !client.is_empty() && !deja_renouvele) {
            let demande = json!({ "client_id": client, "grant_type": "refresh_token", "refresh_token": suite });
            let jetons: Jetons = self.poster("login/oauth/access_token", demande).await?; // injoignable : rien n'est décidé
            if !jetons.access_token.is_empty() {
                return self.ranger(&jetons, Some(&refuse)).map_err(|p| Erreur::Reponse(p.message));
            }
        }
        *self.refuse.lock().unwrap() = Some(refuse);
        Ok(())
    }

    async fn poster<T: serde::de::DeserializeOwned>(&self, chemin: &str, corps: Value) -> Result<T, Erreur> {
        let adresse = self.site.join(chemin).map_err(|e| Erreur::Reponse(e.to_string()))?;
        let reponse = self.http.post(adresse).header(ACCEPT, "application/json").json(&corps).send().await?;
        if !reponse.status().is_success() {
            return Err(Erreur::Reponse(format!("code {}", reponse.status())));
        }
        serde_json::from_slice(&lire(reponse).await?).map_err(|e| Erreur::Reponse(e.to_string()))
    }

    // ---------------------------------------------------------------- L'administration

    /// Une demande de la page Administration, faite avec le compte connecté. Le jeton reste ici ; `permis` borne ce qu'elle peut faire.
    pub async fn appeler(&self, methode: &str, chemin: &str, corps: Option<Value>, catalogue: Option<&str>) -> Result<(u16, Value), Erreur> {
        if !permis(methode, chemin, corps.as_ref(), catalogue) {
            return Err(Erreur::Reponse(format!("demande refusée par le launcher : {methode} {chemin}")));
        }
        let adresse = self.adresse(chemin)?;
        let reponse = if methode == "GET" {
            self.demander(adresse, "application/vnd.github+json", None).await?
        } else {
            let mut renouvele = false;
            loop {
                let jeton = self.jeton().ok_or(Erreur::JetonRefuse)?;
                let demande = self.http.request(if methode == "PUT" { Method::PUT } else { Method::POST }, adresse.clone());
                let demande = demande.header(ACCEPT, "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28").json(&corps);
                let reponse = demande.bearer_auth(&jeton).send().await?;
                if reponse.status() != StatusCode::UNAUTHORIZED {
                    break reponse;
                }
                self.remplacer(jeton, std::mem::replace(&mut renouvele, true)).await?;
            }
        };
        let code = reponse.status();
        match self.refus(code, reponse.headers()) {
            refus @ (Erreur::JetonRefuse | Erreur::Limite { .. }) => Err(refus),
            _ => Ok((code.as_u16(), serde_json::from_slice(&lire(reponse).await?).unwrap_or(Value::Null))),
        }
    }

    fn adresse(&self, chemin: &str) -> Result<Url, Erreur> {
        self.api.join(chemin).map_err(|e| Erreur::Reponse(e.to_string()))
    }

    /// Suit les redirections. Le jeton (et l'ETag) n'accompagnent que les demandes faites à l'API elle-même.
    async fn demander(&self, mut adresse: Url, format: &str, etag: Option<&str>) -> Result<Response, Erreur> {
        let mut renouvele = false;
        for _ in 0..8 {
            let mut demande = self.http.get(adresse.clone()).header(ACCEPT, format);
            let mut jeton = None;
            if adresse.origin() == self.api.origin() {
                demande = demande.header("X-GitHub-Api-Version", "2022-11-28");
                jeton = self.jeton();
                if let Some(jeton) = &jeton {
                    demande = demande.bearer_auth(jeton);
                }
                if let Some(etag) = etag.filter(|e| !e.is_empty()) {
                    demande = demande.header(IF_NONE_MATCH, etag);
                }
            }
            let reponse = demande.send().await?;
            if let Some(jeton) = jeton.filter(|_| reponse.status() == StatusCode::UNAUTHORIZED) {
                self.remplacer(jeton, std::mem::replace(&mut renouvele, true)).await?;
                continue; // avec le nouveau jeton, ou sans
            }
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
            (403 | 429, Some(secondes)) => Erreur::Limite { minutes: secondes.div_ceil(60).max(1), jeton: self.jeton().is_some() },
            (401, _) => Erreur::JetonRefuse,
            (403 | 404, _) => Erreur::Introuvable { jeton: self.jeton().is_some() },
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

/// Où la page Administration prépare la publication d'un projet. Rien n'y change avant que la pull request soit fusionnée.
const BRANCHE: &str = "xenaris/publication";
const WORKFLOW: &str = ".github/workflows/xenaris.yml";

/// Ce que la page Administration a le droit de demander : lire, écrire le catalogue, et proposer un workflow par une pull request. Rien
/// d'autre, même si l'interface le demandait : ni un autre fichier, ni une autre branche, ni une étiquette, ni les réglages d'un dépôt.
fn permis(methode: &str, chemin: &str, corps: Option<&Value>, catalogue: Option<&str>) -> bool {
    let simple = chemin.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_./?=&%,:".contains(&c));
    let (route, question) = chemin.split_once('?').map_or((chemin, false), |(route, _)| (route, true));
    // Une écriture dit tout dans son corps, que les règles plus bas relisent : « ?branch=… » y échapperait.
    if !simple || (question && methode != "GET") || route.split('/').any(|m| m.is_empty() || m == "." || m == ".." || m.to_ascii_lowercase().contains("%2")) {
        return false;
    }
    let champ = |nom: &str| corps.and_then(|c| c[nom].as_str()).unwrap_or_default();
    if chemin == "graphql" {
        return methode == "POST" && champ("query").trim_start().starts_with("query") && !champ("query").contains("mutation");
    }
    let mut morceaux = route.splitn(4, '/');
    let (Some("repos"), Some(proprietaire), Some(nom), suite) = (morceaux.next(), morceaux.next(), morceaux.next(), morceaux.next()) else { return false };
    let depot = format!("{proprietaire}/{nom}");
    crate::bibliotheque::depot_valide(&depot)
        && match (methode, suite) {
            ("GET", None) => true,
            ("GET", Some(suite)) => suite == "pulls" || ["contents/", "git/"].iter().any(|debut| suite.starts_with(debut)),
            ("PUT", Some("contents/catalogue.json")) => catalogue == Some(depot.as_str()) && champ("branch").is_empty(),
            ("PUT", Some(suite)) => suite.strip_prefix("contents/") == Some(WORKFLOW) && champ("branch") == BRANCHE,
            ("POST", Some("git/refs")) => champ("ref").strip_prefix("refs/heads/") == Some(BRANCHE),
            ("POST", Some("pulls")) => champ("head") == BRANCHE,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administration_bornee() {
        let permis = |methode: &str, chemin: &str, corps: Value| permis(methode, chemin, Some(&corps), Some("a/launcher"));
        let rien = || json!({});
        for (methode, chemin, corps) in [
            ("GET", "repos/a/b", rien()),
            ("GET", "repos/a/launcher/contents/catalogue.json", rien()),
            ("GET", "repos/a/b/contents/.github/workflows/xenaris.yml?ref=xenaris/publication", rien()),
            ("GET", "repos/a/b/git/trees/main?recursive=1", rien()),
            ("GET", "repos/a/b/git/ref/heads/main", rien()),
            ("GET", "repos/a/b/pulls?state=open&head=a:xenaris/publication", rien()),
            ("PUT", "repos/a/launcher/contents/catalogue.json", json!({ "content": "", "sha": "1" })),
            ("PUT", "repos/a/b/contents/.github/workflows/xenaris.yml", json!({ "branch": BRANCHE })),
            ("POST", "repos/a/b/git/refs", json!({ "ref": "refs/heads/xenaris/publication" })),
            ("POST", "repos/a/b/pulls", json!({ "head": BRANCHE })),
            ("POST", "graphql", json!({ "query": "query { viewer { login } }" })),
        ] {
            assert!(permis(methode, chemin, corps), "{methode} {chemin}");
        }
        for (methode, chemin, corps) in [
            ("DELETE", "repos/a/b", rien()),
            ("PATCH", "repos/a/b", rien()),
            ("PUT", "repos/a/b/collaborators/x", rien()),
            ("PUT", "repos/a/b/pulls/1/merge", rien()),
            ("PUT", "repos/a/b/contents/catalogue.json", rien()),
            ("PUT", "repos/a/launcher/contents/catalogue.json", json!({ "branch": "autre" })),
            ("PUT", "repos/a/launcher/contents/catalogue.json?branch=autre", json!({ "content": "", "sha": "1" })),
            ("PUT", "repos/a/b/contents/.github/workflows/xenaris.yml?branch=main", json!({ "branch": BRANCHE })),
            ("POST", "repos/a/b/git/refs?ref=refs/heads/main", json!({ "ref": "refs/heads/xenaris/publication" })),
            ("POST", "repos/a/b/pulls?head=pirate:main", json!({ "head": BRANCHE })),
            ("PUT", "repos/a/launcher/contents/src-tauri/src/lib.rs", rien()),
            ("PUT", "repos/a/b/contents/.github/workflows/xenaris.yml", rien()),
            ("PUT", "repos/a/b/contents/.github/workflows/ci.yml", json!({ "branch": BRANCHE })),
            ("POST", "repos/a/launcher/git/refs", json!({ "ref": "refs/tags/v99.0.0" })),
            ("POST", "repos/a/b/git/refs", json!({ "ref": "refs/heads/main" })),
            ("POST", "repos/a/b/pulls", json!({ "head": "pirate:main" })),
            ("POST", "repos/a/b/hooks", rien()),
            ("GET", "repos/a/b/actions/secrets", rien()),
            ("GET", "repos/a/../../user", rien()),
            ("GET", "repos/a/b/contents/%2e%2e/%2E%2e/hooks", rien()),
            ("GET", "repos/a/b/contents/..%2Fhooks", rien()),
            ("GET", "user/emails", rien()),
            ("GET", "https://pirate.example/repos/a/b", rien()),
            ("GET", "//pirate.example/repos/a/b", rien()),
            ("GET", "/repos/a/b", rien()),
            ("GET", "graphql", rien()),
            ("POST", "graphql", rien()),
            ("POST", "graphql", json!({ "query": "mutation { deleteRef }" })),
            ("POST", "graphql", json!({ "query": "query { a } mutation { b }" })),
            ("GET", "repos/a/b c", rien()),
        ] {
            assert!(!permis(methode, chemin, corps), "{methode} {chemin}");
        }
    }
}
