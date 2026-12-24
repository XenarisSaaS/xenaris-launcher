//! Quel fichier d'une version convient à cet ordinateur. Dans le doute, aucun : la page des versions prend le relais.

use crate::github::Fichier;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Systeme {
    Linux,
    Windows,
    Mac,
    Autre,
}

#[derive(Clone, Copy, Debug)]
pub struct Ordinateur {
    pub systeme: Systeme,
    /// Comme l'écrit Rust : x86_64, aarch64…
    pub processeur: &'static str,
}

impl Ordinateur {
    pub fn celui_ci() -> Self {
        let systeme = match std::env::consts::OS {
            "linux" => Systeme::Linux,
            "windows" => Systeme::Windows,
            "macos" => Systeme::Mac,
            _ => Systeme::Autre,
        };
        Self { systeme, processeur: std::env::consts::ARCH }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    AppImage,
    Nsis,
    Msi,
    Zip,
    /// macOS : une image disque, avec le dossier `.app` dedans.
    Dmg,
    /// macOS : le dossier `.app` dans une archive `.app.tar.gz` (celle que Tauri fabrique pour ses mises à jour).
    AppTar,
    /// macOS : le dossier `.app` dans une archive `.zip`. À part de `Zip` : un `.app` a des liens et des droits, que macOS sait remettre.
    ZipMac,
}

/// `.AppImage` sous Linux ; sous Windows, l'installateur `*-setup.exe`, sinon `.msi`, sinon une archive `.zip` qui dit être pour Windows ;
/// sous macOS, `.dmg`, sinon `.app.tar.gz`, sinon une archive `.zip` qui dit être pour Mac.
pub fn choisir(ordinateur: Ordinateur, fichiers: &[Fichier]) -> Option<(Format, &Fichier)> {
    let parmi = |format, convient: fn(&str) -> bool| {
        let candidats = fichiers.iter().filter(|f| convient(&f.name.to_ascii_lowercase()));
        // Le plus précis d'abord ; à égalité, le premier publié.
        candidats.filter_map(|f| Some((rang(&f.name, ordinateur)?, f))).min_by_key(|(rang, _)| *rang).map(|(_, f)| (format, f))
    };
    match ordinateur.systeme {
        Systeme::Linux => parmi(Format::AppImage, |nom| nom.ends_with(".appimage")),
        Systeme::Windows => parmi(Format::Nsis, |nom| nom.ends_with("-setup.exe")).or_else(|| parmi(Format::Msi, |nom| nom.ends_with(".msi"))).or_else(|| {
            // « projet-1.0.zip » peut être n'importe quoi : du code source, une version pour Mac…
            parmi(Format::Zip, |nom| nom.ends_with(".zip") && mots(nom).any(|m| matches!(m, "win" | "windows" | "win64" | "win32" | "winx64" | "portable")))
        }),
        Systeme::Mac => parmi(Format::Dmg, |nom| nom.ends_with(".dmg"))
            .or_else(|| parmi(Format::AppTar, |nom| nom.ends_with(".app.tar.gz")))
            .or_else(|| parmi(Format::ZipMac, |nom| nom.ends_with(".zip") && mots(nom).any(|m| matches!(m, "mac" | "macos" | "macosx" | "osx" | "darwin")))),
        Systeme::Autre => None,
    }
}

fn mots(nom: &str) -> impl Iterator<Item = &str> {
    nom.split(|c: char| !c.is_ascii_alphanumeric())
}

/// Le fichier va-t-il à ce processeur, et à quel point (0 : c'est écrit) ? `None` : il est pour un autre.
///
/// Un fichier qui ne dit rien est pour x86_64 : c'est l'usage, et les autres processeurs sont toujours nommés. Sauf sous macOS, où
/// il est le plus souvent universel : il est pris faute de mieux, après celui qui nomme ce processeur et celui qui se dit universel.
fn rang(nom: &str, ordinateur: Ordinateur) -> Option<u8> {
    let nom = nom.to_ascii_lowercase().replace("x86_64", "x64").replace("x86-64", "x64");
    let mac = ordinateur.systeme == Systeme::Mac;
    let annonce = mots(&nom).find_map(|mot| match mot {
        "x64" | "amd64" | "win64" | "winx64" => Some("x86_64"),
        "arm64" | "aarch64" => Some("aarch64"),
        "x86" | "i386" | "i686" | "ia32" => Some("x86"),
        "arm" | "armhf" | "armv7" | "armv7l" => Some("arm"),
        "riscv64" => Some("riscv64"),
        "intel" if mac => Some("x86_64"),
        "silicon" if mac => Some("aarch64"),
        "universal" if mac => Some("universel"),
        _ => None,
    });
    match annonce {
        Some(processeur) if processeur == ordinateur.processeur => Some(0),
        Some("universel") => Some(1),
        None if mac => Some(2),
        None if ordinateur.processeur == "x86_64" => Some(0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINUX: Ordinateur = Ordinateur { systeme: Systeme::Linux, processeur: "x86_64" };
    const LINUX_ARM: Ordinateur = Ordinateur { processeur: "aarch64", ..LINUX };
    const WINDOWS: Ordinateur = Ordinateur { systeme: Systeme::Windows, processeur: "x86_64" };
    const WINDOWS_ARM: Ordinateur = Ordinateur { processeur: "aarch64", ..WINDOWS };
    const MAC: Ordinateur = Ordinateur { systeme: Systeme::Mac, processeur: "aarch64" };
    const MAC_INTEL: Ordinateur = Ordinateur { processeur: "x86_64", ..MAC };
    const AUTRE: Ordinateur = Ordinateur { systeme: Systeme::Autre, processeur: "x86_64" };

    fn choix(ordinateur: Ordinateur, noms: &[&str]) -> Option<(Format, String)> {
        let fichiers: Vec<_> = noms.iter().map(|nom| Fichier { id: 1, name: (*nom).into(), size: 1, digest: None }).collect();
        choisir(ordinateur, &fichiers).map(|(format, f)| (format, f.name.clone()))
    }

    /// Les noms que publie XenSecure (infra/desktop/publier/fichiers.mjs), avec l'installateur Windows sous le nom que lui donne Tauri.
    const XENSECURE: &[&str] = &[
        "compose.yaml",
        "latest.json",
        "PKGBUILD",
        "SHA256SUMS",
        "xensecure-1.4.0-arch-x86_64.tar.gz",
        "xensecure-1.4.0-linux-x86_64.deb",
        "xensecure-1.4.0-linux-x86_64.AppImage",
        "xensecure-1.4.0-linux-x86_64.rpm",
        "xensecure-1.4.0-serveur-macos-arm64.tar.gz",
        "XenSecure_1.4.0_x64-setup.exe",
    ];

    #[test]
    fn un_fichier_par_systeme() {
        assert_eq!(choix(LINUX, XENSECURE), Some((Format::AppImage, "xensecure-1.4.0-linux-x86_64.AppImage".into())));
        assert_eq!(choix(WINDOWS, XENSECURE), Some((Format::Nsis, "XenSecure_1.4.0_x64-setup.exe".into())));
        // « serveur-macos-arm64.tar.gz » n'est pas une application : ni `.dmg`, ni `.app.tar.gz`.
        for autre in [LINUX_ARM, WINDOWS_ARM, MAC, MAC_INTEL, AUTRE] {
            assert_eq!(choix(autre, XENSECURE), None);
        }
    }

    #[test]
    fn processeur_dit_ou_sous_entendu() {
        let deux = &["App-aarch64.AppImage", "App-x86_64.AppImage"];
        assert_eq!(choix(LINUX, deux).unwrap().1, "App-x86_64.AppImage");
        assert_eq!(choix(LINUX_ARM, deux).unwrap().1, "App-aarch64.AppImage");
        assert_eq!(choix(LINUX, &["App.AppImage"]).unwrap().1, "App.AppImage");
        assert_eq!(choix(LINUX_ARM, &["App.AppImage"]), None);
        assert_eq!(choix(LINUX, &["App-i386.AppImage"]), None);
        assert_eq!(choix(WINDOWS, &["App_1.0_arm64-setup.exe"]), None);
        assert_eq!(choix(WINDOWS_ARM, &["App_1.0_arm64-setup.exe"]).unwrap().0, Format::Nsis);
    }

    #[test]
    fn rien_d_autre_n_est_tente() {
        assert_eq!(choix(LINUX, &["App.deb", "App.AppImage.zsync", "App.AppImage.sig", "App-linux.zip", "App.sh", "App.exe"]), None);
        assert_eq!(
            choix(WINDOWS, &["App.exe", "App.msi.sha256", "App.zip", "App-macos-x64.zip", "App-linux-x64.zip", "source.zip", "App-setup.exe.sig"]),
            None
        );
        assert_eq!(choix(LINUX, &[]), None);
    }

    /// Les noms que donnent Tauri (launcher compris), electron-builder et les projets qui nomment à la main.
    #[test]
    fn mac() {
        let launcher = &["Xenaris-Launcher_0.2.0_universal.dmg", "Xenaris-Launcher_0.2.0_x64-setup.exe", "Xenaris-Launcher_0.2.0_amd64.AppImage"];
        for ordinateur in [MAC, MAC_INTEL] {
            assert_eq!(choix(ordinateur, launcher), Some((Format::Dmg, "Xenaris-Launcher_0.2.0_universal.dmg".into())));
        }
        assert_eq!(choix(LINUX, launcher).unwrap().0, Format::AppImage);
        assert_eq!(choix(WINDOWS, launcher).unwrap().0, Format::Nsis);
        assert_eq!(choix(AUTRE, launcher), None);

        // Le processeur écrit passe avant l'universel, qui passe avant celui qui ne dit rien.
        let trois = &["App-1.0.dmg", "App-1.0-universal.dmg", "App-1.0-arm64.dmg", "App_1.0_x64.dmg"];
        assert_eq!(choix(MAC, trois).unwrap().1, "App-1.0-arm64.dmg");
        assert_eq!(choix(MAC_INTEL, trois).unwrap().1, "App_1.0_x64.dmg");
        assert_eq!(choix(MAC, &trois[..2]).unwrap().1, "App-1.0-universal.dmg");
        assert_eq!(choix(MAC_INTEL, &["App-1.0.dmg", "App-1.0-arm64.dmg"]).unwrap().1, "App-1.0.dmg");
        assert_eq!(choix(MAC, &["App-1.0.dmg"]).unwrap().1, "App-1.0.dmg");
        assert_eq!(choix(MAC, &["App-mac-intel.dmg", "App-apple-silicon.dmg"]).unwrap().1, "App-apple-silicon.dmg");
        assert_eq!(choix(MAC_INTEL, &["App-mac-intel.dmg", "App-apple-silicon.dmg"]).unwrap().1, "App-mac-intel.dmg");
        // Pour l'autre processeur seulement : rien, plutôt qu'une application qui ne s'ouvrirait pas.
        assert_eq!(choix(MAC, &["App_1.0_x64.dmg", "App-x86_64.app.tar.gz", "App-darwin-x64.zip"]), None);
        assert_eq!(choix(MAC_INTEL, &["App_1.0_aarch64.dmg", "App-macos-arm64.zip"]), None);

        // L'image disque d'abord, puis les archives ; une archive `.zip` doit dire qu'elle est pour Mac.
        assert_eq!(choix(MAC, &["App.app.tar.gz", "App_1.0_aarch64.dmg"]).unwrap().0, Format::Dmg);
        assert_eq!(choix(MAC, &["App.app.tar.gz", "App.app.tar.gz.sig", "App_1.0_x64.dmg"]), Some((Format::AppTar, "App.app.tar.gz".into())));
        for nom in ["App-darwin-arm64.zip", "App_macos_universal.zip", "App-1.0-mac.zip", "App-osx.zip"] {
            assert_eq!(choix(MAC, &[nom]), Some((Format::ZipMac, nom.into())), "{nom}");
        }
        assert_eq!(choix(MAC, &["App.zip", "App-win32-x64.zip", "App-linux.zip", "App.dmg.sha256", "App.tar.gz", "App.pkg", "App.AppImage"]), None);
        // Et rien de tout cela ailleurs.
        for ailleurs in [LINUX, WINDOWS] {
            assert_eq!(choix(ailleurs, &["App.dmg", "App.app.tar.gz", "App-macos-x64.zip"]), None);
        }
    }

    /// Les noms que publie FastStage (paquets/publier.sh et windows.yml).
    #[test]
    fn faststage() {
        let publies = &["FastStage-1.0.42-x86_64.AppImage", "FastStage-1.0.42.exe", "FastStage-1.0.42.msi"];
        assert_eq!(choix(LINUX, publies), Some((Format::AppImage, "FastStage-1.0.42-x86_64.AppImage".into())));
        assert_eq!(choix(WINDOWS, publies), Some((Format::Msi, "FastStage-1.0.42.msi".into())));
        assert_eq!(choix(WINDOWS, &["App-1.0.msi", "App-1.0-setup.exe"]).unwrap().0, Format::Nsis);
    }

    #[test]
    fn archive_portable_faute_d_installateur() {
        assert_eq!(choix(WINDOWS, &["App-win32-x64.zip", "App-setup.exe"]).unwrap().0, Format::Nsis);
        for nom in ["App-win32-x64.zip", "App_windows_amd64.zip", "App-1.0-win64.zip", "App-portable.zip"] {
            assert_eq!(choix(WINDOWS, &[nom]).unwrap().0, Format::Zip, "{nom}");
        }
        assert_eq!(choix(WINDOWS, &["App-win-arm64.zip"]), None);
    }
}
