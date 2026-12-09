export interface FindMatchOptions {
  caseSensitive?: boolean;
  regex?: boolean;
  wholeWord?: boolean;
}

export interface TextRange {
  from: number;
  to: number;
}

export interface SourceTokenSpan {
  from: number;
  to: number;
  className: string;
}

/**
 * Escapes special regex metacharacters for literal search.
 */
function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * Compiles a safe global RegExp for FindBar / Vim `/` search. Returns `null` for empty or
 * invalid regex patterns.
 */
export function buildFindRegex(query: string, options: FindMatchOptions = {}): RegExp | null {
  if (!query) return null;
  let pattern = options.regex ? query : escapeRegExp(query);
  if (options.wholeWord) {
    pattern = `(?<![\\p{L}\\p{N}_])(?:${pattern})(?![\\p{L}\\p{N}_])`;
  }
  const flags = options.caseSensitive ? 'gu' : 'giu';
  try {
    return new RegExp(pattern, flags);
  } catch {
    return null;
  }
}

/**
 * Finds all non-overlapping match ranges in `text` for the given query and options.
 */
export function findMatchesInText(
  text: string,
  query: string,
  options: FindMatchOptions = {},
): TextRange[] {
  const rx = buildFindRegex(query, options);
  if (!rx || !text) return [];
  const matches: TextRange[] = [];
  let guard = 0;
  let m: RegExpExecArray | null;
  while ((m = rx.exec(text)) !== null && guard < 10_000) {
    guard += 1;
    const len = m[0].length;
    if (len === 0) {
      rx.lastIndex += 1;
      continue;
    }
    matches.push({ from: m.index, to: m.index + len });
  }
  return matches;
}

interface Rule {
  regex: RegExp;
  className: string;
}

const INLINE_RULES: Rule[] = [
  { regex: /^`[^`\n]+`/, className: 'md-tok--code' },
  { regex: /^\$\$[^$\n]+\$\$|^\$[^$\s][^$\n]*\$/, className: 'md-tok--math' },
  { regex: /^%%[^%\n]*%%|^<!--[\s\S]*?-->/, className: 'md-tok--comment' },
  { regex: /^\{\{[^}\n]+\}\}/, className: 'md-tok--macro' },
  { regex: /^\(\([^)\n]+\)\)/, className: 'md-tok--link' },
  { regex: /^!?\[\[[^\]\n]+\]\]/, className: 'md-tok--link' },
  { regex: /^!?\[[^\]\n]+\]\([^)\n]+\)/, className: 'md-tok--link' },
  { regex: /^https?:\/\/[^\s)<>]+/, className: 'md-tok--url' },
  { regex: /^==[^=\n]+==/, className: 'md-tok--mark' },
  { regex: /^\*\*[^*\n]+\*\*/, className: 'md-tok--strong' },
  { regex: /^__[^_\n]+__/, className: 'md-tok--strong' },
  { regex: /^~~[^~\n]+~~/, className: 'md-tok--strike' },
  { regex: /^\*[^*\s][^*\n]*\*/, className: 'md-tok--em' },
  { regex: /^_[^_\s][^_\n]*_/, className: 'md-tok--em' },
  {
    regex: /^(?:📅|⏳|🛫|➕|✅|❌|⏰!?|🔁)\s*[^\s\n]+(?:\s+\d{1,2}:\d{2})?/,
    className: 'md-tok--date',
  },
  { regex: /^#[\p{L}\p{N}_/-]+/u, className: 'md-tok--tag' },
  { regex: /^[A-Za-z0-9_-]+::/, className: 'md-tok--fm-key' },
];

/**
 * Tokenizes a Markdown document into non-overlapping highlighted spans covering the entire
 * document while preserving exact monospace advance width for the Source mode mirror layer.
 */
export function tokenizeMarkdownSource(source: string): SourceTokenSpan[] {
  const spans: SourceTokenSpan[] = [];
  const lines = source.split('\n');
  let offset = 0;
  let inFrontmatter = false;
  let inCodeFence = false;

  for (let lineIdx = 0; lineIdx < lines.length; lineIdx += 1) {
    const line = lines[lineIdx]!;
    const lineStart = offset;
    const lineEnd = offset + line.length;

    if (lineIdx === 0 && line.trim() === '---') {
      inFrontmatter = true;
      spans.push({ from: lineStart, to: lineEnd, className: 'md-tok--frontmatter' });
    } else if (inFrontmatter) {
      if (line.trim() === '---' || line.trim() === '...') {
        inFrontmatter = false;
        spans.push({ from: lineStart, to: lineEnd, className: 'md-tok--frontmatter' });
      } else {
        const keyMatch = /^(\s*[A-Za-z0-9_-]+:)(.*)$/.exec(line);
        if (keyMatch) {
          const keyLen = keyMatch[1]!.length;
          spans.push({ from: lineStart, to: lineStart + keyLen, className: 'md-tok--fm-key' });
          if (lineEnd > lineStart + keyLen) {
            spans.push({ from: lineStart + keyLen, to: lineEnd, className: 'md-tok--frontmatter' });
          }
        } else {
          spans.push({ from: lineStart, to: lineEnd, className: 'md-tok--frontmatter' });
        }
      }
    } else if (/^\s*```/.test(line)) {
      inCodeFence = !inCodeFence;
      spans.push({ from: lineStart, to: lineEnd, className: 'md-tok--code' });
    } else if (inCodeFence) {
      spans.push({ from: lineStart, to: lineEnd, className: 'md-tok--code' });
    } else {
      tokenizeLine(line, lineStart, spans);
    }

    if (lineIdx < lines.length - 1) {
      spans.push({ from: lineEnd, to: lineEnd + 1, className: 'md-tok' });
    }
    offset = lineEnd + 1;
  }

  return spans;
}

