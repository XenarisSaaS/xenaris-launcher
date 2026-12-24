//! Les applications connues : celles du catalogue commun (catalogue.json du dépôt du launcher, une copie est embarquée), puis celles que
//! l'utilisateur ajoute par leur adresse.

use crate::contrat::{AppInfo, Kind};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Ce que l'administrateur publie pour tout le monde. Les lignes restent telles qu'il les a écrites : une version plus ancienne du launcher
/// ignore ce qu'elle ne comprend pas, sans perdre le reste.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalogue {
    /// L'identifiant public de l'application GitHub qui sert à se connecter par code. Vide : connexion par jeton.
    #[serde(default)]
    pub connexion: String,
    pub apps: Vec<Value>,
}

impl Catalogue {
    pub fn embarque() -> Self {
        serde_json::from_str(include_str!("../../catalogue.json")).expect("catalogue.json est vérifié par un test")
    }

    /// Les fiches sûres, et si elles sont montrées. Masquée, une application ne reste que chez ceux qui l'ont installée.
    pub fn fiches(&self) -> Vec<(AppInfo, bool)> {
        let mut fiches: Vec<(AppInfo, bool)> = Vec::new();
        for ligne in &self.apps {
            let Ok(info) = serde_json::from_value::<AppInfo>(ligne.clone()) else { continue };
            if valide(&info) && fiches.iter().all(|(autre, _)| autre.id != info.id) {
                fiches.push((AppInfo { added: false, ..info }, ligne["hidden"] != true));
            }
        }
        fiches
    }
}

/// Le fichier des ajouts est à l'utilisateur : une ligne abîmée ou inventée est ignorée, les autres restent.
pub fn ajoutees(lignes: Vec<Value>) -> Vec<AppInfo> {
    let lues = lignes.into_iter().filter_map(|ligne| serde_json::from_value::<AppInfo>(ligne).ok());
    lues.filter(|info| info.kind != Kind::Docker && valide(info)).map(|info| AppInfo { added: true, icon: None, restore: None, ..info }).collect()
}

/// Une fiche dont tout ce qui servira à construire un chemin, une adresse ou une commande est sûr.
fn valide(info: &AppInfo) -> bool {
    let depot = info.repo.as_deref().is_some_and(depot_valide);
    let adresse = info.url.as_deref().is_some_and(|url| Url::parse(url).is_ok_and(|url| site_valide(&url)));
    id_valide(&info.id)
        && match info.kind {
            Kind::Release => depot,
            Kind::Docker => depot && adresse,
            Kind::Web => adresse,
        }
}

/// Sert de nom de dossier et de nom de projet Docker : minuscules, chiffres et tirets.
fn id_valide(id: &str) -> bool {
    (1..=64).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

pub fn depot_valide(depot: &str) -> bool {
    let Some((proprietaire, nom)) = depot.split_once('/') else { return false };
    let proprietaire_ok = (1..=39).contains(&proprietaire.len()) && proprietaire.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    let nom_ok = (1..=100).contains(&nom.len()) && nom.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)) && nom != "." && nom != "..";
    proprietaire_ok && nom_ok
}

/// Seulement ce qu'un navigateur ouvre, et sans mot de passe écrit dedans (« https://github.com@ailleurs.fr » trompe l'œil).
fn site_valide(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty()) && url.username().is_empty() && url.password().is_none()
}

