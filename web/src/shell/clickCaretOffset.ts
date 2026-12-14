/**
 * Where the caret goes in a block's Markdown source for a click on its rendered text.
 *
 * The rendered text is not the source: `**bold**` draws "bold", `[[Target|Alias]]` draws "Alias",
 * task dates become chips. A click gives a position in the drawn text (a DOM text node and an
 * offset in it); this module answers the offset in the source the editor's textarea then shows.
 *
 * It works in three steps, all pure:
 *
 * 1. `projectInline` reads the source with the renderer's own token grammar and answers the text
 *    the renderer is expected to draw, with the source offset of every drawn character.
 * 2. `alignRendered` lines the text actually drawn up with that projection. They are the same
 *    string for ordinary text; they differ where the renderer shows something else than the source
 *    (a calculation's result, a formula, a stripped task date, a comment), and there the alignment
 *    keeps every other character in its place. A difference between this module's grammar and the
 *    renderer's therefore costs precision around that token, never a wrong block-wide answer.
 * 3. `mapRenderedCaret` turns the caret's place between two drawn characters into a source offset.
 *
 * Offsets are UTF-16 code units throughout: what DOM text nodes, JavaScript strings and a
 * textarea's `selectionStart` all count in.
 */

/** The text a piece of Markdown is expected to draw, with each drawn character's source offsets. */
export interface InlineProjection {
  /** The expected drawn text. */
  text: string;
  /** Per drawn character: the source offset of a caret standing right before it. */
  before: number[];
  /** Per drawn character: the source offset of a caret standing right after it. */
  after: number[];
}

/** The Markdown a rendered element shows: a slice of the block's source and where it starts. */
export interface RenderedSource {
  text: string;
  /** Offset of `text` in the block's source (a heading's text starts after its `## `). */
  base: number;
}

/** A caret position in the document, as `caretPositionFromPoint` / `caretRangeFromPoint` give it. */
export interface CaretPoint {
  node: Node;
  offset: number;
}

/** Which neighbour a caret between two drawn characters belongs to. */
export type CaretSide = 'before' | 'after';

/**
 * The inline token grammar of `parseInlineNodes` (`InlineMarkdown.tsx`), kept the same so tokens
 * start and end where the renderer's do (a test compares the two). Groups: 1–2 an allowlisted
 * HTML tag and its content, 3–4 the character before a `#tag` and the tag.
 */