function tokenizeLine(line: string, lineStart: number, out: SourceTokenSpan[]): void {
  if (!line) return;
  let cursor = 0;

  // Callout header `> [!type]`
  const calloutMatch = /^(\s*>\s*\[![^\]]+\])(.*)$/.exec(line);
  if (calloutMatch) {
    const headLen = calloutMatch[1]!.length;
    out.push({ from: lineStart, to: lineStart + headLen, className: 'md-tok--callout' });
    if (line.length > headLen) {
      tokenizeInlineRun(line, headLen, lineStart, out, 'md-tok--quote');
    }
    return;
  }

  // Blockquote
  const quoteMatch = /^(\s*>+\s?)(.*)$/.exec(line);
  if (quoteMatch) {
    const prefixLen = quoteMatch[1]!.length;
    out.push({ from: lineStart, to: lineStart + prefixLen, className: 'md-tok--punct' });
    tokenizeInlineRun(line, prefixLen, lineStart, out, 'md-tok--quote');
    return;
  }

  // List bullet / task marker
  const listMatch = /^(\s*(?:[-*+]|\d+\.)\s+)/.exec(line);
  if (listMatch) {
    const bulletLen = listMatch[1]!.length;
    out.push({ from: lineStart, to: lineStart + bulletLen, className: 'md-tok--punct' });
    cursor = bulletLen;
  }

  // ATX heading (either top-level or inside an outliner bullet)
  const headingMatch = /^(#{1,6}\s+)(.*)$/.exec(line.slice(cursor));
  if (headingMatch) {
    const markLen = headingMatch[1]!.length;
    out.push({
      from: lineStart + cursor,
      to: lineStart + cursor + markLen,
      className: 'md-tok--heading-mark',
    });
    if (cursor + markLen < line.length) {
      out.push({
        from: lineStart + cursor + markLen,
        to: lineStart + line.length,
        className: 'md-tok--heading',
      });
    }
    return;
  }

  // Task checkbox or keyword marker
  const taskDoneMatch = /^(\[[xX-]\]|DONE|CANCELLED|CANCELED)(?=\s|$)/.exec(line.slice(cursor));
  if (taskDoneMatch) {
    const len = taskDoneMatch[1]!.length;
    out.push({
      from: lineStart + cursor,
      to: lineStart + cursor + len,
      className: 'md-tok--task-done',
    });
    cursor += len;
  } else {
    const taskOpenMatch = /^(\[[ /]\]|TODO|DOING|NOW|WAITING|LATER)(?=\s|$)/.exec(
      line.slice(cursor),
    );
    if (taskOpenMatch) {
      const len = taskOpenMatch[1]!.length;
      out.push({
        from: lineStart + cursor,
        to: lineStart + cursor + len,
        className: 'md-tok--task',
      });
      cursor += len;
    }
  }

  tokenizeInlineRun(line, cursor, lineStart, out, 'md-tok');
}

