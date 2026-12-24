//! Les fichiers JSON du launcher : écrits d'un seul coup, relus sans jamais empêcher l'ouverture.

use serde::{Serialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

/// Absent ou abîmé : la valeur d'origine. L'abîmé est gardé à côté, pour comprendre ; il n'est plus relu.
pub fn lire<T: DeserializeOwned + Default>(fichier: &Path) -> T {
    let Ok(contenu) = fs::read(fichier) else { return T::default() };
    serde_json::from_slice(&contenu).unwrap_or_else(|_| {
        let _ = fs::rename(fichier, fichier.with_extension("abime"));
        T::default()
    })
}

/// Fichier temporaire, puis renommage : une coupure laisse l'ancien ou le nouveau, jamais la moitié d'un.
pub fn ecrire(fichier: &Path, valeur: &impl Serialize) -> io::Result<()> {
    if let Some(dossier) = fichier.parent() {
        fs::create_dir_all(dossier)?;
    }
    let temporaire = fichier.with_extension("tmp");
    let mut sortie = File::create(&temporaire)?;
    sortie.write_all(&serde_json::to_vec_pretty(valeur)?)?;
    sortie.sync_all()?;
    drop(sortie);
    etape!("json-ecrit");
    fs::rename(&temporaire, fichier)
}

/// Maintenant, comme l'écrit GitHub : 2026-12-24T08:30:00Z.
pub fn maintenant() -> String {
    let seconde = time::OffsetDateTime::now_utc().replace_nanosecond(0).expect("zéro est une valeur permise");
    seconde.format(&time::format_description::well_known::Rfc3339).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relu_meme_abime() {
        let dossier = tempfile::tempdir().unwrap();
        let fichier = dossier.path().join("sous/liste.json");
        assert_eq!(lire::<Vec<u32>>(&fichier), [0; 0]);
        ecrire(&fichier, &[1, 2]).unwrap();
        ecrire(&fichier, &[1, 2, 3]).unwrap();
        assert_eq!(lire::<Vec<u32>>(&fichier), [1, 2, 3]);
        assert!(!fichier.with_extension("tmp").exists());

        fs::write(&fichier, "[1, 2").unwrap();
        assert_eq!(lire::<Vec<u32>>(&fichier), [0; 0]);
        assert_eq!(fs::read_to_string(fichier.with_extension("abime")).unwrap(), "[1, 2");
        ecrire(&fichier, &[4]).unwrap();
        assert_eq!(lire::<Vec<u32>>(&fichier), [4]);
    }

    #[test]
    fn date_comme_celles_de_github() {
        let date = maintenant();
        assert!(date.len() == 20 && date.ends_with('Z') && date.as_bytes()[10] == b'T', "{date}");
    }
}
