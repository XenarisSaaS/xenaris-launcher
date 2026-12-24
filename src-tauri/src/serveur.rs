//! Les applications Docker : installées, ouvertes, et mises à jour sans attendre qu'on les éteigne.
//!
//! Une mise à jour note les images qui marchent, télécharge les nouvelles, puis remplace les conteneurs : la coupure dure quelques secondes.
//! Si la nouvelle version ne tient pas, la précédente revient avec ses images et, quand l'application sait les remettre, ses données d'avant.
//! Chaque étape est écrite dans la fiche avant de commencer (`Chantier`) : coupée, la mise à jour est finie à la prochaine occasion.

use super::*;
use crate::docker::{Conteneur, Projet};

impl Moteur {
    fn projet(&self, info: &AppInfo, posee: &Posee) -> Result<Projet, Echec> {
        let place = self.place(&info.id);
        Ok(Projet { docker: self.dehors.docker.clone(), id: info.id.clone(), dossier: place.projet()?, compose: place.programme(posee) })
    }

    /// Range compose.yaml, reçu et vérifié, dans le dossier de sa version.
    fn ranger(&self, info: &AppInfo, numero: String, recu: &Path) -> Result<Posee, Echec> {
        let place = self.place(&info.id);
        let dossier = place.nouveau(&numero)?;
        fs::rename(recu, place.chemin(&dossier).join(COMPOSE))?;
        let bytes = installation::taille(&place.chemin(&dossier));
        Ok(Posee { version: numero, at: donnees::maintenant(), bytes, dossier, programme: COMPOSE.into(), images: Vec::new() })
    }

    pub(super) async fn installer_serveur(
        self: &Arc<Self>,
        info: &AppInfo,
        numero: String,
        recu: PathBuf,
        annule: &watch::Receiver<bool>,
    ) -> Result<(), Echec> {
        let posee = self.ranger(info, numero, &recu)?;
        let (projet, moteur, annule) = (self.projet(info, &posee)?, self.clone(), annule.clone());
        a_part(move || {
            let faite = projet.installer(&annule).and_then(|()| moteur.sceller(&projet.id));
            if faite.is_err() {
                let _ = projet.docker.retirer(&projet.id); // des conteneurs à moitié créés garderaient le port
            }
            faite
        })
        .await?;
        etape!("remplie");
        self.enregistrer(&info.id, Fiche { actuelle: posee, precedente: None, refusee: None, chantier: None })?;
        self.changer(&info.id, |s| s.tourne = true);
        Ok(())
    }

    pub(super) async fn remplacer_serveur(
        self: &Arc<Self>,
        info: &AppInfo,
        numero: String,
        recu: PathBuf,
        ancienne: Fiche,
        annule: &watch::Receiver<bool>,
    ) -> Result<(), Echec> {
        let (docker, id) = (self.dehors.docker.clone(), info.id.clone());
        let conteneurs = a_part(move || docker.conteneurs(&id)).await?;
        let tournait = conteneurs.iter().any(Conteneur::tourne);
        // L'adresse ne juge la nouvelle version que si elle répondait avant : l'utilisateur a pu changer le port dans son `.env`.
        let adresse = !tournait || self.repond(info).await;

        let nouvelle = self.ranger(info, numero, &recu)?;
        let mut avant = ancienne;
        // Une version jamais démarrée attend déjà : c'est la précédente qui a marché, et ses images sont déjà notées.
        if avant.precedente.is_none() {
            avant.actuelle.images = images(&conteneurs);
            avant.chantier = Some(Chantier::Images);
            self.enregistrer(&info.id, avant.clone())?;
        }
        etape!("images-notees");
        let (projet, moteur, annule) = (self.projet(info, &nouvelle)?, self.clone(), annule.clone());
        let recues = a_part(move || projet.telecharger(&annule).and_then(|()| moteur.sceller(&projet.id))).await;
        etape!("images-recues");
        if let Err(echec) = recues {
            self.reprendre_serveur(info).await?; // rend leurs noms aux images d'avant
            return Err(echec);
        }

        let eteinte = avant.refusee.as_ref().is_some_and(|r| r.eteinte);
        let chantier = (tournait || eteinte).then_some(Chantier::Essai);
        let precedente = avant.precedente.or(Some(avant.actuelle));
        self.enregistrer(&info.id, Fiche { actuelle: nouvelle, precedente, refusee: None, chantier })?;
        etape!("basculee");
        // Éteinte par l'utilisateur, elle le reste : l'essai se fera quand il l'ouvrira.
        if chantier.is_some() { self.essayer(info, adresse).await } else { Ok(()) }
    }