function tokenizeInlineRun(
  line: string,
  startIdx: number,
  lineStart: number,
  out: SourceTokenSpan[],
  baseClass: string,
): void {
  let i = startIdx;
  let plainStart = startIdx;

  const flushPlain = (endIdx: number) => {
    if (endIdx > plainStart) {
      out.push({
        from: lineStart + plainStart,
        to: lineStart + endIdx,
        className: baseClass,
      });
    }
  };

  while (i < line.length) {
    const slice = line.slice(i);
    let matched = false;
    for (const rule of INLINE_RULES) {
      if (rule.className === 'md-tok--tag' && i > 0 && !/\s/.test(line[i - 1]!)) {
        continue;
      }
      const m = rule.regex.exec(slice);
      if (m && m[0].length > 0) {
        flushPlain(i);
        out.push({
          from: lineStart + i,
          to: lineStart + i + m[0].length,
          className: rule.className,
        });
        i += m[0].length;
        plainStart = i;
        matched = true;
        break;
      }
    }
    if (!matched) {
      i += 1;
    }
  }
  flushPlain(line.length);
}

export interface RenderedSourceSegment {
  text: string;
  className: string;
  findKind: 'none' | 'match' | 'active';
}

/**
 * Merges syntax spans with optional FindBar match ranges into flat non-overlapping render segments.
 */
export function buildHighlightedSegments(
  source: string,
  matches: TextRange[],
  activeMatchIndex: number,
): RenderedSourceSegment[] {
  const tokens = tokenizeMarkdownSource(source);
  if (matches.length === 0) {
    return tokens.map((t) => ({
      text: source.slice(t.from, t.to),
      className: t.className,
      findKind: 'none',
    }));
  }

  const cuts = new Set<number>([0, source.length]);
  for (const t of tokens) {
    cuts.add(t.from);
    cuts.add(t.to);
  }
  for (const m of matches) {
    cuts.add(Math.max(0, Math.min(source.length, m.from)));
    cuts.add(Math.max(0, Math.min(source.length, m.to)));
  }
  const sorted = Array.from(cuts).sort((a, b) => a - b);

  let tokIdx = 0;
  let matchIdx = 0;
  const segments: RenderedSourceSegment[] = [];

  for (let i = 0; i < sorted.length - 1; i += 1) {
    const from = sorted[i]!;
    const to = sorted[i + 1]!;
    if (from >= to) continue;

    while (tokIdx < tokens.length && tokens[tokIdx]!.to <= from) {
      tokIdx += 1;
    }
    while (matchIdx < matches.length && matches[matchIdx]!.to <= from) {
      matchIdx += 1;
    }

    const tok = tokens[tokIdx];
    const className = tok && tok.from <= from && tok.to >= to ? tok.className : 'md-tok';
    const match = matches[matchIdx];
    let findKind: 'none' | 'match' | 'active' = 'none';
    if (match && match.from <= from && match.to >= to) {
      findKind = matchIdx === activeMatchIndex ? 'active' : 'match';
    }
    segments.push({
      text: source.slice(from, to),
      className,
      findKind,
    });
  }

  return segments;
}
