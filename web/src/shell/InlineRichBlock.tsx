import {
  AlertTriangle,
  BarChart3,
  Calculator,
  Check,
  ChevronRight,
  Code2,
  Copy,
  Database,
  FileText,
  GitBranch,
  Info,
  Link2,
  Pencil,
  Puzzle,
  Sigma,
  Table2,
} from 'lucide-react';
import { useEffect, useState, type KeyboardEvent } from 'react';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  normalizeRpcError,
  offlineArchiveUrl,
  type EditorBlock,
  type PageRichBlocksResult,
  type RichBaseBlock,
  type RichCalcBlock,
  type RichChartBlock,
  type RichDataviewBlock,
  type RichDiagramBlock,
  type RichExtensionViewBlock,
  type RichTableBlock,
  type RichTransclusion,
  type RichXEmbedBlock,
  type RichYouTubeEmbedBlock,
  type RichMediaEmbedBlock,
  type RichSocialEmbedBlock,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  BaseBlockRenderer,
  type BaseCellChange,
  type BaseCellSaveOutcome,
} from '@/views/BasesView';
import { ExtensionKeyedSlot } from './ExtensionSlotHost';
import { InlineExtensionViewBlock } from './InlineExtensionViewBlock';
import { InlineMarkdown } from './InlineMarkdown';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { MathRenderer } from './MathRenderer';
import { isReservedBlockLang } from './slotResolver';
import { MediaEmbedCard } from './MediaEmbedCard';
import { parseMediaEmbedFallback } from './mediaEmbedFallback';
import { SocialEmbedCard } from './SocialEmbedCard';
import { parseSocialEmbedFallback } from './socialEmbedFallback';
import { WebLinkPreviewCard } from './WebLinkPreviewCard';
import { parseStandaloneWebBookmark, type StandaloneWebBookmark } from './webLinkPreview';
import { CodeBlockView, parseCalloutHeader } from './OfmBlocks';
import {
  CalcBlockCard,
  ChartBlockCard,
  DataviewBlockCard,
  DiagramBlockCard,
  TransclusionCard,
} from './RichPageBlocks';
import { XPostEmbedCard } from './XPostEmbedCard';
import { parseXEmbedFallback } from './xEmbedFallback';
import { YouTubeEmbedCard } from './YouTubeEmbedCard';
import { parseYouTubeEmbedFallback } from './youtubeEmbedFallback';

export type InlineRichKind =
  | 'code'
  | 'math'
  | 'callout'
  | 'calc'
  | 'table'
  | 'query'
  | 'diagram'
  | 'chart'
  | 'base'
  | 'extensionView'
  | 'transclusion'
  | 'xEmbed'
  | 'youtubeEmbed'
  | 'mediaEmbed'
  | 'socialEmbed'
  | 'linkPreview';

export interface DetectedInlineRichBlock {
  kind: InlineRichKind;
  lang?: string;
  body: string;
  calloutType?: string;
  calloutTitle?: string;
  calloutFold?: 'open' | 'closed' | null;
  transclusionTarget?: string;
  /** Optional richBlocks match key (e.g. `calc:0`, `table:0`, `diagram:0`) to avoid duplicating in RichPageBlocks. */
  richKey?: string;
  /** True when `richBlocks` has already been loaded from the backend (distinguishes loading from unmatched/empty). */
  richBlocksLoaded?: boolean;
  calcBlock?: RichCalcBlock;
  tableBlock?: RichTableBlock;
  dataviewBlock?: RichDataviewBlock;
  diagramBlock?: RichDiagramBlock;
  chartBlock?: RichChartBlock;
  baseBlock?: RichBaseBlock;
  extensionViewBlock?: RichExtensionViewBlock;
  transclusion?: { item: RichTransclusion; index: number };
  xEmbedBlock?: RichXEmbedBlock;
  youtubeEmbedBlock?: RichYouTubeEmbedBlock;
  mediaEmbedBlock?: RichMediaEmbedBlock;
  socialEmbedBlock?: RichSocialEmbedBlock;
  linkPreviewBookmark?: StandaloneWebBookmark;
}

