# Xenaris Launcher : plan de la première version

Un seul endroit pour installer, ouvrir et mettre à jour les applications de Gabin (et les suivantes), dans l'esprit du client Riot,
avec le même style que XenSecure. Tauri 2 : coquille en Rust (`src-tauri/`), interface en React (`ui/`). Linux et Windows d'abord.

## Ce qu'il fait
1. **Bibliothèque** : les applications du catalogue et celles que l'utilisateur ajoute (adresse d'un dépôt GitHub, ou d'un site).
2. **Page d'une application** : gros bouton unique (Installer → progression → Ouvrir → Mettre à jour), nouveautés, version, taille, désinstaller.
3. **Mises à jour** : cherchées à l'ouverture puis toutes les 30 minutes, installées seules (réglage, actif d'origine). Une application ouverte n'est jamais
   touchée : la mise à jour part dès qu'elle se ferme. Un serveur Docker, lui, reste allumé : ses images sont téléchargées d'abord, puis ses conteneurs remplacés.
4. **Réglages** : mises à jour automatiques, démarrer avec le PC, jeton GitHub pour les dépôts privés (coffre du système, jamais dans un fichier), dossier d'installation (affiché).

## Trois sortes d'applications
| `kind` | Installer | Ouvrir | Mettre à jour |
|---|---|---|---|
| `release` | dernier fichier publié sur GitHub Releases pour ce système | lance le programme | nouvelle version à côté, l'ancienne gardée jusqu'au premier lancement réussi |
| `docker` | prend `compose.yaml` dans la version, `docker compose -p <id> up -d --pull always` | ouvre l'adresse locale | nouveau `compose.yaml`, `pull`, puis `up -d` ; gardée si les conteneurs vont bien et que l'adresse répond |
| `web` | rien | ouvre l'adresse dans le navigateur | rien |

Fichiers reconnus (`release`) : Linux `.AppImage` ; Windows `*-setup.exe` NSIS (`/S /D=dossier`) ou `.zip` portable. Rien d'autre n'est tenté :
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

## Hors de cette version (à dire, pas à faire)
Compte, boutique, chat, macOS, applications Android (le code garde `lib.rs` + `main.rs` comme le demande Tauri mobile, sans rien promettre).

## Catalogue de départ
`catalogue.json`, embarqué : XenSecure (`release`, dépôt `XenarisSaaS/XenSecure`) et XenSecure Serveur (`docker`, même dépôt, port 3000). Les autres applications
de Gabin s'ajoutent par leur adresse : ne pas inventer de dépôt ni d'adresse.
