//! Quel fichier d'une version convient à cet ordinateur. Dans le doute, aucun : la page des versions prend le relais.

use crate::github::Fichier;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Systeme {
    Linux,
    Windows,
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
}

/// `.AppImage` sous Linux ; sous Windows, l'installateur `*-setup.exe`, sinon `.msi`, sinon une archive `.zip` qui dit être pour Windows.
pub fn choisir(ordinateur: Ordinateur, fichiers: &[Fichier]) -> Option<(Format, &Fichier)> {
    let parmi = |format, convient: fn(&str) -> bool| {
        let bon = |f: &&Fichier| convient(&f.name.to_ascii_lowercase()) && pour_ce_processeur(&f.name, ordinateur.processeur);
        fichiers.iter().find(bon).map(|f| (format, f))
    };
    match ordinateur.systeme {
        Systeme::Linux => parmi(Format::AppImage, |nom| nom.ends_with(".appimage")),
        Systeme::Windows => parmi(Format::Nsis, |nom| nom.ends_with("-setup.exe")).or_else(|| parmi(Format::Msi, |nom| nom.ends_with(".msi"))).or_else(|| {
            // « projet-1.0.zip » peut être n'importe quoi : du code source, une version pour Mac…
            parmi(Format::Zip, |nom| nom.ends_with(".zip") && mots(nom).any(|m| matches!(m, "win" | "windows" | "win64" | "win32" | "winx64" | "portable")))
        }),
        Systeme::Autre => None,
    }
}

fn mots(nom: &str) -> impl Iterator<Item = &str> {
    nom.split(|c: char| !c.is_ascii_alphanumeric())
}

/// Un fichier qui ne dit rien est pour x86_64 : c'est l'usage, et les autres processeurs sont toujours nommés.
fn pour_ce_processeur(nom: &str, processeur: &str) -> bool {
    let nom = nom.to_ascii_lowercase().replace("x86_64", "x64").replace("x86-64", "x64");
    let annonce = mots(&nom).find_map(|mot| match mot {
        "x64" | "amd64" | "win64" | "winx64" => Some("x86_64"),
        "arm64" | "aarch64" => Some("aarch64"),
        "x86" | "i386" | "i686" | "ia32" => Some("x86"),
        "arm" | "armhf" | "armv7" | "armv7l" => Some("arm"),
        "riscv64" => Some("riscv64"),
        _ => None,
    });
    annonce.unwrap_or("x86_64") == processeur
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINUX: Ordinateur = Ordinateur { systeme: Systeme::Linux, processeur: "x86_64" };
    const LINUX_ARM: Ordinateur = Ordinateur { processeur: "aarch64", ..LINUX };
    const WINDOWS: Ordinateur = Ordinateur { systeme: Systeme::Windows, processeur: "x86_64" };
    const WINDOWS_ARM: Ordinateur = Ordinateur { processeur: "aarch64", ..WINDOWS };
    const MAC: Ordinateur = Ordinateur { systeme: Systeme::Autre, processeur: "aarch64" };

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
        for autre in [LINUX_ARM, WINDOWS_ARM, MAC] {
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