const IMAGE_AUDIO_VIDEO_PDF_RE =
  /\.(?:png|jpe?g|gif|webp|svg|bmp|avif|ico|mp3|m4a|wav|ogg|opus|flac|webm|3gp|mp4|mov|mkv|ogv|m4v|pdf)(?:[#|]|$)/i;

function parseMarkdownTableFallback(text: string, index: number): RichTableBlock | null {
  const lines = text
    .trim()
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length < 2) return null;
  if (!lines[0]!.includes('|')) return null;
  if (!/^\|?[\s:|-]+\|[\s:|-]*$/.test(lines[1]!)) return null;
  // As the shell splits a row: `\|` is a pipe in the cell's text.
  const splitRow = (line: string) => {
    const cells: string[] = [];
    let isEscaped = false;
    for (const part of line.split('|')) {
      if (isEscaped) cells.push(`${cells.pop()!.slice(0, -1)}|${part}`);
      else cells.push(part);
      isEscaped = part.endsWith('\\');
    }
    if (cells[0] === '') cells.shift();
    if (cells.at(-1) === '') cells.pop();
    return cells.map((cell) => cell.trim());
  };
  const headers = splitRow(lines[0]!);
  const sepCells = splitRow(lines[1]!);
  const alignments = headers.map((_, ci) => {
    const s = (sepCells[ci] ?? '').trim();
    if (s.startsWith(':') && s.endsWith(':')) return 'center';
    if (s.endsWith(':')) return 'right';
    return 'left';
  });
  const rows = lines.slice(2).map((l) => {
    const cols = splitRow(l);
    return headers.map((_, ci) => cols[ci] ?? '');
  });
  const evaluatedCells = rows.map((row) =>
    row.map((val) => ({
      value: val,
      isFormula: val.trim().startsWith('='),
    })),
  );
  return {
    index,
    startLine: 0,
    headers,
    alignments,
    rows,
    evaluatedCells,
    hasFormulas: rows.some((r) => r.some((c) => c.trim().startsWith('='))),
  };
}

function normalizeRichSource(source: string): string {
  return source.replace(/\r\n?/g, '\n').trim();
}

function normalizeRichSourceLines(source: string): string {
  return normalizeRichSource(source)
    .split('\n')
    .map((line) => line.trim())
    .join('\n');
}

function matchRichBySourceStrict<T extends { source: string }>(
  list: T[] | undefined,
  body: string,
  preferredIndex?: number,
): T | undefined {
  if (!list || list.length === 0) return undefined;
  const normBody = normalizeRichSource(body);
  const strippedBody = normalizeRichSourceLines(body);
  if (preferredIndex !== undefined && preferredIndex >= 0 && preferredIndex < list.length) {
    const atIndex = list[preferredIndex]!;
    if (
      normalizeRichSource(atIndex.source) === normBody ||
      normalizeRichSourceLines(atIndex.source) === strippedBody
    ) {
      return atIndex;
    }
  }
  const exact = list.find((item) => normalizeRichSource(item.source) === normBody);
  if (exact) return exact;
  return list.find((item) => normalizeRichSourceLines(item.source) === strippedBody);
}

function matchRichBySource<T extends { source: string }>(
  list: T[] | undefined,
  body: string,
  fallbackIndex?: number,
): T | undefined {
  if (!list || list.length === 0) return undefined;
  const strict = matchRichBySourceStrict(list, body, fallbackIndex);
  if (strict) return strict;
  return fallbackIndex !== undefined ? list[fallbackIndex] : undefined;
}

/**
 * Detects whether a single outline `EditorBlock` represents a rich block that should render
 * in-place via `InlineRichBlock` when not focused.
 */
export function detectInlineRichBlock(
  blockText: string,
  richBlocks?: PageRichBlocksResult | null,
  occurrenceIndex = 0,
): DetectedInlineRichBlock | null {
  const trimmed = blockText.replace(/\r\n?/g, '\n').trim();
  if (!trimmed) return null;
  const richBlocksLoaded = richBlocks != null;

  // 1. Fenced code / calc / dataview / query / mermaid / chart / base / view / database
  const fenceMatch = /^(`{3,}|~{3,})([^\n]*)\n(?:([\s\S]*?)\n)?[ \t]*\1[ \t]*$/.exec(trimmed);
  if (fenceMatch) {
    const rawInfo = (fenceMatch[2] ?? '').trim();
    const lang = rawInfo.split(/\s+/)[0]?.toLowerCase() ?? '';
    const body = fenceMatch[3] ?? '';

    if (lang === 'calc') {
      const calcBlock = matchRichBySource(richBlocks?.calcBlocks, body, occurrenceIndex);
      return {
        kind: 'calc',
        lang: 'calc',
        body,
        calcBlock,
        richBlocksLoaded,
        richKey: calcBlock ? `calc:${calcBlock.index}` : undefined,
      };
    }
    if (lang === 'dataview' || lang === 'query') {
      const dataviewBlock = matchRichBySource(richBlocks?.dataviews, body, occurrenceIndex);
      return {
        kind: 'query',
        lang,
        body,
        dataviewBlock,
        richBlocksLoaded,
        richKey: dataviewBlock ? `dataview:${dataviewBlock.index}` : undefined,
      };
    }
    if (lang === 'mermaid') {
      const diagramBlock = matchRichBySource(richBlocks?.diagrams, body, occurrenceIndex);
      return {
        kind: 'diagram',
        lang: 'mermaid',
        body,
        diagramBlock,
        richBlocksLoaded,
        richKey: diagramBlock ? `diagram:${diagramBlock.index}` : undefined,
      };
    }
    if (lang === 'chart') {
      const chartBlock = matchRichBySource(richBlocks?.charts, body, occurrenceIndex);
      return {
        kind: 'chart',
        lang: 'chart',
        body,
        chartBlock,
        richBlocksLoaded,
        richKey: chartBlock ? `chart:${chartBlock.index}` : undefined,
      };
    }
    if (lang === 'view') {
      const extensionViewBlock = matchRichBySource(
        richBlocks?.extensionViews,
        body,
        occurrenceIndex,
      );
      return {
        kind: 'extensionView',
        lang: 'view',
        body,
        extensionViewBlock,
        richBlocksLoaded,
        richKey: extensionViewBlock ? `extensionView:${extensionViewBlock.index}` : undefined,
      };
    }
    if (lang === 'base' || lang === 'database') {
      const baseBlock = (richBlocks?.bases ?? [])[occurrenceIndex] ?? richBlocks?.bases?.[0];
      return {
        kind: 'base',
        lang,
        body,
        baseBlock,
        richBlocksLoaded,
        richKey: baseBlock ? `base:${baseBlock.index}` : undefined,
      };
    }
    if (lang === 'math' || lang === 'latex' || lang === 'tex') {
      return { kind: 'math', lang, body };
    }
    return { kind: 'code', lang: lang || 'text', body };
  }

  // 2. Display math block (`$$ ... $$`)
  if (trimmed.startsWith('$$') && trimmed.endsWith('$$') && trimmed.length > 4) {
    return { kind: 'math', body: trimmed.slice(2, -2).trim() };
  }

  // 3. Callout block (`> [!type] title ...`)
  const firstLine = trimmed.split('\n')[0] ?? '';
  const calloutHeader = firstLine.startsWith('>')
    ? parseCalloutHeader(firstLine.replace(/^>\s*/, ''))
    : null;
  if (calloutHeader) {
    const restLines = trimmed
      .split('\n')
      .slice(1)
      .map((l) => l.replace(/^>\s?/, ''))
      .join('\n')
      .trim();
    return {
      kind: 'callout',
      calloutType: calloutHeader.rawType,
      calloutTitle: calloutHeader.title,
      calloutFold:
        calloutHeader.fold === '-' ? 'closed' : calloutHeader.fold === '+' ? 'open' : null,
      body: restLines,
    };
  }

  // 4. Multi-line GFM pipe table
  if (trimmed.includes('\n') && trimmed.startsWith('|')) {
    const fallback = parseMarkdownTableFallback(trimmed, occurrenceIndex);
    if (fallback) {
      const alike = (richBlocks?.tables ?? []).filter(
        (tbl) =>
          tbl.headers.length === fallback.headers.length &&
          tbl.headers.every((h, idx) => h.trim() === fallback.headers[idx]?.trim()),
      );
      // Of tables with the same header, this block's: the one at its place, else the one with
      // its rows (a table outside the outline's blocks moves the places).
      const cells = JSON.stringify(fallback.rows);
      const withRows = alike.filter((tbl) => JSON.stringify(tbl.rows) === cells);
      const matched =
        withRows.find((tbl) => tbl.index === occurrenceIndex) ??
        withRows[0] ??
        alike.find((tbl) => tbl.index === occurrenceIndex) ??
        alike[0] ??
        fallback;
      return {
        kind: 'table',
        body: trimmed,
        tableBlock: matched,
        richKey: richBlocks?.tables.some((t) => t.index === matched.index)
          ? `table:${matched.index}`
          : undefined,
      };
    }
  }

  // 4b. Embedded X post (official `<blockquote class="twitter-tweet">` + optional `widgets.js`
  //     or standalone Obsidian `![](https://x.com/.../status/...)` / `![[https://x.com/...]]`).
  //     Check backend-parsed `richBlocks.xEmbeds` FIRST (strictly by source) so Rust-parsed embeds
  //     are never suppressed by TS fallback divergences; use `parseXEmbedFallback` only when the
  //     backend did not match (e.g. while `richBlocks` is still loading or before save).
  const matchedBackendXEmbed = matchRichBySourceStrict(
    richBlocks?.xEmbeds,
    trimmed,
    occurrenceIndex,
  );
  if (matchedBackendXEmbed) {
    return {
      kind: 'xEmbed',
      body: trimmed,
      xEmbedBlock: matchedBackendXEmbed,
      richBlocksLoaded,
      richKey: `xEmbed:${matchedBackendXEmbed.index}`,
    };
  }
  const xFallback = parseXEmbedFallback(trimmed, occurrenceIndex);
  if (xFallback) {
    const candidateAtIndex = richBlocks?.xEmbeds?.[occurrenceIndex];
    const matchedByIdentity =
      candidateAtIndex &&
      candidateAtIndex.statusId === xFallback.statusId &&
      candidateAtIndex.sourceKind === xFallback.sourceKind
        ? candidateAtIndex
        : undefined;
    const xEmbedBlock = matchedByIdentity ?? xFallback;
    return {
      kind: 'xEmbed',
      body: trimmed,
      xEmbedBlock,
      richBlocksLoaded,
      richKey: matchedByIdentity ? `xEmbed:${matchedByIdentity.index}` : undefined,
    };
  }

  // 4c. Embedded YouTube video (`![](https://youtube.com/...)`, `![[https://youtu.be/...]]`,
  //     `{{video https://...}}`, or `<iframe src="https://www.youtube.com/embed/..."></iframe>`).
  //     Check backend-parsed `richBlocks.youtubeEmbeds` first by source, falling back to the TS
  //     parser while `richBlocks` is loading or before save.
  const matchedBackendYouTube = matchRichBySourceStrict(
    richBlocks?.youtubeEmbeds,
    trimmed,
    occurrenceIndex,
  );
  if (matchedBackendYouTube) {
    return {
      kind: 'youtubeEmbed',
      body: trimmed,
      youtubeEmbedBlock: matchedBackendYouTube,
      richBlocksLoaded,
      richKey: `youtubeEmbed:${matchedBackendYouTube.index}`,
    };
  }
  const ytFallback = parseYouTubeEmbedFallback(trimmed, occurrenceIndex);
  if (ytFallback) {
    const candidateAtIndex = richBlocks?.youtubeEmbeds?.[occurrenceIndex];
    const matchedByIdentity =
      candidateAtIndex &&
      candidateAtIndex.videoId === ytFallback.videoId &&
      candidateAtIndex.sourceKind === ytFallback.sourceKind
        ? candidateAtIndex
        : undefined;
    const youtubeEmbedBlock = matchedByIdentity ?? ytFallback;
    return {
      kind: 'youtubeEmbed',
      body: trimmed,
      youtubeEmbedBlock,
      richBlocksLoaded,
      richKey: matchedByIdentity ? `youtubeEmbed:${matchedByIdentity.index}` : undefined,
    };
  }

  // 4d. Embedded Vimeo, Spotify, SoundCloud, or Loom media (`![](url)`, `![[url|Caption]]`,
  //     `{{video url}}` for Vimeo/Loom, or official `<iframe src="..."></iframe>`).
  const matchedBackendMedia = matchRichBySourceStrict(
    richBlocks?.mediaEmbeds,
    trimmed,
    occurrenceIndex,
  );
  if (matchedBackendMedia) {
    return {
      kind: 'mediaEmbed',
      body: trimmed,
      mediaEmbedBlock: matchedBackendMedia,
      richBlocksLoaded,
      richKey: `mediaEmbed:${matchedBackendMedia.index}`,
    };
  }
  const mediaFallback = parseMediaEmbedFallback(trimmed, occurrenceIndex);
  if (mediaFallback) {
    const candidateAtIndex = richBlocks?.mediaEmbeds?.[occurrenceIndex];
    const matchedByIdentity =
      candidateAtIndex &&
      candidateAtIndex.provider === mediaFallback.provider &&
      candidateAtIndex.itemId === mediaFallback.itemId &&
      candidateAtIndex.sourceKind === mediaFallback.sourceKind
        ? candidateAtIndex
        : undefined;
    const mediaEmbedBlock = matchedByIdentity ?? mediaFallback;
    return {
      kind: 'mediaEmbed',
      body: trimmed,
      mediaEmbedBlock,
      richBlocksLoaded,
      richKey: matchedByIdentity ? `mediaEmbed:${matchedByIdentity.index}` : undefined,
    };
  }

  // 4e. Embedded Bluesky, Reddit, CodePen, or Figma content (`![](url)`, `![[url|Caption]]`,
  //     official `<blockquote>` + optional companion `<script>`, or official `<iframe>`).
  const matchedBackendSocial = matchRichBySourceStrict(
    richBlocks?.socialEmbeds,
    trimmed,
    occurrenceIndex,
  );
  if (matchedBackendSocial) {
    return {
      kind: 'socialEmbed',
      body: trimmed,
      socialEmbedBlock: matchedBackendSocial,
      richBlocksLoaded,
      richKey: `socialEmbed:${matchedBackendSocial.index}`,
    };
  }
  const socialFallback = parseSocialEmbedFallback(trimmed, occurrenceIndex);
  if (socialFallback) {
    const candidateAtIndex = richBlocks?.socialEmbeds?.[occurrenceIndex];
    const matchedByIdentity =
      candidateAtIndex &&
      candidateAtIndex.provider === socialFallback.provider &&
      candidateAtIndex.itemId === socialFallback.itemId &&
      candidateAtIndex.sourceKind === socialFallback.sourceKind
        ? candidateAtIndex
        : undefined;
    const socialEmbedBlock = matchedByIdentity ?? socialFallback;
    return {
      kind: 'socialEmbed',
      body: trimmed,
      socialEmbedBlock,
      richBlocksLoaded,
      richKey: matchedByIdentity ? `socialEmbed:${matchedByIdentity.index}` : undefined,
    };
  }

  // 5. Standalone note/block transclusion (`![[Note]]`, `!((block-id))`, or `{{embed [[Note]]}}`)
  const transMatch =
    /^!\[\[([^\]\n]+)\]\]$/.exec(trimmed) ??
    /^!\(\(([^)\n]+)\)\)$/.exec(trimmed) ??
    /^\{\{\s*embed\s+(?:\[\[([^\]\n]+)\]\]|\(\(([^)\n]+)\)\))\s*\}\}$/i.exec(trimmed);
  if (transMatch) {
    const rawTarget = (transMatch[1] ?? transMatch[2] ?? '').trim();
    if (rawTarget && !IMAGE_AUDIO_VIDEO_PDF_RE.test(rawTarget)) {
      const idx =
        richBlocks?.transclusions.findIndex(
          (tr) =>
            tr.token.includes(rawTarget) ||
            tr.targetTitle.toLowerCase() === rawTarget.split('|')[0]!.split('#')[0]!.trim().toLowerCase(),
        ) ?? -1;
      const item = idx >= 0 ? richBlocks?.transclusions[idx] : undefined;
      return {
        kind: 'transclusion',
        body: trimmed,
        transclusionTarget: rawTarget,
        transclusion: item ? { item, index: idx } : undefined,
        richKey: idx >= 0 ? `transclusion:${idx}` : undefined,
      };
    }
  }

  // 6. Standalone external web bookmark URL (`https://example.com`, `<https://...>`, or
  //    `[Title](https://...)`) outside dedicated embed providers and direct media URLs.
  const webBookmark = parseStandaloneWebBookmark(trimmed);
  if (webBookmark) {
    return {
      kind: 'linkPreview',
      body: trimmed,
      linkPreviewBookmark: webBookmark,
      richBlocksLoaded,
    };
  }

  return null;
}

