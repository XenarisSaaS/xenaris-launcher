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

Fichiers reconnus (`release`) : Linux `.AppImage` ; Windows `*-setup.exe` NSIS (`/S /D=dossier`), `.msi` (extrait par `msiexec /a`) ou `.zip` portable ; Android `.apk`. Rien d'autre n'est tenté :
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
Boutique, paiement, chat, macOS, et les iPhone : Apple n'y laisse installer que ce qui vient de l'App Store.

## Catalogue de départ
XenSecure (`release`, dépôt `XenarisSaaS/XenSecure`), FastStage (`release`, dépôt `xXxenarisXx/FastStage`) et XenSecure Serveur (`docker`, dépôt de XenSecure, port 3000).
Les suivantes s'ajoutent depuis la page Administration.
