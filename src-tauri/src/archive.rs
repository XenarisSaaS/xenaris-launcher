//! Ouvre une archive portable sans lui faire confiance : rien ne sort du dossier, aucun lien, taille bornée.

use crate::installation::Echec;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

pub struct Bornes {
    pub octets: u64,
    pub fichiers: usize,
}

/// Large pour une vraie application, bien trop petit pour remplir un disque.
pub const BORNES: Bornes = Bornes { octets: 8 << 30, fichiers: 100_000 };

/// `dossier` est neuf et vide. En cas d'échec il reste à moitié rempli : c'est à l'appelant de le jeter.
pub fn extraire(archive: &Path, dossier: &Path, bornes: &Bornes, continuer: impl Fn(u64) -> bool) -> Result<(), Echec> {
    let refus = |detail: String| Echec::avec("Cette archive est abîmée ou dangereuse : rien n’a été installé.", detail);
    let mut zip = ZipArchive::new(io::BufReader::new(File::open(archive)?)).map_err(|e| refus(e.to_string()))?;
    if zip.len() > bornes.fichiers {
        return Err(refus(format!("{} fichiers", zip.len())));
    }
    let mut ecrits = 0;
    let mut tampon = vec![0; 128 << 10];
    for i in 0..zip.len() {
        let mut entree = zip.by_index(i).map_err(|e| refus(e.to_string()))?;
        let nom = entree.name().map_err(|e| refus(e.to_string()))?.into_owned();
        // Tout ce qui n'est ni fichier ni dossier (lien, tube, périphérique) est refusé.
        let genre = entree.unix_mode().unwrap_or(0) & 0o170_000;
        let relatif = chemin_sur(&nom).filter(|_| !entree.is_symlink() && matches!(genre, 0 | 0o100_000 | 0o040_000));
        let chemin = dossier.join(relatif.ok_or_else(|| refus(format!("nom refusé : {nom:?}")))?);
        if entree.is_dir() {
            fs::create_dir_all(chemin)?;
            continue;
        }
        fs::create_dir_all(chemin.parent().expect("le chemin est dans le dossier"))?;
        // create_new : deux entrées du même nom, ou qui ne diffèrent que par la casse sous Windows, ne s'écrasent pas.
        let mut sortie =
            File::create_new(chemin).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { refus(format!("en double : {nom:?}")) } else { e.into() })?;
        loop {
            // La taille annoncée peut mentir : on compte ce qui sort vraiment.
            let lus = entree.read(&mut tampon).map_err(|e| refus(e.to_string()))?;
            if lus == 0 {
                break;
            }
            ecrits += lus as u64;
            if ecrits > bornes.octets {
                return Err(refus(format!("plus de {} octets une fois ouverte", bornes.octets)));
            }
            if !continuer(ecrits) {
                return Err(Echec::Annule);
            }
            sortie.write_all(&tampon[..lus])?;
        }
        sortie.sync_all()?; // la version est déclarée installée juste après : ses fichiers doivent y être, même si le courant saute
    }
    Ok(())
}

/// Le nom d'une entrée, devenu un chemin relatif qui ne peut mener que plus bas. Les règles de Windows partout : un même fichier est
/// accepté ou refusé de la même façon sur tous les systèmes.
pub fn chemin_sur(nom: &str) -> Option<PathBuf> {
    let nom = nom.replace('\\', "/");
    let nom = nom.strip_suffix('/').unwrap_or(&nom);
    nom.split('/').map(|morceau| nom_sur(morceau).then_some(morceau)).collect()
}