/**
 * Computes the set of `richKey`s already rendered inline inside Outline blocks so `RichPageBlocks`
 * beneath the outliner does not duplicate them.
 */
export function collectInlineRichKeys(
  blocks: EditorBlock[],
  richBlocks?: PageRichBlocksResult | null,
): Set<string> {
  const keys = new Set<string>();
  if (!richBlocks) return keys;
  const counts: Record<string, number> = {};
  for (const blk of blocks) {
    const probe =
      detectInlineRichBlock(blk.text, null) ?? detectInlineRichBlock(blk.text, richBlocks);
    if (!probe) continue;
    const occurrence = counts[probe.kind] ?? 0;
    counts[probe.kind] = occurrence + 1;
    const detected = detectInlineRichBlock(blk.text, richBlocks, occurrence);
    if (detected?.richKey) {
      keys.add(detected.richKey);
    }
  }
  return keys;
}

function calloutTone(type?: string): 'info' | 'warning' | 'danger' | 'success' | 'neutral' {
  const k = (type ?? '').toLowerCase();
  if (['warning', 'caution', 'attention'].includes(k)) return 'warning';
  if (['danger', 'error', 'bug', 'fail', 'failure'].includes(k)) return 'danger';
  if (['success', 'check', 'done', 'tip', 'hint'].includes(k)) return 'success';
  if (['note', 'info', 'abstract', 'summary', 'todo', 'question', 'example'].includes(k)) {
    return 'info';
  }
  return 'neutral';
}