/// L'adresse donnée par l'utilisateur, devenue une application. `prises` : les identifiants déjà utilisés.
pub fn lire_adresse(adresse: &str, prises: &[AppInfo]) -> Result<AppInfo, String> {
    let refus = || "Cette adresse n’est pas reconnue. Donne celle d’un dépôt GitHub (https://github.com/nom/projet) ou d’un site.".to_owned();
    let adresse = adresse.trim();
    if adresse.is_empty() || adresse.len() > 2000 || adresse.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(refus());
    }
    // Sans « https:// », c'est sous-entendu ; mais un mot tout seul n'est pas une adresse.
    let complete = adresse.contains("://");
    let url = Url::parse(&if complete { adresse.to_owned() } else { format!("https://{adresse}") }).map_err(|_| refus())?;
    let hote = url.host_str().unwrap_or_default().trim_start_matches("www.").to_owned();
    if !site_valide(&url) || !(complete || hote.contains('.')) {
        return Err(refus());
    }

    let (nom, repo, adresse) = if hote == "github.com" {
        let morceaux: Vec<_> = url.path_segments().into_iter().flatten().filter(|m| !m.is_empty()).collect();
        let [proprietaire, nom, ..] = morceaux[..] else { return Err("Il manque le nom du dépôt : https://github.com/nom/projet.".into()) };
        let nom = nom.strip_suffix(".git").unwrap_or(nom);
        let depot = format!("{proprietaire}/{nom}");
        if !depot_valide(&depot) {
            return Err(refus());
        }
        (nom.to_owned(), Some(depot), None)
    } else {
        (hote, None, Some(url.to_string()))
    };

    let deja = |a: &&AppInfo| match &repo {
        Some(depot) => a.kind == Kind::Release && a.repo.as_ref().is_some_and(|d| d.eq_ignore_ascii_case(depot)),
        None => a.kind == Kind::Web && a.url == adresse,
    };
    if let Some(deja) = prises.iter().find(deja) {
        return Err(format!("{} est déjà dans la bibliothèque.", deja.name));
    }
    Ok(AppInfo {
        id: identifiant(repo.as_deref().or(adresse.as_deref()).unwrap_or_default(), prises),
        name: nom,
        tagline: repo.clone().or_else(|| adresse.clone()).unwrap_or_default(),
        description: String::new(),
        kind: if repo.is_some() { Kind::Release } else { Kind::Web },
        repo,
        url: adresse,
        icon: None,
        added: true,
        restore: None,
    })
}

