import { Fragment, useMemo, type ReactNode } from 'react';
import { InlineMarkdown, type ParsedFileLink } from '@/shell/InlineMarkdown';
import { MD_LINK_DEST_SRC, MD_LINK_LABEL_SRC } from '@/shell/markdownLinks';
import { CodeBlockView } from '@/shell/OfmBlocks';
import { useAppStore } from '@/store/appStore';
import '@/styles/views/AgentMarkdown.css';

export interface AgentMarkdownProps {
  text: string;
  streaming?: boolean;
  testId?: string;
  className?: string;
  onOpenFile?: (path: string, line?: number) => void;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  onOpenFileLink?: (link: ParsedFileLink) => void;
}

export type TableAlignment = 'left' | 'center' | 'right';

type AgentMdBlock =
  | { kind: 'code'; language: string; code: string; unclosed?: boolean }
  | { kind: 'table'; headers: string[]; alignments: Array<TableAlignment | undefined>; rows: string[][] }
  | { kind: 'heading'; level: 1 | 2 | 3 | 4; text: string }
  | { kind: 'hr' }
  | { kind: 'blockquote'; lines: string[] }
  | { kind: 'ul'; items: Array<{ text: string; checked?: boolean }> }
  | { kind: 'ol'; start: number; items: string[] }
  | { kind: 'paragraph'; lines: string[] };

const KNOWN_CODE_EXTENSIONS = new Set([
  'ts',
  'tsx',
  'js',
  'jsx',
  'mjs',
  'cjs',
  'rs',
  'py',
  'pyi',
  'go',
  'java',
  'kt',
  'kts',
  'c',
  'h',
  'cc',
  'cpp',
  'cxx',
  'hpp',
  'hh',
  'cs',
  'rb',
  'php',
  'swift',
  'm',
  'mm',
  'sh',
  'bash',
  'zsh',
  'fish',
  'ps1',
  'nix',
  'toml',
  'yaml',
  'yml',
  'json',
  'jsonc',
  'md',
  'mdx',
  'css',
  'scss',
  'sass',
  'less',
  'html',
  'htm',
  'xml',
  'svg',
  'sql',
  'lua',
  'luau',
  'zig',
  'vue',
  'svelte',
  'astro',
  'gradle',
  'properties',
  'ini',
  'cfg',
  'conf',
  'env',
  'txt',
  'csv',
  'lock',
  'proto',
  'graphql',
  'gql',
  'prisma',
  'tf',
  'tfvars',
  'ex',
  'exs',
  'erl',
  'hs',
  'ml',
  'mli',
  'clj',
  'cljs',
  'scala',
  'r',
  'dart',
  'wasm',
  'wat',
  'cmake',
  'mk',
]);

const KNOWN_REPO_FILENAMES = new Set([
  'makefile',
  'dockerfile',
  'justfile',
  'procfile',
  'gemfile',
  'rakefile',
  'podfile',
  'vagrantfile',
  'cmakelists.txt',
  'cargo.toml',
  'cargo.lock',
  'package.json',
  'package-lock.json',
  'tsconfig.json',
  'flake.nix',
  'flake.lock',
  'license',
  'readme',
  'readme.md',
  'agents.md',
  'design.md',
  'todo.md',
]);

const SAFE_PATH_RE = /^[A-Za-z0-9._~+@][\p{L}\p{N}._~+@/-]*$/u;
const PURE_DATE_OR_FRACTION_RE = /^\d+(?:\/\d+)+$/;
const PROTOCOL_RE = /^(?:[a-zA-Z][a-zA-Z0-9+.-]*:\/\/|(?:mailto|javascript|data|vbscript|file):)/i;
const TRAVERSAL_RE = /(?:^|\/)\.\.(?:\/|$)/;

/**
 * Parses a plausible repository file path from an inline code span (e.g. `src/app.ts`,
 * `rust/crates/foo/src/lib.rs:42`, `pantry/units.py`, `Cargo.toml`).
 * Rejects URLs, protocols, whitespace, CLI flags, traversal segments, and plain words.
 */
