import assert from 'node:assert/strict';
import { test } from 'node:test';
import { amount, host, percent, remaining, size, speed, timeAgo, version } from './format.ts';

/** Les espaces insécables se lisent mal dans un test : on les compare comme des espaces. */
const plain = (text: string) => text.replaceAll(/[\u00a0\u202f]/g, ' ');

test('tailles : une unité courte, une décimale seulement quand elle dit quelque chose', () => {
  const cases: [number, string][] = [
    [0, '0 o'],
    [-5, '0 o'],
    [999, '999 o'],
    [1000, '1 Ko'],
    [640_400, '640 Ko'],
    [4_830_000, '4,8 Mo'],
    [38_000_000, '38 Mo'],
    [999_700_000, '1 Go'],
    [1_240_000_000, '1,2 Go'],
  ];
  for (const [bytes, text] of cases) assert.equal(plain(size(bytes)), text);
});

test('avancement : dans l’unité du total, du début à la fin', () => {
  assert.equal(plain(amount(38_000_000, 90_000_000)), '38 Mo sur 90');
  assert.equal(plain(amount(400_000, 90_000_000)), '0 Mo sur 90');
  assert.equal(plain(amount(640_000_000, 1_240_000_000)), '0,6 Go sur 1,2');
  assert.equal(plain(amount(95_000_000, 90_000_000)), '90 Mo sur 90');
  assert.equal(plain(amount(38_000_000)), '38 Mo');
});

test('pourcentage : 100 seulement quand tout est là, rien quand le total est inconnu', () => {
  assert.equal(percent(0, 90), 0);
  assert.equal(percent(38, 90), 42);
  assert.equal(percent(89.99, 90), 99);
  assert.equal(percent(90, 90), 100);
  assert.equal(percent(12), undefined);
  assert.equal(percent(12, 0), undefined);
});

test('vitesse et temps restant', () => {
  assert.equal(plain(speed(4_200_000)), '4,2 Mo/s');
  assert.equal(plain(speed(820_000)), '820 Ko/s');
  assert.equal(remaining(4), 'encore quelques secondes');
  assert.equal(plain(remaining(37)), 'encore 40 s');
  assert.equal(plain(remaining(170)), 'encore 3 min');
  assert.equal(plain(remaining(4200)), 'encore 1 h 10');
  assert.equal(plain(remaining(3600)), 'encore 1 h');
});

test('versions, adresses et dates', () => {
  assert.equal(version('v1.4.0'), '1.4.0');
  assert.equal(version('1.4.0'), '1.4.0');
  assert.equal(version('vendredi'), 'vendredi');
  assert.equal(host('http://localhost:3000/'), 'localhost:3000');
  assert.equal(host('pas une adresse'), 'pas une adresse');
  const now = Date.parse('2026-12-23T12:00:00Z');
  assert.equal(timeAgo('2026-12-23T12:00:20Z', now), 'à l’instant');
  assert.equal(plain(timeAgo('2026-12-20T12:00:00Z', now)), 'il y a 3 jours');
  assert.equal(timeAgo('n’importe quoi', now), '');
});
