import assert from 'node:assert/strict';
import { test } from 'node:test';
import { flight, introLeft } from './opening.ts';

test('l’ouverture ne retarde jamais une interface prête : assemblage fini, zéro attente', () => {
  assert.equal(introLeft([{ currentTime: 560, endTime: 560 }, { currentTime: 900, endTime: 440 }]), 0);
  // Aucune animation (mouvement réduit, Android après l'écran du système, moteur sans animations CSS)
  assert.equal(introLeft([]), 0);
});

test('interface prête avant la fin de l’assemblage : on laisse finir le plus long, rien de plus', () => {
  assert.equal(introLeft([{ currentTime: 200, endTime: 260 }, { currentTime: 200, endTime: 560 }, { currentTime: 200, endTime: 510 }]), 360);
  // Pas encore partie (première image pas encore dessinée) : sa durée entière
  assert.equal(introLeft([{ currentTime: null, endTime: 560 }]), 560);
});

test('une animation sans fin ne bloque pas l’ouverture', () => {
  assert.equal(introLeft([{ currentTime: 10, endTime: Infinity }, { currentTime: 10, endTime: NaN }]), 0);
});

test('le rond arrive centré sur le logo de la barre, à sa taille', () => {
  assert.deepEqual(flight({ left: 530, top: 340, width: 120, height: 120 }, { left: 20, top: 20, width: 32, height: 32 }), { x: -554, y: -364, scale: 32 / 120 });
  assert.equal(flight({ left: 0, top: 0, width: 0, height: 0 }, { left: 0, top: 0, width: 32, height: 32 }).scale, 1);
});
