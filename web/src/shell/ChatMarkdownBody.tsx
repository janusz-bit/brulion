import { Check } from 'lucide-react';
import { Fragment, useMemo, type ReactNode } from 'react';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown, type ParsedFileLink } from './InlineMarkdown';
import { CodeBlockView } from './OfmBlocks';

export type ChatTableAlign = 'left' | 'center' | 'right';

export interface ChatListItem {
  lines: string[];
  checked?: boolean;
  children: ChatListBlock[];
}

export interface ChatListBlock {
  kind: 'ul' | 'ol';
  start?: number;
  items: ChatListItem[];
}

export type ChatMarkdownBlock =
  | { kind: 'code'; lang: string; code: string }
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'hr' }
  | { kind: 'quote'; blocks: ChatMarkdownBlock[] }
  | { kind: 'table'; headers: string[]; alignments: ChatTableAlign[]; rows: string[][] }
  | ChatListBlock
  | { kind: 'paragraph'; lines: string[] };

export interface ParsedChatMarkdown {
  blocks: ChatMarkdownBlock[];
  refLinks: Map<string, string>;
}

const MAX_QUOTE_DEPTH = 4;
const MAX_LIST_DEPTH = 6;

const FENCE_OPEN_RE = /^[ \t]{0,3}(`{3,}|~{3,})([^\n]*)$/;
const HEADING_RE = /^[ \t]{0,3}(#{1,6})\s+(.+?)(?:\s+#+\s*)?$/;
const HR_RE = /^[ \t]{0,3}([-*_])(?:\s*\1){2,}\s*$/;
const QUOTE_RE = /^[ \t]{0,3}>\s?(.*)$/;
const UL_ITEM_RE = /^([ \t]*)([-*+])\s+(.*)$/;
const OL_ITEM_RE = /^([ \t]*)(\d+)[.)]\s+(.*)$/;
const TASK_PREFIX_RE = /^\[([ xX])\]\s+(.*)$/;
const TABLE_SEP_RE = /^[ \t]*\|?\s*:?-{3,}:?(?:\s*\|\s*:?-{3,}:?)*\s*\|?[ \t]*$/;
const REF_DEF_RE =
  /^[ \t]{0,3}\[([^\]\n]+)\]:\s*(?:<([^>\n]+)>|(\S+))(?:\s+(?:"[^"\n]*"|'[^'\n]*'|\([^)\n]*\)))?\s*$/;

function indentWidth(leading: string): number {
  let width = 0;
  for (let i = 0; i < leading.length; i += 1) {
    width += leading[i] === '\t' ? 2 : 1;
  }
  return width;
}

/**
 * Splits a GFM pipe table row into cells while preserving `|` inside backtick inline code
 * spans and unescaping `\|`.
 */
export function splitTableRowCells(line: string): string[] {
  let s = line.trim();
  if (s.startsWith('|')) s = s.slice(1);
  if (s.endsWith('|') && !s.endsWith('\\|')) s = s.slice(0, -1);

  const cells: string[] = [];
  let cur = '';
  let inCode = false;
  for (let i = 0; i < s.length; i += 1) {
    const ch = s[i]!;
    if (ch === '\\' && !inCode && i + 1 < s.length && s[i + 1] === '|') {
      cur += '|';
      i += 1;
      continue;
    }
    if (ch === '`') {
      inCode = !inCode;
      cur += ch;
      continue;
    }
    if (ch === '|' && !inCode) {
      cells.push(cur.trim());
      cur = '';
      continue;
    }
    cur += ch;
  }
  cells.push(cur.trim());
  return cells;
}

function parseTableSeparator(line: string): ChatTableAlign[] | null {
  if (!line.includes('|') || !line.includes('-') || !TABLE_SEP_RE.test(line)) return null;
  const rawCells = splitTableRowCells(line);
  if (rawCells.length === 0) return null;
  const alignments: ChatTableAlign[] = [];
  for (const cell of rawCells) {
    if (!/^:?-{3,}:?$/.test(cell)) return null;
    const left = cell.startsWith(':');
    const right = cell.endsWith(':');
    alignments.push(left && right ? 'center' : right ? 'right' : 'left');
  }
  return alignments;
}