export function parseRepoFileRef(raw: string): { path: string; line?: number } | null {
  if (!raw || raw.length > 260 || /\s/.test(raw)) return null;
  if (PROTOCOL_RE.test(raw)) return null;
  if (raw.startsWith('-') || raw.startsWith('/')) return null;
  if (/[<>"'*?|\\]/.test(raw)) return null;

  let pathPart = raw;
  let line: number | undefined;
  const lineMatch = /^(.+?):(\d+)(?::\d+)?$/.exec(raw);
  if (lineMatch) {
    pathPart = lineMatch[1]!;
    const parsedLine = Number.parseInt(lineMatch[2]!, 10);
    if (!Number.isFinite(parsedLine) || parsedLine < 1) return null;
    line = parsedLine;
  }

  if (!pathPart || pathPart.includes(':') || pathPart.includes('//') || pathPart.endsWith('/')) {
    return null;
  }
  if (TRAVERSAL_RE.test(pathPart)) return null;
  if (!SAFE_PATH_RE.test(pathPart)) return null;
  if (PURE_DATE_OR_FRACTION_RE.test(pathPart)) return null;

  const clean = pathPart.startsWith('./') ? pathPart.slice(2) : pathPart;
  if (!clean) return null;

  const baseName = clean.split('/').pop() ?? '';
  if (!baseName || baseName === '.' || baseName === '..') return null;

  const hasSlash = clean.includes('/');
  const lowerBase = baseName.toLowerCase();
  const dotIdx = baseName.lastIndexOf('.');
  const ext = dotIdx > 0 && dotIdx < baseName.length - 1 ? baseName.slice(dotIdx + 1).toLowerCase() : '';

  if (hasSlash) {
    // Reject obvious non-file ratios/identifiers like `a/b` only if neither extension nor repo-like path.
    // Valid paths with `/` either have an extension (e.g. `src/app.ts`, `pantry/units.py`) or known filename,
    // or a multi-segment path with a recognizable filename segment.
    const segments = clean.split('/');
    if (segments.some((s) => s.length === 0)) return null;
    if (ext && /^[a-z0-9]{1,12}$/.test(ext)) {
      return { path: pathPart, line };
    }
    if (KNOWN_REPO_FILENAMES.has(lowerBase)) {
      return { path: pathPart, line };
    }
    // Allow extensionless repo file references with explicit `:line` or nested paths like `bin/run`
    if (line !== undefined) {
      return { path: pathPart, line };
    }
    return null;
  }

  // Bare filename without `/`: require a known code/config extension or known filename.
  if (KNOWN_REPO_FILENAMES.has(lowerBase)) {
    return { path: pathPart, line };
  }
  if (ext && KNOWN_CODE_EXTENSIONS.has(ext)) {
    return { path: pathPart, line };
  }
  return null;
}

function splitTableRow(line: string): string[] {
  const trimmed = line.trim();
  const cells: string[] = [];
  let current = '';
  let inCode = false;
  let i = 0;

  while (i < trimmed.length) {
    const ch = trimmed[i]!;
    if (ch === '\\' && i + 1 < trimmed.length && trimmed[i + 1] === '|') {
      current += '|';
      i += 2;
      continue;
    }
    if (ch === '`') {
      inCode = !inCode;
      current += ch;
      i += 1;
      continue;
    }
    if (ch === '|' && !inCode) {
      cells.push(current.trim());
      current = '';
      i += 1;
      continue;
    }
    current += ch;
    i += 1;
  }
  cells.push(current.trim());

  // Strip empty outer cells caused by leading / trailing pipes (`| a | b |`).
  if (trimmed.startsWith('|') && cells.length > 0 && cells[0] === '') {
    cells.shift();
  }
  if (trimmed.endsWith('|') && !trimmed.endsWith('\\|') && cells.length > 0 && cells[cells.length - 1] === '') {
    cells.pop();
  }
  return cells;
}

function parseTableDelimiterRow(
  line: string,
  expectedCols: number,
): Array<TableAlignment | undefined> | null {
  const trimmed = line.trim();
  if (!trimmed.includes('|') || !trimmed.includes('-')) return null;
  const cells = splitTableRow(trimmed);
  if (cells.length === 0 || cells.length !== expectedCols) return null;

  const alignments: Array<TableAlignment | undefined> = [];
  for (const cell of cells) {
    const clean = cell.trim();
    if (!/^:?-{1,}:?$/.test(clean)) return null;
    if (expectedCols === 1 && !/^:?-{3,}:?$/.test(clean)) return null;
    const startsColon = clean.startsWith(':');
    const endsColon = clean.endsWith(':');
    if (startsColon && endsColon) {
      alignments.push('center');
    } else if (endsColon) {
      alignments.push('right');
    } else if (startsColon) {
      alignments.push('left');
    } else {
      alignments.push(undefined);
    }
  }
  return alignments;
}

function isIncompleteTableSeparatorLine(line: string, prevLine: string | undefined): boolean {
  if (!prevLine || !prevLine.includes('|')) return false;
  const trimmed = line.trim();
  if (!trimmed) return false;
  // Matches partial separator fragments such as `|`, `| -`, `| ---`, `| --- | :--`
  if (!/^\|?[\s:|-]+$/.test(trimmed)) return false;
  if (!trimmed.includes('|') && !trimmed.includes('-')) return false;
  const headerCols = splitTableRow(prevLine).length;
  return parseTableDelimiterRow(trimmed, headerCols) === null;
}

function isUnfinishedStreamingTrailingLine(line: string, prevLine: string | undefined): boolean {
  // Bare list bullet or checkbox with no item text yet (`- `, `* `, `+ `, `- [ ] `, `1. `)
  if (/^\s*(?:[-*+]|\d+[.)])\s*(?:\[[ xX]?\])?\s*$/.test(line)) return true;
  // Bare heading marker with no text yet (`#`, `## `)
  if (/^\s*#{1,6}\s*$/.test(line)) return true;
  // Bare blockquote marker (`>`, `> `)
  if (/^\s*>\s*$/.test(line)) return true;
  // Lone opening code fence without a newline/body yet (` ``` `, ` ```ts `)
  if (/^\s*(?:`{3,}|~{3,})[^\n`]*$/.test(line)) return true;
  // Incomplete GFM table separator line directly below a pipe row
  if (isIncompleteTableSeparatorLine(line, prevLine)) return true;
  return false;
}

const FENCE_OPEN_RE = /^\s*(`{3,}|~{3,})([^\n`]*)$/;
const HEADING_RE = /^(#{1,6})\s+(.+)$/;
const HR_RE = /^(?:---+|\*\*\*+|___+)\s*$/;
const UL_RE = /^\s*[-*+]\s+(.+)$/;
const TASK_RE = /^\[([ xX])\]\s+(.+)$/;
const OL_RE = /^\s*(\d+)[.)]\s+(.+)$/;
const BLOCKQUOTE_RE = /^\s*>\s?(.*)$/;

function isBlockBoundary(lines: string[], idx: number): boolean {
  const line = lines[idx]!;
  const trimmed = line.trim();
  if (!trimmed) return true;
  if (FENCE_OPEN_RE.test(line)) return true;
  if (HEADING_RE.test(trimmed)) return true;
  if (HR_RE.test(trimmed)) return true;
  if (BLOCKQUOTE_RE.test(line)) return true;
  if (UL_RE.test(line)) return true;
  if (OL_RE.test(line)) return true;
  if (trimmed.includes('|') && idx + 1 < lines.length) {
    const headerCells = splitTableRow(trimmed);
    if (headerCells.length > 0 && parseTableDelimiterRow(lines[idx + 1]!, headerCells.length) !== null) {
      return true;
    }
  }
  return false;
}

const REF_DEF_RE =
  /^[ \t]{0,3}\[([^\]\n]+)\]:\s*(?:<([^>\n]+)>|(\S+))(?:\s+(?:"[^"\n]*"|'[^'\n]*'|\([^)\n]*\)))?\s*$/;

const MD_LINK_AT_RE = new RegExp(
  `\\[(?:${MD_LINK_LABEL_SRC})\\](?:\\((?:${MD_LINK_DEST_SRC})\\)|\\[[^\\]\\n]+\\])`,
  'y',
);

function parseMarkdownDocument(
  rawText: string,
  streaming: boolean,
): { blocks: AgentMdBlock[]; refLinks: Map<string, string> } {
  const normalized = rawText.replace(/\r\n?/g, '\n');
  const rawLines = normalized.split('\n');
  const refLinks = new Map<string, string>();
  const keptLines: string[] = [];

  let activeFence: { char: string; len: number } | null = null;
  for (let idx = 0; idx < rawLines.length; idx += 1) {
    const line = rawLines[idx]!;
    if (activeFence) {
      keptLines.push(line);
      const closeRe = new RegExp(`^\\s*${activeFence.char}{${activeFence.len},}\\s*$`);
      if (closeRe.test(line)) {
        activeFence = null;
      }
      continue;
    }
    const open = FENCE_OPEN_RE.exec(line);
    if (open) {
      if (idx < rawLines.length - 1) {
        activeFence = { char: open[1]![0]!, len: open[1]!.length };
      }
      keptLines.push(line);
      continue;
    }
    const refDef = REF_DEF_RE.exec(line);
    if (refDef) {
      const id = (refDef[1] ?? '').trim().toLowerCase();
      const href = (refDef[2] ?? refDef[3] ?? '').trim();
      if (id && href) {
        refLinks.set(id, href);
        continue;
      }
    }
    keptLines.push(line);
  }

  return {
    blocks: parseMarkdownBlocks(keptLines.join('\n'), streaming),
    refLinks,
  };
}

function parseMarkdownBlocks(rawText: string, streaming: boolean): AgentMdBlock[] {
  const normalized = rawText.replace(/\r\n?/g, '\n');
  const lines = normalized.split('\n');
  const blocks: AgentMdBlock[] = [];

  // Determine if we are inside an unclosed code fence at the end before stripping trailing partials.
  let inFence: { char: string; len: number } | null = null;
  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx]!;
    if (!inFence) {
      const open = FENCE_OPEN_RE.exec(line);
      if (open && idx < lines.length - 1) {
        inFence = { char: open[1]![0]!, len: open[1]!.length };
      }
    } else {
      const closeRe = new RegExp(`^\\s*${inFence.char}{${inFence.len},}\\s*$`);
      if (closeRe.test(line)) {
        inFence = null;
      }
    }
  }

  // While streaming and NOT inside a fenced code body, hold back an unfinished trailing partial line
  // so bare bullets, lone `#`, lone opening fences, or incomplete table separators never flash.
  if (streaming && !inFence && lines.length > 0) {
    const lastIdx = lines.length - 1;
    const lastLine = lines[lastIdx]!;
    const prevLine = lastIdx > 0 ? lines[lastIdx - 1] : undefined;
    if (isUnfinishedStreamingTrailingLine(lastLine, prevLine)) {
      lines.pop();
    }
  }

  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    const trimmed = line.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // 1. Fenced code block (closed or streaming unclosed)
    const fenceMatch = FENCE_OPEN_RE.exec(line);
    if (fenceMatch) {
      const marker = fenceMatch[1]!;
      const fenceChar = marker[0]!;
      const fenceLen = marker.length;
      const lang = (fenceMatch[2] ?? '').trim().split(/\s+/)[0] || 'text';
      const closeRe = new RegExp(`^\\s*${fenceChar}{${fenceLen},}\\s*$`);
      const bodyLines: string[] = [];
      let closed = false;
      i += 1;
      while (i < lines.length) {
        if (closeRe.test(lines[i]!)) {
          closed = true;
          i += 1;
          break;
        }
        bodyLines.push(lines[i]!);
        i += 1;
      }
      // If streaming and this unclosed fence has no content yet, hold it back.
      if (!closed && streaming && bodyLines.every((l) => l.trim().length === 0)) {
        continue;
      }
      blocks.push({
        kind: 'code',
        language: lang,
        code: bodyLines.join('\n'),
        unclosed: !closed,
      });
      continue;
    }

    // 2. GFM Table
    if (trimmed.includes('|') && i + 1 < lines.length) {
      const headers = splitTableRow(trimmed);
      const alignments =
        headers.length > 0 ? parseTableDelimiterRow(lines[i + 1]!, headers.length) : null;
      if (alignments) {
        const rows: string[][] = [];
        i += 2;
        while (i < lines.length) {
          const rowLine = lines[i]!;
          const rowTrimmed = rowLine.trim();
          if (
            !rowTrimmed ||
            !rowTrimmed.includes('|') ||
            FENCE_OPEN_RE.test(rowLine) ||
            HEADING_RE.test(rowTrimmed) ||
            HR_RE.test(rowTrimmed) ||
            BLOCKQUOTE_RE.test(rowLine)
          ) {
            break;
          }
          const rawCells = splitTableRow(rowTrimmed);
          const normalizedRow = headers.map((_, colIdx) => rawCells[colIdx] ?? '');
          rows.push(normalizedRow);
          i += 1;
        }
        blocks.push({ kind: 'table', headers, alignments, rows });
        continue;
      }
    }

    // 3. Headings (# .. ####)
    const headingMatch = HEADING_RE.exec(trimmed);
    if (headingMatch) {
      const rawLevel = headingMatch[1]!.length;
      const level = (rawLevel <= 4 ? rawLevel : 4) as 1 | 2 | 3 | 4;
      blocks.push({ kind: 'heading', level, text: headingMatch[2]!.trim() });
      i += 1;
      continue;
    }

    // 4. Horizontal rule
    if (HR_RE.test(trimmed)) {
      blocks.push({ kind: 'hr' });
      i += 1;
      continue;
    }

    // 5. Blockquote
    if (BLOCKQUOTE_RE.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length) {
        const bq = BLOCKQUOTE_RE.exec(lines[i]!);
        if (!bq) break;
        quoteLines.push(bq[1] ?? '');
        i += 1;
      }
      blocks.push({ kind: 'blockquote', lines: quoteLines });
      continue;
    }

    // 6. Unordered list (including GFM task items)
    if (UL_RE.test(line)) {
      const items: Array<{ text: string; checked?: boolean }> = [];
      while (i < lines.length) {
        const ul = UL_RE.exec(lines[i]!);
        if (!ul) break;
        const itemText = ul[1]!;
        const task = TASK_RE.exec(itemText);
        if (task) {
          items.push({
            text: task[2]!,
            checked: task[1]!.toLowerCase() === 'x',
          });
        } else {
          items.push({ text: itemText });
        }
        i += 1;
      }
      blocks.push({ kind: 'ul', items });
      continue;
    }

    // 7. Ordered list
    const firstOl = OL_RE.exec(line);
    if (firstOl) {
      const start = Math.max(1, Number.parseInt(firstOl[1]!, 10) || 1);
      const items: string[] = [];
      while (i < lines.length) {
        const ol = OL_RE.exec(lines[i]!);
        if (!ol) break;
        items.push(ol[2]!);
        i += 1;
      }
      blocks.push({ kind: 'ol', start, items });
      continue;
    }

    // 8. Paragraph (group consecutive plain lines until next block boundary)
    const paraLines: string[] = [line];
    i += 1;
    while (i < lines.length && !isBlockBoundary(lines, i)) {
      paraLines.push(lines[i]!);
      i += 1;
    }
    blocks.push({ kind: 'paragraph', lines: paraLines });
  }

  return blocks;
}

