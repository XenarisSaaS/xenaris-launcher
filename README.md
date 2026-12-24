# Xenaris Launcher

Un seul endroit pour installer, ouvrir et garder à jour les applications de Xenaris, et celles que tu ajoutes. Linux et Windows.

- Une application s'installe d'un clic et se met à jour toute seule : dès que tu la fermes, ou sans l'éteindre si c'est un serveur Docker.
- Une version qui ne démarre pas est retirée, la précédente revient, et le launcher dit pourquoi.
- Le launcher se met à jour lui aussi, sans se fermer sous tes yeux : la nouvelle version sert à la prochaine ouverture.
- Rien n'est lancé sans que son empreinte soit celle annoncée par GitHub.

## Installer
Prends le fichier de ton système sur la page des versions de ce dépôt : `.AppImage`, `.deb` ou `.rpm` sous Linux, `-setup.exe` sous Windows (pas besoin
d'être administrateur). Les applications Docker demandent [Docker](https://docs.docker.com/get-started/get-docker/) en plus.

## Ajouter une application
« Ajouter », puis l'adresse d'un dépôt GitHub (`https://github.com/nom/projet`) ou d'un site. Pour un dépôt privé, mets d'abord un jeton GitHub dans les
réglages : un jeton « fine-grained », limité à ce dépôt, avec le seul droit de lire le contenu. Il reste dans le coffre du système et ne part que vers GitHub.

## Rendre ton application installable
Publie une version GitHub (ni brouillon, ni préversion) avec un de ces fichiers. Rien d'autre n'est tenté.

| Système | Nom du fichier | Ce que c'est |
|---|---|---|
| Linux | `*.AppImage` | lancée telle quelle |
| Windows | `*-setup.exe` | installateur NSIS (celui de Tauri, par exemple), sans droits d'administrateur |
| Windows, à défaut | `*.zip` avec `windows`, `win`, `win32`, `win64` ou `portable` dans le nom | un seul programme, ou un programme au nom du dépôt |
| Android | `*.apk`, ni `debug` ni `unsigned` ; s'il y en a plusieurs, un par processeur (`arm64-v8a`…) ou `universal` | installé par Android, qui demande de confirmer la première fois |

- **Processeur** : un nom qui n'en dit rien est pour x64. Sinon : `x86_64`, `x64` ou `amd64`, et `arm64` ou `aarch64`.
- **Empreinte** : GitHub calcule le `digest` (sha256) de chaque fichier à son envoi. Un vieux fichier qui n'en a pas est refusé : envoie-le à nouveau.
- **Numéro** : celui du tag (`v1.4.0`). Les notes de la version s'affichent dans « Nouveautés ».
- **Démarrage** : une nouvelle version qui s'arrête avec une erreur dans les dix premières secondes est refusée.

Les applications Docker ne s'ajoutent que dans `catalogue.json`. Il leur faut un `compose.yaml` dans la version, et l'adresse locale où elles s'ouvrent.
`restore`, facultatif, est la commande qui remet les données d'avant une mise à jour ratée : le service, puis ce qu'il exécute.

## Développer
Il faut Node 24, Rust (la version est dans `src-tauri/rust-toolchain.toml`) et, sous Linux, `libwebkit2gtk-4.1-dev` et `librsvg2-dev`.

```bash
npm ci && npm ci --prefix ui
npm run dev         # ouvre le launcher
npm run verifier    # tout ce que vérifie la CI
npm run build       # fabrique les paquets de ton système
```

L'interface est dans `ui/` (React), le reste dans `src-tauri/` (Rust). `ui/src/contrat.ts` dit comment ils se parlent. Le pourquoi est dans [PLAN.md](PLAN.md).

### Android
La même interface, dans une WebView. Le moteur est en TypeScript (`ui/src/mobile/`) ; `android/` est une petite coquille Java pour ce qu'une page ne sait
pas faire : garder le jeton, télécharger, installer. Ni Gradle ni Android Studio : Java 17 et un SDK suffisent.

```bash
npm run verifier:android                            # essais, puis un APK signé avec une clé d'essai
LAUNCHER_DEPOT=proprio/depot android/construire.sh  # l'APK, dans android/sortie/
android/cle.sh proprio/depot                        # une seule fois : la clé des vraies versions, confiée aux secrets du dépôt
```
**Garde une copie de la clé** (`~/.config/xenaris`). Android n'accepte une mise à jour que signée par la même : perdue, il faut désinstaller partout. Sans clé
dans les secrets, une version sort sans APK.

### Page de téléchargement
`site/`, publiée telle quelle à chaque changement. À activer une fois dans les réglages du dépôt : Pages, puis « GitHub Actions » comme source.

## Publier une version du launcher
```bash
git tag v1.0.0 && git push origin v1.0.0
```
GitHub fabrique les paquets, les installe, les ouvre, puis les publie d'un coup. Le numéro vient du tag. Les launchers déjà installés prennent cette version tout seuls ; si le dépôt est privé, il leur faut un jeton GitHub dans les réglages. La publication passe par l'environnement
`publication` du dépôt : c'est là qu'on peut demander une validation.

## Limites
- **Android demandera des auteurs vérifiés.** Google annonce pour mars 2027, dans tous les pays, le blocage des applications dont l'auteur n'est pas inscrit, sauf
  réglage avancé sur le téléphone. Le launcher et chaque application devront l'être : [vérification des développeurs](https://developer.android.com/developer-verification).
- Sur Android, les mises à jour se cherchent quand le launcher est ouvert. Elles se posent sans rien demander à partir d'Android 12, en Wi-Fi, si le launcher a
  installé l'application ; sinon, un appui suffit. Les applications Docker n'y existent pas, et une version qui ne démarre pas ne revient pas en arrière.
- **Installé par `.deb` ou `.rpm`, le launcher ne se met pas à jour lui-même** : prends l'`.AppImage` si tu veux ne plus y penser.
- Une nouvelle version du launcher n'a pas de retour arrière. La CI l'installe et l'ouvre avant de la publier.
- **Windows n'a été essayé que sous Wine**, sans la fenêtre. Pas de macOS.
- Une application portable (`.zip`) qui range ses données à côté de son programme les perd à chaque mise à jour.
- Sous Windows, après un retour à la version d'avant, le raccourci du menu Démarrer peut ne plus marcher. Ouvre l'application depuis le launcher.
- Un serveur Docker se met à jour même s'il travaille : un scan en cours dans XenSecure Serveur est interrompu.
- XenSecure déjà installé à la main avec Docker n'est pas repris : le launcher en crée un autre, avec ses propres données.
- Sans zone de notification (GNOME d'origine), fermer la fenêtre arrête le launcher, donc la recherche de mises à jour. Tes applications restent ouvertes.