function calloutTypeLabel(rawType: string | undefined, language: 'pl' | 'en' | 'de', fallback: string): string {
  const k = (rawType ?? '').trim().toLowerCase();
  if (!k) return fallback;
  const plLabels: Record<string, string> = {
    note: 'Notatka',
    abstract: 'Podsumowanie',
    summary: 'Podsumowanie',
    tldr: 'W skrócie',
    info: 'Informacja',
    todo: 'Do zrobienia',
    tip: 'Wskazówka',
    hint: 'Wskazówka',
    important: 'Ważne',
    success: 'Sukces',
    check: 'Gotowe',
    done: 'Gotowe',
    question: 'Pytanie',
    help: 'Pomoc',
    faq: 'FAQ',
    warning: 'Ostrzeżenie',
    caution: 'Uwaga',
    attention: 'Uwaga',
    failure: 'Niepowodzenie',
    fail: 'Niepowodzenie',
    missing: 'Brak',
    danger: 'Niebezpieczeństwo',
    error: 'Błąd',
    bug: 'Błąd',
    example: 'Przykład',
    quote: 'Cytat',
    cite: 'Cytat',
  };
  const deLabels: Record<string, string> = {
    note: 'Notiz',
    abstract: 'Zusammenfassung',
    summary: 'Zusammenfassung',
    tldr: 'Kurzfassung',
    info: 'Info',
    todo: 'Aufgabe',
    tip: 'Tipp',
    hint: 'Hinweis',
    important: 'Wichtig',
    success: 'Erfolg',
    check: 'Erledigt',
    done: 'Erledigt',
    question: 'Frage',
    help: 'Hilfe',
    faq: 'FAQ',
    warning: 'Warnung',
    caution: 'Vorsicht',
    attention: 'Achtung',
    failure: 'Fehlgeschlagen',
    fail: 'Fehlgeschlagen',
    missing: 'Fehlt',
    danger: 'Gefahr',
    error: 'Fehler',
    bug: 'Fehler',
    example: 'Beispiel',
    quote: 'Zitat',
    cite: 'Zitat',
  };
  if (language === 'pl' && plLabels[k]) return plLabels[k]!;
  if (language === 'de' && deLabels[k]) return deLabels[k]!;
  return k.charAt(0).toUpperCase() + k.slice(1);
}

