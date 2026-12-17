/**
 * The mobile toolbar's list button (`MobileKeyboardBar`): the list marker belongs to a block's
 * source line, never to the text its editor shows, so the button rewrites that line. Every byte it
 * has no reason to change — line endings included — stays.
 */
import type { EditorBlock } from '@/rpc';

const LIST_LINE = /^([ \t]*)([-*+]|\d{1,9}[.)])(?:([ \t]+)(.*))?$/;
const LEADING_MARKERS = /^(?:(?:[-*+]|\d{1,9}[.)])[ \t]+)+/;
const TASK_BOX = /^\[.\](?:[ \t]|$)/;

const isOrdered = (marker: string) => /^\d/.test(marker);

/** `text` without the list markers typed at its start, and the first of their numbers. */
export function stripLeadingListMarkers(text: string): { text: string; number: number | null } {
  const found = LEADING_MARKERS.exec(text)?.[0] ?? '';
  const number = /^(\d+)[.)]/.exec(found)?.[1];
  return { text: text.slice(found.length), number: number ? Number(number) : null };
}

/** The Markdown source editor: `- ` → `1. ` → no marker → `- `; a task keeps a marker. */
export function cycleSourceLine(line: string): string {
  const match = LIST_LINE.exec(line);
  if (!match) {
    const indent = /^[ \t]*/.exec(line)![0];
    return `${indent}- ${line.slice(indent.length)}`;
  }
  const [, indent = '', marker = '', space = ' ', rest = ''] = match;
  const { text, number } = stripLeadingListMarkers(rest);
  if (!isOrdered(marker)) return `${indent}${number ?? 1}.${space}${text}`;
  return TASK_BOX.test(text) ? `${indent}-${space}${text}` : `${indent}${text}`;
}

export interface ListCycle {
  source: string;
  /** The line the block starts on in `source`. */
  line: number;
  /** Whether the block is a list item now. */
  listed: boolean;
}

/** The number an ordered item at `index` takes: one more than the ordered sibling above it. */
function nextNumber(blocks: EditorBlock[], index: number): number {
  const depth = blocks[index]!.indent;
  for (let i = index - 1; i >= 0; i -= 1) {
    const above = blocks[i]!;
    if (above.indent > depth) continue;
    const number = above.indent === depth ? /^(\d+)/.exec(above.listMarker ?? '')?.[1] : undefined;
    return number ? Number(number) + 1 : 1;
  }
  return 1;
}

/** Moves a continuation or child line by `delta` columns; tab-indented and lazy lines stay. */
function shiftLine(line: string, indent: string, delta: number): string {
  if (!line.startsWith(`${indent} `) || line.trim() === '') return line;
  const inner = line.slice(indent.length);
  if (delta > 0) return `${indent}${' '.repeat(delta)}${inner}`;
  const spaces = /^ */.exec(inner)![0].length;
  return `${indent}${inner.slice(Math.min(-delta, spaces))}`;
}

/**
 * The list style of `blocks[index]` moved one step on: bullet ↔ numbered in an outline; in a
 * document bullet → numbered → paragraph → bullet. A block that cannot be a paragraph (nested, a
 * task, with children, empty) goes back to a bullet. `null`: nothing to do for this block.
 */
export function cycleBlockList(
  source: string,
  blocks: EditorBlock[],
  index: number,
  documentMode: boolean,
): ListCycle | null {
  const block = blocks[index];
  if (!block || block.line === undefined) return null;
  // A code block, a table, a quote… has no list style to step through.
  if (block.kind && !['listItem', 'paragraph', 'heading'].includes(block.kind)) return null;
  // Lines at the even places, their terminators at the odd ones.
  const parts = source.split(/(\r\n|\r|\n)/);
  const lines = parts.filter((_, i) => i % 2 === 0);
  const eols = parts.filter((_, i) => i % 2 === 1);
  const eol = eols[0] ?? '\n';
  const at = block.line;
  const first = lines[at];
  if (first === undefined) return null;

  // The block's own continuation lines and its subtree end where the next block not under it starts.
  const after = blocks.slice(index + 1).find((b) => b.indent <= block.indent && b.line !== undefined);
  const end = after?.line ?? lines.length;
  const shift = (indent: string, delta: number) => {
    for (let i = at + 1; i < end; i += 1) lines[i] = shiftLine(lines[i]!, indent, delta);
  };

  let line = at;
  let listed = true;
  const match = LIST_LINE.exec(first);
  if (match) {
    const [, indent = '', marker = '', space = ' ', rest = ''] = match;
    const { text, number } = stripLeadingListMarkers(rest);
    const asParagraph =
      isOrdered(marker) &&
      documentMode &&
      indent === '' &&
      text.trim() !== '' &&
      !block.isTask &&
      !block.hasChildren &&
      !TASK_BOX.test(text);
    if (asParagraph) {
      listed = false;
      lines[at] = text;
      const width = marker.length + space.length;
      let last = at;
      for (let i = at + 1; i < end; i += 1) {
        if (lines[i]!.trim() === '') continue;
        lines[i] = lines[i]!.replace(new RegExp(`^ {0,${width}}`), '');
        last = i;
      }
      // A paragraph beside a list item would be read as part of it.
      if (lines[last + 1] !== undefined && lines[last + 1]!.trim() !== '') {
        lines.splice(last + 1, 0, '');
        eols.splice(last, 0, eol);
      }
      if (at > 0 && lines[at - 1]!.trim() !== '') {
        lines.splice(at, 0, '');
        eols.splice(at, 0, eol);
        line = at + 1;
      }
    } else {
      const next = isOrdered(marker) ? '-' : `${number ?? nextNumber(blocks, index)}.`;
      lines[at] = `${indent}${next}${space}${text}`;
      shift(indent, next.length - marker.length);
    }
  } else {
    const indent = /^[ \t]*/.exec(first)![0];
    lines[at] = `${indent}- ${stripLeadingListMarkers(first.slice(indent.length)).text}`;
    for (let i = at + 1; i < end; i += 1) {
      if (lines[i]!.trim() !== '') lines[i] = `  ${lines[i]}`;
    }
  }

  return { source: lines.map((text, i) => `${text}${eols[i] ?? ''}`).join(''), line, listed };
}
