//! Les mêmes histoires pour une application Docker, avec un faux `docker` qui tient ses images, ses conteneurs et une « base ».

use super::scenarios::*;
use super::*;
use crate::essais::{Serveur, attendre, reponse, script};
use tauri::async_runtime::block_on;

/// Une image s'appelle « sha256:<numéro> ». `casse-N` : la N ne démarre pas. `transforme` : elle laisse la base illisible aux précédentes. `meurt` : Docker
/// s'éteint en démarrant cette version-là.
const FAUX_DOCKER: &str = r#"
cd "$(dirname "$0")/docker-etat" || exit 9
echo "$*" >> demandes
[ -e eteint ] && { echo 'Cannot connect to the Docker daemon' >&2; exit 1; }
for dernier; do :; done
demarrer() {
  numero=$(cut -d: -f2 nom)
  [ "$(cat meurt 2>/dev/null)" = "$numero" ] && { touch eteint; exit 1; }
  base=$(cat base 2>/dev/null || echo 0)
  if [ -e "casse-$numero" ]; then
    etat='restarting||1|3'
    [ -e transforme ] && echo "$numero" > base
  elif [ "$base" -gt "$numero" ]; then etat='exited||1|0'
  else etat='running|healthy|0|0'
  fi
  echo "$(cat nom)|app:latest|$etat" > conteneur
}
case " $* " in
  *' version '*) ;;
  *' pull ') cp publiee nom; [ ! -e coupe ];;
  *' up -d --pull always ') cp publiee nom; demarrer;;
  *' up '*) demarrer;;
  *' run '*) rm -f base;;
  *' stop ') [ ! -e conteneur ] || sed -i 's/|running|healthy|0|/|exited||0|/; s/|restarting|/|exited|/' conteneur;;
  *' down ') rm -f conteneur;;
  *' ps -aq '*) [ ! -e conteneur ] || printf '%064d\n' 1;;
  *' container inspect '*) cat conteneur;;
  *' ps '*) grep -qs '|running|' conteneur && echo abc;;
  *' tag '*) echo "$2" > nom;;
  *' image inspect '*) [ "$dernier" = "$(cat nom)" ] && echo 1 || echo 0;;
  *' image rm '*) echo "$dernier" >> effacees;;
  *' logs '*) echo 'api | migration impossible';;
esac
"#;

struct Maison {
    monde: Monde,
    site: Serveur,
}

impl Maison {
    fn new() -> Self {
        let monde = Monde::new();
        script(monde.dossier.path(), "docker", FAUX_DOCKER);
        let etat = monde.dossier.path().join("docker-etat");
        fs::create_dir(&etat).unwrap();
        // Le site répond si le conteneur tourne, sauf avec une image « muette ».
        let site = Serveur::new(move |_, vers| {
            let conteneur = fs::read_to_string(etat.join("conteneur")).unwrap_or_default();
            let numero = conteneur.split(['|', ':']).nth(1).unwrap_or_default().to_owned();
            let va_bien = conteneur.contains("|running|") && !etat.join(format!("muette-{numero}")).exists();
            reponse(vers, if va_bien { "200 OK" } else { "503 Service Unavailable" }, "", b"");
        });
        Self { monde, site }
    }

    fn publier(&self, numero: u32) {
        self.monde.publier(&format!("v{numero}.0.0"), "");
        self.monde.publie.lock().unwrap().fichiers.push(("compose.yaml".into(), format!("services: {{}} # {numero}\n").into_bytes()));
        self.poser("publiee", &format!("sha256:{numero}"));
    }

    fn poser(&self, nom: &str, contenu: &str) {
        fs::write(self.monde.dossier.path().join("docker-etat").join(nom), format!("{contenu}\n")).unwrap();
    }

    fn enlever(&self, nom: &str) {
        fs::remove_file(self.monde.dossier.path().join("docker-etat").join(nom)).unwrap();
    }

    fn lire(&self, nom: &str) -> String {
        fs::read_to_string(self.monde.dossier.path().join("docker-etat").join(nom)).unwrap_or_default().trim().to_owned()
    }

    fn moteur(&self) -> Arc<Moteur> {
        let moteur = self.monde.moteur();
        moteur.memoire.lock().unwrap().trouver(SERVEUR).unwrap().0.url = Some(self.site.adresse.clone());
        moteur
    }

    /// La version 1, installée et allumée.
    fn avec_la_1(&self) -> Arc<Moteur> {
        self.publier(1);
        let moteur = self.moteur();
        moteur.installer(SERVEUR).unwrap();
        assert_eq!(fini(&moteur, SERVEUR).status, Status::Running);
        self.enlever("demandes");
        moteur
    }

