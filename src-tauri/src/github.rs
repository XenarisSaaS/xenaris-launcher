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
    /// Minutes à attendre
    Limite(u64),
    Reponse(String),
}

impl Erreur {
    /// Concerne ce dépôt, et pas GitHub en entier : inutile d'arrêter de chercher les autres.
    pub fn du_depot(&self) -> bool {
        matches!(self, Self::Introuvable { .. } | Self::SansVersion)
    }

    fn est_une_limite(&self) -> bool {
        matches!(self, Self::Limite(_))
    }
}

impl From<Erreur> for Problem {
    fn from(erreur: Erreur) -> Self {
        match erreur {
            Erreur::HorsLigne(detail) => Self::avec("GitHub est injoignable. Vérifie ta connexion à Internet, puis réessaie.", detail),
            Erreur::Introuvable { jeton: false } => {
                Self::dire("Réservée aux personnes invitées, ou introuvable. Connecte-toi à GitHub dans les réglages, avec un compte qui y a accès.")
            }
            Erreur::Introuvable { jeton: true } => {
                Self::dire("Ton compte GitHub n’y a pas accès, ou l’adresse n’existe plus. Demande une invitation à son auteur.")
            }
            Erreur::SansVersion => Self::dire("Aucune version n’est encore publiée. Il n’y a rien à installer pour l’instant."),
            Erreur::JetonRefuse => Self::dire("GitHub t’a déconnecté. Reconnecte-toi dans les réglages."),
            Erreur::Limite(minutes) => {
                Self::dire(format!("GitHub limite le nombre de demandes. Réessaie dans {minutes} min, ou connecte-toi à GitHub dans les réglages."))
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
        Ok(Self { http, api, site, coffre, suite, client: Mutex::default(), renouvellement: tokio::sync::Mutex::default(), connues, fichier })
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
                StatusCode::NOT_FOUND | StatusCode::FORBIDDEN => Ok(None),
                code => Err(self.refus(code, reponse.headers())),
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
        let client = self.client.lock().unwrap().clone();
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
                "" if !jetons.access_token.is_empty() => return self.ranger(&jetons),
                "authorization_pending" => {}
                "slow_down" => pause += Duration::from_secs(5),
                "access_denied" => return Err(Problem::dire("Tu as refusé la connexion sur GitHub.")),
                "expired_token" => break,
                autre => return Err(Problem::avec("GitHub a refusé la connexion. Réessaie.", autre)),
            }
        }
        Err(Problem::dire("Le code a expiré. Recommence pour en avoir un nouveau."))
    }

    fn ranger(&self, jetons: &Jetons) -> Result<(), Problem> {
        self.suite.enregistrer(&jetons.refresh_token)?;
        self.coffre.enregistrer(&jetons.access_token)
    }