export const INLINE_TOKEN_RE =
  /(?:\\[\\`*_{}[\]()#+\-.!~=$<>|]|`[^`\n]+`|\{=[^}\n]+\}|\$\$[^$\n]+?\$\$|\$(?!\s)(?:[^$\n\\]|\\.)+?(?<!\s)\$|!\[\[[^\]\n]+\]\]|\[\[[^\]\n]+\]\]|!\(\([^)\n]+\)\)|\(\([^)\n]+\)\)|\{\{[^}\n]+\}\}|!\[[^\]\n]*\]\([^\s)]+\)|\[(?:\d{1,2}:)?\d{2}:\d{2}\]|\[[^\]\n]+\]\([^\s)]+\)|\[[^\]\n]+\]\[[^\]\n]+\]|\[\^[^\s\]^:]+\](?!:)|\^\[[^\]\n]+\]|<mark(?:\s+[^>\n]*)?>[\s\S]*?<\/mark>|<br\s*\/?>|<(u|sub|sup|kbd|s|del|ins|small)>([^<\n]*?)<\/\1>|https?:\/\/[^\s<>]+|\bwww\.[^\s<>]+|\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b|\*\*\*[^\n]+?\*\*\*|___[^\n]+?___|\*\*[^\n]+?\*\*|__[^\n]+?__|==[^=\n]+?==|~~[^\n]+?~~|\*[^*\s](?:[^*\n]*?[^*\s])?\*|(?<![\p{L}\p{N}])_[^_\s](?:[^_\n]*?[^_\s])?_(?![\p{L}\p{N}])|(^|[\s([,])(#\[\[[^\]\n]+\]\]|#[\p{L}\p{N}_/-]+))/gu;

/** Deeper nesting is drawn as typed, as the renderer does. */
const MAX_DEPTH = 5;

interface ProjectionBuilder {
  chars: string[];
  before: number[];
  after: number[];
}

/** Draws `text[from..to)` as itself: every character stands where it is written. */
function emitPlain(
  out: ProjectionBuilder,
  text: string,
  from: number,
  to: number,
  base: number,
): void {
  for (let i = from; i < to; i += 1) {
    out.chars.push(text[i]!);
    out.before.push(base + i);
    out.after.push(base + i + 1);
  }
}

/**
 * Closes a token whose drawn characters start at `mark`: a caret before its first drawn character
 * stands before the token's opening marker, one after its last stands after the closing marker,
 * so text typed at a formatted word's edge lands outside the formatting.
 */
function closeToken(out: ProjectionBuilder, mark: number, start: number, end: number): void {
  const last = out.chars.length - 1;
  if (last < mark) return;
  out.before[mark] = Math.min(out.before[mark]!, start);
  out.after[last] = Math.max(out.after[last]!, end);
}

/** `[from, to)` without the whitespace at either end. */
function trimRange(text: string, from: number, to: number): [number, number] {
  let a = from;
  let b = to;
  while (a < b && /\s/.test(text[a]!)) a += 1;
  while (b > a && /\s/.test(text[b - 1]!)) b -= 1;
  return [a, b];
}

function projectInto(out: ProjectionBuilder, text: string, base: number, depth: number): void {
  if (!text) return;
  if (depth > MAX_DEPTH) {
    emitPlain(out, text, 0, text.length, base);
    return;
  }
  const tokenRe = new RegExp(INLINE_TOKEN_RE.source, INLINE_TOKEN_RE.flags);
  let lastIndex = 0;
  let match: RegExpExecArray | null = tokenRe.exec(text);
  while (match !== null) {
    emitPlain(out, text, lastIndex, match.index, base);

    const token = match[0];
    const len = token.length;
    const start = base + match.index;
    const end = start + len;
    const mark = out.chars.length;
    /** Draws the token's `[from, to)` as itself. */
    const plain = (from: number, to: number) => emitPlain(out, token, from, to, start);
    /** Draws the token's `[from, to)` as Markdown of its own. */
    const nested = (from: number, to: number) =>
      projectInto(out, token.slice(from, to), start + from, depth + 1);

    if (len === 2 && token[0] === '\\') {
      plain(1, 2);
      closeToken(out, mark, start, end);
    } else if (token.startsWith('{=')) {
      // Without a result it is drawn as typed; a result takes its place and is aligned around.
      plain(0, len);
    } else if (token.startsWith('`') && token.endsWith('`') && len >= 3) {
      plain(1, len - 1);
      closeToken(out, mark, start, end);
    } else if (token.startsWith('$') && token.endsWith('$') && len > 2) {
      // A formula: what is drawn is not the source.
    } else if (token.startsWith('![[') && token.endsWith(']]')) {
      // An embed.
    } else if (token.startsWith('[[') && token.endsWith(']]')) {
      const pipe = token.indexOf('|', 2);
      const hasPipe = pipe >= 0 && pipe < len - 2;
      let [from, to] = trimRange(token, hasPipe ? pipe + 1 : 2, len - 2);
      if (from === to && hasPipe) {
        // `[[Target|]]` shows the target.
        [from, to] = trimRange(token, 2, pipe);
      }
      plain(from, to);
      closeToken(out, mark, start, end);
    } else if (
      (token.startsWith('!((') || token.startsWith('((')) &&
      token.endsWith('))')
    ) {
      const [from, to] = trimRange(token, token.startsWith('!') ? 3 : 2, len - 2);
      plain(from, to);
      closeToken(out, mark, start, end);
    } else if (token.startsWith('{{') && token.endsWith('}}') && len > 4) {
      // A macro's chip shows the token; a deck note's cloze `{{c1::answer::hint}}` shows the
      // answer and the hint, which the alignment finds in it.
      plain(0, len);
    } else if (token.startsWith('![')) {
      // An image (or its placeholder).
    } else if (
      (token.startsWith('[^') || token.startsWith('^[')) &&
      token.endsWith(']')
    ) {
      // A footnote's number.
    } else if (/^\[(?:\d{1,2}:)?\d{2}:\d{2}\]$/.test(token)) {
      plain(1, len - 1);
      closeToken(out, mark, start, end);
    } else if (token.startsWith('[')) {
      const link =
        /^\[([^\]\n]+)\]\(([^\s)]+)\)$/.exec(token) ?? /^\[([^\]\n]+)\]\[([^\]\n]+)\]$/.exec(token);
      if (link) {
        plain(1, 1 + link[1]!.length);
        closeToken(out, mark, start, end);
      } else {
        plain(0, len);
      }
    } else if (/^<mark(?:\s+[^>\n]*)?>[\s\S]*<\/mark>$/i.test(token)) {
      nested(token.indexOf('>') + 1, len - '</mark>'.length);
      closeToken(out, mark, start, end);
    } else if (/^<br\s*\/?>$/i.test(token)) {
      // A line break.
    } else if (match[1] && match[2] !== undefined) {
      const from = token.indexOf('>') + 1;
      nested(from, from + match[2].length);
      closeToken(out, mark, start, end);
    } else if (
      token.startsWith('http://') ||
      token.startsWith('https://') ||
      token.startsWith('www.') ||
      /^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$/.test(token)
    ) {
      plain(0, len);
    } else if (
      (token.startsWith('***') && token.endsWith('***') && len > 6) ||
      (token.startsWith('___') && token.endsWith('___') && len > 6)
    ) {
      nested(3, len - 3);
      closeToken(out, mark, start, end);
    } else if (
      (token.startsWith('**') && token.endsWith('**') && len > 4) ||
      (token.startsWith('__') && token.endsWith('__') && len > 4) ||
      (token.startsWith('==') && token.endsWith('==') && len > 4) ||
      (token.startsWith('~~') && token.endsWith('~~') && len > 4)
    ) {
      nested(2, len - 2);
      closeToken(out, mark, start, end);
    } else if (
      (token.startsWith('*') && token.endsWith('*') && len > 2) ||
      (token.startsWith('_') && token.endsWith('_') && len > 2)
    ) {
      nested(1, len - 1);
      closeToken(out, mark, start, end);
    } else if (match[4]?.startsWith('#')) {
      const lead = (match[3] ?? '').length;
      plain(0, lead);
      const tagMark = out.chars.length;
      if (/^#\[\[.+\]\]$/.test(match[4])) {
        // `#[[two words]]` is drawn "#two words".
        plain(lead, lead + 1);
        plain(lead + 3, len - 2);
      } else {
        plain(lead, len);
      }
      closeToken(out, tagMark, start + lead, end);
    } else {
      plain(0, len);
    }

    lastIndex = tokenRe.lastIndex;
    match = tokenRe.exec(text);
  }
  emitPlain(out, text, lastIndex, text.length, base);
}