    fn mettre_a_jour(&self, moteur: &Arc<Moteur>) -> AppState {
        block_on(moteur.chercher()).unwrap();
        block_on(moteur.mettre_a_jour_seul());
        fini(moteur, SERVEUR)
    }

    /// Ce que Docker a dû faire, dans l'ordre : ce qui ne change rien n'y est pas.
    fn gestes(&self) -> Vec<String> {
        let gestes = ["pull", "up", "run", "stop", "down", "tag"];
        let demandes = self.lire("demandes");
        demandes.lines().filter_map(|l| l.split(' ').find(|mot| gestes.contains(mot))).map(str::to_owned).collect()
    }
}

fn numero(etat: &AppState) -> &str {
    &etat.installed.as_ref().unwrap().version
}

#[test]
fn installer_ouvrir_arreter_desinstaller() {
    let maison = Maison::new();
    maison.publier(1);
    maison.poser("eteint", "");
    let moteur = maison.moteur();
    moteur.installer(SERVEUR).unwrap();
    assert!(fini(&moteur, SERVEUR).problem.unwrap().message.contains("éteint"));
    maison.enlever("eteint");

    moteur.installer(SERVEUR).unwrap();
    assert_eq!(fini(&moteur, SERVEUR).status, Status::Running);
    let place = maison.monde.donnees().join("apps").join(SERVEUR).display().to_string();
    let attendu = format!("compose -p {SERVEUR} -f {place}/v1.0.0/compose.yaml --project-directory {place}/projet up -d --pull always");
    assert!(maison.lire("demandes").lines().any(|l| l == attendu));
    block_on(moteur.lancer(SERVEUR)).unwrap();
    assert_eq!(maison.monde.visites.lock().unwrap().join(" "), maison.site.adresse);

    // Arrêtée puis rouverte : sans chercher de nouvelles images.
    block_on(moteur.arreter(SERVEUR)).unwrap();
    assert_eq!(etat(&moteur, SERVEUR).status, Status::Ready);
    block_on(moteur.lancer(SERVEUR)).unwrap();
    assert!(maison.lire("demandes").lines().any(|l| l.ends_with("projet up -d")));
    assert_eq!(etat(&moteur, SERVEUR).status, Status::Running);

    // Le launcher rouvert demande à Docker où elle en est. Une donnée posée dans le projet survit à la désinstallation.
    fs::write(format!("{place}/projet/.env"), "TZ=Europe/Paris").unwrap();
    let moteur = maison.moteur();
    block_on(moteur.chercher()).unwrap();
    assert_eq!(etat(&moteur, SERVEUR).status, Status::Running);
    block_on(moteur.desinstaller(SERVEUR)).unwrap();
    assert_eq!((etat(&moteur, SERVEUR).status, etat(&moteur, SERVEUR).problem), (Status::Absent, None));
    let demandes = maison.lire("demandes");
    assert!(demandes.lines().any(|l| l == format!("compose -p {SERVEUR} down")) && !demandes.contains(" -v"));
    assert!(Path::new(&place).join("projet/.env").exists());
}

#[test]
fn mise_a_jour_sans_l_eteindre() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    maison.publier(2);
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat), etat.updatable, &etat.problem), (Status::Running, "2.0.0", false, &None));
    // Les images d'abord, les conteneurs ensuite, et jamais arrêtés entre les deux.
    assert_eq!(maison.gestes(), ["pull", "up"]);
    assert_eq!((maison.lire("nom"), maison.lire("effacees")), ("sha256:2".into(), "sha256:1".into()));
    assert!(maison.monde.visites.lock().unwrap().is_empty(), "personne n'a demandé à l'ouvrir");
    assert_eq!(fs::read_dir(maison.monde.donnees().join("apps").join(SERVEUR)).unwrap().count(), 2, "la fiche et la version 2");

    // Demandée d'un clic, allumée : pareil.
    maison.publier(3);
    moteur.mettre_a_jour(SERVEUR).unwrap();
    assert_eq!(numero(&fini(&moteur, SERVEUR)), "3.0.0");
}

