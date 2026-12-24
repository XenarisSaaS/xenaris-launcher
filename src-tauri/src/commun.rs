//! Ce qui est commun à tous les launchers : le catalogue que l'administrateur tient sur GitHub, et le compte qui dit qui l'est.

use super::*;
use crate::bibliotheque::Catalogue;
use crate::contrat::{Account, Connection, GithubReply};
use crate::github::PAGE_DU_JETON;
use serde_json::Value;

/// La dernière copie du catalogue, relue à l'ouverture : la bibliothèque s'affiche même hors ligne.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Copie {
    etag: String,
    pub catalogue: Catalogue,
    /// Retirées ou masquées par l'administrateur, mais encore installées ici : on doit pouvoir les ouvrir et les désinstaller.
    gardees: Vec<Value>,
}

impl Copie {
    /// Celle du disque ; sinon, celle livrée avec le launcher.
    pub fn lire(dossier: &Path) -> Self {
        donnees::lire::<Option<Self>>(&dossier.join("catalogue.json")).unwrap_or_else(|| Self { catalogue: Catalogue::embarque(), ..Self::default() })
    }

    /// Les applications à montrer, dans l'ordre du catalogue.
    pub fn apps(&self, installee: impl Fn(&str) -> bool) -> Vec<AppInfo> {
        let mut apps: Vec<_> = self.catalogue.fiches().into_iter().filter(|(info, montree)| *montree || installee(&info.id)).map(|(info, _)| info).collect();
        let gardees = Catalogue { apps: self.gardees.clone(), ..Catalogue::default() };
        for (info, _) in gardees.fiches() {
            if installee(&info.id) && apps.iter().all(|autre| autre.id != info.id) {
                apps.push(info);
            }
        }
        apps
    }
}

impl Moteur {
    pub fn compte(&self) -> Option<Account> {
        self.memoire.lock().unwrap().compte.clone()
    }

    pub fn depot_du_catalogue(&self) -> Option<&str> {
        self.dehors.catalogue.as_deref()
    }

    /// Relit le catalogue commun. Injoignable, privé ou abîmé : on garde la copie d'avant.
    pub async fn relire_catalogue(&self) -> Result<(), Erreur> {
        let Some(depot) = &self.dehors.catalogue else { return Ok(()) };
        let etag = self.memoire.lock().unwrap().copie.etag.clone();
        let Some((etag, contenu)) = self.github.fichier(depot, "catalogue.json", &etag).await? else { return Ok(()) };
        let catalogue = serde_json::from_slice::<Catalogue>(&contenu).map_err(|e| Erreur::Reponse(format!("catalogue.json : {e}")))?;
        self.adopter(etag, catalogue);
        Ok(())
    }

    /// Après une modification de l'administrateur : tout de suite, et ce qui vient d'être ajouté est cherché dans la foulée.
    pub async fn actualiser_catalogue(self: &Arc<Self>) -> Result<(), String> {
        self.relire_catalogue().await.map_err(|e| Problem::from(e).message)?;
        let moteur = self.clone();
        spawn(async move { moteur.chercher().await });
        Ok(())
    }

    fn adopter(&self, etag: String, catalogue: Catalogue) {
        {
            let mut memoire = self.memoire.lock().unwrap();
            let avant = std::mem::take(&mut memoire.copie);
            let gardees = avant.catalogue.apps.into_iter().chain(avant.gardees);
            memoire.copie = Copie { etag, catalogue, gardees: gardees.collect() };
            self.ranger_les_apps(&mut memoire);
        }
        (self.dehors.prevenir)(Evenement::Liste);
    }

    /// Une application retirée du catalogue quitte la bibliothèque dès qu'elle n'est plus installée.
    pub(super) fn oublier_les_gardees(&self) {
        {
            let mut memoire = self.memoire.lock().unwrap();
            let montrees = memoire.copie.apps(|id| memoire.apps.iter().any(|(info, s)| info.id == id && s.sert()));
            if memoire.apps.iter().all(|(info, _)| info.added || montrees.iter().any(|m| m.id == info.id)) {
                return;
            }
            self.ranger_les_apps(&mut memoire);
        }
        (self.dehors.prevenir)(Evenement::Liste);
    }

    /// Recompose la bibliothèque : le catalogue, puis les ajouts personnels. Ce qui est en cours sur une application continue.
    fn ranger_les_apps(&self, memoire: &mut Memoire) {
        let mut suivis: Vec<_> = std::mem::take(&mut memoire.apps);
        let mut infos = memoire.copie.apps(|id| suivis.iter().any(|(info, s)| info.id == id && s.sert()));
        let ids: BTreeSet<_> = infos.iter().map(|i| i.id.clone()).collect();
        // Ne garder que ce qui sert encore, une fois chacune.
        let mut vues = BTreeSet::new();
        let publiees: BTreeSet<_> = memoire.copie.catalogue.fiches().into_iter().map(|(info, _)| info.id).collect();
        memoire.copie.gardees.retain(|ligne| {
            let id = ligne["id"].as_str().unwrap_or_default();
            ids.contains(id) && !publiees.contains(id) && vues.insert(id.to_owned())
        });
        infos.extend(suivis.iter().map(|(info, _)| info).filter(|info| info.added && !ids.contains(&info.id)).cloned());
        memoire.apps = infos
            .into_iter()
            .map(|info| {
                let mut suivi = suivis.iter().position(|(ancienne, _)| ancienne.id == info.id).map(|i| suivis.swap_remove(i));
                if suivi.as_ref().is_none_or(|(ancienne, _)| ancienne.repo != info.repo) {
                    let derniere = info.repo.as_deref().and_then(|depot| self.github.connue(depot));
                    suivi.get_or_insert_with(|| (info.clone(), Suivi::default())).1.derniere = derniere;
                }
                (info, suivi.expect("créé à la ligne d’avant").1)
            })
            .collect();
        self.github.connexion_par_code(&memoire.copie.catalogue.connexion);
        let _ = donnees::ecrire(&self.dossier.join("catalogue.json"), &Some(&memoire.copie)); // un cache : sans lui, on redemande
        let _ = self.ecrire_liste(memoire.apps.iter().map(|(info, _)| info)); // un ajout personnel que le catalogue a repris n'en est plus un
    }