/**
 * The text `source` is expected to draw and each drawn character's offsets in the block's source
 * (`base` is where `source` starts in it).
 */
export function projectInline(source: string, base = 0): InlineProjection {
  const out: ProjectionBuilder = { chars: [], before: [], after: [] };
  projectInto(out, source, base, 0);
  return { text: out.chars.join(''), before: out.before, after: out.after };
}

/** The table of the exact alignment stays under this many cells (a few megabytes). */
const MAX_ALIGN_CELLS = 4_000_000;
/** How far the fallback for texts beyond that looks ahead for a drawn character. */
const GREEDY_WINDOW = 96;

/**
 * Lines the drawn text up with the projected one: for each drawn character the index of the
 * projected character it is, or -1 where it has none (text the renderer added). The pairs keep
 * their order and are as many as can be (a longest common subsequence), after the common start
 * and end are paired directly — for ordinary text that is all of it.
 */
export function alignRendered(rendered: string, projected: string): Int32Array {
  const n = rendered.length;
  const m = projected.length;
  const match = new Int32Array(n).fill(-1);
  let pre = 0;
  while (pre < n && pre < m && rendered[pre] === projected[pre]) {
    match[pre] = pre;
    pre += 1;
  }
  let suf = 0;
  while (suf < n - pre && suf < m - pre && rendered[n - 1 - suf] === projected[m - 1 - suf]) {
    match[n - 1 - suf] = m - 1 - suf;
    suf += 1;
  }
  const rn = n - pre - suf;
  const pm = m - pre - suf;
  if (rn === 0 || pm === 0) return match;

  if ((rn + 1) * (pm + 1) > MAX_ALIGN_CELLS) {
    let j = 0;
    for (let i = 0; i < rn; i += 1) {
      const ch = rendered[pre + i];
      const limit = Math.min(pm, j + GREEDY_WINDOW);
      let k = j;
      while (k < limit && projected[pre + k] !== ch) k += 1;
      if (k < limit) {
        match[pre + i] = pre + k;
        j = k + 1;
      }
    }
    return match;
  }

  // lcs[i * width + j]: the longest common subsequence of rendered[i..] and projected[j..].
  const width = pm + 1;
  const lcs = new Uint16Array((rn + 1) * width);
  for (let i = rn - 1; i >= 0; i -= 1) {
    const ch = rendered[pre + i];
    for (let j = pm - 1; j >= 0; j -= 1) {
      lcs[i * width + j] =
        ch === projected[pre + j]
          ? lcs[(i + 1) * width + j + 1]! + 1
          : Math.max(lcs[(i + 1) * width + j]!, lcs[i * width + j + 1]!);
    }
  }
  let i = 0;
  let j = 0;
  while (i < rn && j < pm) {
    if (rendered[pre + i] === projected[pre + j]) {
      match[pre + i] = pre + j;
      i += 1;
      j += 1;
    } else if (lcs[(i + 1) * width + j]! >= lcs[i * width + j + 1]!) {
      i += 1;
    } else {
      j += 1;
    }
  }
  return match;
}