#[test]
fn la_nouvelle_ne_demarre_pas_la_precedente_revient_avec_ses_donnees() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    maison.publier(2);
    maison.poser("casse-2", "");
    maison.poser("transforme", "");
    let etat = maison.mettre_a_jour(&moteur);
    let probleme = etat.problem.clone().unwrap();
    assert_eq!((etat.status, numero(&etat), etat.updatable), (Status::Running, "1.0.0", false));
    assert!(probleme.message.contains("La 1.0.0 est revenue, avec tes données d’avant"), "{probleme:?}");
    assert!(probleme.detail.as_ref().unwrap().contains("migration impossible"));
    let annoncees = maison.monde.etats.lock().unwrap().iter().any(|e| e.id == SERVEUR && e.installed.as_ref().is_some_and(|i| i.version == "2.0.0"));
    assert!(!annoncees, "une version à l'essai n'est pas encore installée");
    // Arrêtée, images d'avant, données d'avant, puis relancée avec ces images-là et aucune autre.
    assert_eq!(maison.gestes(), ["pull", "up", "stop", "tag", "run", "up"]);
    let demandes = maison.lire("demandes");
    assert!(demandes.contains("v1.0.0/compose.yaml") && demandes.contains(" run --rm --no-deps -T api node src/cli/restore-database.ts\n"));
    assert!(demandes.lines().any(|l| l.ends_with("up -d --pull never")));
    assert_eq!((maison.lire("nom"), maison.lire("effacees")), ("sha256:1".into(), "sha256:2".into()));

    // Jamais réessayée seule, et l'explication reste après un redémarrage du launcher.
    let moteur = maison.moteur();
    assert_eq!(scenarios::etat(&moteur, SERVEUR).problem, Some(probleme));
    assert_eq!(numero(&maison.mettre_a_jour(&moteur)), "1.0.0");
    maison.publier(3);
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat), &etat.problem), (Status::Running, "3.0.0", &None));
}

#[test]
fn aucune_des_deux_ne_redemarre_et_c_est_dit() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    moteur.memoire.lock().unwrap().trouver(SERVEUR).unwrap().0.restore = None; // une application qui ne sait pas remettre ses données
    maison.publier(2);
    maison.poser("casse-2", "");
    maison.poser("transforme", "");
    let etat = maison.mettre_a_jour(&moteur);
    let message = etat.problem.clone().unwrap().message;
    assert!(message.contains("la 1.0.0 ne redémarre pas non plus") && message.contains("Rien n’est effacé"), "{message}");
    assert_eq!((etat.status, numero(&etat), etat.updatable), (Status::Ready, "1.0.0", false));
    assert!(maison.lire("conteneur").contains("|exited|"), "ne redémarre pas sans fin");

    // Ce n'est pas l'utilisateur qui l'a éteinte : la suivante, qui sait lire la base, la rallume.
    maison.publier(3);
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat), &etat.problem), (Status::Running, "3.0.0", &None));
}

#[test]
fn l_adresse_juge_seulement_si_elle_repondait() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    maison.publier(2);
    maison.poser("muette-2", "");
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat)), (Status::Running, "1.0.0"));
    assert!(etat.problem.unwrap().detail.unwrap().contains("Aucune réponse à http"));

    // Port changé par l'utilisateur : l'adresse du catalogue était déjà muette, les conteneurs décident seuls.
    maison.poser("muette-1", "");
    maison.poser("muette-3", "");
    maison.publier(3);
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat), &etat.problem), (Status::Running, "3.0.0", &None));
}

#[test]
fn eteinte_elle_le_reste_et_l_essai_se_fait_a_l_ouverture() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    maison.publier(2);
    maison.poser("casse-2", "");
    block_on(moteur.arreter(SERVEUR)).unwrap();
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat), &etat.problem), (Status::Ready, "2.0.0", &None));
    assert_eq!(maison.gestes(), ["stop", "pull"]);

    block_on(moteur.lancer(SERVEUR)).unwrap();
    let etat = fini(&moteur, SERVEUR);
    assert_eq!((etat.status, numero(&etat)), (Status::Running, "1.0.0"));
    assert!(etat.problem.unwrap().message.contains("est revenue"));

    maison.publier(3);
    block_on(moteur.arreter(SERVEUR)).unwrap();
    maison.mettre_a_jour(&moteur);
    maison.monde.visites.lock().unwrap().clear();
    block_on(moteur.lancer(SERVEUR)).unwrap();
    let etat = fini(&moteur, SERVEUR);
    assert_eq!((etat.status, numero(&etat), &etat.problem), (Status::Running, "3.0.0", &None));
    assert_eq!(maison.monde.visites.lock().unwrap().join(" "), maison.site.adresse);
}

