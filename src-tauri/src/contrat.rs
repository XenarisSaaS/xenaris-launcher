//! Le contrat entre l'interface et la coquille. Son jumeau : ui/src/contrat.ts. Les deux changent ensemble (un test compare leurs champs).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Release,
    Docker,
    Web,
}

/// Ce qu'est une application. Sert aussi de format à catalogue.json et à la liste des applications ajoutées.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub added: bool,
    /// Pas dans le contrat : lu dans le catalogue seulement, jamais envoyé à l'interface ni accepté d'un ajout. Le service et la
    /// commande qui remettent les données d'avant une mise à jour ratée (serveur.rs).
    #[serde(default, skip_serializing)]
    pub restore: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Download,
    Verify,
    Install,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Absent,
    Working,
    Ready,
    Running,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Installed {
    pub version: String,
    pub at: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Latest {
    pub version: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub notes: String,
    pub page: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// Une phrase, et quoi faire. Ce qui est technique va dans `detail`. Jamais de jeton, ni dans l'une ni dans l'autre.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Problem {
    pub fn dire(message: impl Into<String>) -> Self {
        Self { message: message.into(), detail: None }
    }

    pub fn avec(message: impl Into<String>, detail: impl ToString) -> Self {
        let detail = detail.to_string();
        Self { message: message.into(), detail: Some(detail.trim().to_owned()).filter(|d| !d.is_empty()) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppState {
    pub id: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<Installed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<Latest>,
    pub updatable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct App {
    pub info: AppInfo,
    pub state: AppState,
}

/// Le compte GitHub connecté. `admin` : il peut écrire dans le dépôt du catalogue. C'est GitHub qui le dit, et qui le fait respecter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub login: String,
    pub admin: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub auto_update: bool,
    pub start_with_computer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
    /// Le dépôt qui tient le catalogue commun. Absent : un launcher fabriqué à la main, sans dépôt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalogue: Option<String>,
    pub folder: String,
    pub version: String,
}

/// La réponse de `connect`. Vide : c'est fait. Avec `code` : à taper sur `page`, la suite arrive par l'événement `account`. `page` seule :
/// un jeton à y créer, puis à coller (`save_token`). `page` est relative à github.com.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Connection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// La réponse de GitHub à une demande de l'administration.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GithubReply {
    pub status: u16,
    pub body: serde_json::Value,
}

/// Événement : l'état complet d'une application, à chaque changement.
pub const APP_STATE: &str = "app-state";
/// Événement : la liste a changé, à relire avec `list`.
pub const APPS: &str = "apps";
/// Événement : le compte connecté a changé, à relire avec `settings`. Porte une phrase si la connexion a échoué.
pub const ACCOUNT: &str = "account";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json, to_value};
    use std::collections::BTreeSet;

    const JUMEAU: &str = include_str!("../../ui/src/contrat.ts");

    /// Le corps de « export interface Nom { … } », sans ses commentaires.
    fn corps(nom: &str) -> String {
        let debut = JUMEAU.find(&format!("export interface {nom} {{")).unwrap_or_else(|| panic!("{nom} absent de contrat.ts"));
        let texte = &JUMEAU[debut..];
        let texte = &texte[texte.find('{').unwrap() + 1..texte.find("\n}").unwrap()];
        texte.lines().filter(|l| !l.trim_start().starts_with("/**")).collect::<Vec<_>>().join("\n")
    }

    /// Tous les noms de champs, y compris ceux des objets imbriqués : « nom: » ou « nom?: ».
    fn champs(nom: &str) -> BTreeSet<String> {
        let corps = corps(nom);
        let morceaux = corps.split(':').collect::<Vec<_>>();
        let avant = morceaux[..morceaux.len() - 1].iter();
        avant.map(|m| m.trim_end_matches('?').rsplit(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap().to_owned()).collect()
    }

    fn cles(valeur: &Value) -> BTreeSet<String> {
        let Value::Object(objet) = valeur else { return BTreeSet::new() };
        objet.iter().flat_map(|(cle, v)| std::iter::once(cle.clone()).chain(cles(v))).collect()
    }

    fn choix(nom: &str) -> Vec<String> {
        let ligne = JUMEAU.lines().find(|l| l.starts_with(&format!("export type {nom} ="))).unwrap();
        ligne.split('\'').skip(1).step_by(2).map(str::to_owned).collect()
    }

    fn info() -> AppInfo {
        AppInfo {
            id: "essai".into(),
            name: "Essai".into(),
            tagline: "t".into(),
            description: "d".into(),
            kind: Kind::Docker,
            repo: Some("a/b".into()),
            url: Some("http://localhost:1".into()),
            icon: Some("essai".into()),
            added: true,
            restore: Some(vec!["service".into()]),
        }
    }

    fn etat() -> AppState {
        AppState {
            id: "essai".into(),
            status: Status::Working,
            installed: Some(Installed { version: "1".into(), at: "2026-01-01T00:00:00Z".into(), bytes: 1 }),
            latest: Some(Latest { version: "2".into(), at: "2026-01-02T00:00:00Z".into(), bytes: Some(2), notes: "n".into(), page: "p".into() }),
            updatable: true,
            progress: Some(Progress { phase: Phase::Download, done: 1, total: Some(2) }),
            problem: Some(Problem::avec("m", "d")),
        }
    }

    #[test]
    fn memes_champs_que_l_interface() {
        assert_eq!(cles(&to_value(info()).unwrap()), champs("AppInfo"));
        assert_eq!(cles(&to_value(etat()).unwrap()), champs("AppState"));
        let account = Account { login: "a".into(), admin: true };
        assert_eq!(cles(&to_value(&account).unwrap()), champs("Account"));
        let (folder, version, catalogue) = ("/".into(), "1".into(), Some("a/b".into()));
        let reglages = to_value(Settings { auto_update: true, start_with_computer: false, account: Some(account), catalogue, folder, version }).unwrap();
        assert_eq!(reglages.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>(), champs("Settings"));
        assert_eq!(cles(&to_value(Connection { code: Some("c".into()), page: Some("p".into()) }).unwrap()), champs("Connection"));
        assert_eq!(cles(&to_value(GithubReply { status: 200, body: Value::Null }).unwrap()), champs("GithubReply"));
        let app = to_value(App { info: info(), state: etat() }).unwrap();
        assert_eq!(app.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>(), champs("App"));
    }

    #[test]
    fn memes_mots_que_l_interface() {
        assert_eq!(json!([Kind::Release, Kind::Docker, Kind::Web]), json!(choix("Kind")));
        assert_eq!(json!([Phase::Download, Phase::Verify, Phase::Install]), json!(choix("Phase")));
        assert_eq!(json!([Status::Absent, Status::Working, Status::Ready, Status::Running, Status::Unavailable]), json!(choix("Status")));
        for (nom, valeur) in [("APP_STATE", APP_STATE), ("APPS", APPS), ("ACCOUNT", ACCOUNT)] {
            assert!(JUMEAU.contains(&format!("{nom} = '{valeur}'")));
        }
    }

    /// Un champ facultatif absent ne doit pas arriver en `null` : l'interface teste `undefined`.
    #[test]
    fn rien_plutot_que_null() {
        let vide = AppState { installed: None, latest: None, progress: None, problem: None, ..etat() };
        assert!(!to_value(vide).unwrap().to_string().contains("null"));
        let nu = AppInfo { repo: None, url: None, icon: None, ..info() };
        assert!(!to_value(nu).unwrap().to_string().contains("null"));
    }

    /// Une commande du contrat oubliée dans build.rs ou dans les capacités serait refusée sans explication.
    #[test]
    fn commandes_toutes_ouvertes() {
        let (declarees, capacites) = (include_str!("../build.rs"), include_str!("../capabilities/interface.json"));
        let corps = corps("Commands");
        let noms: Vec<_> = corps.lines().filter_map(|l| l.trim().split_once(": { args:").map(|(nom, _)| nom)).collect();
        assert_eq!(noms.len(), 18);
        for nom in noms {
            assert!(declarees.contains(&format!("\"{nom}\"")), "{nom} manque dans build.rs");
            assert!(capacites.contains(&format!("\"allow-{}\"", nom.replace('_', "-"))), "{nom} manque dans les capacités");
        }
    }
}