/**
 * The source offset of a caret standing at `offset` in the drawn text.
 *
 * The caret takes its place from the nearest drawn character that is in the source: the one
 * before it or the one after it, whichever has fewer added characters in between (a click on the
 * left half of a calculation's result lands before the calculation, on the right half after it).
 * Where both are as near — ordinary text — `side` says which one the caret belongs to; the two
 * differ only when hidden source lies between them, and then a click past a line's last character
 * stays at that line's end. `bounds` are the ends of the source: its own start and end count as
 * the neighbours of the first and the last drawn character.
 */
export function mapRenderedCaret(
  projection: InlineProjection,
  rendered: string,
  offset: number,
  side: CaretSide,
  bounds: { start: number; end: number },
): number {
  const match = alignRendered(rendered, projection.text);
  const at = Math.max(0, Math.min(rendered.length, offset));
  let prev = at - 1;
  while (prev >= 0 && match[prev]! < 0) prev -= 1;
  let next = at;
  while (next < rendered.length && match[next]! < 0) next += 1;
  const afterPrev = prev >= 0 ? projection.after[match[prev]!]! : bounds.start;
  const beforeNext = next < rendered.length ? projection.before[match[next]!]! : bounds.end;
  const addedBefore = at - 1 - prev;
  const addedAfter = next - at;
  if (addedBefore !== addedAfter) return addedBefore < addedAfter ? afterPrev : beforeNext;
  return side === 'after' ? afterPrev : beforeNext;
}

/** Drawn inside the text but standing for no source character (a card's arrow, a block id's `#`). */
const DECORATION_SELECTOR = '[aria-hidden="true"], .inline-block-id';

