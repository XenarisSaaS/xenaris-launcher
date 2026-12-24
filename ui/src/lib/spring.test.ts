import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spring, springAt } from './spring.ts';

const points = (easing: string) => easing.slice('linear('.length, -1).split(', ').map(Number);

test('un ressort part de 0 et se pose exactement sur 1', () => {
  for (const [damping, response] of [[1, 0.4], [0.8, 0.3], [0.7, 0.35]] as const) {
    const { easing, duration } = spring(damping, response);
    const values = points(easing);
    assert.equal(values[0], 0);
    assert.equal(values.at(-1), 1);
    assert.ok(duration > 100 && duration < 900, `${duration} ms`);
  }
});

test('amortissement 1 : jamais de dépassement ; 0,8 : un seul petit rebond', () => {
  assert.ok(points(spring(1, 0.4).easing).every((value) => value <= 1));
  const bouncy = points(spring(0.8, 0.3).easing);
  const peak = Math.max(...bouncy);
  assert.ok(peak > 1 && peak < 1.05, String(peak));
});

test('la réponse règle la vivacité, pas la forme', () => {
  assert.ok(springAt(0.1, 1, 0.3) > springAt(0.1, 1, 0.5));
  assert.equal(springAt(0, 0.8, 0.3), 0);
});