    /// Finit ce qu'une coupure a laissé en route. Sans chantier : ne fait rien.
    pub(super) async fn reprendre_serveur(self: &Arc<Self>, info: &AppInfo) -> Result<(), Echec> {
        let Some(fiche) = self.fiche(&info.id) else { return Ok(()) };
        match fiche.chantier {
            None => Ok(()),
            Some(Chantier::Images) => {
                let (docker, images) = (self.dehors.docker.clone(), fiche.actuelle.images.clone());
                a_part(move || docker.nommer(&images)).await?;
                self.enregistrer(&info.id, Fiche { actuelle: Posee { images: Vec::new(), ..fiche.actuelle }, chantier: None, ..fiche })
            }
            Some(Chantier::Essai) => self.essayer(info, true).await,
            Some(Chantier::Retour) => self.retourner(info, "La mise à jour a été coupée pendant le retour.".into(), true).await,
        }
    }

    /// La même chose sans que personne ne l'ait demandé, à l'ouverture du launcher. Docker éteint : ce sera pour plus tard, sans se plaindre.
    pub(super) fn reprendre_a_part(self: &Arc<Self>, id: &str) {
        if self.fiche(id).is_none_or(|f| f.chantier.is_none()) {
            return;
        }
        if let Ok((info, reservation)) = self.reserver(id, true, |_, _| Ok(())) {
            let moteur = self.clone();
            spawn(async move {
                let _ = moteur.sceller(&info.id);
                let docker = moteur.dehors.docker.clone();
                let fin = if a_part(move || docker.pret()).await.is_ok() { moteur.reprendre_serveur(&info).await } else { Ok(()) };
                moteur.ranger_la_place(&info.id).await;
                reservation.finir(fin);
            });
        }
    }

    /// Démarre la version de la fiche, et la garde si elle tient. Sinon, la précédente revient.
    async fn essayer(self: &Arc<Self>, info: &AppInfo, adresse: bool) -> Result<(), Echec> {
        let Some(fiche) = self.fiche(&info.id) else { return Ok(()) };
        let (projet, limite) = (self.projet(info, &fiche.actuelle)?, self.dehors.reponse);
        let demarree = a_part(move || projet.demarrer(Some(limite), None)).await;
        etape!("essayee");
        let panne = match demarree {
            Ok(()) => self.tient(info, adresse).await.err(),
            Err(Echec::Probleme(Problem { message, detail })) => Some(detail.unwrap_or(message)),
            Err(Echec::Annule) => None, // impossible : rien ne peut plus annuler
        };
        // Docker s'est éteint (l'ordinateur aussi, peut-être) : la version n'y est pour rien. L'essai reprendra.
        let docker = self.dehors.docker.clone();
        a_part(move || docker.pret()).await?;
        if let Some(panne) = panne {
            return self.retourner(info, panne, adresse).await;
        }
        let anciennes = fiche.precedente.as_ref().map(|p| p.images.clone()).unwrap_or_default();
        self.enregistrer(&info.id, Fiche { precedente: None, chantier: None, ..fiche })?;
        etape!("confirmee");
        self.changer(&info.id, |s| s.tourne = true);
        self.oublier_les_images(anciennes).await;
        Ok(())
    }

