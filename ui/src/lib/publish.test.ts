import assert from 'node:assert/strict';
import { test } from 'node:test';
import { recipe } from './publish.ts';

test('Flutter : une étape par système présent', () => {
  const both = recipe(['pubspec.yaml', 'android/build.gradle', 'windows/CMakeLists.txt', 'lib/main.dart'], 'moi/XenClothes', 'main');
  assert.equal(both?.kind, 'Flutter');
  assert.equal(both.targets, 'Android et Windows');
  assert.ok(both.signed && both.workflow.includes("--out 'XenClothes-android.apk' 'build/app/outputs/flutter-apk/app-release.apk'"));
  assert.ok(both.workflow.includes('needs: [android, windows]'));
  const phone = recipe(['mobile/pubspec.yaml', 'mobile/android/build.gradle', 'mobile/packages/x/pubspec.yaml'], 'moi/appli', 'dev');
  assert.ok(phone?.workflow.includes('working-directory: mobile\n') && phone.workflow.includes("branches: ['dev']") && !phone.workflow.includes('windows-2025'));
  assert.equal(recipe(['pubspec.yaml', 'lib/main.dart'], 'moi/bibliotheque', 'main'), undefined, 'un paquet Dart n’est pas une application');
});

test('Tauri : avec l’outil du projet', () => {
  const app = recipe(['package.json', 'pnpm-lock.yaml', 'src-tauri/tauri.conf.json'], 'moi/appli', 'main');
  assert.ok(app?.workflow.includes('pnpm exec tauri build') && !app.signed);
  assert.equal(recipe(['src-tauri/tauri.conf.json'], 'moi/appli', 'main'), undefined, 'sans verrou, on ne sait pas l’installer');
});

test('rien d’étrange ne passe dans le workflow', () => {
  assert.equal(recipe(['a"; rm -rf ~/pubspec.yaml', 'a"; rm -rf ~/android/x'], 'moi/appli', 'main'), undefined);
  assert.equal(recipe(['pubspec.yaml', 'android/x'], 'moi/appli', "main'] }"), undefined);
  assert.equal(recipe(['README.md'], 'moi/appli', 'main'), undefined);
});