interface InlinePart {
  kind: 'markdown' | 'file';
  text: string;
  path?: string;
  line?: number;
  wrap?: 'strong' | 'em';
}

interface AgentInlineContext {
  refLinks?: Map<string, string>;
  onOpenFile?: (path: string, line?: number) => void;
  onOpenLink: (title: string) => void;
  onClickTag: (tag: string) => void;
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  onOpenFileLink?: (link: ParsedFileLink) => void;
}

function splitInlineWithFileLinks(text: string): InlinePart[] {
  const parts: InlinePart[] = [];
  let cursor = 0;
  let i = 0;

  while (i < text.length) {
    if (text[i] === '\\' && i + 1 < text.length) {
      i += 2;
      continue;
    }
    // Leave complete Markdown links `[label](dest)` / `[label][ref]` intact for InlineMarkdown
    // so code-labeled `file://` or web links like `[`src/app.ts`](file:///...)` are never split.
    if (text[i] === '[') {
      MD_LINK_AT_RE.lastIndex = i;
      const linkMatch = MD_LINK_AT_RE.exec(text);
      if (linkMatch) {
        i += linkMatch[0].length;
        continue;
      }
    }
    if (text[i] === '`') {
      const closeIdx = text.indexOf('`', i + 1);
      if (closeIdx > i + 1) {
        const inner = text.slice(i + 1, closeIdx);
        const ref = parseRepoFileRef(inner);
        if (ref) {
          let spanStart = i;
          let spanEnd = closeIdx + 1;
          let wrap: 'strong' | 'em' | undefined;

          if (
            spanStart >= 2 &&
            text.slice(spanStart - 2, spanStart) === '**' &&
            text.slice(spanEnd, spanEnd + 2) === '**'
          ) {
            spanStart -= 2;
            spanEnd += 2;
            wrap = 'strong';
          } else if (
            spanStart >= 1 &&
            text[spanStart - 1] === '*' &&
            text[spanEnd] === '*' &&
            text[spanStart - 2] !== '*' &&
            text[spanEnd + 1] !== '*'
          ) {
            spanStart -= 1;
            spanEnd += 1;
            wrap = 'em';
          }

          if (spanStart > cursor) {
            parts.push({ kind: 'markdown', text: text.slice(cursor, spanStart) });
          }
          parts.push({
            kind: 'file',
            text: inner,
            path: ref.path,
            line: ref.line,
            wrap,
          });
          cursor = spanEnd;
          i = spanEnd;
          continue;
        }
        i = closeIdx + 1;
        continue;
      }
    }
    i += 1;
  }

  if (cursor < text.length) {
    parts.push({ kind: 'markdown', text: text.slice(cursor) });
  }
  return parts;
}