function matchListItem(
  line: string,
): { kind: 'ul' | 'ol'; indent: number; start?: number; content: string } | null {
  if (HR_RE.test(line)) return null;
  const ul = UL_ITEM_RE.exec(line);
  if (ul) {
    return { kind: 'ul', indent: indentWidth(ul[1] ?? ''), content: ul[3] ?? '' };
  }
  const ol = OL_ITEM_RE.exec(line);
  if (ol) {
    const start = Number.parseInt(ol[2] ?? '1', 10);
    return {
      kind: 'ol',
      indent: indentWidth(ol[1] ?? ''),
      start: Number.isFinite(start) ? start : 1,
      content: ol[3] ?? '',
    };
  }
  return null;
}

function isFenceOpen(line: string): { ch: string; len: number; lang: string } | null {
  const m = FENCE_OPEN_RE.exec(line);
  if (!m) return null;
  const marker = m[1]!;
  const ch = marker[0]!;
  const info = (m[2] ?? '').trim();
  // CommonMark §4.5: backtick fence info strings cannot contain backticks (prevents ```` ```inline``` ````).
  if (ch === '`' && info.includes('`')) return null;
  return { ch, len: marker.length, lang: info.split(/\s+/)[0] || 'text' };
}

function isFenceClose(line: string, ch: string, minLen: number): boolean {
  const trimmed = line.replace(/^[ \t]{0,3}/, '').trimEnd();
  if (trimmed.length < minLen) return false;
  for (let i = 0; i < trimmed.length; i += 1) {
    if (trimmed[i] !== ch) return false;
  }
  return true;
}

function startsBlockBoundary(lines: readonly string[], idx: number): boolean {
  const line = lines[idx]!;
  if (!line.trim()) return true;
  if (isFenceOpen(line)) return true;
  if (HEADING_RE.test(line)) return true;
  if (HR_RE.test(line)) return true;
  if (QUOTE_RE.test(line)) return true;
  if (matchListItem(line)) return true;
  if (
    idx + 1 < lines.length &&
    line.includes('|') &&
    parseTableSeparator(lines[idx + 1]!) !== null
  ) {
    return true;
  }
  return false;
}

function parseListBlock(
  lines: readonly string[],
  startIdx: number,
  baseIndent: number,
  expectedKind: 'ul' | 'ol',
  depth: number,
): { block: ChatListBlock; nextIdx: number } {
  const items: ChatListItem[] = [];
  let listStart: number | undefined;
  let i = startIdx;

  while (i < lines.length) {
    const line = lines[i]!;
    if (!line.trim()) {
      // Loose list: consume blank lines only if the next non-blank line continues this list.
      let look = i + 1;
      while (look < lines.length && !lines[look]!.trim()) look += 1;
      if (look >= lines.length) break;
      const nextItem = matchListItem(lines[look]!);
      if (nextItem && (nextItem.indent > baseIndent || (nextItem.indent === baseIndent && nextItem.kind === expectedKind))) {
        i = look;
        continue;
      }
      break;
    }

    const itemMatch = matchListItem(line);
    if (itemMatch) {
      if (itemMatch.indent < baseIndent) break;
      if (itemMatch.indent > baseIndent) {
        const parent = items[items.length - 1];
        if (parent && depth < MAX_LIST_DEPTH) {
          const child = parseListBlock(lines, i, itemMatch.indent, itemMatch.kind, depth + 1);
          parent.children.push(child.block);
          i = child.nextIdx;
          continue;
        }
        // Beyond max depth, keep content visible at the current list level rather than dropping it.
      } else if (itemMatch.kind !== expectedKind) {
        break;
      }

      if (expectedKind === 'ol' && listStart === undefined && itemMatch.start !== undefined) {
        listStart = itemMatch.start;
      }

      let itemText = itemMatch.content;
      let checked: boolean | undefined;
      if (itemMatch.kind === 'ul') {
        const task = TASK_PREFIX_RE.exec(itemText);
        if (task) {
          checked = task[1]!.toLowerCase() === 'x';
          itemText = task[2] ?? '';
        }
      }
      items.push({
        lines: [itemText],
        ...(checked !== undefined ? { checked } : {}),
        children: [],
      });
      i += 1;
      continue;
    }

    // Indented continuation line of the current list item
    const leadMatch = /^([ \t]+)/.exec(line);
    const lineIndent = leadMatch ? indentWidth(leadMatch[1]!) : 0;
    const currentItem = items[items.length - 1];
    if (currentItem && lineIndent >= baseIndent + 2 && !startsBlockBoundary(lines, i)) {
      currentItem.lines.push(line.trim());
      i += 1;
      continue;
    }

    break;
  }

  return {
    block: {
      kind: expectedKind,
      ...(expectedKind === 'ol' && listStart !== undefined && listStart !== 1
        ? { start: listStart }
        : {}),
      items,
    },
    nextIdx: i,
  };
}

