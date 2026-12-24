# Xenaris Launcher : comment il est fait, et pourquoi

Un seul endroit pour installer, ouvrir et mettre à jour les applications de Gabin (et les suivantes), dans l'esprit du client Riot,
avec le même style que XenSecure. Tauri 2 : coquille en Rust (`src-tauri/`), interface en React (`ui/`). La même interface sert sur Android (`android/`), avec un moteur en TypeScript (`ui/src/mobile/`).

## Ce qu'il fait
1. **Bibliothèque** : les applications du catalogue et celles que l'utilisateur ajoute (adresse d'un dépôt GitHub, ou d'un site).
2. **Page d'une application** : gros bouton unique (Installer → progression → Ouvrir → Mettre à jour), nouveautés, version, taille, désinstaller.
3. **Mises à jour** : cherchées à l'ouverture puis toutes les 30 minutes, installées seules (réglage, actif d'origine). Une application ouverte n'est jamais
   touchée : la mise à jour part dès qu'elle se ferme. Un serveur Docker, lui, reste allumé : ses images sont téléchargées d'abord, puis ses conteneurs remplacés.
4. **Réglages** : mises à jour automatiques, démarrer avec le PC, compte GitHub (coffre du système, jamais dans un fichier), dossier d'installation (affiché).
5. **Administration** : le catalogue commun, pour le compte GitHub qui peut écrire dans ce dépôt.

## Trois sortes d'applications
| `kind` | Installer | Ouvrir | Mettre à jour |
|---|---|---|---|
| `release` | dernier fichier publié sur GitHub Releases pour ce système | lance le programme | nouvelle version à côté, l'ancienne gardée jusqu'au premier lancement réussi |
| `docker` | prend `compose.yaml` dans la version, `docker compose -p <id> up -d --pull always` | ouvre l'adresse locale | nouveau `compose.yaml`, `pull`, puis `up -d` ; gardée si les conteneurs vont bien et que l'adresse répond |
| `web` | rien | ouvre l'adresse dans le navigateur | rien |

Fichiers reconnus (`release`) : Linux `.AppImage` ; Windows `*-setup.exe` NSIS (`/S /D=dossier`), `.msi` (extrait par `msiexec /a`) ou `.zip` portable ;
macOS `.dmg`, `.app.tar.gz` ou `.zip` pour Mac ; Android `.apk`. Rien d'autre n'est tenté :
l'application est alors « pas disponible sur ce système », avec le lien de la page des versions.

## Quand une nouvelle version ne démarre pas
La précédente revient, la version est retenue comme refusée (plus proposée ni réessayée seule, jusqu'à la suivante) et l'explication reste affichée, même après
un redémarrage du launcher. Pour un serveur Docker : les empreintes de ses images sont notées avant le téléchargement, puis leurs noms leur sont rendus ; si la
nouvelle version a transformé les données, la commande `restore` du catalogue remet la copie d'avant (XenSecure en fait une avant chaque migration). Si rien
ne redémarre, c'est dit tel quel, et rien n'est effacé. Chaque étape est notée avant de commencer : coupée, la mise à jour se finit plus tard.

## Android
La même interface, avec un moteur en TypeScript et une coquille Java (`android/`), plutôt que Tauri mobile : ni Gradle, ni Rust à compiler pour chaque
processeur, et presque rien du moteur d'ordinateur (processus, archives, Docker, retour arrière) n'a de sens sur un téléphone, où Android installe,
lance et arrête lui-même. Le prix : les règles du catalogue et les phrases de GitHub existent deux fois, avec les mêmes cas d'essai des deux côtés.

## macOS
Le même moteur, avec les outils du système plutôt que de nouvelles bibliothèques (`src-tauri/src/mac.rs`, derrière `cfg(target_os = "macos")`).

- **Installer** : l'image disque est montée par `hdiutil` sans fenêtre ni icône, en lecture seule, dans le dossier de réception ; le `.app` est copié
  par `ditto` (liens, droits et signature gardés) dans le dossier de la version, comme partout ailleurs ; l'image est démontée quoi qu'il arrive
  (échec, annulation), et une image restée montée par un launcher coupé net est démontée avant la suivante. Archives : `tar` et `ditto`.
- **Quarantaine** : retirée du `.app` posé, et de lui seul. C'est le launcher qui l'a téléchargé, et son empreinte est celle de GitHub : la même
  confiance que pour un `.AppImage` rendu exécutable.
- **Ouvrir** : par `open -W`, pas en lançant le programme. L'application demande alors ses permissions (micro, dossiers…) en son nom et non au nom
  du launcher. `open` reste tant qu'elle est ouverte : c'est lui qui est suivi. Le prix : son code de fin n'est pas celui de l'application.
- **Savoir si elle tourne, l'arrêter** : macOS n'a pas de `/proc` ; `ps` donne l'heure de départ, les parents et le chemin de chaque programme.
  L'application n'est pas l'enfant du launcher : elle est retrouvée par son dossier `.app`, puis arrêtée avec ses descendants.
- **Le launcher lui-même** : un seul `.dmg` universel (Intel et Apple Silicon), signé ad hoc faute de compte Apple Developer. Il se met à jour en
  échangeant son dossier `.app` contre le nouveau, sur place ; le launcher ouvert garde l'ancien en mémoire jusqu'à sa fermeture. La connexion à
  GitHub va dans le trousseau (`apple-native-keyring-store`, la seule dépendance ajoutée : sans elle, pas de coffre). Démarrer avec l'ordinateur :
  un agent de lancement (`~/Library/LaunchAgents`), posé par le même module que sous Windows et Linux.

## Vérifier et publier
- `ci.yml` : chaque push sur `main` et chaque pull request, sous Linux, Windows et macOS ; Android ; relecture des workflows (actionlint, shellcheck, zizmor).
- `version.yml` (« Nouvelle version », à la main) : calcule le numéro, pousse le commit et l'étiquette, puis **appelle** `application.yml` : une
  étiquette poussée par le jeton d'un workflow n'en déclenche aucun autre.
- `application.yml` : fabrique, installe et ouvre chaque paquet, puis publie d'un coup. Aucun cache, des actions épinglées par SHA, des permissions
  données travail par travail, les secrets donnés aux seules étapes qui signent.
- L'interface embarquée est toujours celle du commit : `tauri build` la construit lui-même (`beforeBuildCommand`), en CI comme à la main.

## Sécurité (non négociable)
- Un fichier n'est exécuté qu'après vérification de l'empreinte `digest` (sha256) donnée par l'API GitHub, en HTTPS. Pas d'empreinte : pas d'installation.
- Téléchargement dans `*.part`, renommé une fois vérifié. Archives : aucun chemin ne sort du dossier, aucun lien, taille décompressée bornée.
- L'interface ne donne que des identifiants : ni chemin, ni commande, ni adresse à exécuter. Tout est revalidé en Rust.
- Le jeton ne part que vers `api.github.com` ; les redirections vers le stockage de GitHub se font sans lui. Il n'est jamais renvoyé à l'interface ni écrit dans un journal.
- CSP stricte, capacités Tauri minimales, aucune page distante dans la fenêtre du launcher.

## Catalogue commun et administrateur
Pas de serveur, pas de base, pas de mot de passe à nous : `catalogue.json`, à la racine de ce dépôt, est lu par tous les launchers par l'API GitHub (ETag, copie
sur le disque, copie embarquée en dernier recours). L'administrateur est celui à qui GitHub permet d'écrire dans ce dépôt : la même confiance que pour le launcher
lui-même, qui se met à jour d'ici. Cacher la page Administration n'est qu'un confort : sans ce droit, GitHub refuse l'écriture.

