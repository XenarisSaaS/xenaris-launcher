//! macOS : poser dans le dossier d'une version l'application reçue (`.dmg`, `.app.tar.gz` ou `.zip`), avec les outils du système.
//!
//! Le fichier a déjà été vérifié par son empreinte (`Place::recevoir`) : c'est ce qui permet de retirer la quarantaine de ce qu'il
//! contient, et de rien d'autre. Sans cela, macOS refuserait d'ouvrir une application que son auteur n'a pas fait signer par Apple.

use super::*;
use crate::processus::fin_du_journal;
use std::process::{Command, Stdio};

/// Rend le programme de l'application, relatif au dossier de la version : `Nom.app/Contents/MacOS/programme`.
pub fn poser(format: Format, recu: &Path, cible: &Path, noms: &[&str], annule: &watch::Receiver<bool>) -> Result<String, Echec> {
    let journal = recu.with_extension("journal");
    let paquet = match format {
        Format::Dmg => {
            let image = Montage::ouvrir(recu)?;
            let dedans = paquet_dans(&image.0, noms)?;
            let paquet = dedans.rsplit('/').next().unwrap_or(&dedans).to_owned();
            // ditto : la copie de macOS, qui garde les liens, les droits et la signature.
            outil(Command::new("/usr/bin/ditto").arg(image.0.join(&dedans)).arg(cible.join(&paquet)), &journal, annule)?;
            paquet
        }
        Format::AppTar => {
            // Sans « -P » : tar refuse les chemins qui remontent et ceux qui passent par un lien.
            outil(Command::new("/usr/bin/tar").arg("-xzf").arg(recu).arg("-C").arg(cible), &journal, annule)?;
            paquet_dans(cible, noms)?
        }
        _ => {
            outil(Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(recu).arg(cible), &journal, annule)?;
            paquet_dans(cible, noms)?
        }
    };
    sans_quarantaine(&cible.join(&paquet));
    programme(cible, &paquet)
}

/// Met le launcher reçu à la place de celui qui tourne. Le launcher ouvert garde l'ancien, déjà en mémoire, jusqu'à sa fermeture.
pub fn remplacer_launcher(recu: &Path, paquet: &Path) -> Result<(), Echec> {
    // À côté : un renommage ne change pas de disque.
    let (nouveau, ancien) = (paquet.with_extension("nouveau"), paquet.with_extension("ancien"));
    let menage = || {
        let _ = fs::remove_dir_all(&nouveau);
        let _ = fs::remove_dir_all(&ancien);
    };
    menage(); // restes d'une fois coupée net
    let pose = echanger(recu, paquet, &nouveau, &ancien);
    menage();
    let _ = fs::remove_file(recu); // plus rien à en faire
    pose
}

fn echanger(recu: &Path, paquet: &Path, nouveau: &Path, ancien: &Path) -> Result<(), Echec> {
    let (_garde, annule) = watch::channel(false);
    let image = Montage::ouvrir(recu)?;
    let dedans = paquet_dans(&image.0, &["Xenaris Launcher"])?;
    outil(Command::new("/usr/bin/ditto").arg(image.0.join(dedans)).arg(nouveau), &recu.with_extension("journal"), &annule)?;
    drop(image);
    sans_quarantaine(nouveau);
    fs::rename(paquet, ancien)?;
    // Raté : l'ancien revient à sa place.
    fs::rename(nouveau, paquet).or_else(|erreur| fs::rename(ancien, paquet).and(Err(erreur)))?;
    Ok(())
}

/// Une image disque montée : ni fenêtre, ni icône sur le bureau, et rien ne peut y être écrit. Démontée quoi qu'il arrive ensuite
/// (échec, annulation), puisque c'est en disparaissant qu'elle le fait.
struct Montage(PathBuf);