/**
 * The text drawn inside `root` and the caret's offset in it. A caret outside `root`'s own text
 * (on a chip after it, in the gap before it) counts the text that lies before it in the document.
 */
export function renderedCaretIn(
  root: Element,
  point: CaretPoint,
): { text: string; offset: number; side: CaretSide } | null {
  const doc = root.ownerDocument;
  const pointNode = point.node;
  const pointLength =
    pointNode.nodeType === 1 /* ELEMENT_NODE */
      ? pointNode.childNodes.length
      : (pointNode.nodeValue ?? '').length;
  const pointOffset = Math.max(0, Math.min(pointLength, point.offset));
  let boundary: Range;
  try {
    boundary = doc.createRange();
    boundary.setStart(pointNode, pointOffset);
    boundary.collapse(true);
  } catch {
    return null;
  }

  let text = '';
  let offset = 0;
  let inOwnText = false;
  const walker = doc.createTreeWalker(root, 4 /* NodeFilter.SHOW_TEXT */);
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const decoration = node.parentElement?.closest(DECORATION_SELECTOR);
    if (decoration && root.contains(decoration) && decoration !== root) continue;
    const data = node.nodeValue ?? '';
    if (node === pointNode) {
      offset = text.length + pointOffset;
      inOwnText = true;
    } else {
      let isBefore = false;
      try {
        isBefore = boundary.comparePoint(node, 0) < 0;
      } catch {
        isBefore = false;
      }
      if (isBefore) offset = text.length + data.length;
    }
    text += data;
  }
  const side: CaretSide = (inOwnText ? pointOffset > 0 : offset > 0) ? 'after' : 'before';
  return { text, offset, side };
}

/** The caret position under a point of the window, or null where the document cannot tell. */
export function caretPointFromClientPoint(doc: Document, x: number, y: number): CaretPoint | null {
  const source = doc as unknown as {
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node | null; offset: number } | null;
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
  };
  try {
    if (typeof source.caretPositionFromPoint === 'function') {
      const position = source.caretPositionFromPoint(x, y);
      if (position?.offsetNode) return { node: position.offsetNode, offset: position.offset };
    }
    // WebKit before 18.4 (WebKitGTK before 2.48) and older Chromium.
    if (typeof source.caretRangeFromPoint === 'function') {
      const range = source.caretRangeFromPoint(x, y);
      if (range) return { node: range.startContainer, offset: range.startOffset };
    }
  } catch {
    return null;
  }
  return null;
}

/**
 * The offset in the block's source for a caret position in the document, where `root` is the
 * element that draws `source`. Null when the position cannot be read.
 */
export function sourceOffsetForCaretPoint(
  root: Element,
  source: RenderedSource,
  point: CaretPoint,
): number | null {
  const rendered = renderedCaretIn(root, point);
  if (!rendered) return null;
  const start = source.base;
  const end = source.base + source.text.length;
  const mapped = mapRenderedCaret(
    projectInline(source.text, source.base),
    rendered.text,
    rendered.offset,
    rendered.side,
    { start, end },
  );
  let offset = Math.max(start, Math.min(end, mapped));
  // Never between the two halves of one character (an emoji is two code units).
  const local = offset - start;
  if (local > 0 && local < source.text.length) {
    const high = source.text.charCodeAt(local - 1);
    const low = source.text.charCodeAt(local);
    if (high >= 0xd800 && high <= 0xdbff && low >= 0xdc00 && low <= 0xdfff) offset += 1;
  }
  return offset;
}

/** Whether the document exposes a caret-from-point API at all. */
function hasCaretFromPoint(doc: Document): boolean {
  const source = doc as unknown as {
    caretPositionFromPoint?: unknown;
    caretRangeFromPoint?: unknown;
  };
  return (
    typeof source.caretPositionFromPoint === 'function' ||
    typeof source.caretRangeFromPoint === 'function'
  );
}