/// Le téléchargement échoue après avoir déjà renommé une image : l'ancienne reprend son nom, rien ne s'arrête.
#[test]
fn telechargement_des_images_coupe() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    maison.publier(2);
    maison.poser("coupe", "");
    let etat = maison.mettre_a_jour(&moteur);
    assert_eq!((etat.status, numero(&etat), etat.updatable), (Status::Running, "1.0.0", true));
    assert!(etat.problem.is_some());
    assert_eq!((maison.gestes(), maison.lire("nom")), (vec!["pull".to_owned(), "tag".into()], "sha256:1".into()));
    maison.enlever("coupe");
    assert_eq!(numero(&maison.mettre_a_jour(&moteur)), "2.0.0");
}

#[test]
fn coupures_pendant_une_mise_a_jour() {
    // Les étapes d'une version qui marche, puis celles d'une version cassée. « json-ecrit:1 » est la liste des versions connues.
    let bonne = ["images-notees", "images-recues", "json-ecrit:3", "basculee", "essayee", "json-ecrit:4", "confirmee"];
    let cassee = ["basculee", "essayee", "json-ecrit:4", "retour", "json-ecrit:5", "revenue"];
    for (casse, etape) in bonne.map(|e| (false, e)).into_iter().chain(cassee.map(|e| (true, e))) {
        let maison = Maison::new();
        drop(maison.avec_la_1());
        maison.publier(2);
        if casse {
            maison.poser("casse-2", "");
            maison.poser("transforme", "");
        }
        maison.monde.couper_app(SERVEUR, &maison.site.adresse, "mettre à jour", etape);

        // Docker n'est pas encore là quand le launcher revient : il attend, sans rien casser ni se plaindre.
        maison.poser("eteint", "");
        let moteur = maison.moteur();
        block_on(moteur.chercher()).unwrap();
        let etat = fini(&moteur, SERVEUR);
        assert!(etat.problem.is_none_or(|p| p.message.contains("La version 2.0.0")), "{etape}");
        maison.enlever("eteint");

        // La reprise, puis au besoin la mise à jour depuis le début.
        block_on(moteur.chercher()).unwrap();
        fini(&moteur, SERVEUR);
        let etat = maison.mettre_a_jour(&moteur);
        let (version, image) = if casse { ("1.0.0", "sha256:1") } else { ("2.0.0", "sha256:2") };
        assert_eq!((etat.status, numero(&etat), maison.lire("nom").as_str()), (Status::Running, version, image), "{etape}");
        assert_eq!(etat.problem.is_some(), casse, "{etape}");
        let conteneur = maison.lire("conteneur");
        assert!(conteneur.starts_with(image) && conteneur.contains("|running|"), "{etape} : {conteneur}");
        assert_eq!(moteur.fiche(SERVEUR).unwrap().chantier, None, "{etape}");
    }
}

/// L'ordinateur s'éteint au mauvais moment : la version n'y est pour rien, et la mise à jour se finit au retour de Docker.
#[test]
fn docker_s_eteint_en_route() {
    for (casse, meurt, version) in [(false, "2", "2.0.0"), (true, "2", "1.0.0"), (true, "1", "1.0.0")] {
        let maison = Maison::new();
        let moteur = maison.avec_la_1();
        maison.publier(2);
        maison.poser("meurt", meurt);
        if casse {
            maison.poser("casse-2", "");
            maison.poser("transforme", "");
        }
        let etat = maison.mettre_a_jour(&moteur);
        assert!(etat.problem.unwrap().message.contains("éteint") && moteur.fiche(SERVEUR).unwrap().refusee.is_none(), "{casse} {meurt}");
        maison.enlever("eteint");
        maison.enlever("meurt");
        block_on(moteur.chercher()).unwrap();
        let etat = fini(&moteur, SERVEUR);
        assert_eq!((etat.status, numero(&etat), etat.problem.is_some()), (Status::Running, version, casse), "{meurt}");
    }
}

#[test]
fn annuler_pendant_les_images() {
    let maison = Maison::new();
    let moteur = maison.avec_la_1();
    maison.publier(2);
    // Un `docker pull` qui n'en finit pas.
    let lent = FAUX_DOCKER.replace("cp publiee nom; [ ! -e coupe ]", "cp publiee nom; touch en-cours; sleep 30 & wait");
    script(maison.monde.dossier.path(), "docker", &lent);
    moteur.mettre_a_jour(SERVEUR).unwrap();
    let en_cours = maison.monde.dossier.path().join("docker-etat/en-cours");
    attendre(|| en_cours.exists());
    moteur.annuler(SERVEUR).unwrap();
    let etat = fini(&moteur, SERVEUR);
    assert_eq!((etat.status, numero(&etat), &etat.problem), (Status::Running, "1.0.0", &None));
    assert_eq!(maison.lire("nom"), "sha256:1");
}