impl Montage {
    fn ouvrir(image: &Path) -> Result<Self, Echec> {
        let refus = |detail: String| {
            Echec::avec("macOS n’a pas pu ouvrir cette image disque. Réessaie, ou installe l’application à la main depuis la page des versions.", detail)
        };
        let point = image.with_extension("montage");
        demonter(&point); // restée d'une installation coupée net
        fs::create_dir_all(&point)?;
        // « -noverify » : son empreinte vient d'être vérifiée. Sans clavier : une image qui demande d'accepter une licence est refusée.
        let mut hdiutil = Command::new("/usr/bin/hdiutil");
        hdiutil.args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-noverify", "-mountpoint"]).arg(&point).arg(image);
        let mut essais = 0;
        loop {
            match hdiutil.stdin(Stdio::null()).output() {
                Ok(fin) if fin.status.success() => return Ok(Self(point)),
                Ok(fin) => {
                    let dit = String::from_utf8_lossy(&fin.stderr);
                    if occupe(&dit) && essais < 10 {
                        essais += 1;
                        std::thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                    demonter(&point);
                    return Err(refus(format!("{}\n{}", fin.status, dit.trim())));
                }
                Err(erreur) => return Err(refus(erreur.to_string())),
            }
        }
    }
}

/// macOS n'ouvre que quelques images à la fois : occupé, il demande de revenir un peu plus tard.
fn occupe(dit: &str) -> bool {
    dit.contains("Resource temporarily unavailable") || dit.contains("Resource busy")
}

impl Drop for Montage {
    fn drop(&mut self) {
        demonter(&self.0);
    }
}

fn demonter(point: &Path) {
    if point.is_dir() {
        let _ = Command::new("/usr/bin/hdiutil").arg("detach").arg(point).arg("-force").output();
        let _ = fs::remove_dir(point); // ne réussit que s'il est vide : démonté
    }
}

/// Lance un outil du système et l'attend, prêt à l'arrêter si l'utilisateur annule.
fn outil(commande: &mut Command, journal: &Path, annule: &watch::Receiver<bool>) -> Result<(), Echec> {
    let refus =
        |detail: String| Echec::avec("macOS n’a pas pu ouvrir ce fichier. Réessaie, ou installe l’application à la main depuis la page des versions.", detail);
    if *annule.borrow() {
        return Err(Echec::Annule);
    }
    let erreurs = File::create(journal)?;
    let mut enfant = commande.stdin(Stdio::null()).stdout(Stdio::null()).stderr(erreurs).spawn().map_err(|e| refus(e.to_string()))?;
    loop {
        match enfant.try_wait() {
            Ok(Some(fin)) if fin.success() => return Ok(()),
            Ok(Some(fin)) => return Err(refus(format!("{fin}\n{}", fin_du_journal(journal)))),
            Ok(None) if *annule.borrow() => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                return Err(Echec::Annule);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(erreur) => return Err(refus(erreur.to_string())),
        }
    }
}

/// Le dossier `.app` : à la racine, ou dans l'unique dossier d'une archive. Un lien (celui vers « Applications » d'une image disque)
/// n'est pas un dossier.
fn paquet_dans(dossier: &Path, noms: &[&str]) -> Result<String, Echec> {
    let dossiers = |ou: &Path| -> Vec<String> {
        contenu(ou).into_iter().filter(|(nom, est_dossier)| *est_dossier && !nom.starts_with(['.', '_'])).map(|(nom, _)| nom).collect()
    };
    let mut trouves = dossiers(dossier);
    if let [seul] = &trouves[..]
        && !seul.ends_with(".app")
    {
        let prefixe = format!("{seul}/");
        trouves = dossiers(&dossier.join(seul)).into_iter().map(|nom| format!("{prefixe}{nom}")).collect();
    }
    choisir_programme(&trouves, ".app", noms)
}

/// Seulement sur ce que le launcher a téléchargé et vérifié lui-même.
fn sans_quarantaine(paquet: &Path) {
    let _ = Command::new("/usr/bin/xattr").args(["-dr", "com.apple.quarantine"]).arg(paquet).output();
}

/// Le programme que nomme `Info.plist` (qui peut être binaire : c'est macOS qui le lit) ; à défaut, le seul qu'il y ait.
fn programme(cible: &Path, paquet: &str) -> Result<String, Echec> {
    let interieur = cible.join(paquet).join("Contents");
    let lu = Command::new("/usr/libexec/PlistBuddy").args(["-c", "Print :CFBundleExecutable"]).arg(interieur.join("Info.plist")).output();
    let annonce = lu.ok().filter(|lu| lu.status.success()).map(|lu| String::from_utf8_lossy(&lu.stdout).trim().to_owned());
    let seul = || match &contenu(&interieur.join("MacOS"))[..] {
        [(nom, false)] => Some(nom.clone()),
        _ => None,
    };
    let nom = annonce.filter(|nom| nom_sur(nom) && interieur.join("MacOS").join(nom).is_file()).or_else(seul);
    // La fiche ne garde que des chemins sûrs partout (archive.rs) : un nom qu'elle refuserait rendrait l'application introuvable.
    let relatif = nom.map(|nom| format!("{paquet}/Contents/MacOS/{nom}")).filter(|chemin| chemin_sur(chemin).is_some());
    relatif.ok_or_else(|| Echec::avec("Cette application n’est pas rangée comme macOS l’attend. Installe-la à la main depuis la page des versions.", paquet))
}

/// Avec de vraies images disque et les vrais outils de macOS : la CI macOS le passe.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::processus::{Processus, lancer};
    use std::os::unix::fs::PermissionsExt;

    fn reussir(commande: &mut Command) {
        let fin = commande.output().unwrap();
        assert!(fin.status.success(), "{commande:?} : {}", String::from_utf8_lossy(&fin.stderr));
    }