/// « XenarisSaaS/XenSecure » → « xenarissaas-xensecure », puis -2, -3… si le nom est pris.
fn identifiant(source: &str, prises: &[AppInfo]) -> String {
    let source = source.split_once("://").map_or(source, |(_, reste)| reste).to_ascii_lowercase();
    let mots: Vec<_> = source.split(|c: char| !c.is_ascii_alphanumeric()).filter(|m| !m.is_empty()).collect();
    let mut base = mots.join("-");
    base.truncate(50); // que de l'ASCII : aucun caractère coupé en deux
    let base = if base.is_empty() { "site" } else { base.trim_end_matches('-') };
    let libre = |id: &String| prises.iter().all(|a| a.id != *id);
    std::iter::once(base.to_owned()).chain((2..).map(|n| format!("{base}-{n}"))).find(libre).expect("la suite ne finit pas")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_valide() {
        let catalogue = Catalogue::embarque();
        let fiches = catalogue.fiches();
        assert_eq!(fiches.iter().map(|(a, _)| a.id.as_str()).collect::<Vec<_>>(), ["xensecure", "faststage", "xensecure-serveur"]);
        assert_eq!(fiches.len(), catalogue.apps.len(), "aucune ligne écartée");
    }

    #[test]
    fn catalogue_lu_avec_prudence() {
        let ligne = |id: &str, depot: &str| serde_json::json!({ "id": id, "name": "A", "tagline": "", "description": "", "kind": "release", "repo": depot });
        let mut masquee = ligne("c", "a/c");
        masquee["hidden"] = true.into();
        masquee["nouveau"] = "champ d'une version suivante".into();
        let apps = vec![ligne("a", "a/a"), ligne("a", "pirate/a"), ligne("../b", "a/b"), Value::Null, ligne("d", "a/../d"), masquee];
        let vues: Vec<_> = Catalogue { apps, ..Catalogue::default() }.fiches().into_iter().map(|(a, montree)| (a.id, a.repo.unwrap(), montree)).collect();
        assert_eq!(vues, [("a".to_owned(), "a/a".to_owned(), true), ("c".to_owned(), "a/c".to_owned(), false)]);
    }

    #[test]
    fn adresses_acceptees() {
        for adresse in [
            "https://github.com/XenarisSaaS/XenSecure",
            "  github.com/XenarisSaaS/XenSecure  ",
            "http://www.github.com/XenarisSaaS/XenSecure.git",
            "https://github.com/XenarisSaaS/XenSecure/releases/tag/v1?a=b#c",
        ] {
            let app = lire_adresse(adresse, &[]).unwrap();
            assert_eq!((app.kind, app.repo.as_deref(), app.id.as_str()), (Kind::Release, Some("XenarisSaaS/XenSecure"), "xenarissaas-xensecure"), "{adresse}");
            assert!(app.added && valide(&app));
        }
        for (adresse, id, url) in [
            ("exemple.fr", "exemple-fr", "https://exemple.fr/"),
            ("http://192.168.1.10:8123", "192-168-1-10-8123", "http://192.168.1.10:8123/"),
            ("http://nas:5000/photos", "nas-5000-photos", "http://nas:5000/photos"),
            ("https://été.fr/x", "xn-t-9ja6b-fr-x", ""),
        ] {
            let app = lire_adresse(adresse, &[]).unwrap();
            assert_eq!(app.kind, Kind::Web);
            assert!(valide(&app), "{adresse}");
            if !url.is_empty() {
                assert_eq!((app.id.as_str(), app.url.as_deref()), (id, Some(url)));
            }
        }
    }

    #[test]
    fn adresses_refusees() {
        for adresse in [
            "",
            "   ",
            "bonjour",
            "localhost:3000",
            "javascript:alert(1)",
            "javascript://exemple.fr/%0aalert(1)",
            "file:///etc/passwd",
            "ftp://exemple.fr",
            "https://",
            "https://github.com",
            "https://github.com/XenarisSaaS",
            "https://github.com/../..",
            "https://github.com/a%2Fb/c",
            "https://github.com/a/b%20c",
            "https://github.com@ailleurs.fr/a/b",
            "https://moi:secret@exemple.fr",
            "https://exemple.fr/a b",
            "https://exemple.fr/\u{7}",
            "/etc/passwd",
            "C:\\Windows\\notepad.exe",
        ] {
            assert!(lire_adresse(adresse, &[]).is_err(), "{adresse:?} aurait dû être refusée");
        }
        assert!(lire_adresse(&format!("https://exemple.fr/{}", "a".repeat(2000)), &[]).is_err());
    }

    #[test]
    fn ni_doublon_ni_identifiant_pris() {
        let premiere = lire_adresse("https://github.com/a/b.c", &[]).unwrap();
        assert!(lire_adresse("github.com/A/B.C", std::slice::from_ref(&premiere)).unwrap_err().contains("déjà"));
        let autre = lire_adresse("https://github.com/a/b-c", std::slice::from_ref(&premiere)).unwrap();
        assert_eq!((premiere.id.as_str(), autre.id.as_str()), ("a-b-c", "a-b-c-2"));
    }

    #[test]
    fn ajouts_relus_avec_prudence() {
        let bonne = serde_json::to_value(lire_adresse("github.com/a/b", &[]).unwrap()).unwrap();
        let modifiee = |cle: &str, valeur: &str| {
            let mut copie = bonne.clone();
            copie[cle] = valeur.into();
            copie
        };
        let lignes = vec![
            bonne.clone(),
            Value::Null,
            "texte".into(),
            modifiee("id", "../ailleurs"),
            modifiee("id", ""),
            modifiee("repo", "a/../b"),
            modifiee("repo", "a/.."),
            modifiee("kind", "docker"),
            modifiee("kind", "web"),
        ];
        assert_eq!(ajoutees(lignes).len(), 1);
    }
}