pub fn nom_sur(nom: &str) -> bool {
    let base = nom.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let reserve = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (base.starts_with("COM") || base.starts_with("LPT")) && base.chars().count() == 4 && base.ends_with(|c: char| c.is_numeric());
    // « . » et « .. » finissent par un point ; « C: » et « fichier:flux » ont deux-points.
    !nom.is_empty() && nom.len() <= 255 && !nom.ends_with(['.', ' ']) && !nom.contains(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c)) && !reserve
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::CompressionMethod;
    use zip::write::{SimpleFileOptions, ZipWriter};

    const PETITES: Bornes = Bornes { octets: 1 << 20, fichiers: 10 };

    fn archive(dossier: &Path, entrees: &[(&str, &[u8])]) -> PathBuf {
        let chemin = dossier.join("a.zip");
        let mut zip = ZipWriter::new(File::create(&chemin).unwrap());
        for (nom, contenu) in entrees {
            zip.start_file(*nom, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
            zip.write_all(contenu).unwrap();
        }
        zip.finish().unwrap();
        chemin
    }

    fn essayer(archive: &Path, bornes: &Bornes) -> (tempfile::TempDir, Result<(), Echec>) {
        let parent = tempfile::tempdir().unwrap();
        let dossier = parent.path().join("app");
        fs::create_dir(&dossier).unwrap();
        let fin = extraire(archive, &dossier, bornes, |_| true);
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1, "quelque chose est sorti du dossier");
        (parent, fin)
    }

    #[test]
    fn archive_ordinaire() {
        let atelier = tempfile::tempdir().unwrap();
        let archive = archive(atelier.path(), &[("App/App.exe", b"MZ"), ("App/donnees/été.txt", "été".as_bytes()), ("lisez-moi", b"")]);
        let (sortie, fin) = essayer(&archive, &PETITES);
        fin.unwrap();
        assert_eq!(fs::read(sortie.path().join("app/App/App.exe")).unwrap(), b"MZ");
        assert_eq!(fs::read_to_string(sortie.path().join("app/App/donnees/été.txt")).unwrap(), "été");
    }

    #[test]
    fn noms_pieges() {
        for nom in [
            "../dehors",
            "a/../../dehors",
            "/etc/passwd",
            "a//b",
            "C:/x",
            "C:x",
            "..\\dehors",
            "\\\\serveur\\x",
            "a/.",
            "nul",
            "a/COM1.txt",
            "a.",
            "a ",
            "a:flux",
            "",
            "a\0b",
        ] {
            assert_eq!(chemin_sur(nom), None, "{nom:?}");
        }
        for nom in ["a", "a/b.txt", "a\\b", "dossier/", ".cache/x", "console.exe", "..a/b", "COM10"] {
            assert!(chemin_sur(nom).is_some(), "{nom:?}");
        }
    }

    #[test]
    fn archives_piegees_refusees() {
        let atelier = tempfile::tempdir().unwrap();
        for nom in ["../dehors.txt", "a/../../dehors.txt", "/tmp/xenaris-dehors.txt", "..\\dehors.txt", "C:\\dehors.txt"] {
            let (_, fin) = essayer(&archive(atelier.path(), &[("bon.txt", b"1"), (nom, b"2")]), &PETITES);
            assert!(matches!(fin, Err(Echec::Probleme(_))), "{nom}");
        }
        assert!(!Path::new("/tmp/xenaris-dehors.txt").exists());

        let chemin = atelier.path().join("lien.zip");
        let mut zip = ZipWriter::new(File::create(&chemin).unwrap());
        zip.add_symlink("sortie", "/tmp", SimpleFileOptions::default()).unwrap();
        zip.start_file("sortie/dehors.txt", SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        assert!(matches!(essayer(&chemin, &PETITES).1, Err(Echec::Probleme(_))));
    }

    #[test]
    fn trop_gros_ou_trop_nombreux() {
        let atelier = tempfile::tempdir().unwrap();
        let bombe = archive(atelier.path(), &[("a", &vec![0; 700 << 10]), ("b", &vec![0; 700 << 10])]);
        assert!(fs::metadata(&bombe).unwrap().len() < 10 << 10);
        assert!(matches!(essayer(&bombe, &PETITES).1, Err(Echec::Probleme(_))));
        let noms: Vec<_> = (0..11).map(|n| n.to_string()).collect();
        let foule = archive(atelier.path(), &noms.iter().map(|n| (n.as_str(), &b""[..])).collect::<Vec<_>>());
        assert!(matches!(essayer(&foule, &PETITES).1, Err(Echec::Probleme(_))));
    }

    #[test]
    fn annulation_et_fichier_abime() {
        let atelier = tempfile::tempdir().unwrap();
        let chemin = archive(atelier.path(), &[("a", &[7; 5000])]);
        let sortie = tempfile::tempdir().unwrap();
        assert!(matches!(extraire(&chemin, sortie.path(), &PETITES, |_| false), Err(Echec::Annule)));

        let mut octets = fs::read(&chemin).unwrap();
        octets.truncate(octets.len() / 2);
        fs::write(&chemin, octets).unwrap();
        assert!(matches!(essayer(&chemin, &PETITES).1, Err(Echec::Probleme(_))));
    }
}
