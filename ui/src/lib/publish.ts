/** « Préparer la publication » : le fichier qui apprend à un projet à publier une version à chaque changement, prêt pour le launcher. */

export interface Recipe {
  kind: 'Flutter' | 'Tauri';
  targets: string;
  workflow: string;
  /** Le projet fabrique une application Android : il lui faut la clé de signature */
  signed: boolean;
}

/** Où le workflow est posé dans le projet. */
export const WORKFLOW = '.github/workflows/xenaris.yml';

const CHECKOUT = `- uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false`;
const upload = (name: string, path: string, more = '') => `- uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: ${name}
          path: ${path}
          if-no-files-found: ${more || 'error'}
          retention-days: 3
          compression-level: 0`;

const head = (branch: string) => `# Posé par Xenaris Launcher. À chaque changement sur ${branch} : une nouvelle version, que le launcher installe chez tout le monde.
name: Publier

on:
  push:
    branches: ['${branch}']
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: publier

defaults:
  run:
    shell: bash

env:
  VERSION: 1.0.\${{ github.run_number }}

jobs:
`;

const publish = (needs: string[]) => `  publier:
    name: Version GitHub
    needs: [${needs.join(', ')}]
    runs-on: ubuntu-24.04
    timeout-minutes: 10
    permissions:
      contents: write # créer la version GitHub
    steps:
      - uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2
        with:
          path: recus
          merge-multiple: true
      - name: Publication
        env:
          GH_TOKEN: \${{ github.token }}
          GH_REPO: \${{ github.repository }}
        run: |
          mkdir publier
          find recus -type f | while read -r fichier; do
            nom=$(basename "$fichier")
            mv "$fichier" "publier/\${nom// /-}"
          done
          # En brouillon jusqu'au dernier fichier : personne ne doit voir une version à moitié remplie.
          gh release create "v$VERSION" publier/* --draft --target "$GITHUB_SHA" --generate-notes --title "$VERSION"
          gh release edit "v$VERSION" --draft=false --latest
`;

/** Un chemin venu du dépôt finit dans un fichier YAML et une commande : seulement ce qui ne peut rien y changer. */
const SAFE = /^[\w./-]*$/;

/** Le dossier du fichier cherché, au plus près de la racine. « . » : la racine elle-même. */
function folderOf(paths: readonly string[], file: string): string | undefined {
  const found = paths.filter((path) => path === file || path.endsWith(`/${file}`)).toSorted((a, b) => a.split('/').length - b.split('/').length)[0];
  if (found === undefined || !SAFE.test(found)) return undefined;
  return found === file ? '.' : found.slice(0, -file.length - 1);
}

const under = (folder: string, path: string) => (folder === '.' ? path : `${folder}/${path}`);

function flutter(folder: string, paths: readonly string[], name: string, branch: string): Recipe | undefined {
  const has = (target: string) => paths.some((path) => path.startsWith(under(folder, `${target}/`)));
  const setup = `- uses: subosito/flutter-action@65e5822761c45b7f5db6a348c78e39e77e3ff2dc # v2.24.0
        with:
          channel: stable`;
  const jobs: string[] = [];
  const targets: string[] = [];
  let text = '';
  if (has('android')) {
    jobs.push('android');
    targets.push('Android');
    text += `  android:
    runs-on: ubuntu-24.04
    timeout-minutes: 45
    steps:
      # La clé n'est donnée qu'aux deux étapes qui s'en servent : ni Gradle ni les dépendances du projet ne la voient.
      - name: Clé de signature
        env:
          CLE: \${{ secrets.ANDROID_CLE_BASE64 }}
        run: |
          [ -n "$CLE" ] || { echo '::error::Il manque la clé de signature Android. Une fois pour toutes, depuis le dossier du launcher : bash android/cle.sh '"$GITHUB_REPOSITORY"; exit 1; }
      ${CHECKOUT}
      ${setup}
      - name: Construction
        working-directory: ${folder}
        run: |
          flutter pub get
          flutter build apk --release --build-name "$VERSION" --build-number "$GITHUB_RUN_NUMBER"
      # Toujours la même clé : sans elle, Android refuserait d'installer une version par-dessus la précédente.
      - name: Signature
        env:
          CLE: \${{ secrets.ANDROID_CLE_BASE64 }}
          MOT_DE_PASSE: \${{ secrets.ANDROID_CLE_MOT_DE_PASSE }}
        run: |
          base64 -d <<< "$CLE" > "$RUNNER_TEMP/cle.p12"
          outils=$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -1)
          "$outils/apksigner" sign --ks "$RUNNER_TEMP/cle.p12" --ks-pass env:MOT_DE_PASSE --out '${name}-android.apk' '${under(folder, 'build/app/outputs/flutter-apk/app-release.apk')}'
          rm "$RUNNER_TEMP/cle.p12"
      ${upload('android', `${name}-android.apk`)}

`;
  }
  if (has('windows')) {
    jobs.push('windows');
    targets.push('Windows');
    text += `  windows:
    runs-on: windows-2025
    timeout-minutes: 45
    steps:
      ${CHECKOUT}
      ${setup}
      - name: Construction
        working-directory: ${folder}
        run: |
          flutter pub get
          flutter build windows --release --build-name "$VERSION" --build-number "$GITHUB_RUN_NUMBER"
          # Sans ces trois fichiers, l'application ne s'ouvre pas sur un Windows tout neuf.
          cp /c/Windows/System32/{msvcp140,vcruntime140,vcruntime140_1}.dll build/windows/x64/runner/Release/
      - name: Archive
        shell: pwsh
        run: Compress-Archive -Path '${under(folder, 'build/windows/x64/runner/Release/*')}' -DestinationPath '${name}-windows-x64.zip'
      ${upload('windows', `${name}-windows-x64.zip`)}

`;
  }
  if (has('macos')) {
    jobs.push('macos');
    targets.push('macOS');
    text += `  macos:
    runs-on: macos-15
    timeout-minutes: 45
    steps:
      ${CHECKOUT}
      ${setup}
      # Pour Intel et Apple Silicon à la fois. Sans compte Apple Developer : signée « pour cet ordinateur », ce qui suffit au launcher.
      - name: Construction
        working-directory: ${folder}
        run: |
          flutter pub get
          flutter build macos --release --build-name "$VERSION" --build-number "$GITHUB_RUN_NUMBER"
          mkdir image
          cp -R build/macos/Build/Products/Release/*.app image/
          hdiutil create -volname '${name}' -srcfolder image -ov -format UDZO "$GITHUB_WORKSPACE/${name}-macos-universal.dmg"
      ${upload('macos', `${name}-macos-universal.dmg`)}

`;
  }
  if (jobs.length === 0) return undefined;
  return { kind: 'Flutter', targets: targets.length > 2 ? `${targets.slice(0, -1).join(', ')} et ${targets.at(-1)}` : targets.join(' et '), workflow: head(branch) + text + publish(jobs), signed: has('android') };
}

