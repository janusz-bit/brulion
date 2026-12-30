import { isXEmbedBlockquoteOpen, isXWidgetsScriptLine } from '@/shell/xEmbedFallback';
import type {
  DiffLineDto,
  BlockChange,
  EditorBlock,
  OutlineHeading,
  PageDetail,
  QrPartDto,
} from '../../protocol';

export function normalizeForMatch(input: string): string {
  return input
    .toLowerCase()
    .replaceAll('ł', 'l')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

export function cloneBlocks(blocks: EditorBlock[]): EditorBlock[] {
  return blocks.map((block) => ({
    ...block,
    tags: block.tags ? [...block.tags] : undefined,
    links: block.links ? [...block.links] : undefined,
    ticks: block.ticks ? block.ticks.map((tick) => ({ ...tick })) : undefined,
  }));
}

export function extractInlineTags(text: string): string[] {
  return Array.from(text.matchAll(/(?:^|\s)#([\p{L}\p{N}_/-]+)/gu), (m) => m[1] ?? '').filter(
    Boolean,
  );
}

export function extractInlineLinks(text: string): string[] {
  return Array.from(text.matchAll(/\[\[([^\]|]+)(?:\|[^\]]+)?\]\]/g), (m) => (m[1] ?? '').trim()).filter(
    Boolean,
  );
}

/** What a command did to the blocks: made, taken away, or with another text. */
export function blockChanges(before: EditorBlock[], after: EditorBlock[]): BlockChange[] {
  const was = new Map(before.map((b) => [b.id, b.text]));
  const is = new Set(after.map((b) => b.id));
  return [
    ...after
      .filter((b) => was.get(b.id) !== b.text)
      .map((b) => ({ blockId: b.id, ...(was.has(b.id) ? { from: was.get(b.id)! } : {}), to: b.text })),
    ...before.filter((b) => !is.has(b.id)).map((b) => ({ blockId: b.id, from: b.text })),
  ];
}

export function recomputeBlockMeta(blocks: EditorBlock[], preserveSeeded = false): EditorBlock[] {
  const result = cloneBlocks(blocks);
  for (let i = 0; i < result.length; i += 1) {
    const block = result[i]!;
    let descCount = 0;
    for (let j = i + 1; j < result.length; j += 1) {
      if (result[j]!.indent > block.indent) {
        descCount += 1;
      } else {
        break;
      }
    }
    const tags = extractInlineTags(block.text);
    const links = extractInlineLinks(block.text);
    if (preserveSeeded) {
      const mergedTags = Array.from(new Set([...(block.tags ?? []), ...tags]));
      const mergedLinks = Array.from(new Set([...(block.links ?? []), ...links]));
      block.tags = mergedTags.length > 0 ? mergedTags : undefined;
      block.links = mergedLinks.length > 0 ? mergedLinks : undefined;
    } else {
      block.tags = tags.length > 0 ? tags : undefined;
      block.links = links.length > 0 ? links : undefined;
    }
    block.hasChildren = descCount > 0;
    block.collapsed = descCount > 0 ? Boolean(block.collapsed) : false;
    block.hiddenCount = block.collapsed ? descCount : 0;
  }
  return result;
}

export function findSubtreeEnd(blocks: EditorBlock[], index: number): number {
  const baseIndent = blocks[index]?.indent ?? 0;
  let end = index;
  while (end + 1 < blocks.length && blocks[end + 1]!.indent > baseIndent) {
    end += 1;
  }
  return end;
}

export function blocksToMarkdown(blocks: EditorBlock[]): string {
  return blocks
    .map((block) => {
      const marker = block.listMarker ?? '-';
      const prefix = `${'  '.repeat(block.indent)}${marker} `;
      const taskPrefix = block.isTask ? (block.done ? '[x] ' : '[ ] ') : '';
      const trimmedText = block.text.trimEnd();
      const caretToken = block.blockId ? `^${block.blockId}` : '';
      const hasCaretToken =
        caretToken.length > 0 &&
        (trimmedText === caretToken ||
          trimmedText.endsWith(` ${caretToken}`) ||
          trimmedText.endsWith(`\t${caretToken}`));
      const blockIdSuffix = caretToken && !hasCaretToken ? ` ${caretToken}` : '';
      return `${prefix}${taskPrefix}${block.text}${blockIdSuffix}`;
    })
    .join('\n');
}

