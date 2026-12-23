export type Block = { kind: 'title'; text: string } | { kind: 'text'; text: string } | { kind: 'list'; items: string[] };

/** Au-delà, ce ne sont plus des nouveautés mais un journal : la page des versions a le reste. */
const MAX = 20_000;

/** Les marques Markdown les plus courantes, retirées : on affiche du texte, jamais du HTML ni un lien venu d'ailleurs. */
const clean = (line: string) =>
  line
    .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    // « … by @quelquun in https://github.com/… » : la signature automatique de GitHub
    .replace(/ by @\S+ in https?:\/\/\S+$/, '')
    .replace(/(\*\*|__)(.+?)\1/g, '$2')
    .replace(/`([^`]+)`/g, '$1')
    .trim();

/** Les nouveautés d'une version, écrites en Markdown sur GitHub, découpées en titres, listes et paragraphes. */
export function parseNotes(source: string): Block[] {
  const blocks: Block[] = [];
  let open: Block | undefined;
  const push = (block: Block) => {
    blocks.push(block);
    open = block;
  };

  for (const raw of source.slice(0, MAX).replace(/<!--[\s\S]*?-->/g, '').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || /^(```|---+$|\*\*\*+$|===+$)/.test(line) || /^\**Full Changelog/i.test(line)) {
      open = undefined;
      continue;
    }
    const title = /^#{1,6}\s+(.*?)\s*#*$/.exec(line);
    const item = /^(?:[-*+•]|\d+[.)])\s+(?:\[[ xX]\]\s+)?(.*)$/.exec(line);
    const text = clean(title?.[1] ?? item?.[1] ?? line);
    if (!text) continue;
    if (title) {
      push({ kind: 'title', text });
      open = undefined;
    } else if (item) {
      if (open?.kind === 'list') open.items.push(text);
      else push({ kind: 'list', items: [text] });
    } else if (open?.kind === 'list') {
      // Une ligne coupée continue l'entrée d'au-dessus.
      open.items.push(`${open.items.pop()} ${text}`);
    } else if (open?.kind === 'text') open.text += ` ${text}`;
    else push({ kind: 'text', text });
  }
  return blocks;
}

/** Le début des nouveautés, `lines` lignes au plus, sans couper une liste ni finir sur un titre. Le premier bloc y est toujours. */
export function fold(blocks: Block[], lines: number): Block[] {
  let end = 0;
  for (let used = 0; end < blocks.length; end++) {
    const block = blocks[end]!;
    used += block.kind === 'list' ? block.items.length : 1;
    if (used > lines && end > 0) break;
  }
  while (end > 1 && end < blocks.length && blocks[end - 1]!.kind === 'title') end--;
  return blocks.slice(0, end);
}
