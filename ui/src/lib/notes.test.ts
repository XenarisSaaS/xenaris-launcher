import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fold, parseNotes } from './notes.ts';

test('titres, listes et paragraphes, sans leurs marques', () => {
  const notes = '<!-- généré -->\n## Nouveau\r\n- **Pilote** : ouvre les `pull requests`\n- [x] Mode [sombre](https://exemple.fr)\n  sur deux lignes\n\nMerci à tous,\net à bientôt.\n\n1. Un\n2. Deux\n---\n**Full Changelog**: https://github.com/a/b';
  assert.deepEqual(parseNotes(notes), [
    { kind: 'title', text: 'Nouveau' },
    { kind: 'list', items: ['Pilote : ouvre les pull requests', 'Mode sombre sur deux lignes'] },
    { kind: 'text', text: 'Merci à tous, et à bientôt.' },
    { kind: 'list', items: ['Un', 'Deux'] },
  ]);
});

test('la signature automatique de GitHub disparaît', () => {
  assert.deepEqual(parseNotes('* Corrige l’ouverture by @quelquun in https://github.com/a/b/pull/12'), [{ kind: 'list', items: ['Corrige l’ouverture'] }]);
});

test('du HTML reste du texte, et rien ne donne rien', () => {
  assert.deepEqual(parseNotes('<img src=x onerror=alert(1)>'), [{ kind: 'text', text: '<img src=x onerror=alert(1)>' }]);
  assert.deepEqual(parseNotes(' \n\n![capture](x.png)\n'), []);
});

test('un texte énorme est coupé avant d’être lu', () => {
  const [block] = parseNotes('a'.repeat(1_000_000));
  assert.equal(block?.kind === 'text' && block.text.length, 20_000);
});

test('le début : assez pour comprendre, jamais un titre sans sa suite', () => {
  const blocks = parseNotes('## Un\n- a\n- b\n- c\n## Deux\n- d\n- e\n- f');
  assert.equal(fold(blocks, 20).length, 4);
  assert.deepEqual(fold(blocks, 6), blocks.slice(0, 2));
  assert.deepEqual(fold(parseNotes('- a\n- b\n- c'), 2).length, 1);
  assert.deepEqual(fold([], 9), []);
});