export function markdownToBlocks(pageId: string, content: string): EditorBlock[] {
  const rawLines = content.replace(/\r\n?/g, '\n').split('\n');
  const blocks: EditorBlock[] = [];
  let i = 0;

  while (i < rawLines.length) {
    const line = rawLines[i]!;
    if (line.trim().length === 0) {
      i += 1;
      continue;
    }

    // Mirror `brulion-markdown` structure parser: keep `<blockquote class="twitter-tweet">...</blockquote>`
    // (including internal blank lines) and an optional companion `widgets.js` script line as one block.
    if (isXEmbedBlockquoteOpen(line)) {
      const startLine = i;
      let closeLine = -1;
      for (let j = i; j < rawLines.length && j - i < 200; j += 1) {
        if (rawLines[j]!.toLowerCase().includes('</blockquote>')) {
          closeLine = j;
          break;
        }
      }
      if (closeLine >= 0) {
        let endLine = closeLine;
        let probe = closeLine + 1;
        if (probe < rawLines.length && rawLines[probe]!.trim().length === 0) {
          probe += 1;
        }
        if (probe < rawLines.length && isXWidgetsScriptLine(rawLines[probe]!)) {
          endLine = probe;
        }
        const rawBlock = rawLines.slice(startLine, endLine + 1).join('\n').trim();
        const leadingSpaces = line.length - line.trimStart().length;
        const indent = Math.min(4, Math.floor(leadingSpaces / 2));
        blocks.push({
          id: `${pageId}-b${blocks.length + 1}`,
          indent,
          text: rawBlock,
          kind: 'html',
          isTask: false,
          done: false,
          tags: [],
          links: [],
        });
        i = endLine + 1;
        continue;
      }
    }

    const leadingSpaces = line.length - line.trimStart().length;
    const indent = Math.min(4, Math.floor(leadingSpaces / 2));
    let trimmed = line.trim();
    let kind: EditorBlock['kind'] = 'paragraph';
    let listMarker: string | undefined;
    const listMatch = /^([-*+]|\d+[.)])\s+(.*)$/.exec(trimmed);
    if (listMatch) {
      kind = 'listItem';
      listMarker = listMatch[1];
      trimmed = listMatch[2] ?? '';
    } else if (/^#{1,6}\s+/.test(trimmed)) {
      kind = 'heading';
    } else if (/^>\s*\[![^\]]+\]/.test(trimmed)) {
      kind = 'callout';
    } else if (trimmed.startsWith('>')) {
      kind = 'quote';
    } else if (/^(?:[-*_]\s*){3,}$/.test(trimmed)) {
      kind = 'rule';
    } else if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      kind = 'code';
    } else if (trimmed.startsWith('|')) {
      kind = 'table';
    }
    let isTask = false;
    let done = false;
    if (trimmed.startsWith('[ ] ')) {
      isTask = true;
      trimmed = trimmed.slice(4);
    } else if (trimmed.startsWith('[x] ') || trimmed.startsWith('[X] ')) {
      isTask = true;
      done = true;
      trimmed = trimmed.slice(4);
    }
    let blockId: string | undefined;
    const blockIdMatch = /^(.*?)\s+\^([A-Za-z0-9-]+)$/.exec(trimmed);
    if (blockIdMatch) {
      trimmed = blockIdMatch[1]!.trimEnd();
      blockId = blockIdMatch[2];
    }
    const tags = Array.from(trimmed.matchAll(/#([\p{L}\p{N}_/-]+)/gu), (m) => m[1] ?? '');
    const links = Array.from(trimmed.matchAll(/\[\[([^\]]+)\]\]/g), (m) => m[1] ?? '');
    blocks.push({
      id: `${pageId}-b${blocks.length + 1}`,
      indent,
      text: trimmed,
      kind,
      ...(listMarker ? { listMarker } : {}),
      ...(blockId ? { blockId } : {}),
      isTask,
      done,
      tags,
      links,
    });
    i += 1;
  }

  if (blocks.length === 0) {
    return [{ id: `${pageId}-b0`, indent: 0, text: '', kind: 'paragraph' }];
  }
  return blocks;
}

