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

  // Ordered token / subsequence match
  let pos = 0;
  let score = 0;
  for (const ch of q) {
    const found = hay.indexOf(ch, pos);
    if (found < 0) return 0;
    score += found === pos ? 4 : 2;
    pos = found + 1;
  }
  return Math.min(45, score);
}
