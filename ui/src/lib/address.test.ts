import assert from 'node:assert/strict';
import { test } from 'node:test';
import { addressProblem } from './address.ts';

test('les adresses plausibles passent, le launcher tranchera', () => {
  for (const ok of ['https://github.com/nom/projet', 'github.com/nom/projet', 'nom/projet', ' https://exemple.fr ', 'localhost:3000', 'http://192.168.1.4:8080']) assert.equal(addressProblem(ok), undefined, ok);
});

test('les fautes évidentes disent quoi corriger', () => {
  assert.match(addressProblem('  ')!, /^Écris/);
  assert.match(addressProblem('github.com / nom')!, /espace/);
  assert.match(addressProblem('javascript:alert(1)')!, /https/);
  assert.match(addressProblem('file:///etc/passwd')!, /https/);
  assert.match(addressProblem('projet')!, /fin de l’adresse/);
});