function AgentInline({
  text,
  ctx,
}: {
  text: string;
  ctx: AgentInlineContext;
}): ReactNode {
  const renderMd = (value: string, key?: string) => (
    <InlineMarkdown
      key={key}
      text={value}
      refLinks={ctx.refLinks}
      onOpenLink={ctx.onOpenLink}
      onClickTag={ctx.onClickTag}
      canOpenFileLink={ctx.canOpenFileLink}
      onOpenFileLink={ctx.onOpenFileLink}
    />
  );

  if (!ctx.onOpenFile || !text.includes('`')) {
    return renderMd(text);
  }
  const parts = splitInlineWithFileLinks(text);
  if (parts.length === 1 && parts[0]!.kind === 'markdown') {
    return renderMd(text);
  }
  const onOpenFile = ctx.onOpenFile;
  return parts.map((part, idx) => {
    if (part.kind === 'markdown') {
      return renderMd(part.text, `md-${idx}`);
    }
    const button = (
      <button
        key={`file-${idx}`}
        type="button"
        className="agent-md__file-link"
        data-testid="agent-md-file-link"
        data-file-path={part.path}
        data-file-line={part.line !== undefined ? String(part.line) : undefined}
        title={part.line !== undefined ? `${part.path}:${part.line}` : part.path}
        onClick={(e) => {
          e.stopPropagation();
          onOpenFile(part.path!, part.line);
        }}
      >
        <code>{part.text}</code>
      </button>
    );
    if (part.wrap === 'strong') {
      return <strong key={`file-wrap-${idx}`}>{button}</strong>;
    }
    if (part.wrap === 'em') {
      return <em key={`file-wrap-${idx}`}>{button}</em>;
    }
    return button;
  });
}

