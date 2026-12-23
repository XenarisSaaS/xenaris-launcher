import assert from 'node:assert/strict';
import { test } from 'node:test';
import { DRAWINGS, draw, hash, pattern } from './pattern.ts';

test('le même identifiant donne toujours la même affiche, un autre en donne une autre', () => {
  assert.equal(pattern('xensecure'), pattern('xensecure'));
  assert.notEqual(pattern('xensecure'), pattern('xensecure-serveur'));
  for (let i = 0; i < DRAWINGS.length; i++) assert.notEqual(draw(i, 'a'), draw(i, 'b'));
});

test('chaque dessin est un tracé fermé, fait de nombres, et reste léger', () => {
  for (const id of ['', 'a', 'xensecure', 'owner-un-nom-de-depot-tres-long', 'é😀']) {
    for (let i = 0; i < DRAWINGS.length; i++) {
      const d = draw(i, id);
      assert.match(d, /^M[-0-9. MLAVaZ]+Z$/, `dessin ${i}, « ${id} »`);
      assert.ok(d.length < 160_000, `dessin ${i} : ${d.length} caractères`);
    }
  }
});

test('les familles se partagent bien les identifiants', () => {
  const count = DRAWINGS.map(() => 0);
  for (let i = 0; i < 1000; i++) count[hash(`appli-${i}`) % DRAWINGS.length]!++;
  assert.ok(Math.min(...count) > 140, count.join(' '));
});
