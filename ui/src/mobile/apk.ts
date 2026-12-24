/** Quel fichier d'une version convient à ce téléphone. Dans le doute, aucun : la page des versions prend le relais. Son jumeau : fichiers.rs. */
import type { Asset } from './github.ts';

/** Les noms d'Android, et ceux que les auteurs écrivent. */
const ABI: Record<string, string> = {
  arm64: 'arm64-v8a',
  aarch64: 'arm64-v8a',
  armeabi: 'armeabi-v7a',
  armv7: 'armeabi-v7a',
  armv7a: 'armeabi-v7a',
  armhf: 'armeabi-v7a',
  arm: 'armeabi-v7a',
  x64: 'x86_64',
  amd64: 'x86_64',
  x86: 'x86',
  i686: 'x86',
};

/** L'APK du processeur, sinon l'universel, sinon le seul qui ne dit rien. Ni celui d'un développeur, ni un fichier qu'Android refuserait. */
export function chooseApk(assets: readonly Asset[], abis: readonly string[]): Asset | undefined {
  const files = assets.flatMap((asset) => {
    const name = asset.name.toLowerCase().replaceAll(/x86[_-]64/g, 'x64');
    const words = name.split(/[^a-z0-9]+/);
    if (!name.endsWith('.apk') || words.includes('debug') || words.includes('unsigned')) return [];
    return [{ asset, universal: words.includes('universal'), abi: words.map((word) => Object.hasOwn(ABI, word) && ABI[word]).find(Boolean) }];
  });
  for (const abi of abis) {
    const exact = files.find((file) => file.abi === abi);
    if (exact) return exact.asset;
  }
  const others = files.filter((file) => !file.abi);
  return (others.find((file) => file.universal) ?? (others.length === 1 ? others[0] : undefined))?.asset;
}