/**
 * Resolves a click strictly past the right edge of a visual line (or below the last line) inside
 * `root`. WebKit/WKWebView can answer `(container, 0)`, `(root, 0)`, or `null` when clicking the
 * empty space to the right of formatted inline elements (such as `<code>` + punctuation).
 */
function caretPastLineEnd(root: Element, x: number, y: number): CaretPoint | null {
  const doc = root.ownerDocument;
  if (doc.defaultView?.getComputedStyle?.(root)?.direction === 'rtl') return null;

  const rects: Array<{ node: Node; rect: DOMRect }> = [];
  let firstNode: Node | null = null;
  let lastTextNode: Node | null = null;
  let maxBottom = -Infinity;

  const walker = doc.createTreeWalker(root, 4 /* NodeFilter.SHOW_TEXT */);
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const decoration = node.parentElement?.closest(DECORATION_SELECTOR);
    if (decoration && root.contains(decoration) && decoration !== root) continue;
    if ((node.nodeValue ?? '').length === 0) continue;
    let nodeRects: DOMRectList | null = null;
    try {
      const range = doc.createRange();
      range.selectNodeContents(node);
      nodeRects = typeof range.getClientRects === 'function' ? range.getClientRects() : null;
    } catch {
      nodeRects = null;
    }
    if (!nodeRects) continue;
    for (let i = 0; i < nodeRects.length; i += 1) {
      const rect = nodeRects[i]!;
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (!firstNode) firstNode = node;
      lastTextNode = node;
      if (rect.bottom > maxBottom) maxBottom = rect.bottom;
      rects.push({ node, rect });
    }
  }

  if (rects.length === 0 || !lastTextNode) return null;

  const LINE_SLOP = 2;
  if (y > maxBottom + LINE_SLOP) {
    return { node: lastTextNode, offset: (lastTextNode.nodeValue ?? '').length };
  }

  let lineLeft = Infinity;
  let lineRight = -Infinity;
  let lineTop = Infinity;
  let lineBottom = -Infinity;
  let rightmostNode: Node | null = null;
  for (const entry of rects) {
    if (entry.rect.top - LINE_SLOP <= y && y <= entry.rect.bottom + LINE_SLOP) {
      if (entry.rect.left < lineLeft) lineLeft = entry.rect.left;
      if (entry.rect.right >= lineRight) {
        lineRight = entry.rect.right;
        rightmostNode = entry.node;
      }
      if (entry.rect.top < lineTop) lineTop = entry.rect.top;
      if (entry.rect.bottom > lineBottom) lineBottom = entry.rect.bottom;
    }
  }
  if (!rightmostNode || x < lineRight - 0.5) return null;

  const hasLineBelow = rects.some((entry) => entry.rect.top >= lineBottom - 1);
  if (!hasLineBelow) {
    return { node: lastTextNode, offset: (lastTextNode.nodeValue ?? '').length };
  }

  const probed = caretPointFromClientPoint(
    doc,
    Math.max(lineLeft, lineRight - 1),
    (lineTop + lineBottom) / 2,
  );
  if (probed && root.contains(probed.node) && (probed.node !== firstNode || probed.offset > 0)) {
    return probed;
  }
  return { node: rightmostNode, offset: (rightmostNode.nodeValue ?? '').length };
}

/**
 * The offset in the block's source for a click at a point of the window on `root`, the element
 * that draws `source`. Null where the document has no caret-from-point (then nothing is known
 * about the click's place in the text).
 */
export function sourceOffsetAtPoint(
  root: Element,
  source: RenderedSource,
  x: number,
  y: number,
): number | null {
  const doc = root.ownerDocument;
  if (!hasCaretFromPoint(doc)) return null;
  const pastEnd = caretPastLineEnd(root, x, y);
  if (pastEnd) return sourceOffsetForCaretPoint(root, source, pastEnd);
  const point = caretPointFromClientPoint(doc, x, y);
  return point ? sourceOffsetForCaretPoint(root, source, point) : null;
}
