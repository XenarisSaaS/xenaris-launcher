//! Le catalogue commun et le compte GitHub, avec un faux GitHub qui tient les deux.

use super::scenarios::{coffre_en_memoire, dehors, etat, fini};
use super::*;
use crate::contrat::Connection;
use crate::essais::{Serveur, attendre, reponse, script, sha256};
use serde_json::{Value, json};
use tauri::async_runtime::block_on;

const DEPOT: &str = "xenaris/launcher";
const PREMIER: &str = "ghu_0123456789abcdefPREMIER";
const SECOND: &str = "ghu_0123456789abcdefSECOND";
const SUITE: &str = "ghr_0123456789abcdefSUITE";
const PROGRAMME: &[u8] = b"#!/bin/sh\nexit 0\n";

struct Faux {
    catalogue: Value,
    /// Les jetons que GitHub accepte, et si leur compte peut écrire dans le dépôt.
    comptes: Vec<(&'static str, bool)>,
    /// Combien de fois répondre « pas encore tapé ».
    attente: u32,
    /// Ce que GitHub répond à la place, pour une adresse : le code, et ses en-têtes.
    panne: Option<(&'static str, &'static str, &'static str)>,
    /// Le renouvellement prend son temps.
    lent: Duration,
}

struct Monde {
    dossier: tempfile::TempDir,
    serveur: Serveur,
    faux: Arc<Mutex<Faux>>,
    coffre: Arc<Coffre>,
    suite: Arc<Coffre>,
    comptes: Arc<Mutex<Vec<Option<String>>>>,
}

fn ligne(id: &str, depot: &str) -> Value {
    json!({ "id": id, "name": id.to_uppercase(), "tagline": "", "description": "", "kind": "release", "repo": depot })
}

impl Monde {
    fn new(catalogue: Value) -> Self {
        let faux = Arc::new(Mutex::new(Faux { catalogue, comptes: vec![(PREMIER, true)], attente: 1, panne: None, lent: Duration::ZERO }));
        let source = faux.clone();
        let serveur = Serveur::new(move |demande, vers| {
            let mut faux = source.lock().unwrap();
            let donne = demande.lines().find_map(|l| l.strip_prefix("authorization: bearer "));
            let compte = faux.comptes.iter().find(|(jeton, _)| Some(jeton.to_lowercase().as_str()) == donne).copied();
            if let Some((_, code, en_tetes)) = faux.panne.filter(|(chemin, ..)| demande.split(' ').nth(1) == Some(chemin)) {
                return reponse(vers, code, en_tetes, b"{}");
            }
            if donne.is_some() && compte.is_none() {
                return reponse(vers, "401 Unauthorized", "", b"{}");
            }
            let mut dire = |valeur: Value| reponse(vers, "200 OK", "", valeur.to_string().as_bytes());
            match demande.lines().next().unwrap().trim_end_matches(" HTTP/1.1") {
                "GET /user" if compte.is_some() => dire(json!({ "login": "gabin" })),
                "GET /repos/xenaris/launcher" => dire(json!({ "permissions": { "push": compte.is_some_and(|(_, admin)| admin) } })),
                "GET /repos/xenaris/launcher/contents/catalogue.json" => {
                    let contenu = faux.catalogue.to_string();
                    let etag = format!("\"{}\"", sha256(contenu.as_bytes()));
                    if demande.contains(&format!("if-none-match: {etag}")) {
                        return reponse(vers, "304 Not Modified", "", b"");
                    }
                    reponse(vers, "200 OK", &format!("ETag: {etag}\r\n"), contenu.as_bytes());
                }
                "PUT /repos/xenaris/launcher/contents/catalogue.json" if compte.is_some_and(|(_, admin)| admin) => {
                    faux.catalogue = serde_json::from_str::<Value>(demande.lines().last().unwrap()).unwrap()["content"].clone();
                    dire(json!({}));
                }
                "POST /login/device/code" => {
                    assert!(demande.ends_with(r#"{"client_id":"Iv23abc"}"#));
                    let page = format!("http://{}/login/device", demande.lines().find_map(|l| l.strip_prefix("host: ")).unwrap());
                    dire(json!({ "device_code": "secret", "user_code": "ABCD-1234", "verification_uri": page, "expires_in": 900, "interval": 0 }));
                }
                "POST /login/oauth/access_token" if demande.contains("refresh_token") => {
                    let (bon, lent) = (demande.contains(SUITE), faux.lent);
                    std::thread::sleep(lent);
                    faux.comptes = vec![(SECOND, true)];
                    dire(if bon { json!({ "access_token": SECOND, "refresh_token": SUITE }) } else { json!({ "error": "bad_refresh_token" }) });
                }
                "POST /login/oauth/access_token" if faux.attente > 0 => {
                    faux.attente -= 1;
                    dire(json!({ "error": "authorization_pending" }));
                }
                "POST /login/oauth/access_token" => dire(json!({ "access_token": PREMIER, "refresh_token": SUITE })),
                "GET /repos/a/une/releases/latest" => {
                    let nom = format!("une-linux-{}.AppImage", std::env::consts::ARCH);
                    let empreinte = format!("sha256:{}", sha256(PROGRAMME));
                    dire(json!({ "tag_name": "v1.0.0", "assets": [{ "id": 1, "name": nom, "size": PROGRAMME.len(), "digest": empreinte }] }));
                }
                "GET /repos/a/une/releases/assets/1" => reponse(vers, "200 OK", "", PROGRAMME),
                _ => reponse(vers, "404 Not Found", "", b"{}"),
            }
        });
        let (coffre, suite) = (coffre_en_memoire(crate::coffre::JETON), coffre_en_memoire(crate::coffre::SUITE));
        Self { dossier: tempfile::tempdir().unwrap(), serveur, faux, coffre, suite, comptes: Arc::default() }
    }

    fn moteur(&self) -> Arc<Moteur> {
        self.moteur_vers(&self.serveur.adresse)
    }

    fn moteur_vers(&self, api: &str) -> Arc<Moteur> {
        let (donnees, comptes) = (self.dossier.path().join("donnees"), self.comptes.clone());
        let prevenir = Box::new(move |evenement| {
            if let Evenement::Compte(echec) = evenement {
                comptes.lock().unwrap().push(echec);
            }
        });
        let dehors = dehors(&donnees, api, self.coffre.clone(), prevenir, Box::new(|_| {}));
        Moteur::ouvrir(donnees, Dehors { catalogue: Some(DEPOT.into()), suite: self.suite.clone(), ..dehors }).unwrap()
    }

    fn publier(&self, apps: Value) {
        self.faux.lock().unwrap().catalogue["apps"] = apps;
    }
}

fn ids(moteur: &Moteur) -> Vec<String> {
    moteur.liste().into_iter().map(|a| a.info.id).collect()
}

#[test]
fn catalogue_change_partout_sans_rien_perdre() {
    let monde = Monde::new(json!({ "apps": [ligne("une", "a/une"), ligne("deux", "a/deux")] }));
    let moteur = monde.moteur();
    assert_eq!(ids(&moteur), ["xensecure", "faststage", "xensecure-serveur"], "avant la première réponse : la copie embarquée");
    block_on(moteur.relire_catalogue()).unwrap();
    assert_eq!(ids(&moteur), ["une", "deux"]);
    block_on(moteur.ajouter("github.com/a/perso")).unwrap_err(); // introuvable
    block_on(moteur.ajouter("exemple.fr")).unwrap();
    moteur.installer("une").unwrap();
    assert_eq!(fini(&moteur, "une").status, Status::Ready);

    // Retirée, masquée, ajoutée : « une » reste parce qu'elle est installée ici.
    let mut masquee = ligne("deux", "a/deux");
    masquee["hidden"] = true.into();
    monde.publier(json!([masquee, ligne("trois", "a/trois")]));
    block_on(moteur.actualiser_catalogue()).unwrap();
    assert_eq!(ids(&moteur), ["trois", "une", "exemple-fr"]);
    assert_eq!(etat(&moteur, "une").status, Status::Ready);

    // Le catalogue change encore, puis le launcher se rouvre hors ligne : rien n'est perdu.
    monde.publier(json!([ligne("trois", "a/trois"), ligne("quatre", "a/quatre")]));
    block_on(moteur.relire_catalogue()).unwrap();
    drop(moteur);
    let moteur = monde.moteur_vers("http://127.0.0.1:1/");
    assert!(block_on(moteur.relire_catalogue()).is_err());
    assert_eq!(ids(&moteur), ["trois", "quatre", "une", "exemple-fr"]);
    assert_eq!(etat(&moteur, "une").status, Status::Ready);

    // Désinstallée, elle n'a plus de raison d'être là.
    block_on(moteur.desinstaller("une")).unwrap();
    assert_eq!(ids(&moteur), ["trois", "quatre", "exemple-fr"]);
    drop(moteur);
    assert_eq!(ids(&monde.moteur()), ["trois", "quatre", "exemple-fr"]);
}

#[test]
fn catalogue_abime_ou_repris() {
    let monde = Monde::new(json!({ "apps": [ligne("une", "a/une")] }));
    let moteur = monde.moteur();
    block_on(moteur.relire_catalogue()).unwrap();
    monde.faux.lock().unwrap().catalogue = json!("pas un catalogue");
    assert!(matches!(block_on(moteur.relire_catalogue()), Err(Erreur::Reponse(_))));
    monde.faux.lock().unwrap().catalogue = json!({});
    assert!(matches!(block_on(moteur.relire_catalogue()), Err(Erreur::Reponse(_))));
    assert_eq!(ids(&moteur), ["une"]);
    // Ajoutée par l'utilisateur, puis publiée par l'administrateur : une seule fois, et plus retirable.
    block_on(moteur.ajouter("exemple.fr")).unwrap();
    let site = json!({ "id": "exemple-fr", "name": "Exemple", "tagline": "", "description": "", "kind": "web", "url": "https://exemple.fr/" });
    monde.faux.lock().unwrap().catalogue = json!({ "apps": [site] });
    block_on(moteur.relire_catalogue()).unwrap();
    assert_eq!(moteur.liste().iter().map(|a| (a.info.name.as_str(), a.info.added)).collect::<Vec<_>>(), [("Exemple", false)]);
    assert!(moteur.retirer("exemple-fr").unwrap_err().contains("catalogue"));
}

#[test]
fn se_connecter_par_code_puis_renouveler() {
    let monde = Monde::new(json!({ "connexion": "Iv23abc", "apps": [] }));
    let moteur = monde.moteur();
    block_on(moteur.relire_catalogue()).unwrap();
    let demande = block_on(moteur.connecter()).unwrap();
    assert_eq!(demande, Connection { code: Some("ABCD-1234".into()), page: Some("login/device".into()) });
    attendre(|| monde.comptes.lock().unwrap().len() == 2); // le compte, puis la fin de la connexion
    assert!(monde.comptes.lock().unwrap().iter().all(Option::is_none));
    assert_eq!(moteur.compte(), Some(Account { login: "gabin".into(), admin: true }));
    assert_eq!((monde.coffre.jeton().as_deref(), monde.suite.jeton().as_deref()), (Some(PREMIER), Some(SUITE)));

    // Huit heures plus tard, GitHub ne veut plus du premier jeton : personne ne s'en aperçoit.
    monde.faux.lock().unwrap().comptes.clear();
    block_on(moteur.reconnaitre()).unwrap();
    assert_eq!(monde.coffre.jeton().as_deref(), Some(SECOND));
    assert!(moteur.compte().is_some());

    // GitHub en panne, ou trop de demandes : on reste connecté.
    monde.faux.lock().unwrap().comptes.clear();
    monde.faux.lock().unwrap().panne = Some(("/login/oauth/access_token", "503 Service Unavailable", ""));
    assert!(matches!(block_on(moteur.reconnaitre()), Err(Erreur::Reponse(_))));
    monde.faux.lock().unwrap().comptes.push((SECOND, true));
    monde.faux.lock().unwrap().panne = Some(("/user", "403 Forbidden", "X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 1\r\n"));
    assert!(matches!(block_on(moteur.reconnaitre()), Err(Erreur::Limite { .. })));
    assert!(moteur.compte().is_some() && monde.coffre.jeton().is_some());
    monde.faux.lock().unwrap().panne = None;

    // Il se déconnecte pendant un renouvellement : la réponse en retard ne le reconnecte pas.
    monde.faux.lock().unwrap().comptes.clear();
    monde.faux.lock().unwrap().lent = Duration::from_millis(400);
    let (en_vol, autre) = (moteur.clone(), moteur.clone());
    let en_vol = std::thread::spawn(move || block_on(en_vol.reconnaitre()));
    std::thread::sleep(Duration::from_millis(150));
    block_on(autre.enregistrer_jeton(String::new())).unwrap();
    let _ = en_vol.join().unwrap();
    assert_eq!((monde.coffre.jeton(), monde.suite.jeton()), (None, None));
    monde.coffre.enregistrer(SECOND).unwrap();

    // Déconnecté depuis GitHub : le launcher le dit, et l'administration se ferme.
    monde.suite.enregistrer("").unwrap();
    monde.faux.lock().unwrap().comptes.clear();
    assert_eq!(block_on(moteur.reconnaitre()), Err(Erreur::JetonRefuse));
    assert_eq!(moteur.compte(), None);
    // Ce qui est public reste lisible, sans jeton : le catalogue, et les mises à jour du launcher.
    block_on(moteur.actualiser_catalogue()).unwrap();
    assert!(monde.coffre.jeton().is_some() && block_on(moteur.github.derniere("a/une")).is_ok());

    // Aucun de ces secrets dans les fichiers.
    for fichier in ["catalogue.json", "compte.json", "versions.json"] {
        let contenu = fs::read_to_string(monde.dossier.path().join("donnees").join(fichier)).unwrap_or_default();
        assert!(!contenu.contains("0123456789abcdef"), "{fichier}");
    }
}

#[test]
fn se_connecter_sans_code() {
    let monde = Monde::new(json!({ "apps": [] }));
    let moteur = monde.moteur();
    block_on(moteur.relire_catalogue()).unwrap();
    let page = block_on(moteur.connecter()).unwrap();
    assert!(page.code.is_none() && page.page.as_deref().is_some_and(|p| moteur.page_github(p).is_ok()));
    assert!(block_on(moteur.enregistrer_jeton("ghp_0123456789abcdefFAUX".into())).unwrap_err().contains("n’accepte pas"));
    assert_eq!(monde.coffre.jeton(), None);
    // Un ami invité à lire seulement : connecté, pas administrateur.
    monde.faux.lock().unwrap().comptes = vec![(SECOND, false)];
    block_on(moteur.enregistrer_jeton(SECOND.into())).unwrap();
    assert_eq!(moteur.compte(), Some(Account { login: "gabin".into(), admin: false }));
    block_on(moteur.enregistrer_jeton(String::new())).unwrap();
    assert_eq!((moteur.compte(), monde.coffre.jeton()), (None, None));
    // GitHub CLI connecté sur l'ordinateur : un clic suffit.
    script(monde.dossier.path(), "gh", &format!("[ \"$*\" = 'auth token --hostname github.com' ] && echo {SECOND}"));
    assert_eq!(block_on(moteur.connecter()).unwrap(), Connection::default());
    assert!(moteur.compte().is_some());
}

#[test]
fn administrer_depuis_l_interface() {
    let monde = Monde::new(json!({ "apps": [] }));
    let moteur = monde.moteur();
    let ajout = || Some(json!({ "content": { "apps": [ligne("une", "a/une")] } }));
    let ecrire = |chemin: &str| block_on(moteur.demander_a_github("PUT", chemin, ajout()));
    assert_eq!(ecrire("repos/xenaris/launcher/contents/catalogue.json").unwrap_err(), "GitHub t’a déconnecté. Reconnecte-toi dans les réglages.");
    block_on(moteur.enregistrer_jeton(PREMIER.into())).unwrap();
    assert!(ecrire("repos/xenaris/launcher/collaborators/pirate").is_err());
    assert!(ecrire("repos/xenaris/launcher/contents/src-tauri/src/lib.rs").is_err());
    assert_eq!(ecrire("repos/xenaris/launcher/contents/catalogue.json").unwrap().status, 200);
    block_on(moteur.actualiser_catalogue()).unwrap();
    assert_eq!(ids(&moteur), ["une"]);
    for page in ["/pirate.example", "@pirate.example", "a b", "\\pirate"] {
        assert!(moteur.page_github(page).is_err(), "{page}");
    }
    // Ce que l'interface reçoit n'a jamais le jeton.
    let recu = format!("{:?}", ecrire("repos/xenaris/launcher/contents/catalogue.json"));
    assert!(!recu.contains("0123456789abcdef"));
}