export interface InlineRichBlockProps {
  block: EditorBlock;
  detected: DetectedInlineRichBlock;
  pageId?: string;
  depth?: number;
  onEditSource: () => void;
  onCommitSource?: (nextText: string) => void | Promise<void>;
  /** Replaces the entire block with (potentially multi-block) Markdown in one undoable step. */
  onReplaceBlockMarkdown?: (nextMarkdown: string) => void | boolean | Promise<void | boolean>;
  onOpenPage?: (pageId: string) => void;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onNavigateVertical?: (direction: 'up' | 'down') => void;
  onRichBlocksReload?: () => void | Promise<void>;
}

export function InlineRichBlock({
  block,
  detected,
  pageId,
  depth = 0,
  onEditSource,
  onCommitSource,
  onReplaceBlockMarkdown,
  onOpenPage,
  onOpenLink,
  onClickTag,
  onNavigateVertical,
  onRichBlocksReload,
}: InlineRichBlockProps) {
  const { t, tp, language } = useI18n();
  const client = useAppStore((s) => s.client);
  const loadPageRichBlocks = useAppStore((s) => s.loadPageRichBlocks);
  const pushToast = useAppStore((s) => s.pushToast);
  const [collapsed, setCollapsed] = useState(detected.calloutFold === 'closed');
  const [copied, setCopied] = useState(false);
  const [savingOffline, setSavingOffline] = useState(false);
  const [queryOpen, setQueryOpen] = useState(false);
  const [queryDraft, setQueryDraft] = useState(detected.body);

  const handleSaveOffline = async (url: string | undefined) => {
    if (!url || savingOffline || (!onReplaceBlockMarkdown && !onCommitSource)) return;
    setSavingOffline(true);
    try {
      const res = await offlineArchiveUrl(url, { isAuto: false, pagePath: pageId });
      if (!res.ok || !res.markdown) {
        const msg =
          res.unsupported || res.errorCode === 'browser_unsupported'
            ? t('offlineArchiveBrowserUnsupported')
            : res.errorCode === 'locked' || res.errorCode === 'note_locked'
              ? t('offlineArchiveBlocked')
              : res.error || t('offlineArchiveError');
        pushToast({
          id: `offline-archive-err-${Date.now()}`,
          message: msg,
          tone: res.unsupported ? 'warning' : 'danger',
        });
        return;
      }
      if (onReplaceBlockMarkdown) {
        const replaced = await onReplaceBlockMarkdown(res.markdown);
        if (replaced === false) return;
      } else if (onCommitSource) {
        await onCommitSource(res.markdown);
      }
      await onRichBlocksReload?.();
      const message = res.archivePageTitle
        ? t('offlineArchiveSavedPage', { title: res.archivePageTitle })
        : res.savedImages > 0
          ? tp('offlineArchiveSavedWithImages', res.savedImages)
          : t('offlineArchiveSaved');
      pushToast({
        id: `offline-archive-ok-${Date.now()}`,
        message,
        tone: 'success',
      });
    } finally {
      setSavingOffline(false);
    }
  };

  useEffect(() => {
    if (!queryOpen) {
      setQueryDraft(detected.body);
    }
  }, [detected.body, queryOpen]);

  const kindLabel = (): string => {
    switch (detected.kind) {
      case 'code':
        return t('richInlineKindCode');
      case 'math':
        return t('richInlineKindMath');
      case 'callout':
        return calloutTypeLabel(detected.calloutType, language, t('richInlineKindCallout'));
      case 'calc':
        return t('richInlineKindCalc');
      case 'table':
        return t('richInlineKindTable');
      case 'query':
        return t('richInlineKindQuery');
      case 'diagram':
        return t('richInlineKindDiagram');
      case 'chart':
        return t('richInlineKindChart');
      case 'base':
        return t('richInlineKindBase');
      case 'extensionView':
        return t('richInlineKindView');
      case 'transclusion':
        return t('richInlineKindTransclusion');
      case 'xEmbed':
        return t('richInlineKindXEmbed');
      case 'youtubeEmbed':
        return t('richInlineKindYouTubeEmbed');
      case 'mediaEmbed':
        return t('richInlineKindMediaEmbed');
      case 'socialEmbed':
        return t('richInlineKindSocialEmbed');
      case 'linkPreview':
        return t('linkPreviewKind');
    }
  };

  const renderKindIcon = () => {
    switch (detected.kind) {
      case 'code':
        return <Code2 size={13} aria-hidden="true" />;
      case 'math':
        return <Sigma size={13} aria-hidden="true" />;
      case 'callout':
        return <Info size={13} aria-hidden="true" />;
      case 'calc':
        return <Calculator size={13} aria-hidden="true" />;
      case 'table':
        return <Table2 size={13} aria-hidden="true" />;
      case 'query':
      case 'base':
        return <Database size={13} aria-hidden="true" />;
      case 'extensionView':
        return <Puzzle size={13} aria-hidden="true" />;
      case 'diagram':
        return <GitBranch size={13} aria-hidden="true" />;
      case 'chart':
        return <BarChart3 size={13} aria-hidden="true" />;
      case 'transclusion':
        return detected.transclusion?.item.kind === 'block' ? (
          <Link2 size={13} aria-hidden="true" />
        ) : (
          <FileText size={13} aria-hidden="true" />
        );
      case 'xEmbed':
      case 'youtubeEmbed':
      case 'mediaEmbed':
      case 'socialEmbed':
      case 'linkPreview':
        return <Link2 size={13} aria-hidden="true" />;
    }
  };

  const canCopy =
    detected.kind === 'code' || detected.kind === 'math' || detected.kind === 'calc';
  const hasError = Boolean(
    detected.diagramBlock?.error ||
      detected.chartBlock?.error ||
      detected.dataviewBlock?.kind === 'error',
  );

  const handleCopy = async () => {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(detected.body);
      }
    } catch {
      // Ignore clipboard unavailability.
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  useEffect(() => {
    if (detected.kind !== 'base' || !client) return;
    let timer: number | null = null;
    const unsubscribe = client.on('vault.changed', (event) => {
      if (
        event.reason !== 'pages' &&
        event.reason !== 'created' &&
        event.reason !== 'deleted' &&
        event.reason !== 'opened' &&
        event.reason !== 'tasks' &&
        event.reason !== 'journal'
      ) {
        return;
      }
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        const reload = async () => {
          if (onRichBlocksReload) {
            await onRichBlocksReload();
          } else {
            const targetPageId = pageId ?? useAppStore.getState().activePageId;
            if (targetPageId) {
              await loadPageRichBlocks(targetPageId);
            }
          }
        };
        void reload().catch((err: unknown) => {
          void diagLogEvent('bases', 'warning', normalizeRpcError(err).message);
        });
      }, 60);
    });
    return () => {
      if (timer !== null) window.clearTimeout(timer);
      unsubscribe();
    };
  }, [detected.kind, client, onRichBlocksReload, pageId, loadPageRichBlocks]);

  const handleBaseCellSave = async (
    rowPageId: string,
    property: string,
    value: string,
    valueType?: string,
    expectedValue?: string,
  ) => {
    if (!client) return;
    await client.call('bases.save', {
      rowPageId,
      property,
      value,
      ...(valueType ? { valueType } : {}),
      ...(expectedValue !== undefined ? { expectedValue } : {}),
    });
    if (onRichBlocksReload) {
      await onRichBlocksReload();
    } else {
      const targetPageId = pageId ?? useAppStore.getState().activePageId;
      if (targetPageId) {
        await loadPageRichBlocks(targetPageId);
      }
    }
  };

  const handleBaseCellsSave = async (changes: BaseCellChange[]): Promise<BaseCellSaveOutcome[]> => {
    if (!client || changes.length === 0) return changes.map(() => ({ ok: false }));
    let outcomes: BaseCellSaveOutcome[];
    try {
      const saved = await client.call('bases.saveCells', {
        cells: changes.map((change) => ({
          rowPageId: change.rowPageId,
          property: change.property,
          value: change.value,
          ...(change.valueType ? { valueType: change.valueType } : {}),
          ...(change.expectedValue !== undefined ? { expectedValue: change.expectedValue } : {}),
        })),
      });
      outcomes = changes.map((_, idx) => {
        const res = saved.results[idx];
        return res ? { ok: res.ok, code: res.code, error: res.error } : { ok: false };
      });
    } catch (err) {
      const rpcErr = normalizeRpcError(err);
      return changes.map(() => ({ ok: false, code: rpcErr.code, error: rpcErr.message }));
    }
    if (outcomes.some((o) => o.ok)) {
      try {
        if (onRichBlocksReload) {
          await onRichBlocksReload();
        } else {
          const targetPageId = pageId ?? useAppStore.getState().activePageId;
          if (targetPageId) {
            await loadPageRichBlocks(targetPageId);
          }
        }
      } catch (err) {
        void diagLogEvent('bases', 'warning', normalizeRpcError(err).message);
      }
    }
    return outcomes;
  };

  const handleCardKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget) {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        e.currentTarget.focus();
      }
      return;
    }
    if (e.key === 'Enter' || e.key === 'F2') {
      e.preventDefault();
      e.stopPropagation();
      onEditSource();
    } else if (e.key === ' ' && detected.kind === 'callout') {
      e.preventDefault();
      e.stopPropagation();
      setCollapsed((c) => !c);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      onNavigateVertical?.('up');
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      onNavigateVertical?.('down');
    }
  };

  const bodyId = `irb-body-${block.id}`;
  const calloutDefaultTitle = detected.calloutType
    ? detected.calloutType.charAt(0).toUpperCase() + detected.calloutType.slice(1).toLowerCase()
    : '';
  const hasCustomCalloutTitle =
    Boolean(detected.calloutTitle) &&
    detected.calloutTitle!.trim().toLowerCase() !== calloutDefaultTitle.toLowerCase();
  const titleText =
    detected.kind === 'code'
      ? detected.lang
      : detected.kind === 'callout'
        ? hasCustomCalloutTitle
          ? detected.calloutTitle
          : undefined
        : detected.kind === 'chart'
          ? detected.chartBlock?.title
          : detected.kind === 'base'
            ? detected.baseBlock?.title || detected.lang
            : detected.kind === 'transclusion'
              ? detected.transclusion?.item.targetTitle || detected.transclusionTarget
              : undefined;

  const isTransclusion = detected.kind === 'transclusion';
  const transclusionPageId = detected.transclusion?.item.found
    ? detected.transclusion.item.targetPageId
    : undefined;

  const cardClasses = [
    'irb',
    `irb--${detected.kind}`,
    hasError ? 'irb--error' : '',
  ]
    .filter(Boolean)
    .join(' ');

  if (detected.kind === 'xEmbed' && detected.xEmbedBlock) {
    return (
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
      <div
        className={cardClasses}
        role="group"
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
        tabIndex={0}
        aria-label={t('richInlineAria', { kind: kindLabel() })}
        data-kind="xEmbed"
        data-testid={`inline-rich-block-${block.id}`}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => {
          if ((e.target as HTMLElement).closest('button, input, textarea, a, iframe')) return;
          e.stopPropagation();
          onEditSource();
        }}
        onKeyDown={handleCardKeyDown}
      >
        <XPostEmbedCard
          embed={detected.xEmbedBlock}
          onEditSource={onEditSource}
          onSaveOffline={
            onReplaceBlockMarkdown || onCommitSource
              ? () => handleSaveOffline(detected.xEmbedBlock?.url)
              : undefined
          }
          savingOffline={savingOffline}
        />
      </div>
    );
  }

  if (detected.kind === 'youtubeEmbed' && detected.youtubeEmbedBlock) {
    return (
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
      <div
        className={cardClasses}
        role="group"
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
        tabIndex={0}
        aria-label={t('richInlineAria', { kind: kindLabel() })}
        data-kind="youtubeEmbed"
        data-testid={`inline-rich-block-${block.id}`}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => {
          if ((e.target as HTMLElement).closest('button, input, textarea, a, iframe')) return;
          e.stopPropagation();
          onEditSource();
        }}
        onKeyDown={handleCardKeyDown}
      >
        <YouTubeEmbedCard
          embed={detected.youtubeEmbedBlock}
          onEditSource={onEditSource}
          onSaveOffline={
            onReplaceBlockMarkdown || onCommitSource
              ? () => handleSaveOffline(detected.youtubeEmbedBlock?.url)
              : undefined
          }
          savingOffline={savingOffline}
        />
      </div>
    );
  }

  if (detected.kind === 'mediaEmbed' && detected.mediaEmbedBlock) {
    return (
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- composite widget handles its own keyboard interactions
      <div
        className={cardClasses}
        role="group"
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- composite widget: one tab stop with its own key handling (WAI-ARIA APG)
        tabIndex={0}
        aria-label={t('richInlineAria', { kind: kindLabel() })}
        data-kind="mediaEmbed"
        data-testid={`inline-rich-block-${block.id}`}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => {
          if ((e.target as HTMLElement).closest('button, input, textarea, a, iframe')) return;
          e.stopPropagation();
          onEditSource();
        }}
        onKeyDown={handleCardKeyDown}
      >
        <MediaEmbedCard
          embed={detected.mediaEmbedBlock}
          onEditSource={onEditSource}
          onSaveOffline={
            onReplaceBlockMarkdown || onCommitSource
              ? () => handleSaveOffline(detected.mediaEmbedBlock?.url)
              : undefined
          }
          savingOffline={savingOffline}
        />
      </div>
    );
  }

  if (detected.kind === 'socialEmbed' && detected.socialEmbedBlock) {
    return (
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- composite widget handles its own keyboard interactions
      <div
        className={cardClasses}
        role="group"
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- composite widget: one tab stop with its own key handling (WAI-ARIA APG)
        tabIndex={0}
        aria-label={t('richInlineAria', { kind: kindLabel() })}
        data-kind="socialEmbed"
        data-testid={`inline-rich-block-${block.id}`}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => {
          if ((e.target as HTMLElement).closest('button, input, textarea, a, iframe')) return;
          e.stopPropagation();
          onEditSource();
        }}
        onKeyDown={handleCardKeyDown}
      >
        <SocialEmbedCard
          embed={detected.socialEmbedBlock}
          onEditSource={onEditSource}
          onSaveOffline={
            onReplaceBlockMarkdown || onCommitSource
              ? () => handleSaveOffline(detected.socialEmbedBlock?.url)
              : undefined
          }
          savingOffline={savingOffline}
        />
      </div>
    );
  }

  if (detected.kind === 'linkPreview' && detected.linkPreviewBookmark) {
    return (
      <section
        className={cardClasses}
        aria-label={t('richInlineAria', { kind: kindLabel() })}
        data-kind="linkPreview"
        data-testid={`inline-rich-block-${block.id}`}
      >
        <WebLinkPreviewCard
          bookmark={detected.linkPreviewBookmark}
          onEditSource={onEditSource}
          onSaveOffline={
            onReplaceBlockMarkdown || onCommitSource
              ? () => handleSaveOffline(detected.linkPreviewBookmark?.url)
              : undefined
          }
          savingOffline={savingOffline}
        />
      </section>
    );
  }

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <div
      className={cardClasses}
      role="group"
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
      tabIndex={0}
      aria-label={t('richInlineAria', { kind: kindLabel() })}
      data-kind={detected.kind}
      data-collapsed={collapsed ? 'true' : 'false'}
      data-tone={detected.kind === 'callout' ? calloutTone(detected.calloutType) : undefined}
      data-testid={`inline-rich-block-${block.id}`}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => {
        if ((e.target as HTMLElement).closest('button, input, textarea, a, td, th')) return;
        e.stopPropagation();
        onEditSource();
      }}
      onKeyDown={handleCardKeyDown}
    >
      <div className="irb__head">
        {detected.kind === 'callout' ? (
          <button
            type="button"
            className="rbv-icon-btn irb__fold"
            data-testid={`inline-rich-fold-${block.id}`}
            aria-expanded={!collapsed}
            aria-controls={bodyId}
            aria-label={collapsed ? t('richInlineExpand') : t('richInlineCollapse')}
            onClick={() => setCollapsed((c) => !c)}
          >
            <ChevronRight size={13} aria-hidden="true" />
          </button>
        ) : null}

        {isTransclusion ? (
          <span className="irb__transclusion-head">
            <span className="irb__kind-icon">{renderKindIcon()}</span>
            {titleText ? (
              transclusionPageId && onOpenPage ? (
                <button
                  type="button"
                  className="inline-link irb__title"
                  onClick={() => onOpenPage(transclusionPageId)}
                >
                  {titleText}
                </button>
              ) : (
                <span className="irb__title">{titleText}</span>
              )
            ) : (
              <span className="irb__kind">{kindLabel()}</span>
            )}
          </span>
        ) : (
          <>
            <span className="irb__kind">
              {renderKindIcon()}
              <span>{detected.kind === 'chart' && titleText ? titleText : kindLabel()}</span>
            </span>

            {titleText && detected.kind !== 'chart' ? (
              <span className="irb__title">{titleText}</span>
            ) : null}
          </>
        )}

        <div className="irb__actions">
          {isTransclusion && transclusionPageId && onOpenPage ? (
            <button
              type="button"
              className="rbv-icon-btn irb__open-btn"
              data-testid={`inline-rich-open-${block.id}`}
              aria-label={`${t('canvasOpenLinkedPage')}: ${titleText ?? ''}`}
              title={t('canvasOpenLinkedPage')}
              onClick={() => onOpenPage(transclusionPageId)}
            >
              ↗
            </button>
          ) : null}
          {canCopy ? (
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid={`inline-rich-copy-${block.id}`}
              aria-label={copied ? t('richInlineCopied') : t('richInlineCopy')}
              title={copied ? t('richInlineCopied') : t('richInlineCopy')}
              onClick={() => void handleCopy()}
            >
              {copied ? <Check size={13} aria-hidden="true" /> : <Copy size={13} aria-hidden="true" />}
            </button>
          ) : null}
          <button
            type="button"
            className="rbv-quiet-pill irb__edit"
            data-testid={`inline-rich-edit-${block.id}`}
            aria-label={t('richInlineEditSource')}
            title={t('richInlineEditSource')}
            onClick={() => onEditSource()}
          >
            <Pencil size={12} aria-hidden="true" />
            <span className="irb__edit-label">{t('richInlineEditSource')}</span>
          </button>
        </div>
      </div>

      <div id={bodyId} className="irb__body">
        {detected.kind === 'code' ? (
          isReservedBlockLang(detected.lang || 'text') ? (
            <CodeBlockView language={detected.lang || 'text'} code={detected.body} />
          ) : (
            <ExtensionKeyedSlot
              slot="note.blockRenderer"
              entryKey={(detected.lang || 'text').toLowerCase()}
              params={{
                lang: (detected.lang || 'text').toLowerCase(),
                code: detected.body,
                body: detected.body,
                page: pageId ?? '',
                pageId: pageId ?? '',
                blockId: block.id,
              }}
              fallback={<CodeBlockView language={detected.lang || 'text'} code={detected.body} />}
            />
          )
        ) : detected.kind === 'math' ? (
          <div role="math" aria-label={detected.body}>
            <MathRenderer tex={detected.body} display />
          </div>
        ) : detected.kind === 'callout' ? (
          <div className="irb__callout-content">
            {detected.body ? (
              <InlineMarkdown
                text={detected.body}
                onOpenLink={onOpenLink}
                onClickTag={onClickTag}
              />
            ) : null}
          </div>
        ) : detected.kind === 'calc' ? (
          detected.calcBlock ? (
            <CalcBlockCard block={detected.calcBlock} embedded />
          ) : (
            <pre className="ofm-code__pre">
              <code>{detected.body}</code>
            </pre>
          )
        ) : detected.kind === 'table' && detected.tableBlock ? (
          <InteractiveTableBlock
            table={detected.tableBlock}
            pageId={pageId}
            embedded
            onEscapeTable={() => {
              const host = document.querySelector<HTMLElement>(
                `[data-testid="inline-rich-block-${block.id}"]`,
              );
              host?.focus();
            }}
          />
        ) : detected.kind === 'query' ? (
          <div data-testid={`inline-query-${block.id}`}>
            <div className="rbv-toolbar">
              <button
                type="button"
                className="rbv-quiet-pill"
                data-testid="base-query-toggle"
                aria-expanded={queryOpen}
                onClick={() => setQueryOpen((v) => !v)}
              >
                {t('baseViewQueryToggle')}
              </button>
            </div>
            {queryOpen ? (
              <div className="bv-query__inner" data-testid="base-query-strip">
                <div className="bv-query__source-row">
                  <textarea
                    className="bv-query__source"
                    data-testid="base-query-source"
                    aria-label={t('baseViewQueryAria')}
                    rows={2}
                    value={queryDraft}
                    onChange={(e) => setQueryDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && onCommitSource) {
                        e.preventDefault();
                        void onCommitSource(`\`\`\`${detected.lang || 'dataview'}\n${queryDraft}\n\`\`\``);
                      } else if (e.key === 'Escape') {
                        setQueryOpen(false);
                      }
                    }}
                  />
                  {onCommitSource ? (
                    <button
                      type="button"
                      className="b-btn b-btn--secondary b-btn--sm"
                      data-testid="base-query-run"
                      onClick={() =>
                        void onCommitSource(
                          `\`\`\`${detected.lang || 'dataview'}\n${queryDraft}\n\`\`\``,
                        )
                      }
                    >
                      {t('baseViewQueryRun')}
                    </button>
                  ) : null}
                </div>
              </div>
            ) : null}
            {detected.dataviewBlock ? (
              <DataviewBlockCard
                block={detected.dataviewBlock}
                onOpenPage={onOpenPage}
                title={detected.lang === 'query' ? t('richInlineKindQuery') : undefined}
              />
            ) : detected.richBlocksLoaded ? (
              <div className="rbv-empty" data-testid={`inline-query-empty-${block.id}`}>
                {t('richDataviewEmpty')}
              </div>
            ) : (
              <div className="rbv-empty">{t('richInlineLoading')}</div>
            )}
          </div>
        ) : detected.kind === 'diagram' ? (
          detected.diagramBlock ? (
            <DiagramBlockCard block={detected.diagramBlock} embedded />
          ) : (
            <div className="rich-error-banner" role="alert" data-testid={`inline-rich-error-${block.id}`}>
              <AlertTriangle size={14} aria-hidden="true" />
              <span>{t('richInlineError')}</span>
            </div>
          )
        ) : detected.kind === 'chart' ? (
          detected.chartBlock ? (
            <ChartBlockCard block={detected.chartBlock} embedded />
          ) : (
            <div className="rich-error-banner" role="alert" data-testid={`inline-rich-error-${block.id}`}>
              <AlertTriangle size={14} aria-hidden="true" />
              <span>{t('richInlineError')}</span>
            </div>
          )
        ) : detected.kind === 'extensionView' ? (
          <div data-testid={`inline-ext-view-${block.id}`}>
            <InlineExtensionViewBlock
              source={detected.body}
              parsed={detected.extensionViewBlock}
              pageId={pageId}
              onOpenPage={onOpenPage}
            />
          </div>
        ) : detected.kind === 'base' ? (
          <div data-testid={`inline-base-${block.id}`}>
            {detected.baseBlock ? (
              <BaseBlockRenderer
                block={detected.baseBlock}
                onCellSave={handleBaseCellSave}
                onCellsSave={handleBaseCellsSave}
                onOpenPage={onOpenPage}
              />
            ) : detected.richBlocksLoaded ? (
              <div className="rich-error-banner" role="alert" data-testid={`inline-rich-error-${block.id}`}>
                <AlertTriangle size={14} aria-hidden="true" />
                <span>{t('richInlineError')}</span>
              </div>
            ) : (
              <div className="rbv-empty">{t('richInlineLoading')}</div>
            )}
          </div>
        ) : detected.kind === 'transclusion' ? (
          depth >= 2 ? (
            <span className="rbv-quiet-pill">{t('richInlineNested')}</span>
          ) : detected.transclusion ? (
            <TransclusionCard
              item={detected.transclusion.item}
              index={detected.transclusion.index}
              onOpenPage={onOpenPage}
              onOpenLink={onOpenLink}
              onClickTag={onClickTag}
              embedded
            />
          ) : (
            <div className="rbv-empty">{detected.transclusionTarget}</div>
          )
        ) : null}
      </div>
    </div>
  );
}