/// Le vrai Docker, et XenSecure pour de vrai. COMPOSE_ESSAI : son compose.yaml. IMAGES_ESSAI : le début du nom de ses images, dans un registre
/// local, avec `-leger` étiquetée 1, 2 (deux bonnes versions) et 3 (elle s'arrête en démarrant).
#[test]
#[ignore = "demande Docker, un registre local et les images de XenSecure"]
fn vrai_docker() {
    let (compose, images) = (std::env::var("COMPOSE_ESSAI").unwrap(), std::env::var("IMAGES_ESSAI").unwrap());
    let sh = |commande: &str| {
        let fin = std::process::Command::new("sh").args(["-c", commande]).output().unwrap();
        assert!(fin.status.success(), "{commande} : {}", String::from_utf8_lossy(&fin.stderr));
        String::from_utf8(fin.stdout).unwrap()
    };
    let monde = Monde::new();
    script(monde.dossier.path(), "docker", "exec docker \"$@\"");
    let projet = monde.donnees().join("apps").join(SERVEUR).join("projet");
    fs::create_dir_all(&projet).unwrap();
    fs::write(projet.join(".env"), format!("XENSECURE_IMAGES={images}\nWEB_PORT=3399\n")).unwrap();
    let publier = |numero: u32| {
        sh(&format!("docker tag {images}-leger:{numero} {images}-leger:latest && docker push -q {images}-leger:latest && docker rmi {images}-leger:latest"));
        monde.publier(&format!("v{numero}.0.0"), "");
        monde.publie.lock().unwrap().fichiers.push(("compose.yaml".into(), fs::read(&compose).unwrap()));
    };
    let moteur = monde.moteur();
    let site = "http://localhost:3399";
    moteur.memoire.lock().unwrap().trouver(SERVEUR).unwrap().0.url = Some(site.into());
    let finir = || {
        while etat(&moteur, SERVEUR).status == Status::Working {
            std::thread::sleep(Duration::from_millis(200));
        }
        etat(&moteur, SERVEUR)
    };
    let mettre_a_jour = || {
        block_on(moteur.chercher()).unwrap();
        block_on(moteur.mettre_a_jour_seul());
        finir()
    };
    let bocal = monde.dossier.path().join("bocal").display().to_string();
    let api = |suite: &str| sh(&format!("curl -s -b {bocal} -c {bocal} -H 'Origin: {site}' -H 'Content-Type: application/json' {suite}"));
    let version_servie = |numero: u32| api(&format!("{site}/api/health")).contains(&format!("\"version\":\"{numero}\""));

    publier(1);
    moteur.installer(SERVEUR).unwrap();
    let premiere = finir();
    assert_eq!((premiere.status, &premiere.problem), (Status::Running, &None));
    assert!(version_servie(1));
    api(&format!("{site}/api/auth/setup -d '{{\"password\":\"une phrase de passe\"}}'"));

    publier(2);
    let deuxieme = mettre_a_jour();
    assert_eq!((deuxieme.status, numero(&deuxieme), &deuxieme.problem), (Status::Running, "2.0.0", &None));
    assert!(version_servie(2));
    api(&format!("{site}/api/projects -d '{{\"id\":\"ma-boutique\",\"name\":\"Ma boutique\",\"category\":\"client\",\"url\":\"https://exemple.fr\"}}'"));
    assert!(api(&format!("{site}/api/projects/ma-boutique/settings")).contains("Ma boutique"));

    publier(3);
    let retour = mettre_a_jour();
    println!("{:?}", retour.problem);
    assert_eq!((retour.status, numero(&retour), retour.problem.is_some()), (Status::Running, "2.0.0", true));
    assert!(version_servie(2));
    assert!(api(&format!("{site}/api/projects/ma-boutique/settings")).contains("Ma boutique"), "les données d’avant l’essai sont là");

    block_on(moteur.arreter(SERVEUR)).unwrap();
    assert_eq!(finir().status, Status::Ready);
    block_on(moteur.lancer(SERVEUR)).unwrap();
    assert_eq!(finir().status, Status::Running);
    block_on(moteur.desinstaller(SERVEUR)).unwrap();
    assert_eq!(finir().status, Status::Absent);
    assert!(sh(&format!("docker volume ls -q --filter label=com.docker.compose.project={SERVEUR}")).contains("donnees"), "les données restent");
}