const INSTALL: [lock: string, install: string, run: string][] = [
  ['pnpm-lock.yaml', 'npm install -g pnpm && pnpm install --frozen-lockfile', 'pnpm exec'],
  ['yarn.lock', 'npm install -g yarn && yarn install --frozen-lockfile', 'yarn run'],
  ['package-lock.json', 'npm ci', 'npx'],
];

function tauri(folder: string, paths: readonly string[], branch: string): Recipe | undefined {
  // src-tauri/tauri.conf.json : le projet est le dossier au-dessus.
  const project = folder.includes('/') ? folder.slice(0, folder.lastIndexOf('/')) : '.';
  const [, install, run] = INSTALL.find(([lock]) => paths.includes(under(project, lock))) ?? [];
  if (!install) return undefined;
  const text = `  paquets:
    name: \${{ matrix.systeme }}
    runs-on: \${{ matrix.machine }}
    timeout-minutes: 60
    strategy:
      matrix:
        include:
          - systeme: Windows
            machine: windows-2025
            paquet: nsis
          - systeme: Linux
            machine: ubuntu-22.04
            paquet: appimage
          # Un seul paquet pour Intel et Apple Silicon. Sans compte Apple Developer : signature ad hoc, ce qui suffit au launcher.
          - systeme: macOS
            machine: macos-15
            paquet: dmg
            cible: --target universal-apple-darwin
    steps:
      ${CHECKOUT}
      - uses: actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1 # v7.1.0
        with:
          node-version: 24
          package-manager-cache: false
      - name: Bibliothèques de la fenêtre
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update -q
          sudo apt-get install -yq --no-install-recommends libwebkit2gtk-4.1-dev librsvg2-dev patchelf
      - name: Les deux processeurs des Mac
        if: runner.os == 'macOS'
        working-directory: ${folder}
        run: rustup target add aarch64-apple-darwin x86_64-apple-darwin
      - name: Construction
        working-directory: ${project}
        run: |
          ${install}
          ${run} tauri build --bundles \${{ matrix.paquet }} \${{ matrix.cible }} --config "{\\"version\\":\\"$VERSION\\",\\"bundle\\":{\\"macOS\\":{\\"signingIdentity\\":\\"-\\"}}}"
      ${upload('paquet-${{ matrix.systeme }}', `|
            **/target/release/bundle/nsis/*-setup.exe
            **/target/release/bundle/appimage/*.AppImage
            **/target/universal-apple-darwin/release/bundle/dmg/*.dmg`)}

`;
  return { kind: 'Tauri', targets: 'Windows, Linux et macOS', workflow: head(branch) + text + publish(['paquets']), signed: false };
}

/** La recette d'un projet, d'après ses fichiers. undefined : pas de modèle pour lui. */
export function recipe(paths: readonly string[], repo: string, branch: string): Recipe | undefined {
  const name = repo.slice(repo.indexOf('/') + 1);
  if (!SAFE.test(name) || !SAFE.test(branch)) return undefined;
  const shell = folderOf(paths, 'tauri.conf.json');
  if (shell !== undefined && shell !== '.') return tauri(shell, paths, branch);
  const app = folderOf(paths, 'pubspec.yaml');
  return app === undefined ? undefined : flutter(app, paths, name, branch);
}
