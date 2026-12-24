import assert from 'node:assert/strict';
import { test } from 'node:test';
import { chooseApk } from './apk.ts';

const ARM = ['arm64-v8a', 'armeabi-v7a', 'armeabi'];
const PC = ['x86_64', 'arm64-v8a'];
const choose = (abis: string[], ...names: string[]) => chooseApk(names.map((name, id) => ({ id, name, size: 1 })), abis)?.name;

test('l’APK du processeur, le meilleur d’abord', () => {
  const split = ['app-armeabi-v7a-release.apk', 'app-arm64-v8a-release.apk', 'app-x86_64-release.apk', 'app-universal-release.apk'];
  assert.equal(choose(ARM, ...split), 'app-arm64-v8a-release.apk');
  assert.equal(choose(['armeabi-v7a', 'armeabi'], ...split), 'app-armeabi-v7a-release.apk');
  assert.equal(choose(PC, ...split), 'app-x86_64-release.apk');
  assert.equal(choose(ARM, 'app-armv7.apk', 'app-x64.apk'), 'app-armv7.apk');
});

test('sinon l’universel, sinon le seul', () => {
  assert.equal(choose(ARM, 'app-x86_64.apk', 'app-foss.apk', 'app-universal.apk'), 'app-universal.apk');
  assert.equal(choose(ARM, 'bidule-2.1.0.apk', 'bidule-2.1.0.AppImage', 'SHA256SUMS'), 'bidule-2.1.0.apk');
  assert.equal(choose(ARM, 'Bidule.APK'), 'Bidule.APK');
  assert.equal(choose(ARM, 'app-x86.apk', 'app.apk'), 'app.apk');
});

test('dans le doute, aucun', () => {
  assert.equal(choose(ARM), undefined);
  assert.equal(choose(ARM, 'app-debug.apk', 'app-release-unsigned.apk', 'app.apk.idsig', 'app.aab', 'app.zip'), undefined);
  assert.equal(choose(ARM, 'app-x86_64.apk'), undefined);
  assert.equal(choose(['armeabi-v7a'], 'app-arm64-v8a.apk'), undefined);
  assert.equal(choose(ARM, 'app-foss.apk', 'app-play.apk'), undefined);
  // « debugger » n'est pas « debug ».
  assert.equal(choose(ARM, 'debugger-1.0.apk'), 'debugger-1.0.apk');
});
