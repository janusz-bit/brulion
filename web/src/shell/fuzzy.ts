/**
 * Diacritic-insensitive fuzzy filter for Command Palette (`Ctrl+K`) and Quick Switcher (`Ctrl+O`).
 */

export function foldText(input: string): string {
  return input
    .toLowerCase()
    .replaceAll('ł', 'l')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

export function fuzzyScore(query: string, candidate: string): number {
  const q = foldText(query.trim());
  if (!q) return 1;
  const hay = foldText(candidate);
  if (hay === q) return 100;
  if (hay.startsWith(q)) return 85;
  const idx = hay.indexOf(q);
  if (idx >= 0) return 65 - Math.min(20, idx);

  // Every query word is the start of a word of the candidate, in order ("nowa str" → "Nowa
  // strona", "zm jez" → "Zmień język").
  const queryWords = q.split(/\s+/).filter(Boolean);
  const hayWords = hay.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (queryWords.length > 1) {
    let wi = 0;
    let all = true;
    for (const word of queryWords) {
      while (wi < hayWords.length && !hayWords[wi]!.startsWith(word)) wi += 1;
      if (wi >= hayWords.length) {
        all = false;
        break;
      }
      wi += 1;
    }
    if (all) return 55;
  }

  // Ordered subsequence match, only when it stays compact: letters scattered over a long
  // description ("zmien" in "zaległe, dziś i przypomnienia") are not a match.
  let pos = 0;
  let score = 0;
  let first = -1;
  for (const ch of q) {
    if (ch === ' ') continue;
    const found = hay.indexOf(ch, pos);
    if (found < 0) return 0;
    if (first < 0) first = found;
    score += found === pos ? 4 : 2;
    pos = found + 1;
  }
  const span = pos - Math.max(0, first);
  if (span > q.length * 2 + 2) return 0;
  return Math.min(45, score);
}

/** A file target that is not a note (`[[scan.pdf]]`, `[[photo.png]]`): never in the page tree. */
export const NON_NOTE_FILE_RE = /\.(?!(?:md|mdenc|encrypted)$)(?:[a-z][a-z0-9]{1,7}|7z)$/i;

/**
 * The page a `[[wiki-link]]` target names: without its `|alias`, `#heading` and `^block` parts
 * (and the `\` a table cell puts before `|`); "" for a same-page link (`[[#Heading]]`).
 */
export function wikiLinkPagePart(rawTarget: string): string {
  const withoutAlias = rawTarget.split('|')[0] ?? rawTarget;
  return ((withoutAlias.split('#')[0] ?? '').split('^')[0] ?? '').replace(/\\$/, '').trim();
}

/**
 * Resolves a `[[Target#Heading]]` / `[[Folder/Page]]` / `[[Page]]` wikilink target against
 * known sidebar pages by matching heading title, filename stem, or relative path (diacritic- and
 * case-insensitive).
 */
export function resolvePageByWikilink<T extends { id: string; title: string }>(
  pages: readonly T[],
  rawTarget: string,
): T | undefined {
  const withoutAnchor = (rawTarget.split('#')[0] ?? rawTarget).split('^')[0]?.trim() ?? '';
  if (!withoutAnchor) return undefined;
  const clean = withoutAnchor.replace(/\.md$/i, '').replaceAll('\\', '/');
  const folded = foldText(clean);
  if (!folded) return undefined;

  const exactTitle = pages.find((p) => foldText(p.title) === folded);
  if (exactTitle) return exactTitle;

  const byPath = pages.find((p) => {
    const normalizedId = p.id.replace(/\.md$/i, '').replaceAll('\\', '/');
    if (foldText(normalizedId) === folded) return true;
    const slash = normalizedId.lastIndexOf('/');
    const stem = slash >= 0 ? normalizedId.slice(slash + 1) : normalizedId;
    return foldText(stem) === folded;
  });
  return byPath;
}