    /// La nouvelle version ne tient pas : remet les images, les données et compose.yaml d'avant, et dit franchement si ça a suffi.
    async fn retourner(self: &Arc<Self>, info: &AppInfo, panne: String, adresse: bool) -> Result<(), Echec> {
        let Some(fiche) = self.fiche(&info.id) else { return Ok(()) };
        let (nouvelle, Some(ancienne)) = (fiche.actuelle.clone(), fiche.precedente.clone()) else {
            self.enregistrer(&info.id, Fiche { chantier: None, ..fiche })?; // rien à remettre : inutile d'y revenir
            return Err(Echec::avec(format!("{} ne démarre pas. Réessaie dans une minute.", info.name), panne));
        };
        let (neuve, vieille) = (self.projet(info, &nouvelle)?, self.projet(info, &ancienne)?);
        // Noté d'abord : une fois les noms rendus aux anciennes images, reprendre l'essai lancerait la nouvelle version avec elles.
        self.enregistrer(&info.id, Fiche { chantier: Some(Chantier::Retour), ..fiche })?;
        etape!("retour");

        let (anciennes, remettre, limite) = (ancienne.images.clone(), info.restore.clone(), self.dehors.reponse);
        let (journal, refusees, relance) = a_part(move || {
            let journal = neuve.journal();
            let refusees = images(&neuve.docker.conteneurs(&neuve.id).unwrap_or_default());
            let relancer = || {
                neuve.docker.arreter(&neuve.id)?;
                if anciennes.is_empty() {
                    return Err(Echec::dire("Les images de la version d’avant ne sont plus là."));
                }
                neuve.docker.nommer(&anciennes)?;
                // Raté : la version d'avant dira elle-même si elle sait lire les données.
                let remises = remettre.is_some_and(|commande| vieille.executer(&commande).is_ok());
                vieille.redemarrer(limite).map(|()| remises)
            };
            Ok((journal, refusees, relancer()))
        })
        .await?;
        let revenue = match relance {
            Ok(remises) => self.tient(info, adresse).await.map(|()| remises),
            Err(Echec::Probleme(Problem { message, detail })) => Err(detail.unwrap_or(message)),
            Err(Echec::Annule) => Err(String::new()),
        };
        let docker = self.dehors.docker.clone();
        a_part(move || docker.pret()).await?; // éteint au milieu : le retour reprendra

        let (nom, neuf, vieux) = (&info.name, &nouvelle.version, &ancienne.version);
        let (message, detail) = match &revenue {
            Ok(true) => (
                format!("La version {neuf} de {nom} n’a pas démarré. La {vieux} est revenue, avec tes données d’avant la mise à jour."),
                format!("{panne}\n{journal}"),
            ),
            Ok(false) => (format!("La version {neuf} de {nom} n’a pas démarré. La {vieux} tourne à nouveau."), format!("{panne}\n{journal}")),
            Err(seconde) => (
                format!(
                    "La version {neuf} de {nom} n’a pas démarré, et la {vieux} ne redémarre pas non plus : la {neuf} a peut-être déjà transformé tes données. \
                     Rien n’est effacé, elles sont toujours dans Docker. {nom} est arrêtée ; la prochaine version sera essayée dès sa sortie."
                ),
                format!("Version {neuf} : {panne}\n{journal}\n\nVersion {vieux} : {seconde}"),
            ),
        };
        let tourne = revenue.is_ok();
        if !tourne {
            let (docker, id) = (self.dehors.docker.clone(), info.id.clone());
            let _ = a_part(move || docker.arreter(&id)).await; // sinon Docker la relancerait sans fin
        }
        let refusee = Refusee { version: nouvelle.version, probleme: Problem::avec(message, detail), eteinte: !tourne };
        let actuelle = Posee { images: Vec::new(), ..ancienne };
        self.enregistrer(&info.id, Fiche { actuelle, precedente: None, refusee: Some(refusee), chantier: None })?;
        etape!("revenue");
        self.changer(&info.id, |s| s.tourne = tourne);
        self.oublier_les_images(refusees).await;
        Ok(())
    }