    /// `Mon App.app`, avec un vrai programme qui ne s'arrête pas tout seul, un lien et une étiquette de quarantaine.
    fn application(dossier: &Path) -> PathBuf {
        let paquet = dossier.join("Mon App.app");
        fs::create_dir_all(paquet.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(paquet.join("Contents/Resources")).unwrap();
        // Fabriqué ici : l'éditeur de liens le signe lui-même (signature ad hoc), comme il le faut sur Apple Silicon.
        let source = dossier.join("mon-app.c");
        fs::write(&source, "#include <unistd.h>\nint main(void) { for (;;) pause(); }\n").unwrap();
        reussir(Command::new("cc").arg(&source).arg("-o").arg(paquet.join("Contents/MacOS/mon-app")));
        fs::remove_file(source).unwrap();
        fs::write(paquet.join("Contents/Resources/outil"), "x").unwrap();
        std::os::unix::fs::symlink("Resources/outil", paquet.join("Contents/lien")).unwrap();
        let fiche = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>mon-app</string>
<key>CFBundleIdentifier</key><string>fr.xenaris.essai</string>
<key>CFBundleName</key><string>Mon App</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#;
        fs::write(paquet.join("Contents/Info.plist"), fiche).unwrap();
        reussir(Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", "0081;00000000;Essai;"]).arg(paquet.join("Contents/MacOS/mon-app")));
        paquet
    }

    fn image(dossier: &Path) -> PathBuf {
        let contenu = dossier.join("contenu");
        application(&contenu);
        std::os::unix::fs::symlink("/Applications", contenu.join("Applications")).unwrap();
        let image = dossier.join("Mon-App_1.0.0_universal.dmg");
        for essai in 1.. {
            // Sans « -quiet », qui tairait aussi la raison.
            let fin = Command::new("/usr/bin/hdiutil")
                .args(["create", "-volname", "Mon App", "-format", "UDZO", "-ov", "-srcfolder"])
                .arg(&contenu)
                .arg(&image)
                .output()
                .unwrap();
            let dit = String::from_utf8_lossy(&fin.stderr);
            if fin.status.success() {
                break;
            }
            assert!(occupe(&dit) && essai < 10, "hdiutil create : {dit}");
            std::thread::sleep(Duration::from_secs(1));
        }
        image
    }

    fn montees() -> String {
        String::from_utf8_lossy(&Command::new("/usr/bin/hdiutil").arg("info").output().unwrap().stdout).into_owned()
    }

    fn verifier_posee(cible: &Path, programme: &str) {
        assert_eq!(programme, "Mon App.app/Contents/MacOS/mon-app");
        let pose = cible.join(programme);
        assert!(pose.is_file() && fs::metadata(&pose).unwrap().permissions().mode() & 0o111 != 0, "le programme doit pouvoir se lancer");
        assert_eq!(fs::read_link(cible.join("Mon App.app/Contents/lien")).unwrap(), Path::new("Resources/outil"), "les liens sont gardés");
        let etiquettes = Command::new("/usr/bin/xattr").arg(&pose).output().unwrap();
        assert!(!String::from_utf8_lossy(&etiquettes.stdout).contains("com.apple.quarantine"), "la quarantaine est retirée");
    }

    #[test]
    fn image_disque_posee_puis_demontee() {
        let dossier = tempfile::tempdir().unwrap();
        let (recu, cible) = (image(dossier.path()), dossier.path().join("v1.0.0"));
        fs::create_dir(&cible).unwrap();
        let (_garde, annule) = watch::channel(false);
        let programme = poser(Format::Dmg, &recu, &cible, &["mon-app", "Mon App"], &annule).unwrap();
        verifier_posee(&cible, &programme);
        assert!(!cible.join("Applications").exists(), "seule l'application est copiée");
        let point = recu.with_extension("montage");
        assert!(!point.exists() && !montees().contains(point.to_str().unwrap()), "l'image est démontée");
    }

    #[test]
    fn image_disque_demontee_meme_apres_un_echec_ou_une_annulation() {
        let dossier = tempfile::tempdir().unwrap();
        let (recu, cible) = (image(dossier.path()), dossier.path().join("v1.0.0"));
        fs::create_dir(&cible).unwrap();
        let point = recu.with_extension("montage");
        let demontee = || !point.exists() && !montees().contains(point.to_str().unwrap());

        let (annuler, annule) = watch::channel(true);
        assert_eq!(poser(Format::Dmg, &recu, &cible, &["Mon App"], &annule), Err(Echec::Annule));
        assert!(demontee(), "après une annulation");

        // La copie échoue : sa destination passe par un fichier, où rien ne peut être créé.
        annuler.send(false).unwrap();
        let bouche = dossier.path().join("fichier");
        fs::write(&bouche, "x").unwrap();
        assert!(matches!(poser(Format::Dmg, &recu, &bouche.join("v1"), &["Mon App"], &annule), Err(Echec::Probleme(_))));
        assert!(demontee(), "après un échec");

        // Une image restée montée par un launcher coupé net ne gêne pas la suivante.
        std::mem::forget(Montage::ouvrir(&recu).unwrap());
        assert!(!demontee());
        verifier_posee(&cible, &poser(Format::Dmg, &recu, &cible, &["Mon App"], &annule).unwrap());
        assert!(demontee(), "après une coupure");

        fs::write(&recu, "pas une image").unwrap();
        assert!(matches!(poser(Format::Dmg, &recu, &cible, &["Mon App"], &annule), Err(Echec::Probleme(_))));
        assert!(demontee(), "après une image illisible");
    }

    #[test]
    fn archives() {
        let dossier = tempfile::tempdir().unwrap();
        let paquet = application(&dossier.path().join("contenu"));
        let (_garde, annule) = watch::channel(false);

        let tar = dossier.path().join("Mon-App.app.tar.gz");
        reussir(Command::new("/usr/bin/tar").arg("-czf").arg(&tar).arg("-C").arg(paquet.parent().unwrap()).arg("Mon App.app"));
        let cible = dossier.path().join("v1");
        fs::create_dir(&cible).unwrap();
        verifier_posee(&cible, &poser(Format::AppTar, &tar, &cible, &["Mon App"], &annule).unwrap());

        let zip = dossier.path().join("Mon-App-macos.zip");
        reussir(Command::new("/usr/bin/ditto").args(["-c", "-k", "--keepParent"]).arg(&paquet).arg(&zip));
        let cible = dossier.path().join("v2");
        fs::create_dir(&cible).unwrap();
        verifier_posee(&cible, &poser(Format::ZipMac, &zip, &cible, &["Mon App"], &annule).unwrap());

        fs::write(&zip, "pas une archive").unwrap();
        let cible = dossier.path().join("v3");
        fs::create_dir(&cible).unwrap();
        assert!(matches!(poser(Format::ZipMac, &zip, &cible, &["Mon App"], &annule), Err(Echec::Probleme(_))));
    }

    /// Ouverte par `open`, suivie, puis arrêtée : l'application n'est pas notre enfant, on la retrouve par son dossier.
    #[test]
    fn ouverte_suivie_arretee() {
        let dossier = tempfile::tempdir().unwrap();
        let paquet = application(dossier.path());
        sans_quarantaine(&paquet); // comme après une installation
        let programme = paquet.join("Contents/MacOS/mon-app");
        let mut open = lancer(&programme, &dossier.path().join("journal")).unwrap();
        let suivi = Processus::de(open.id()).unwrap().ouvert(&programme);
        let ouverte = || {
            let tous = Command::new("/bin/ps").args(["-axww", "-o", "comm="]).output().unwrap();
            String::from_utf8_lossy(&tous.stdout).lines().any(|ligne| ligne.ends_with("Mon App.app/Contents/MacOS/mon-app"))
        };
        let debut = Instant::now();
        while !ouverte() && debut.elapsed() < Duration::from_secs(30) {
            assert!(open.try_wait().unwrap().is_none(), "open s'est arrêté : {}", fin_du_journal(&dossier.path().join("journal")));
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(ouverte() && suivi.vivant(), "open attend tant que l'application est ouverte");

        suivi.arreter(Duration::from_secs(5));
        assert!(!ouverte() && !suivi.vivant());
        open.wait().unwrap();
    }

    #[test]
    fn launcher_remplace_sur_place() {
        let dossier = tempfile::tempdir().unwrap();
        // L'image contient « Mon App.app » : ce n'est pas le launcher, mais c'est la seule application.
        let recu = image(dossier.path());
        let installe = dossier.path().join("Applications/Xenaris Launcher.app");
        fs::create_dir_all(installe.join("Contents/MacOS")).unwrap();
        fs::write(installe.join("Contents/MacOS/ancien"), "x").unwrap();
        remplacer_launcher(&recu, &installe).unwrap();
        assert!(installe.join("Contents/MacOS/mon-app").is_file() && !installe.join("Contents/MacOS/ancien").exists());
        let reste: Vec<_> = fs::read_dir(installe.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(reste, ["Xenaris Launcher.app"], "ni l'ancien, ni un reste de copie");
        assert!(!recu.exists() && !recu.with_extension("montage").exists());

        // Une image illisible laisse le launcher comme il était.
        fs::write(&recu, "pas une image").unwrap();
        assert!(remplacer_launcher(&recu, &installe).is_err());
        assert!(installe.join("Contents/MacOS/mon-app").is_file());
    }
}