function parseBlockLines(lines: readonly string[], quoteDepth: number): ChatMarkdownBlock[] {
  const blocks: ChatMarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i]!;
    if (!line.trim()) {
      i += 1;
      continue;
    }

    // 1. Fenced code block (``` or ~~~, including unclosed streaming fences)
    const fence = isFenceOpen(line);
    if (fence) {
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !isFenceClose(lines[i]!, fence.ch, fence.len)) {
        codeLines.push(lines[i]!);
        i += 1;
      }
      if (i < lines.length) i += 1; // consume closing fence
      blocks.push({ kind: 'code', lang: fence.lang, code: codeLines.join('\n') });
      continue;
    }

    // 2. ATX heading (# through ######)
    const heading = HEADING_RE.exec(line);
    if (heading) {
      blocks.push({
        kind: 'heading',
        level: heading[1]!.length,
        text: heading[2]!.trim(),
      });
      i += 1;
      continue;
    }

    // 3. Horizontal rule (---, ***, ___)
    if (HR_RE.test(line)) {
      blocks.push({ kind: 'hr' });
      i += 1;
      continue;
    }

    // 4. Blockquote (> ...)
    if (QUOTE_RE.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length) {
        const qm = QUOTE_RE.exec(lines[i]!);
        if (!qm) break;
        quoteLines.push(qm[1] ?? '');
        i += 1;
      }
      const inner =
        quoteDepth < MAX_QUOTE_DEPTH
          ? parseBlockLines(quoteLines, quoteDepth + 1)
          : quoteLines.filter((l) => l.trim().length > 0).map((l) => ({ kind: 'paragraph' as const, lines: [l] }));
      blocks.push({ kind: 'quote', blocks: inner });
      continue;
    }

    // 5. GFM pipe table
    if (i + 1 < lines.length && line.includes('|')) {
      const alignments = parseTableSeparator(lines[i + 1]!);
      if (alignments) {
        const headers = splitTableRowCells(line);
        if (headers.length === alignments.length || (headers.length > 0 && lines[i + 1]!.includes('|'))) {
          const colCount = Math.max(headers.length, alignments.length);
          const normHeaders = Array.from({ length: colCount }, (_, idx) => headers[idx] ?? '');
          const normAligns: ChatTableAlign[] = Array.from(
            { length: colCount },
            (_, idx) => alignments[idx] ?? 'left',
          );
          const rows: string[][] = [];
          i += 2;
          while (i < lines.length) {
            const rowLine = lines[i]!;
            if (!rowLine.trim() || !rowLine.includes('|')) break;
            if (isFenceOpen(rowLine) || HEADING_RE.test(rowLine) || QUOTE_RE.test(rowLine)) break;
            const rawCells = splitTableRowCells(rowLine);
            rows.push(Array.from({ length: colCount }, (_, idx) => rawCells[idx] ?? ''));
            i += 1;
          }
          blocks.push({ kind: 'table', headers: normHeaders, alignments: normAligns, rows });
          continue;
        }
      }
    }

    // 6. Ordered or unordered list (including nested lists & task items)
    const listMatch = matchListItem(line);
    if (listMatch) {
      const parsed = parseListBlock(lines, i, listMatch.indent, listMatch.kind, 0);
      blocks.push(parsed.block);
      i = parsed.nextIdx;
      continue;
    }

    // 7. Paragraph (contiguous prose lines until blank line or next block construct)
    const paraLines: string[] = [line.trim()];
    i += 1;
    while (i < lines.length && !startsBlockBoundary(lines, i)) {
      paraLines.push(lines[i]!.trim());
      i += 1;
    }
    blocks.push({ kind: 'paragraph', lines: paraLines });
  }

  return blocks;
}

