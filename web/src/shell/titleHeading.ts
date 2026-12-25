import { foldText } from './fuzzy';

/**
 * The blocks under the page's title field: a leading `# Heading` that only repeats the title is
 * not shown twice (the title field above already is that heading, as in the pre-Rust app). The
 * heading stays in the file; the first shown block cannot merge into it (it has no previous one).
 */
export function withoutTitleHeading<T extends { text: string }>(blocks: T[], title: string): T[] {
  const first = blocks[0];
  const match = first ? /^#\s+(.+?)\s*#*\s*$/.exec(first.text) : null;
  if (!match || blocks.length < 2) return blocks;
  return foldText(match[1]!) === foldText(title.trim()) ? blocks.slice(1) : blocks;
}