    /// GitHub refuse le jeton : s'il venait d'un code, il a sans doute fini ses huit heures. Vrai s'il y en a un nouveau.
    async fn renouveler(&self, refuse: &str) -> bool {
        let _un_seul = self.renouvellement.lock().await;
        if self.coffre.jeton().is_some_and(|jeton| jeton != refuse) {
            return true; // une autre demande vient de le faire
        }
        let client = self.client.lock().unwrap().clone();
        let Some(suite) = self.suite.jeton().filter(|_| !client.is_empty()) else { return false };
        let demande = json!({ "client_id": client, "grant_type": "refresh_token", "refresh_token": suite });
        match self.poster::<Jetons>("login/oauth/access_token", demande).await {
            Ok(jetons) if !jetons.access_token.is_empty() => self.ranger(&jetons).is_ok(),
            _ => false,
        }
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
    pub async fn appeler(&self, methode: &str, chemin: &str, corps: Option<Value>) -> Result<(u16, Value), Erreur> {
        if !permis(methode, chemin, corps.as_ref()) {
            return Err(Erreur::Reponse(format!("demande refusée par le launcher : {methode} {chemin}")));
        }
        let adresse = self.adresse(chemin)?;
        let reponse = if methode == "GET" {
            self.demander(adresse, "application/vnd.github+json", None).await?
        } else {
            let methode = if methode == "PUT" { Method::PUT } else { Method::POST };
            let envoyer = async || {
                let demande = self.http.request(methode.clone(), adresse.clone()).header(ACCEPT, "application/vnd.github+json");
                let demande = demande.header("X-GitHub-Api-Version", "2022-11-28").json(&corps);
                let jeton = self.coffre.jeton().unwrap_or_default();
                Ok::<_, Erreur>((demande.bearer_auth(&jeton).send().await?, jeton))
            };
            let (reponse, jeton) = envoyer().await?;
            if reponse.status() == StatusCode::UNAUTHORIZED && self.renouveler(&jeton).await { envoyer().await?.0 } else { reponse }
        };
        let code = reponse.status();
        if code == StatusCode::UNAUTHORIZED || self.refus(code, reponse.headers()).est_une_limite() {
            return Err(self.refus(code, reponse.headers()));
        }
        Ok((code.as_u16(), serde_json::from_slice(&lire(reponse).await?).unwrap_or(Value::Null)))
    }

    fn adresse(&self, chemin: &str) -> Result<Url, Erreur> {
        self.api.join(chemin).map_err(|e| Erreur::Reponse(e.to_string()))
    }

    /// Suit les redirections. Le jeton (et l'ETag) n'accompagnent que les demandes faites à l'API elle-même.
    async fn demander(&self, mut adresse: Url, format: &str, etag: Option<&str>) -> Result<Response, Erreur> {
        let mut renouvele = false;
        for _ in 0..6 {
            let mut demande = self.http.get(adresse.clone()).header(ACCEPT, format);
            let jeton = self.coffre.jeton().filter(|_| adresse.origin() == self.api.origin());
            if adresse.origin() == self.api.origin() {
                demande = demande.header("X-GitHub-Api-Version", "2022-11-28");
                if let Some(jeton) = &jeton {
                    demande = demande.bearer_auth(jeton);
                }
                if let Some(etag) = etag.filter(|e| !e.is_empty()) {
                    demande = demande.header(IF_NONE_MATCH, etag);
                }
            }
            let reponse = demande.send().await?;
            if let Some(jeton) = jeton.filter(|_| reponse.status() == StatusCode::UNAUTHORIZED && !std::mem::replace(&mut renouvele, true))
                && self.renouveler(&jeton).await
            {
                continue;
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

/// Ce que la page Administration a le droit de demander : lire, écrire un fichier, ouvrir une branche et une pull request. Rien d'autre
/// (ni effacer un dépôt, ni toucher à ses réglages), même si l'interface le demandait.
fn permis(methode: &str, chemin: &str, corps: Option<&Value>) -> bool {
    let simple = chemin.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_./?=&%,:".contains(&c));
    let (route, _) = chemin.split_once('?').unwrap_or((chemin, ""));
    if !simple || route.split('/').any(|m| m.is_empty() || m == "." || m == ".." || m.to_ascii_lowercase().contains("%2")) {
        return false;
    }
    if chemin == "graphql" {
        let question = corps.and_then(|c| c["query"].as_str()).unwrap_or_default();
        return methode == "POST" && question.trim_start().starts_with("query") && !question.contains("mutation");
    }
    let morceaux: Vec<_> = route.split('/').collect();
    let ["repos", proprietaire, nom, suite @ ..] = &morceaux[..] else { return false };
    crate::bibliotheque::depot_valide(&format!("{proprietaire}/{nom}"))
        && matches!((methode, suite), ("GET", [] | ["contents" | "git" | "pulls", ..]) | ("PUT", ["contents", _, ..]) | ("POST", ["git", "refs"] | ["pulls"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administration_bornee() {
        let question = |texte: &str| Some(json!({ "query": texte }));
        for (methode, chemin) in [
            ("GET", "repos/a/b"),
            ("GET", "repos/a/b.c/contents/catalogue.json"),
            ("GET", "repos/a/b/git/trees/main?recursive=1"),
            ("GET", "repos/a/b/git/ref/heads/main"),
            ("GET", "repos/a/b/pulls?head=a:xenaris"),
            ("PUT", "repos/a/b/contents/.github/workflows/publier.yml"),
            ("POST", "repos/a/b/git/refs"),
            ("POST", "repos/a/b/pulls"),
        ] {
            assert!(permis(methode, chemin, None), "{methode} {chemin}");
        }
        assert!(permis("POST", "graphql", question("query { viewer { login } }").as_ref()));
        for (methode, chemin) in [
            ("DELETE", "repos/a/b"),
            ("PATCH", "repos/a/b"),
            ("PUT", "repos/a/b/collaborators/x"),
            ("PUT", "repos/a/b/pulls/1/merge"),
            ("PUT", "repos/a/b/contents"),
            ("POST", "repos/a/b/hooks"),
            ("GET", "repos/a/b/actions/secrets"),
            ("GET", "repos/a/../../user"),
            ("GET", "repos/a/b/contents/%2e%2e/%2E%2e/hooks"),
            ("GET", "repos/a/b/contents/..%2Fhooks"),
            ("GET", "user/emails"),
            ("GET", "https://pirate.example/repos/a/b"),
            ("GET", "//pirate.example/repos/a/b"),
            ("GET", "/repos/a/b"),
            ("GET", "graphql"),
            ("POST", "graphql"),
            ("GET", "repos/a/b c"),
        ] {
            assert!(!permis(methode, chemin, None), "{methode} {chemin}");
        }
        for texte in ["mutation { deleteRef }", "query { a } mutation { b }", "  { viewer { login } }"] {
            assert!(!permis("POST", "graphql", question(texte).as_ref()), "{texte}");
        }
    }
}