export function extractHeadings(page: PageDetail): OutlineHeading[] {
  const headings: OutlineHeading[] = [];
  for (const block of page.blocks) {
    const match = /^(#{1,3})\s+(.+)$/.exec(block.text);
    if (match) {
      const hashes = match[1] ?? '#';
      const level = Math.min(3, Math.max(1, hashes.length)) as 1 | 2 | 3;
      headings.push({ id: block.id, level, text: (match[2] ?? '').trim() });
    }
  }
  if (headings.length === 0) {
    for (const block of page.blocks.filter((b) => b.indent === 0).slice(0, 5)) {
      headings.push({ id: block.id, level: 2, text: block.text.slice(0, 64) });
    }
  }
  return headings;
}

export function mockContentHash(content: string): string {
  let hash = 0;
  for (let i = 0; i < content.length; i += 1) {
    hash = (hash * 31 + content.charCodeAt(i)) >>> 0;
  }
  return `${content.length}-${hash.toString(16)}`;
}

export function compileReplaceRegex(
  find: string,
  caseSensitive: boolean,
  regex: boolean,
): RegExp | null {
  if (find.length === 0) return null;
  const flags = caseSensitive ? 'g' : 'gi';
  const pattern = regex ? find : find.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(pattern, flags);
}

export function countRegexMatches(text: string, re: RegExp): number {
  const copy = new RegExp(re.source, re.flags);
  let count = 0;
  let match = copy.exec(text);
  while (match !== null) {
    count += 1;
    if (match[0].length === 0) {
      copy.lastIndex += 1;
    }
    if (count >= 1000) break;
    match = copy.exec(text);
  }
  return count;
}

export function applyTextReplacement(
  text: string,
  re: RegExp,
  replacement: string,
  isRegex: boolean,
): string {
  const copy = new RegExp(re.source, re.flags);
  return isRegex ? text.replace(copy, replacement) : text.replace(copy, () => replacement);
}

export function computeMockLineDiff(oldText: string, newText: string): DiffLineDto[] {
  const oldLines = oldText.length === 0 ? [] : oldText.replace(/\r\n/g, '\n').split('\n');
  const newLines = newText.length === 0 ? [] : newText.replace(/\r\n/g, '\n').split('\n');
  let prefix = 0;
  while (
    prefix < oldLines.length &&
    prefix < newLines.length &&
    oldLines[prefix] === newLines[prefix]
  ) {
    prefix += 1;
  }
  let suffix = 0;
  while (
    oldLines.length - suffix > prefix &&
    newLines.length - suffix > prefix &&
    oldLines[oldLines.length - 1 - suffix] === newLines[newLines.length - 1 - suffix]
  ) {
    suffix += 1;
  }
  const out: DiffLineDto[] = [];
  for (let i = 0; i < prefix; i += 1) {
    out.push({ kind: 'context', text: oldLines[i]!, oldLine: i + 1, newLine: i + 1 });
  }
  const oldEnd = oldLines.length - suffix;
  const newEnd = newLines.length - suffix;
  const oldMid = oldLines.slice(prefix, oldEnd);
  const newMid = newLines.slice(prefix, newEnd);
  const m = oldMid.length;
  const n = newMid.length;
  const dp: number[][] = Array.from({ length: m + 1 }, () => Array<number>(n + 1).fill(0));
  for (let i = m - 1; i >= 0; i -= 1) {
    for (let j = n - 1; j >= 0; j -= 1) {
      dp[i]![j] =
        oldMid[i] === newMid[j]
          ? dp[i + 1]![j + 1]! + 1
          : Math.max(dp[i + 1]![j]!, dp[i]![j + 1]!);
    }
  }
  let i = 0;
  let j = 0;
  while (i < m && j < n) {
    if (oldMid[i] === newMid[j]) {
      out.push({
        kind: 'context',
        text: oldMid[i]!,
        oldLine: prefix + i + 1,
        newLine: prefix + j + 1,
      });
      i += 1;
      j += 1;
    } else if (dp[i + 1]![j]! >= dp[i]![j + 1]!) {
      out.push({ kind: 'removed', text: oldMid[i]!, oldLine: prefix + i + 1 });
      i += 1;
    } else {
      out.push({ kind: 'added', text: newMid[j]!, newLine: prefix + j + 1 });
      j += 1;
    }
  }
  while (i < m) {
    out.push({ kind: 'removed', text: oldMid[i]!, oldLine: prefix + i + 1 });
    i += 1;
  }
  while (j < n) {
    out.push({ kind: 'added', text: newMid[j]!, newLine: prefix + j + 1 });
    j += 1;
  }
  for (let k = 0; k < suffix; k += 1) {
    out.push({
      kind: 'context',
      text: oldLines[oldEnd + k]!,
      oldLine: oldEnd + k + 1,
      newLine: newEnd + k + 1,
    });
  }
  return out;
}

export function countMockMarkdownStats(markdown: string): {
  words: number;
  characters: number;
  charactersNoSpaces: number;
  readingMinutes: number;
} {
  const stripped = markdown
    .replace(/^---\n[\s\S]*?\n---\n?/, '')
    .replace(/```[\s\S]*?```/g, '')
    .replace(/^\s*#{1,6}\s+/gm, '')
    .replace(/^\s*[-*+]\s+(?:\[[^\]]\]\s+)?/gm, '')
    .replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_m, target: string, alias?: string) => alias ?? target)
    .replace(/[*_`~]/g, '');
  const noNewlines = stripped.replace(/[\r\n]+/g, ' ').trim();
  const groupedDigits = noNewlines.replace(/(\d)[\u00A0\u202F](\d)/g, '$1$2');
  const words = groupedDigits
    .split(/\s+/)
    .filter((token) => /[\p{L}\p{N}]/u.test(token)).length;
  const characters = stripped.replace(/[\r\n]/g, '').length;
  const charactersNoSpaces = stripped.replace(/\s+/g, '').length;
  const readingMinutes = words === 0 ? 0 : Math.max(1, Math.round(words / 200));
  return { words, characters, charactersNoSpaces, readingMinutes };
}

export function buildMockQrPart(payload: string, index: number, total: number): QrPartDto {
  const size = payload.length > 900 ? 29 : payload.length > 250 ? 25 : 21;
  const grid: boolean[][] = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const reserved: boolean[][] = Array.from({ length: size }, () => Array<boolean>(size).fill(false));

  const placeFinder = (top: number, left: number) => {
    for (let r = -1; r <= 7; r += 1) {
      for (let c = -1; c <= 7; c += 1) {
        const y = top + r;
        const x = left + c;
        if (y < 0 || x < 0 || y >= size || x >= size) continue;
        reserved[y]![x] = true;
        const inBorder = r >= 0 && r <= 6 && c >= 0 && c <= 6;
        const dark =
          inBorder &&
          (r === 0 || r === 6 || c === 0 || c === 6 || (r >= 2 && r <= 4 && c >= 2 && c <= 4));
        grid[y]![x] = dark;
      }
    }
  };
  placeFinder(0, 0);
  placeFinder(0, size - 7);
  placeFinder(size - 7, 0);

  for (let i = 8; i < size - 8; i += 1) {
    reserved[6]![i] = true;
    reserved[i]![6] = true;
    grid[6]![i] = i % 2 === 0;
    grid[i]![6] = i % 2 === 0;
  }

  let seed = 2166136261;
  for (let i = 0; i < payload.length; i += 1) {
    seed ^= payload.charCodeAt(i);
    seed = Math.imul(seed, 16777619) >>> 0;
  }
  seed ^= index * 2654435761;

  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      if (reserved[y]![x]) continue;
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      grid[y]![x] = ((seed >>> 24) & 1) === 1;
    }
  }

  return {
    index,
    total,
    size,
    rows: grid.map((row) => row.map((dark) => (dark ? '1' : '0')).join('')),
  };
}