function renderHeading(
  level: 1 | 2 | 3 | 4,
  text: string,
  key: string,
  ctx: AgentInlineContext,
): ReactNode {
  const cls = `agent-md__heading agent-md__heading--${level}`;
  const content = <AgentInline text={text} ctx={ctx} />;
  switch (level) {
    case 1:
      return (
        <h1 key={key} className={cls}>
          {content}
        </h1>
      );
    case 2:
      return (
        <h2 key={key} className={cls}>
          {content}
        </h2>
      );
    case 3:
      return (
        <h3 key={key} className={cls}>
          {content}
        </h3>
      );
    default:
      return (
        <h4 key={key} className={cls}>
          {content}
        </h4>
      );
  }
}

function renderBlocks(
  blocks: AgentMdBlock[],
  keyPrefix: string,
  ctx: AgentInlineContext,
): ReactNode[] {
  return blocks.map((block, idx) => {
    const key = `${keyPrefix}-${idx}`;
    switch (block.kind) {
      case 'code':
        return (
          <CodeBlockView
            key={key}
            language={block.language}
            code={block.code}
          />
        );
      case 'table':
        return (
          <div key={key} className="agent-md__table-wrap">
            <table className="agent-md__table">
              <thead>
                <tr>
                  {block.headers.map((header, colIdx) => {
                    const align = block.alignments[colIdx];
                    return (
                      <th
                        key={`h-${colIdx}`}
                        data-align={align}
                        style={align ? { textAlign: align } : undefined}
                      >
                        <AgentInline text={header} ctx={ctx} />
                      </th>
                    );
                  })}
                </tr>
              </thead>
              <tbody>
                {block.rows.map((row, rowIdx) => (
                  <tr key={`r-${rowIdx}`}>
                    {row.map((cell, colIdx) => {
                      const align = block.alignments[colIdx];
                      return (
                        <td
                          key={`c-${colIdx}`}
                          data-align={align}
                          style={align ? { textAlign: align } : undefined}
                        >
                          <AgentInline text={cell} ctx={ctx} />
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      case 'heading':
        return renderHeading(block.level, block.text, key, ctx);
      case 'hr':
        return <hr key={key} className="agent-md__hr" />;
      case 'blockquote': {
        const innerBlocks = parseMarkdownBlocks(block.lines.join('\n'), false);
        return (
          <blockquote key={key} className="agent-md__blockquote">
            {renderBlocks(innerBlocks, `${key}-bq`, ctx)}
          </blockquote>
        );
      }
      case 'ul': {
        const isTaskList = block.items.some((item) => item.checked !== undefined);
        return (
          <ul
            key={key}
            className={`agent-md__list${isTaskList ? ' agent-md__list--tasks' : ''}`}
          >
            {block.items.map((item, itemIdx) =>
              item.checked !== undefined ? (
                <li key={`li-${itemIdx}`} className="agent-md__task-item">
                  <span
                    className="agent-md__task-check"
                    data-checked={item.checked ? 'true' : 'false'}
                    aria-hidden="true"
                  >
                    {item.checked ? '✓' : ''}
                  </span>
                  <span>
                    <AgentInline text={item.text} ctx={ctx} />
                  </span>
                </li>
              ) : (
                <li key={`li-${itemIdx}`}>
                  <AgentInline text={item.text} ctx={ctx} />
                </li>
              ),
            )}
          </ul>
        );
      }
      case 'ol':
        return (
          <ol key={key} className="agent-md__list" start={block.start !== 1 ? block.start : undefined}>
            {block.items.map((item, itemIdx) => (
              <li key={`li-${itemIdx}`}>
                <AgentInline text={item} ctx={ctx} />
              </li>
            ))}
          </ol>
        );
      case 'paragraph':
        return (
          <p key={key} className="agent-md__p">
            {block.lines.map((line, lIdx) => (
              <Fragment key={`pl-${lIdx}`}>
                {lIdx > 0 ? <br /> : null}
                <AgentInline text={line} ctx={ctx} />
              </Fragment>
            ))}
          </p>
        );
    }
  });
}

export function AgentMarkdown({
  text,
  streaming = false,
  testId,
  className,
  onOpenFile,
  onOpenLink,
  onClickTag,
  canOpenFileLink,
  onOpenFileLink,
}: AgentMarkdownProps): React.JSX.Element {
  const parsed = useMemo(() => parseMarkdownDocument(text, streaming), [text, streaming]);
  const rootClass = className ? `agent-md ${className}` : 'agent-md';

  const handleOpenLink =
    onOpenLink ??
    ((target: string) => {
      void useAppStore.getState().followLink(target);
    });
  const handleClickTag =
    onClickTag ??
    ((tag: string) => {
      void useAppStore.getState().navigate({ destination: 'tags', tag });
    });

  const ctx: AgentInlineContext = {
    refLinks: parsed.refLinks.size > 0 ? parsed.refLinks : undefined,
    onOpenFile,
    onOpenLink: handleOpenLink,
    onClickTag: handleClickTag,
    canOpenFileLink,
    onOpenFileLink,
  };

  return (
    <div
      className={rootClass}
      data-testid={testId}
      data-streaming={streaming ? 'true' : undefined}
    >
      {renderBlocks(parsed.blocks, 'b', ctx)}
    </div>
  );
}