/**
 * Extracts Markdown reference link definitions (`[id]: https://...`) outside fenced code blocks
 * and parses the remaining Markdown into structured chat blocks.
 */
export function parseChatMarkdown(rawText: string): ParsedChatMarkdown {
  const normalized = rawText.replace(/\r\n?/g, '\n');
  const rawLines = normalized.split('\n');
  const refLinks = new Map<string, string>();
  const keptLines: string[] = [];

  let activeFence: { ch: string; len: number } | null = null;
  for (const line of rawLines) {
    if (activeFence) {
      keptLines.push(line);
      if (isFenceClose(line, activeFence.ch, activeFence.len)) {
        activeFence = null;
      }
      continue;
    }
    const fence = isFenceOpen(line);
    if (fence) {
      activeFence = { ch: fence.ch, len: fence.len };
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
    blocks: parseBlockLines(keptLines, 0),
    refLinks,
  };
}

export interface ChatMarkdownBodyProps {
  text: string;
  testId?: string;
  /** Extra CSS classes on the outer prose container (defaults to `acp-msg-body t3-prose`). */
  className?: string;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  onOpenFileLink?: (link: ParsedFileLink) => void;
}

interface BlockRenderContext {
  refLinks?: Map<string, string>;
  onOpenLink: (title: string) => void;
  onClickTag: (tag: string) => void;
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  onOpenFileLink?: (link: ParsedFileLink) => void;
}

function renderInlineLines(
  lines: readonly string[],
  ctx: BlockRenderContext,
  keyPrefix: string,
): ReactNode {
  return lines.map((line, idx) => (
    <Fragment key={`${keyPrefix}-${idx}`}>
      {idx > 0 ? <br /> : null}
      <InlineMarkdown
        text={line}
        refLinks={ctx.refLinks}
        onOpenLink={ctx.onOpenLink}
        onClickTag={ctx.onClickTag}
        canOpenFileLink={ctx.canOpenFileLink}
        onOpenFileLink={ctx.onOpenFileLink}
      />
    </Fragment>
  ));
}

function renderListBlock(
  block: ChatListBlock,
  ctx: BlockRenderContext,
  key: string,
  nested = false,
): ReactNode {
  const allTasks =
    block.kind === 'ul' &&
    block.items.length > 0 &&
    block.items.every((item) => item.checked !== undefined);
  const cls = [
    't3-prose__list',
    block.kind === 'ul' ? 't3-prose__list--ul' : 't3-prose__list--ol',
    allTasks ? 't3-prose__list--task' : '',
    nested ? 't3-prose__list--nested' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const children = block.items.map((item, idx) => {
    const itemKey = `${key}-i-${idx}`;
    const isTask = item.checked !== undefined;
    return (
      <li
        key={itemKey}
        className={isTask ? 't3-prose__task' : undefined}
        data-checked={isTask ? (item.checked ? 'true' : 'false') : undefined}
      >
        {isTask ? (
          <div className="t3-prose__task-row">
            <span
              className={`t3-prose__task-box${item.checked ? ' t3-prose__task-box--checked' : ''}`}
              aria-hidden="true"
            >
              {item.checked ? <Check size={11} strokeWidth={2.6} /> : null}
            </span>
            <span
              className={`t3-prose__task-text${item.checked ? ' t3-prose__task-text--done' : ''}`}
            >
              {renderInlineLines(item.lines, ctx, `${itemKey}-ln`)}
            </span>
          </div>
        ) : (
          renderInlineLines(item.lines, ctx, `${itemKey}-ln`)
        )}
        {item.children.map((childList, cIdx) =>
          renderListBlock(childList, ctx, `${itemKey}-sub-${cIdx}`, true),
        )}
      </li>
    );
  });

  if (block.kind === 'ol') {
    return (
      <ol key={key} className={cls} start={block.start}>
        {children}
      </ol>
    );
  }
  return (
    <ul key={key} className={cls}>
      {children}
    </ul>
  );
}

function renderBlocks(
  blocks: readonly ChatMarkdownBlock[],
  ctx: BlockRenderContext,
  keyPrefix: string,
): ReactNode[] {
  return blocks.map((block, idx) => {
    const key = `${keyPrefix}-${idx}`;
    switch (block.kind) {
      case 'code':
        return (
          <CodeBlockView
            key={key}
            language={block.lang || 'text'}
            code={block.code}
          />
        );
      case 'heading':
        return (
          <div
            key={key}
            className={`t3-prose__heading t3-prose__heading--h${Math.min(4, block.level)}`}
            data-heading-level={block.level}
          >
            <InlineMarkdown
              text={block.text}
              refLinks={ctx.refLinks}
              onOpenLink={ctx.onOpenLink}
              onClickTag={ctx.onClickTag}
              canOpenFileLink={ctx.canOpenFileLink}
              onOpenFileLink={ctx.onOpenFileLink}
            />
          </div>
        );
      case 'hr':
        return <hr key={key} className="t3-prose__hr" />;
      case 'quote':
        return (
          <blockquote key={key} className="t3-prose__quote">
            {renderBlocks(block.blocks, ctx, `${key}-q`)}
          </blockquote>
        );
      case 'table':
        return (
          <div key={key} className="t3-prose__table-wrap">
            <table className="t3-prose__table">
              <thead>
                <tr>
                  {block.headers.map((cell, cIdx) => (
                    <th key={cIdx} style={{ textAlign: block.alignments[cIdx] ?? 'left' }}>
                      <InlineMarkdown
                        text={cell}
                        refLinks={ctx.refLinks}
                        onOpenLink={ctx.onOpenLink}
                        onClickTag={ctx.onClickTag}
                        canOpenFileLink={ctx.canOpenFileLink}
                        onOpenFileLink={ctx.onOpenFileLink}
                      />
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {block.rows.map((row, rIdx) => (
                  <tr key={rIdx}>
                    {row.map((cell, cIdx) => (
                      <td key={cIdx} style={{ textAlign: block.alignments[cIdx] ?? 'left' }}>
                        <InlineMarkdown
                          text={cell}
                          refLinks={ctx.refLinks}
                          onOpenLink={ctx.onOpenLink}
                          onClickTag={ctx.onClickTag}
                          canOpenFileLink={ctx.canOpenFileLink}
                          onOpenFileLink={ctx.onOpenFileLink}
                        />
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      case 'ul':
      case 'ol':
        return renderListBlock(block, ctx, key, false);
      case 'paragraph':
        return (
          <p key={key} className="t3-prose__p">
            {renderInlineLines(block.lines, ctx, `${key}-p`)}
          </p>
        );
    }
  });
}

/**
 * Shared pure-React Markdown renderer for AI assistant & ACP agent messages across `AgentsView`,
 * `RemoteThreadCanvas`, and `ChatSidePane`.
 */
export function ChatMarkdownBody({
  text,
  testId = 'acp-msg-markdown',
  className = 'acp-msg-body t3-prose',
  onOpenLink,
  onClickTag,
  canOpenFileLink,
  onOpenFileLink,
}: ChatMarkdownBodyProps) {
  const parsed = useMemo(() => parseChatMarkdown(text), [text]);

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

  if (parsed.blocks.length === 0) {
    return (
      <div className={className} data-testid={testId}>
        {text}
      </div>
    );
  }

  const ctx: BlockRenderContext = {
    refLinks: parsed.refLinks.size > 0 ? parsed.refLinks : undefined,
    onOpenLink: handleOpenLink,
    onClickTag: handleClickTag,
    canOpenFileLink,
    onOpenFileLink,
  };

  return (
    <div className={className} data-testid={testId}>
      {renderBlocks(parsed.blocks, ctx, 'blk')}
    </div>
  );
}