    // ---------------------------------------------------------------- Le compte

    /// Demande à GitHub qui est connecté. Hors ligne : ce qu'on savait reste vrai.
    pub async fn reconnaitre(&self) -> Result<(), Erreur> {
        let connu = if self.a_un_jeton().await {
            match self.github.compte(self.depot_du_catalogue()).await {
                Ok(compte) => Some(compte),
                Err(Erreur::JetonRefuse) => {
                    self.retenir_compte(None);
                    return Err(Erreur::JetonRefuse);
                }
                Err(erreur) => return Err(erreur),
            }
        } else {
            None
        };
        self.retenir_compte(connu);
        Ok(())
    }

    fn retenir_compte(&self, compte: Option<Account>) {
        let change = {
            let mut memoire = self.memoire.lock().unwrap();
            let change = memoire.compte != compte;
            memoire.compte = compte;
            let _ = donnees::ecrire(&self.dossier.join("compte.json"), &memoire.compte);
            change
        };
        if change {
            (self.dehors.prevenir)(Evenement::Compte(None));
        }
    }

    /// « Se connecter avec GitHub » : la session de GitHub CLI si l'ordinateur en a une, sinon un code, sinon un jeton à coller.
    pub async fn connecter(self: &Arc<Self>) -> Result<Connection, String> {
        self.dehors.coffre.reessayer();
        let gh = self.dehors.gh.clone();
        if let Some(jeton) = a_part(move || Ok(crate::systeme::jeton_de_gh(&gh))).await.map_err(message)?
            && self.enregistrer_jeton(jeton).await.is_ok()
        {
            return Ok(Connection::default());
        }
        if self.memoire.lock().unwrap().copie.catalogue.connexion.is_empty() {
            return Ok(Connection { code: None, page: Some(PAGE_DU_JETON.into()) });
        }
        let code = self.github.demander_code().await.map_err(|e| Problem::from(e).message)?;
        let (arret, mut arrete) = watch::channel(false);
        *self.attente.lock().unwrap() = Some(arret); // un code précédent n'est plus attendu
        let (moteur, a_taper) = (self.clone(), Connection { code: Some(code.user_code.clone()), page: Some(code.verification_uri.clone()) });
        spawn(async move {
            let fin = tokio::select! {
                biased; // abandonnée : même si le code vient d'être tapé
                () = demande(&mut arrete) => return,
                fin = moteur.github.attendre_le_code(&code) => fin,
            };
            let fin = match fin {
                Ok(()) => moteur.apres_connexion().await.map_err(|e| Problem::from(e).message),
                Err(probleme) => Err(probleme.message),
            };
            (moteur.dehors.prevenir)(Evenement::Compte(fin.err()));
        });
        Ok(a_taper)
    }

    pub fn abandonner_connexion(&self) {
        self.attente.lock().unwrap().take();
    }

    /// Un jeton vient d'arriver : à qui est-il ? Puis chercher tout de suite avec lui : une application privée apparaît sans attendre.
    async fn apres_connexion(self: &Arc<Self>) -> Result<(), Erreur> {
        self.reconnaitre().await?;
        let moteur = self.clone();
        spawn(async move { moteur.chercher().await });
        Ok(())
    }

    /// Enregistre un jeton collé. Vide : déconnecte.
    pub async fn enregistrer_jeton(self: &Arc<Self>, jeton: String) -> Result<(), String> {
        self.abandonner_connexion();
        let garder = |jeton: String| {
            let moteur = self.clone();
            a_part(move || moteur.github.garder(&jeton).map_err(Echec::Probleme))
        };
        garder(jeton).await.map_err(message)?;
        match self.apres_connexion().await {
            Err(Erreur::JetonRefuse) => {
                let _ = garder(String::new()).await;
                Err("GitHub n’accepte pas ce jeton. Vérifie que tu l’as copié en entier, ou crées-en un nouveau.".into())
            }
            fin => fin.map_err(|e| Problem::from(e).message), // hors ligne : gardé, il servira à la prochaine recherche
        }
    }

    /// Une demande de la page Administration (github.rs dit lesquelles sont permises).
    pub async fn demander_a_github(&self, methode: &str, chemin: &str, corps: Option<Value>) -> Result<GithubReply, String> {
        let (status, body) = self.github.appeler(methode, chemin, corps, self.depot_du_catalogue()).await.map_err(|e| Problem::from(e).message)?;
        Ok(GithubReply { status, body })
    }

    /// Une page de GitHub, dans le navigateur.
    pub fn page_github(&self, chemin: &str) -> Result<(), String> {
        if chemin.starts_with('/') || !chemin.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_./?=&%,+:[]".contains(&c)) {
            return Err("Cette page n’est pas reconnue.".into());
        }
        (self.dehors.navigateur)(&format!("{}{chemin}", crate::github::SITE));
        Ok(())
    }
}