    async fn oublier_les_images(&self, images: Vec<Image>) {
        let docker = self.dehors.docker.clone();
        let _ = a_part(move || {
            docker.oublier(&images);
            Ok(())
        })
        .await;
    }

    /// Les conteneurs vont bien et l'adresse répond, sans défaillir pendant tout l'essai. Sinon, ce qui ne va pas.
    async fn tient(&self, info: &AppInfo, adresse: bool) -> Result<(), String> {
        let debut = Instant::now();
        let mut depuis = None;
        loop {
            let (docker, id) = (self.dehors.docker.clone(), info.id.clone());
            let conteneurs = a_part(move || docker.conteneurs(&id)).await.unwrap_or_default();
            if let Some(panne) = conteneurs.iter().find(|c| c.en_panne()) {
                return Err(format!("Conteneur en panne : {panne}"));
            }
            let vont_bien = conteneurs.iter().any(Conteneur::tourne) && conteneurs.iter().all(Conteneur::va_bien);
            let marche = vont_bien && (!adresse || self.repond(info).await);
            depuis = marche.then(|| depuis.unwrap_or_else(Instant::now));
            if depuis.is_some_and(|d| d.elapsed() >= self.dehors.essai) {
                return Ok(());
            }
            if debut.elapsed() > self.dehors.reponse + self.dehors.essai {
                let adresse = info.url.as_deref().unwrap_or_default();
                return Err(if vont_bien { format!("Aucune réponse à {adresse}") } else { "Les conteneurs ne finissent pas de démarrer.".into() });
            }
            tokio::time::sleep(self.dehors.essai / 10).await;
        }
    }

    /// L'application répond à son adresse locale, autrement que par une erreur de sa part.
    async fn repond(&self, info: &AppInfo) -> bool {
        let client = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(3)).build();
        let Ok(client) = client else { return false };
        client.get(info.url.as_deref().unwrap_or_default()).send().await.is_ok_and(|reponse| !reponse.status().is_server_error())
    }

    pub(super) async fn ouvrir_serveur(self: &Arc<Self>, info: &AppInfo, annule: &mut watch::Receiver<bool>) -> Result<(), Echec> {
        let docker = self.dehors.docker.clone();
        a_part(move || docker.pret()).await?;
        self.reprendre_serveur(info).await?;
        let fiche = self.fiche(&info.id).ok_or_else(|| Echec::dire(format!("{} n’est pas installée.", info.name)))?;
        let adresse = info.url.as_deref().unwrap_or_default();
        if fiche.precedente.is_some() {
            // Mise à jour pendant qu'elle était éteinte : c'est son premier démarrage.
            self.sceller(&info.id)?;
            self.essayer(info, true).await?;
            self.ranger_la_place(&info.id).await;
            if self.memoire.lock().unwrap().trouver(&info.id).is_ok_and(|(_, s)| s.tourne) {
                (self.dehors.navigateur)(adresse);
            }
            return Ok(());
        }
        let (projet, annulation) = (self.projet(info, &fiche.actuelle)?, annule.clone());
        a_part(move || if projet.docker.tourne(&projet.id) { Ok(()) } else { projet.demarrer(None, Some(&annulation)) }).await?;
        self.changer(&info.id, |s| s.tourne = true);
        let repond = async {
            while !self.repond(info).await {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        };
        tokio::select! {
            () = repond => (self.dehors.navigateur)(adresse),
            () = demande(annule) => return Err(Echec::Annule),
            () = tokio::time::sleep(self.dehors.reponse) => {
                return Err(Echec::avec(format!("{} a démarré mais ne répond pas encore. Réessaie dans une minute.", info.name), format!("Aucune réponse à {adresse}")));
            }
        }
        Ok(())
    }
}

/// Les images de ces conteneurs, chacune une fois.
fn images(conteneurs: &[Conteneur]) -> Vec<Image> {
    let mut images: Vec<Image> = Vec::new();
    for conteneur in conteneurs {
        if !images.contains(&conteneur.image) {
            images.push(conteneur.image.clone());
        }
    }
    images
}