- Une ligne du catalogue passe les mêmes contrôles qu'un ajout de l'utilisateur ; une ligne abîmée est ignorée, un fichier illisible laisse le catalogue d'avant.
- La page Administration ne touche GitHub que par la commande `github`, bornée en Rust : lire, écrire un fichier, créer une branche, ouvrir une pull request.
  Le jeton n'arrive jamais dans l'interface.
- Se connecter : la session de GitHub CLI si l'ordinateur en a une, sinon un code à taper sur GitHub (application GitHub de l'administrateur, jeton de huit heures
  renouvelé seul), sinon un jeton à coller.
- L'ajout automatique se fait depuis le launcher de l'administrateur : il faudrait sinon laisser un jeton d'écriture sur un serveur.

## Ouverture et mouvements
- **Ouverture** (une fois par lancement, moins de 1,2 s) : `ui/index.html` pose le fond du thème et le logo avant tout JavaScript (`ui/public/ouverture.css`
  et `ouverture.js`) ; les trois éclats du X s'assemblent en CSS, puis `ui/src/app/opening.ts` fait voler le rond jusqu'au logo de la barre pendant que
  l'écran s'efface. Elle ne retient ni clic ni touche, et n'attend que la fin de son propre assemblage. Mouvement réduit : un fondu.
- **Android 12 et plus** : l'écran de démarrage du système joue le même assemblage (`android/res/drawable/ouverture.xml`, `values-v31`), reste jusqu'à la
  première image de la page (`Accueil.java`), et la page reprend le logo au même endroit (`Pont.ouverture`).
- **Ailleurs** : que des transformations et de l'opacité. Affiche qui s'approche à « Ouvrir », reflet et battement du bouton en fin d'installation
  (`ui/src/ui/effects.ts`), cartes qui répondent au pointeur, pages qui se relaient par View Transitions quand le moteur les connaît (`app/route.ts`).

## Hors de cette version (à dire, pas à faire)
Boutique, paiement, chat, et les iPhone : Apple n'y laisse installer que ce qui vient de l'App Store. La signature d'Apple et la notarisation du
launcher pour macOS : il faut un compte Apple Developer ; les secrets sont prévus dans `application.yml`, sautés tant qu'ils manquent.

## Catalogue de départ
XenSecure (`release`, dépôt `XenarisSaaS/XenSecure`), FastStage (`release`, dépôt `xXxenarisXx/FastStage`) et XenSecure Serveur (`docker`, dépôt de XenSecure, port 3000).
Les suivantes s'ajoutent depuis la page Administration.
