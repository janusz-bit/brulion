import { RpcCallError, type RpcTransport } from '../client';
import { appendText, removeAppended, sameNoteText } from './pageAppendText';
import type {
  AccentName,
  AgentProposedChange,
  AgentProposedChangeInput,
  AgentQuestionCard,
  AgentQuestionCardInput,
  AgentThread,
  AppSettingsSnapshot,
  AttachmentItem,
  BacklinkItem,
  BackupEntry,
  BookmarkItemDto,
  BootstrapResult,
  CalendarItem,
  CanvasDocument,
  CleanupItemDto,
  CodeProjectSummary,
  CommandEntry,
  CommentItemDto,
  CommentListResult,
  CommentThreadDto,
  ConflictEntry,
  CssSnippetDto,
  DatesParseResult,
  DiffLineDto,
  DrawingSceneDto,
  DrawingSummaryDto,
  BlockChange,
  BlockPaste,
  EditorBlock,
  ExtensionSummary,
  FlashcardItem,
  FlashcardOcclusionImage,
  FlashcardsSettingsDto,
  GraphConfigDto,
  GraphEdge,
  GraphNode,
  GymCatalogExerciseDto,
  GymPlanDto,
  GymSummaryResult,
  GymUnit,
  GymWeighInDto,
  GymWorkoutDto,
  HabitEntry,
  HistoryEntryDto,
  HotkeyBindingDto,
  InlineEncryptedSpanDto,
  IoFormatEntry,
  JournalDay,
  LinkedDevice,
  LockStatus,
  NavigateTarget,
  NoteMode,
  NotificationItem,
  OutlineHeading,
  OutlineStyle,
  PageDetail,
  PageQrResult,
  PageRichBlocksResult,
  PageStatsDto,
  PeriodicNoteSummary,
  QrPartDto,
  RecentVault,
  ReplaceFileMatch,
  ReplacedBlock,
  ReplacePageRef,
  RichBaseBlock,
  RichCalcBlock,
  RichCalcLine,
  RichChartBlock,
  RichDataviewBlock,
  RichDiagramBlock,
  RichInlineCalc,
  RichTableBlock,
  RichTableCell,
  RichTransclusion,
  RichXEmbedBlock,
  RichYouTubeEmbedBlock,
  RpcMethodName,
  RpcParams,
  RpcResult,
  SavedTaskQuery,
  SearchResult,
  ShellEvent,
  SyncStatus,
  TabItem,
  TagEntry,
  TaskCounts,
  VaultPropertySummaryDto,
  WorkspaceLayoutDto,
  TaskFilter,
  TaskItem,
  TaskPageOption,
  TaskSection,
  TaskSectionKey,
  TasksListParams,
  TemplateEntryDto,
  ThemePageDto,
  TrashItemDto,
  TreeFolder,
  TreePageRef,
  UiLanguage,
  UpcomingReminder,
  VaultStatsDto,
  VaultStatus,
} from '../protocol';
import {
  isXEmbedBlockquoteOpen,
  isXPostStatusUrl,
  isXWidgetsScriptLine,
  parseXEmbedFallback,
} from '@/shell/xEmbedFallback';
import { isYouTubeUrl, parseYouTubeEmbedFallback } from '@/shell/youtubeEmbedFallback';

/**
 * Exact Nocny 2 (dark) CSS custom properties matching
 * `rust/crates/brulion-app-ui/src/palette.rs::ThemeColors::css_variables()`.
 */
export const NOCNY2_CSS_VARS: Record<string, string> = {
  '--brulion-bg': '#000000',
  '--brulion-bg-rail': '#08080a',
  '--brulion-bg-pane': '#0e0e11',
  '--brulion-bg-sunken': '#141417',
  '--brulion-bg-elevated': '#1c1c20',
  '--brulion-bg-elevated2': '#26262b',
  '--brulion-border': '#26262b',
  '--brulion-border-subtle': '#1c1c20',
  '--brulion-border-strong': '#3a3a42',
  '--brulion-border-control': '#7a7a84',
  '--brulion-accent': '#ff7a66',
  '--brulion-accent-hover': '#ff8a78',
  '--brulion-accent-text': '#ff8a78',
  '--brulion-accent-solid': '#ff7a66',
  '--brulion-accent-on': '#1a0703',
  '--brulion-fg': '#ededf0',
  '--brulion-fg-muted': '#a9a9b1',
  '--brulion-fg-faint': '#94949c',
  '--brulion-link': '#86b7ff',
  '--brulion-link-hover': '#b3d0ff',
  '--brulion-link-missing': '#a9a9b1',
  '--brulion-tag-fg': '#b9a2ff',
  '--brulion-tag-bg': '#b9a2ff21',
  '--brulion-danger': '#ff5d7a',
  '--brulion-danger-hover': '#ff7a91',
  '--brulion-danger-fg': '#1a0307',
  '--brulion-danger-text': '#ff6e88',
  '--brulion-danger-bg': '#ff5d7a29',
  '--brulion-warning-text': '#f2b33d',
  '--brulion-warning-bg': '#f2b33d21',
  '--brulion-success': '#7fd1a8',
  '--brulion-success-text': '#7fd1a8',
  '--brulion-success-bg': '#7fd1a824',
  '--brulion-info': '#86b7ff',
  '--brulion-info-text': '#86b7ff',
  '--brulion-info-bg': '#86b7ff24',
  '--brulion-chip-due-fg': '#a9a9b1',
  '--brulion-chip-due-bg': '#1c1c20',
  '--brulion-chip-overdue-bg': '#ff5d7a29',
  '--brulion-chip-scheduled-fg': '#a9a9b1',
  '--brulion-chip-scheduled-bg': '#1c1c20',
  '--brulion-chip-reminder-fg': '#f2b33d',
  '--brulion-chip-reminder-bg': '#f2b33d21',
  '--brulion-chip-recurrence-fg': '#a9a9b1',
  '--brulion-chip-recurrence-bg': '#1c1c20',
  '--brulion-chip-done-fg': '#94949c',
  '--brulion-chip-done-bg': '#1c1c20',
  '--brulion-chip-neutral-bg': '#1c1c20',
  '--brulion-margin-tick-reminder': '#f2b33d',
  '--brulion-margin-tick-overdue': '#ff5d7a',
  '--brulion-margin-tick-agent': '#b9a2ff',
  '--brulion-margin-tick-conflict': '#86b7ff',
  '--brulion-margin-tick-edit': '#ff7a66',
  '--brulion-agent': '#b9a2ff',
  '--brulion-agent-bg': '#b9a2ff21',
  '--brulion-syntax-keyword': '#c3a6ff',
  '--brulion-syntax-type': '#6fd0dc',
  '--brulion-syntax-function': '#86b7ff',
  '--brulion-syntax-string': '#9bd8a9',
  '--brulion-syntax-number': '#f2b33d',
  '--brulion-syntax-meta': '#ff8ea1',
  '--brulion-bg-hover': '#ededf012',
  '--brulion-bg-pressed': '#ededf01f',
  '--brulion-bg-selected': '#ededf01a',
  '--brulion-bg-inverse': '#ededf0',
  '--brulion-fg-inverse': '#000000',
  '--brulion-primary': '#ededf0',
  '--brulion-primary-hover': '#ffffff',
  '--brulion-primary-pressed': '#d0d0d6',
  '--brulion-primary-fg': '#000000',
  '--brulion-selection': '#ff7a664d',
  '--brulion-focus-ring': '#9fc3e6',
  '--brulion-scrim-modal': '#080a1099',
  '--brulion-diff-add-bg': '#7fd1a821',
  '--brulion-diff-add-strong': '#7fd1a852',
  '--brulion-diff-del-bg': '#ff5d7a24',
  '--brulion-diff-del-strong': '#ff5d7a5c',
  '--brulion-scrollbar': '#ededf038',
  '--brulion-switch-thumb': '#ededf0',
  '--brulion-shadow': '#00000099',
};

/**
 * Exact Papier 2 (light) CSS custom properties matching
 * `rust/crates/brulion-app-ui/src/palette.rs::ThemeColors::css_variables()`.
 */
export const PAPIER2_CSS_VARS: Record<string, string> = {
  '--brulion-bg': '#fbfcfd',
  '--brulion-bg-rail': '#e9ecf0',
  '--brulion-bg-pane': '#f0f2f5',
  '--brulion-bg-sunken': '#f0f2f5',
  '--brulion-bg-elevated': '#ffffff',
  '--brulion-bg-elevated2': '#ffffff',
  '--brulion-border': '#d8dde4',
  '--brulion-border-subtle': '#e3e7ec',
  '--brulion-border-strong': '#c3c9d2',
  '--brulion-border-control': '#7b828d',
  '--brulion-accent': '#b8461c',
  '--brulion-accent-hover': '#a63f19',
  '--brulion-accent-text': '#a63f19',
  '--brulion-accent-solid': '#b8461c',
  '--brulion-accent-on': '#ffffff',
  '--brulion-fg': '#1f2430',
  '--brulion-fg-muted': '#4c5361',
  '--brulion-fg-faint': '#5b616e',
  '--brulion-link': '#2a5fc0',
  '--brulion-link-hover': '#1f4ea3',
  '--brulion-link-missing': '#4c5361',
  '--brulion-tag-fg': '#5f3fc9',
  '--brulion-tag-bg': '#5f3fc91a',
  '--brulion-danger': '#c01f43',
  '--brulion-danger-hover': '#a81a3a',
  '--brulion-danger-fg': '#ffffff',
  '--brulion-danger-text': '#c01f43',
  '--brulion-danger-bg': '#c01f431a',
  '--brulion-warning-text': '#7d5000',
  '--brulion-warning-bg': '#7d500024',
  '--brulion-success': '#1b7046',
  '--brulion-success-text': '#1b7046',
  '--brulion-success-bg': '#1b70461a',
  '--brulion-info': '#2a5fc0',
  '--brulion-info-text': '#2a5fc0',
  '--brulion-info-bg': '#2a5fc01f',
  '--brulion-chip-due-fg': '#4c5361',
  '--brulion-chip-due-bg': '#e3e7ec',
  '--brulion-chip-overdue-bg': '#c01f431a',
  '--brulion-chip-scheduled-fg': '#4c5361',
  '--brulion-chip-scheduled-bg': '#e3e7ec',
  '--brulion-chip-reminder-fg': '#7d5000',
  '--brulion-chip-reminder-bg': '#7d500024',
  '--brulion-chip-recurrence-fg': '#4c5361',
  '--brulion-chip-recurrence-bg': '#e3e7ec',
  '--brulion-chip-done-fg': '#5b616e',
  '--brulion-chip-done-bg': '#e3e7ec',
  '--brulion-chip-neutral-bg': '#e3e7ec',
  '--brulion-margin-tick-reminder': '#7d5000',
  '--brulion-margin-tick-overdue': '#c01f43',
  '--brulion-margin-tick-agent': '#5f3fc9',
  '--brulion-margin-tick-conflict': '#2a5fc0',
  '--brulion-margin-tick-edit': '#b8461c',
  '--brulion-agent': '#5f3fc9',
  '--brulion-agent-bg': '#5f3fc91a',
  '--brulion-syntax-keyword': '#6a3fd0',
  '--brulion-syntax-type': '#09626e',
  '--brulion-syntax-function': '#2556b0',
  '--brulion-syntax-string': '#17653f',
  '--brulion-syntax-number': '#7a4f00',
  '--brulion-syntax-meta': '#ad2340',
  '--brulion-bg-hover': '#1f24300d',
  '--brulion-bg-pressed': '#1f243017',
  '--brulion-bg-selected': '#1f243012',
  '--brulion-bg-inverse': '#1f2430',
  '--brulion-fg-inverse': '#fbfcfd',
  '--brulion-primary': '#1f2430',
  '--brulion-primary-hover': '#2d3445',
  '--brulion-primary-pressed': '#151923',
  '--brulion-primary-fg': '#fbfcfd',
  '--brulion-selection': '#b8461c33',
  '--brulion-focus-ring': '#2f6fd0',
  '--brulion-scrim-modal': '#cbd0d88a',
  '--brulion-diff-add-bg': '#1b704621',
  '--brulion-diff-add-strong': '#1b70464d',
  '--brulion-diff-del-bg': '#c01f431c',
  '--brulion-diff-del-strong': '#c01f4347',
  '--brulion-scrollbar': '#1f243038',
  '--brulion-switch-thumb': '#ffffff',
  '--brulion-shadow': '#1f243029',
};

const ACCENT_OVERRIDES: Record<
  Exclude<AccentName, 'custom'>,
  { dark: [string, string, string, string]; light: [string, string, string, string] }
> = {
  coral: {
    dark: ['#ff7a66', '#ff8a78', '#ff7a66', '#1a0703'],
    light: ['#b8461c', '#a63f19', '#b8461c', '#ffffff'],
  },
  red: {
    dark: ['#e2574c', '#ef7a6f', '#c4463a', '#ffffff'],
    light: ['#c4463a', '#ad3e2c', '#c4463a', '#ffffff'],
  },
  blue: {
    dark: ['#6ea8fe', '#8bc0ff', '#2c65b8', '#ffffff'],
    light: ['#2a5fc0', '#1f4ea3', '#2a5fc0', '#ffffff'],
  },
  green: {
    dark: ['#64c995', '#7fd1a8', '#1e784b', '#ffffff'],
    light: ['#1b7046', '#155c39', '#1b7046', '#ffffff'],
  },
  teal: {
    dark: ['#4ec7be', '#6fd5cd', '#127a72', '#ffffff'],
    light: ['#0f7a72', '#0b615b', '#0f7a72', '#ffffff'],
  },
  violet: {
    dark: ['#b9a2ff', '#cab8ff', '#6a4bd6', '#ffffff'],
    light: ['#6a4bd6', '#5638b8', '#6a4bd6', '#ffffff'],
  },
  graphite: {
    dark: ['#9aa1b0', '#b4bac7', '#555c6a', '#ffffff'],
    light: ['#4c5361', '#3b414d', '#4c5361', '#ffffff'],
  },
};

export function computeMockCssVars(
  dark: boolean,
  accent: AccentName,
  customAccent?: string,
  surfaceName?: string,
): Record<string, string> {
  const base = { ...(dark ? NOCNY2_CSS_VARS : PAPIER2_CSS_VARS) };
  if (dark && surfaceName === 'graphite') {
    base['--brulion-bg'] = '#1e1f24';
    base['--brulion-bg-elevated'] = '#27292f';
    base['--brulion-bg-sunken'] = '#16171b';
    base['--brulion-bg-rail'] = '#16171b';
    base['--brulion-bg-pane'] = '#16171b';
  } else if (dark && surfaceName === 'ink') {
    base['--brulion-bg'] = '#1e1d1a';
    base['--brulion-bg-elevated'] = '#282723';
    base['--brulion-bg-sunken'] = '#151412';
    base['--brulion-bg-rail'] = '#151412';
    base['--brulion-bg-pane'] = '#151412';
  } else if (dark && surfaceName === 'black') {
    base['--brulion-bg'] = '#000000';
    base['--brulion-bg-elevated'] = '#0d0f13';
    base['--brulion-bg-sunken'] = '#08090b';
    base['--brulion-bg-rail'] = '#08090b';
    base['--brulion-bg-pane'] = '#08090b';
  } else if (dark && surfaceName === 'slate') {
    base['--brulion-bg'] = '#1c2130';
    base['--brulion-bg-elevated'] = '#232a3b';
    base['--brulion-bg-sunken'] = '#171b28';
    base['--brulion-bg-rail'] = '#171b28';
    base['--brulion-bg-pane'] = '#171b28';
  } else if (!dark && surfaceName === 'paper') {
    base['--brulion-bg'] = '#fbf7ee';
    base['--brulion-bg-elevated'] = '#fffdf7';
    base['--brulion-bg-sunken'] = '#f3eee2';
    base['--brulion-bg-rail'] = '#f3eee2';
    base['--brulion-bg-pane'] = '#f3eee2';
  } else if (!dark && surfaceName === 'white') {
    base['--brulion-bg'] = '#ffffff';
    base['--brulion-bg-elevated'] = '#ffffff';
    base['--brulion-bg-sunken'] = '#f4f5f7';
    base['--brulion-bg-rail'] = '#f4f5f7';
    base['--brulion-bg-pane'] = '#f4f5f7';
  }
  const cleanCustom =
    accent === 'custom' && customAccent && /^#[0-9a-f]{6}$/i.test(customAccent.trim())
      ? customAccent.trim().toLowerCase()
      : null;
  if (cleanCustom) {
    base['--brulion-accent'] = cleanCustom;
    base['--brulion-accent-hover'] = cleanCustom;
    base['--brulion-accent-text'] = cleanCustom;
    base['--brulion-accent-solid'] = cleanCustom;
    base['--brulion-accent-on'] = '#ffffff';
    base['--brulion-margin-tick-edit'] = cleanCustom;
    base['--brulion-selection'] = `${cleanCustom}${dark ? '4d' : '33'}`;
    return base;
  }
  const preset =
    (accent !== 'custom' ? ACCENT_OVERRIDES[accent] : undefined) ?? ACCENT_OVERRIDES.coral;
  const [mark, text, solid, onAccent] = dark ? preset.dark : preset.light;
  base['--brulion-accent'] = mark;
  base['--brulion-accent-hover'] = text;
  base['--brulion-accent-text'] = text;
  base['--brulion-accent-solid'] = solid;
  base['--brulion-accent-on'] = onAccent;
  base['--brulion-margin-tick-edit'] = mark;
  base['--brulion-selection'] = `${mark}${dark ? '4d' : '33'}`;
  return base;
}

function normalizeForMatch(input: string): string {
  return input
    .toLowerCase()
    .replaceAll('ł', 'l')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

function cloneBlocks(blocks: EditorBlock[]): EditorBlock[] {
  return blocks.map((block) => ({
    ...block,
    tags: block.tags ? [...block.tags] : undefined,
    links: block.links ? [...block.links] : undefined,
    ticks: block.ticks ? block.ticks.map((tick) => ({ ...tick })) : undefined,
  }));
}

function extractInlineTags(text: string): string[] {
  return Array.from(text.matchAll(/(?:^|\s)#([\p{L}\p{N}_/-]+)/gu), (m) => m[1] ?? '').filter(
    Boolean,
  );
}

function extractInlineLinks(text: string): string[] {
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

function recomputeBlockMeta(blocks: EditorBlock[], preserveSeeded = false): EditorBlock[] {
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

function findSubtreeEnd(blocks: EditorBlock[], index: number): number {
  const baseIndent = blocks[index]?.indent ?? 0;
  let end = index;
  while (end + 1 < blocks.length && blocks[end + 1]!.indent > baseIndent) {
    end += 1;
  }
  return end;
}

function blocksToMarkdown(blocks: EditorBlock[]): string {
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

function markdownToBlocks(pageId: string, content: string): EditorBlock[] {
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

function extractHeadings(page: PageDetail): OutlineHeading[] {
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

function escapeMockXml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

function evaluateSimpleMockExpr(
  rawExpr: string,
  scope: Map<string, number>,
): { value?: string; error?: string; numeric?: number } {
  let expr = rawExpr.trim();
  if (!expr) return {};

  let assigned: string | null = null;
  const assignMatch = /^([A-Za-z_][\w]*)\s*=\s*(.+)$/.exec(expr);
  if (assignMatch) {
    assigned = assignMatch[1]!;
    expr = assignMatch[2]!.trim();
  }

  const kmMatch = /^(-?\d+(?:[.,]\d+)?)\s*km\s+(?:to|in|na|->)\s*m$/i.exec(expr);
  if (kmMatch) {
    const km = Number(kmMatch[1]!.replace(',', '.'));
    const meters = km * 1000;
    if (assigned) scope.set(assigned, meters);
    return { value: `${meters} m`, numeric: meters };
  }

  const pctMatch =
    /^(-?\d+(?:[.,]\d+)?)\s*(PLN|EUR|USD|zł)?\s*([+-])\s*(\d+(?:[.,]\d+)?)%$/i.exec(expr);
  if (pctMatch) {
    const base = Number(pctMatch[1]!.replace(',', '.'));
    const currency = pctMatch[2] ?? '';
    const op = pctMatch[3]!;
    const pct = Number(pctMatch[4]!.replace(',', '.'));
    const computed = op === '+' ? base * (1 + pct / 100) : base * (1 - pct / 100);
    const rounded = Math.round(computed * 100) / 100;
    if (assigned) scope.set(assigned, rounded);
    return { value: currency ? `${rounded} ${currency}` : String(rounded), numeric: rounded };
  }

  // Substitute known numeric variables and evaluate simple binary arithmetic safely (no eval).
  const currencyMatch = /\b(PLN|EUR|USD|zł)\b/i.exec(expr);
  const currency = currencyMatch?.[1] ?? '';
  const stripped = expr.replace(/\b(PLN|EUR|USD|zł)\b/gi, '').replaceAll(',', '.').trim();
  const resolved = stripped.replace(/\b([A-Za-z_][\w]*)\b/g, (name) => {
    const v = scope.get(name);
    return v !== undefined ? String(v) : name;
  });

  const singleNum = /^-?\d+(?:\.\d+)?$/.exec(resolved);
  if (singleNum) {
    const n = Number(resolved);
    if (assigned) scope.set(assigned, n);
    return { value: currency ? `${n} ${currency}` : String(n), numeric: n };
  }

  const binMatch = /^(-?\d+(?:\.\d+)?)\s*([+\-*/])\s*(-?\d+(?:\.\d+)?)$/.exec(resolved);
  if (binMatch) {
    const a = Number(binMatch[1]!);
    const op = binMatch[2]!;
    const b = Number(binMatch[3]!);
    if (op === '/' && b === 0) {
      return { error: 'Division by zero' };
    }
    const result = op === '+' ? a + b : op === '-' ? a - b : op === '*' ? a * b : a / b;
    const rounded = Math.round(result * 10000) / 10000;
    if (assigned) scope.set(assigned, rounded);
    return { value: currency ? `${rounded} ${currency}` : String(rounded), numeric: rounded };
  }

  return { error: `Cannot evaluate: ${rawExpr.trim()}` };
}

function buildMockDiagramSvg(source: string, dark: boolean): string {
  const bg = dark ? '#141417' : '#f0f2f5';
  const fill = dark ? '#1c1c20' : '#ffffff';
  const stroke = dark ? '#ff7a66' : '#b8461c';
  const fg = dark ? '#ededf0' : '#1f2430';
  const firstLine = source.split('\n').find((line) => line.trim().length > 0)?.trim() ?? 'Diagram';
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 96" width="320" height="96" role="img" class="brulion-diagram">`,
    `<title>${escapeMockXml(firstLine)}</title>`,
    `<rect x="4" y="4" width="312" height="88" rx="8" fill="${bg}" stroke="${stroke}" stroke-width="1.5"/>`,
    `<rect x="28" y="26" width="108" height="44" rx="6" fill="${fill}" stroke="${stroke}" stroke-width="1.5"/>`,
    `<rect x="184" y="26" width="108" height="44" rx="6" fill="${fill}" stroke="${stroke}" stroke-width="1.5"/>`,
    `<path d="M136 48 L184 48" fill="none" stroke="${stroke}" stroke-width="1.5"/>`,
    `<text x="82" y="48" font-size="13" text-anchor="middle" dominant-baseline="central" fill="${fg}">${escapeMockXml(firstLine.slice(0, 14))}</text>`,
    `<text x="238" y="48" font-size="13" text-anchor="middle" dominant-baseline="central" fill="${fg}">SVG</text>`,
    `</svg>`,
  ].join('\n');
}

function buildMockChartSvg(title: string, dark: boolean): string {
  const bg = dark ? '#141417' : '#f0f2f5';
  const bar = dark ? '#ff7a66' : '#b8461c';
  const fg = dark ? '#ededf0' : '#1f2430';
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 120" width="320" height="120" role="img" class="brulion-diagram">`,
    `<title>${escapeMockXml(title)}</title>`,
    `<rect x="4" y="4" width="312" height="112" rx="8" fill="${bg}"/>`,
    `<rect x="48" y="54" width="44" height="44" rx="3" fill="${bar}"/>`,
    `<rect x="136" y="34" width="44" height="64" rx="3" fill="${bar}"/>`,
    `<rect x="224" y="44" width="44" height="54" rx="3" fill="${bar}"/>`,
    `<text x="160" y="20" font-size="13" font-weight="bold" text-anchor="middle" dominant-baseline="central" fill="${fg}">${escapeMockXml(title)}</text>`,
    `</svg>`,
  ].join('\n');
}

function computeMockRichBlocks(
  page: PageDetail,
  pages: Map<string, PageDetail>,
  dark: boolean,
): PageRichBlocksResult {
  const content = page.content;
  const lines = content.split('\n');
  const scope = new Map<string, number>();

  for (const prop of page.properties) {
    const n = Number(prop.value.replace(',', '.').replace(/[^\d.-]/g, ''));
    if (Number.isFinite(n) && prop.value.trim().length > 0) {
      scope.set(prop.key.toLowerCase(), n);
    }
  }

  const calcBlocks: RichCalcBlock[] = [];
  const inlineCalcs: RichInlineCalc[] = [];
  const tables: RichTableBlock[] = [];
  const dataviews: RichDataviewBlock[] = [];
  const diagrams: RichDiagramBlock[] = [];
  const charts: RichChartBlock[] = [];
  const transclusions: RichTransclusion[] = [];

  const fencedLines = new Set<number>();
  let openLang: string | null = null;
  let openStart = 0;
  let openBody: string[] = [];

  for (let i = 0; i < lines.length; i += 1) {
    const rawLine = lines[i] ?? '';
    const trimmed = rawLine.trim();
    if (openLang === null) {
      const openMatch = /^(?:[-*+]\s+)?(?:```|~~~)([A-Za-z0-9_-]*)/.exec(trimmed);
      if (openMatch) {
        fencedLines.add(i);
        openLang = (openMatch[1] ?? '').toLowerCase();
        openStart = i;
        openBody = [];
      }
    } else {
      fencedLines.add(i);
      if (/^(?:```+|~~~+)$/.test(trimmed)) {
        const source = openBody.join('\n');
        if (openLang === 'calc') {
          const calcLines: RichCalcLine[] = [];
          openBody.forEach((calcLine, idx) => {
            const cTrim = calcLine.trim();
            if (!cTrim || cTrim.startsWith('#') || cTrim.startsWith('//')) return;
            const res = evaluateSimpleMockExpr(cTrim, scope);
            calcLines.push({
              line: idx,
              expression: calcLine,
              result: res.value,
              error: res.error,
            });
          });
          calcBlocks.push({ index: calcBlocks.length, startLine: openStart, source, lines: calcLines });
        } else if (openLang === 'mermaid') {
          const first = source.trim().split(/\s+/)[0] ?? '';
          if (['flowchart', 'graph', 'sequenceDiagram', 'pie'].includes(first)) {
            diagrams.push({
              index: diagrams.length,
              startLine: openStart,
              source,
              svg: buildMockDiagramSvg(source, dark),
            });
          } else {
            diagrams.push({
              index: diagrams.length,
              startLine: openStart,
              source,
              error: 'Unknown Mermaid diagram type.',
            });
          }
        } else if (openLang === 'chart') {
          const titleLine = openBody.find((l) => /^title\s*:/i.test(l.trim()));
          const title = titleLine ? titleLine.split(':').slice(1).join(':').trim() : 'Chart';
          charts.push({
            index: charts.length,
            startLine: openStart,
            source,
            title,
            description: `${title} preview`,
            svg: buildMockChartSvg(title, dark),
          });
        } else if (openLang === 'dataview') {
          const firstWord = (source.trim().split(/\s+/)[0] ?? '').toUpperCase();
          const fromTagMatch = /FROM\s+#([\p{L}\p{N}_/-]+)/iu.exec(source);
          const wantedTag = fromTagMatch?.[1]?.toLowerCase();
          const matchedPages = Array.from(pages.values()).filter(
            (candidate) =>
              !wantedTag || candidate.tags.some((tag) => tag.toLowerCase() === wantedTag),
          );
          if (firstWord === 'TABLE') {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'table',
              columns: ['File', 'Folder'],
              rows: matchedPages.map((p) => [
                { text: p.title, pageId: p.id },
                { text: p.folderName },
              ]),
              items: [],
              total: matchedPages.length,
            });
          } else if (firstWord === 'LIST') {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'list',
              columns: [],
              rows: [],
              items: matchedPages.map((p) => ({ text: p.title, pageId: p.id })),
              total: matchedPages.length,
            });
          } else if (firstWord === 'TASK') {
            const taskItems = matchedPages.flatMap((p) =>
              p.blocks
                .filter((b) => b.isTask)
                .map((b) => ({
                  text: b.text,
                  pageId: p.id,
                  groupLabel: p.title,
                  date: b.due,
                  done: Boolean(b.done),
                })),
            );
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'task',
              columns: [],
              rows: [],
              items: taskItems,
              total: taskItems.length,
            });
          } else if (firstWord === 'CALENDAR') {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'calendar',
              columns: [],
              rows: [],
              items: matchedPages.map((p) => ({
                text: p.title,
                pageId: p.id,
                date: '2026-12-07',
              })),
              total: matchedPages.length,
            });
          } else {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'error',
              columns: [],
              rows: [],
              items: [],
              total: 0,
              error: `Unsupported Dataview query: ${firstWord || 'empty'}`,
            });
          }
        }
        openLang = null;
        openBody = [];
      } else {
        openBody.push(rawLine);
      }
    }
  }

  // Inline `{= expr}` and `` `= expr` `` outside fenced code blocks
  lines.forEach((lineText, lineIdx) => {
    if (fencedLines.has(lineIdx)) return;
    for (const match of lineText.matchAll(/\{=([^}\n]+)\}|`=\s*([^`\n]+)`/g)) {
      const token = match[0]!;
      const expression = (match[1] ?? match[2] ?? '').trim();
      if (!expression) continue;
      const res = evaluateSimpleMockExpr(expression, new Map(scope));
      inlineCalcs.push({
        line: lineIdx,
        token,
        expression,
        result: res.value,
        error: res.error,
      });
    }
  });

  // Simple GFM tables with `=SUM(...)` support
  let rowCursor = 0;
  while (rowCursor + 1 < lines.length) {
    if (fencedLines.has(rowCursor)) {
      rowCursor += 1;
      continue;
    }
    const headerLine = (lines[rowCursor] ?? '').trim();
    const delimLine = (lines[rowCursor + 1] ?? '').trim();
    if (headerLine.includes('|') && /^\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?$/.test(delimLine)) {
      const splitRow = (row: string) =>
        row
          .replace(/^\|/, '')
          .replace(/\|$/, '')
          .split('|')
          .map((c) => c.trim());
      const headers = splitRow(headerLine);
      const startLine = rowCursor;
      rowCursor += 2;
      const rawRows: string[][] = [];
      while (rowCursor < lines.length && !fencedLines.has(rowCursor)) {
        const bodyLine = (lines[rowCursor] ?? '').trim();
        if (!bodyLine || !bodyLine.includes('|')) break;
        const cells = splitRow(bodyLine);
        while (cells.length < headers.length) cells.push('');
        rawRows.push(cells.slice(0, headers.length));
        rowCursor += 1;
      }
      let hasFormulas = false;
      const evaluatedCells: RichTableCell[][] = rawRows.map((row, rIdx) =>
        row.map((cell, cIdx) => {
          if (!cell.startsWith('=')) {
            return { value: cell, isFormula: false };
          }
          hasFormulas = true;
          const formula = cell.slice(1).trim();
          const sumMatch = /^SUM\(\s*([A-Z])(\d+)\s*:\s*([A-Z])(\d+)\s*\)$/i.exec(formula);
          if (sumMatch) {
            const col = sumMatch[1]!.toUpperCase().charCodeAt(0) - 65;
            const r1 = Number(sumMatch[2]!) - 1;
            const r2 = Number(sumMatch[4]!) - 1;
            let total = 0;
            for (let r = Math.max(0, r1); r <= Math.min(rawRows.length - 1, r2); r += 1) {
              if (r === rIdx && col === cIdx) continue;
              const n = Number((rawRows[r]?.[col] ?? '').replace(',', '.'));
              if (Number.isFinite(n)) total += n;
            }
            return { value: String(total), isFormula: true };
          }
          const evalRes = evaluateSimpleMockExpr(formula, new Map(scope));
          return {
            value: evalRes.value ?? '#ERR',
            isFormula: true,
            error: evalRes.error,
          };
        }),
      );
      // Rust writes one alignment per column: `center`, `right`, else `left`.
      const alignments = headers.map((_, col) => {
        const sep = splitRow(delimLine)[col] ?? '';
        if (sep.startsWith(':') && sep.endsWith(':')) return 'center';
        return sep.endsWith(':') ? 'right' : 'left';
      });
      tables.push({
        index: tables.length,
        startLine,
        headers,
        alignments,
        rows: rawRows,
        evaluatedCells,
        hasFormulas,
      });
    } else {
      rowCursor += 1;
    }
  }

  // Transclusions: `![[Page]]` (non-attachment, non-X-post) & `((block-id))`
  const seenTokens = new Set<string>();
  const allPages = Array.from(pages.values());
  for (const match of content.matchAll(/!\[\[([^\]\n]+)\]\]|\(\(([A-Za-z0-9_-]+)\)\)/g)) {
    const token = match[0]!;
    if (seenTokens.has(token)) continue;
    if (match[1]) {
      const targetRaw = match[1].split('|')[0]?.split('#')[0]?.trim() ?? '';
      if (
        /\.(?:png|jpe?g|gif|webp|svg|pdf|mp3|wav|mp4)$/i.test(targetRaw) ||
        isXPostStatusUrl(targetRaw) ||
        isYouTubeUrl(targetRaw)
      ) {
        continue;
      }
      seenTokens.add(token);
      const target = allPages.find((p) => normalizeForMatch(p.title) === normalizeForMatch(targetRaw));
      if (target) {
        transclusions.push({
          kind: 'page',
          token,
          targetPageId: target.id,
          targetTitle: target.title,
          snippet: target.blocks
            .map((b) => b.text)
            .filter(Boolean)
            .slice(0, 3)
            .join(' · '),
          found: true,
        });
      } else {
        transclusions.push({
          kind: 'page',
          token,
          targetTitle: targetRaw,
          snippet: '',
          found: false,
        });
      }
    } else if (match[2]) {
      const blockId = match[2];
      seenTokens.add(token);
      let foundPage: PageDetail | undefined;
      let foundSnippet = '';
      for (const candidate of allPages) {
        const matchedBlock = candidate.blocks.find(
          (b) => b.id === blockId || b.blockId === blockId || b.text.includes(`^${blockId}`),
        );
        if (matchedBlock) {
          foundPage = candidate;
          foundSnippet = matchedBlock.text.replace(`^${blockId}`, '').trim();
          break;
        }
      }
      transclusions.push({
        kind: 'block',
        token,
        targetPageId: foundPage?.id,
        targetTitle: foundPage?.title ?? blockId,
        snippet: foundSnippet,
        found: Boolean(foundPage),
      });
    }
  }

  const xEmbeds: RichXEmbedBlock[] = [];
  const youtubeEmbeds: RichYouTubeEmbedBlock[] = [];
  for (const blk of page.blocks) {
    const parsedX = parseXEmbedFallback(blk.text, xEmbeds.length);
    if (parsedX) {
      xEmbeds.push(parsedX);
      continue;
    }
    const parsedYt = parseYouTubeEmbedFallback(blk.text, youtubeEmbeds.length);
    if (parsedYt) {
      youtubeEmbeds.push(parsedYt);
    }
  }

  return {
    pageId: page.id,
    calcBlocks,
    inlineCalcs,
    tables,
    dataviews,
    diagrams,
    charts,
    transclusions,
    ...(xEmbeds.length > 0 ? { xEmbeds } : {}),
    ...(youtubeEmbeds.length > 0 ? { youtubeEmbeds } : {}),
  };
}

/** Another text, another hash: what `replace.apply` compares a page with. */
function mockContentHash(content: string): string {
  let hash = 0;
  for (let i = 0; i < content.length; i += 1) {
    hash = (hash * 31 + content.charCodeAt(i)) >>> 0;
  }
  return `${content.length}-${hash.toString(16)}`;
}

function compileReplaceRegex(
  find: string,
  caseSensitive: boolean,
  regex: boolean,
): RegExp | null {
  if (find.length === 0) return null;
  const flags = caseSensitive ? 'g' : 'gi';
  const pattern = regex ? find : find.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(pattern, flags);
}

function countRegexMatches(text: string, re: RegExp): number {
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

function applyTextReplacement(
  text: string,
  re: RegExp,
  replacement: string,
  isRegex: boolean,
): string {
  const copy = new RegExp(re.source, re.flags);
  return isRegex ? text.replace(copy, replacement) : text.replace(copy, () => replacement);
}

function computeMockLineDiff(oldText: string, newText: string): DiffLineDto[] {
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

function countMockMarkdownStats(markdown: string): {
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

function buildMockQrPart(payload: string, index: number, total: number): QrPartDto {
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

const PREVIEW_SVG_NOCNY2 = `data:image/svg+xml;utf8,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 280"><rect width="480" height="280" fill="#08080a"/><rect x="18" y="18" width="44" height="244" rx="10" fill="#0e0e11"/><rect x="74" y="18" width="110" height="244" rx="10" fill="#141417"/><rect x="196" y="18" width="266" height="244" rx="12" fill="#000000"/><rect x="220" y="42" width="3" height="192" rx="1.5" fill="#ff7a66" opacity="0.55"/><circle cx="221.5" cy="92" r="4.5" fill="#ff7a66"/><rect x="215" y="138" width="11" height="3" rx="1.5" fill="#f2b33d"/><rect x="215" y="176" width="11" height="3" rx="1.5" fill="#b9a2ff"/><rect x="242" y="54" width="160" height="12" rx="4" fill="#ededf0"/><rect x="242" y="86" width="188" height="8" rx="4" fill="#a9a9b1"/><rect x="242" y="134" width="150" height="8" rx="4" fill="#a9a9b1"/><rect x="242" y="172" width="174" height="8" rx="4" fill="#a9a9b1"/></svg>',
)}`;

const PREVIEW_SVG_TAURI_RPC = `data:image/svg+xml;utf8,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 280"><rect width="480" height="280" fill="#0e0e11"/><rect x="28" y="88" width="132" height="104" rx="12" fill="#1c1c20" stroke="#3a3a42"/><text x="94" y="136" fill="#ededf0" font-family="sans-serif" font-size="14" text-anchor="middle" font-weight="600">React Web UI</text><text x="94" y="158" fill="#a9a9b1" font-family="monospace" font-size="11" text-anchor="middle">Nocny 2</text><rect x="320" y="88" width="132" height="104" rx="12" fill="#1c1c20" stroke="#ff7a66"/><text x="386" y="136" fill="#ededf0" font-family="sans-serif" font-size="14" text-anchor="middle" font-weight="600">Rust Core</text><text x="386" y="158" fill="#7fd1a8" font-family="monospace" font-size="11" text-anchor="middle">brulion-*</text><line x1="166" y1="126" x2="312" y2="126" stroke="#86b7ff" stroke-width="2"/><line x1="312" y1="158" x2="166" y2="158" stroke="#b9a2ff" stroke-width="2"/><text x="240" y="116" fill="#86b7ff" font-family="monospace" font-size="11" text-anchor="middle">invoke(rpc)</text><text x="240" y="178" fill="#b9a2ff" font-family="monospace" font-size="11" text-anchor="middle">brulion:event</text></svg>',
)}`;

export interface MockTransportOptions {
  language?: UiLanguage;
  dark?: boolean;
  outlineStyle?: OutlineStyle;
  seedConflictStatus?: boolean;
  startLocked?: boolean;
  platform?: BootstrapResult['platform'];
}

/**
 * Stateful in-memory mock backend for browser dev/preview and Vitest.
 * Mirrors the exact Rust RPC contract and emits real `ShellEvent`s on state changes.
 */
/**
 * A complete settings snapshot with the mock backend's defaults (Rust always writes every field
 * of `AppSettingsSnapshot`), with `overrides` on top. Tests build their settings from it.
 */
export function mockAppSettings(overrides: Partial<AppSettingsSnapshot> = {}): AppSettingsSnapshot {
  return {
    language: 'pl',
    dark: true,
    newLook: true,
    accent: 'coral',
    outlineStyle: 'dots',
    reduceMotion: false,
    defaultNoteMode: 'outline',
    remindersEnabled: true,
    snoozeMinutes: 10,
    alarmRingMinutes: 10,
    notifyMissed: true,
    backgroundCheckMinutes: 30,
    reminderSound: { mode: 'default', uri: '', title: '' },
    alarmSound: { mode: 'default', uri: '', title: '' },
    themeMode: 'system',
    customAccent: '',
    lightSurface: 'papier2',
    darkSurface: 'nocny2',
    interfaceScale: 100,
    density: 'comfortable',
    uiFont: '',
    readingFont: '',
    monoFont: '',
    editorSourceMode: false,
    editorFont: '',
    editorFontSize: 15,
    editorLineSpacing: 160,
    editorWidth: 'normal',
    taskStatusHistory: true,
    wordCountShown: true,
    typewriterScrolling: false,
    pictureFrames: true,
    lightPictureBacking: false,
    codeLineNumbers: true,
    webPicturesShown: false,
    autoLoadXEmbeds: false,
    autoLoadYouTubeEmbeds: false,
    propertiesExpanded: false,
    vimMode: false,
    ocrEnabled: false,
    ocrFormats: ['pdf', 'docx', 'pptx', 'odt', 'epub', 'xlsx'],
    ocrLanguages: 'pol+eng',
    semanticModel: 'bge-small-en-v1.5-q4',
    semanticAutoIndex: true,
    whisperModel: 'small',
    whisperLanguage: 'auto',
    whisperAutoTranscribe: false,
    whisperLiveDictation: false,
    extensionNotifications: true,
    biometricUnlock: false,
    screenSecurity: 'off',
    backgroundLockMinutes: 0,
    encryptionKeyTimeoutMinutes: 5,
    androidShareTargetMode: 'journal',
    androidShareImmediate: false,
    androidBackgroundCheckEnabled: true,
    androidBackgroundCheckMinutes: 60,
    androidAgentServiceEnabled: true,
    androidNativeSpellcheck: true,
    androidReminderRingtoneUri: '',
    androidReminderRingtoneTitle: '',
    androidAlarmRingtoneUri: '',
    androidAlarmRingtoneTitle: '',
    androidSafTreeUri: '',
    androidSafFolderName: '',
    ...overrides,
  };
}

/** An agent's proposed change as Rust reads it: left-out keys take their zero values. */
const mockProposedChange = (c: AgentProposedChangeInput): AgentProposedChange => ({
  id: c.id,
  pageId: c.pageId,
  title: c.title,
  action: c.action ?? '',
  before: c.before ?? '',
  after: c.after ?? '',
  addedLines: c.addedLines ?? 0,
  removedLines: c.removedLines ?? 0,
  summary: c.summary ?? '',
  status: c.status ?? '',
});

/** An agent's question card as Rust reads it: left-out keys take their zero values. */
const mockQuestionCard = (q: AgentQuestionCardInput): AgentQuestionCard => ({
  ...q,
  options: q.options ?? [],
  allowCustom: q.allowCustom ?? false,
});

/** The fields of a tab's target that Rust `same_target` (brulion-app-shell) compares; `blockId`
 * and the origin fields are not part of a tab's identity. */
const TAB_TARGET_IDENTITY = [
  'destination',
  'pageId',
  'threadId',
  'project',
  'tag',
  'date',
  'canvasId',
  'baseId',
  'filePath',
  'url',
  'extensionId',
  'viewId',
] as const satisfies ReadonlyArray<keyof NavigateTarget>;

function sameTabTarget(a: NavigateTarget, b: NavigateTarget): boolean {
  // `?? undefined` folds a JSON `null` into "absent", as serde reads both as `None`.
  return TAB_TARGET_IDENTITY.every((key) => (a[key] ?? undefined) === (b[key] ?? undefined));
}

/** Rust `destination_label(DestinationKind::Journal, language)`: the fallback journal tab's title. */
const JOURNAL_TAB_TITLE: Record<UiLanguage, string> = {
  en: 'Journal',
  pl: 'Dziennik',
  de: 'Tagebuch',
};

/**
 * What a locked shell answers (`is_rpc_allowed_while_locked` in the shell's `shell.rs`), besides
 * `widgets.snapshot` when its locked form is asked for.
 */
const ANSWERED_WHILE_LOCKED: ReadonlySet<RpcMethodName> = new Set<RpcMethodName>([
  'lock.status',
  'lock.unlock',
  'lock.lock',
  'lock.activity',
  'app.bootstrap',
  'theme.getCssVariables',
  'settings.get',
  'vault.status',
]);

export function createMockTransport(options: MockTransportOptions = {}): RpcTransport {
  const listeners = new Set<(event: ShellEvent) => void>();

  const emit = (event: ShellEvent) => {
    for (const listener of listeners) {
      listener(event);
    }
  };

  let settings: AppSettingsSnapshot = mockAppSettings({
    language: options.language ?? 'pl',
    dark: options.dark ?? true,
    outlineStyle: options.outlineStyle ?? 'dots',
    themeMode: options.dark !== undefined ? (options.dark ? 'dark' : 'light') : 'system',
  });


  let mockVaultConfig = {
    journalsFolder: 'journals',
    journalFileFormat: 'yyyy-MM-dd',
    journalTemplate: 'templates/journal.md',
    weeklyFolder: 'journals',
    weeklyFileFormat: "yyyy-'W'ww",
    weeklyTemplate: 'templates/weekly.md',
    monthlyFolder: 'journals',
    monthlyFileFormat: 'yyyy-MM',
    monthlyTemplate: 'templates/monthly.md',
    templatesFolder: 'templates',
    attachmentsFolder: 'assets',
    newPagesFolder: '',
    defaultReminderTime: '09:00',
    weekStartsOn: 1,
    journalMode: 'outline' as 'outline' | 'document',
    pageMode: 'document' as 'outline' | 'document',
    saveObsidianSettings: false,
    followsOutsideLinks: false,
    skippedOutsideLinks: false,
    adoptedFromObsidian: [] as string[],
    warnings: [] as string[],
    journalPreview: 'journals/2026-12-09.md',
    weeklyPreview: 'journals/2026-W50.md',
    monthlyPreview: 'journals/2026-12.md',
  };

  const DEFAULT_MOCK_RAIL_IDS = [
    'journals',
    'calendar',
    'tasks',
    'habits',
    'gym',
    'flashcards',
    'allPages',
    'tags',
    'graph',
    'search',
  ];
  const DEFAULT_MOCK_PANEL_IDS = ['pages', 'favorites', 'recent'];
  const DEFAULT_MOCK_MORE_IDS = [
    'favorite',
    'rename',
    'move',
    'history',
    'find',
    'replace',
    'newTab',
    'newWindow',
    'splitView',
    'sidePanel',
    'otherApp',
    'reveal',
    'qrCode',
    'pictureText',
    'addProperty',
    'ignoreTasks',
    'noteMode',
    'noteOptions',
    'notifications',
    'importNotes',
    'trash',
  ];
  const DEFAULT_MOCK_BOTTOM_TABS = ['journals', 'calendar', 'tasks', 'search', 'allPages'];

  const buildMockLayoutDsl = (layout: {
    railItems: Array<{ id: string; visible: boolean; separatorAfter?: boolean }>;
    sidebarSections: Array<{ id: string; visible: boolean }>;
    tabBar: boolean;
    moreHidden: string[];
    bottomNavTabs: string[];
  }) => {
    const railParts = layout.railItems.flatMap((item) => {
      const base = item.visible ? item.id : `-${item.id}`;
      return item.separatorAfter ? [base, '|'] : [base];
    });
    const panelParts = layout.sidebarSections.map((s) => (s.visible ? s.id : `-${s.id}`));
    const lines = [
      `#rail(${railParts.join(', ')})`,
      `#panel(${panelParts.join(', ')})`,
      `#tabs(${layout.tabBar ? 'bar' : '-bar'})`,
    ];
    if (layout.moreHidden.length > 0) {
      lines.push(`#more(${layout.moreHidden.map((id) => `-${id}`).join(', ')})`);
    }
    lines.push(`#bottom(${layout.bottomNavTabs.slice(0, 5).join(', ')})`);
    return `${lines.join('\n')}\n`;
  };

  const createDefaultMockLayout = () => {
    const base = {
      sidebarHidden: false,
      sidebarSections: DEFAULT_MOCK_PANEL_IDS.map((id) => ({ id, visible: true, separatorAfter: false })),
      railItems: DEFAULT_MOCK_RAIL_IDS.map((id) => ({ id, visible: true, separatorAfter: false })),
      railExpands: true,
      bottomNavTabs: [...DEFAULT_MOCK_BOTTOM_TABS],
      moreHidden: [] as string[],
      tabBar: true,
      layoutFollowsNotebook: true,
      warnings: [] as string[],
      availableMoreIds: [...DEFAULT_MOCK_MORE_IDS],
      maxBottomTabs: 5,
    };
    return { ...base, dslText: buildMockLayoutDsl(base) };
  };

  let mockLayout = createDefaultMockLayout();
  const mockExtSources = new Map<string, string>();
  const mockExtApprovals = new Map<string, { hash: string; source: string }>();
  const mockExtSettings = new Map<string, Record<string, unknown>>();
  let mockQuestionSerial = 1;
  /** What the menu item of an extension waits to hear, as the shell's `ext_waiting_command`. */
  let mockQuestion:
    | { serial: number; asks: 'habit' }
    | { serial: number; asks: 'exercise' }
    | { serial: number; asks: 'set'; exercise: string }
    | null = null;
  const mockUserMacros: Array<{
    id: string;
    name: string;
    trigger: string;
    body: string;
    description: string;
    builtIn: boolean;
    updatedAtMs: number;
  }> = [
    {
      id: 'builtin-today',
      name: 'Today’s date',
      trigger: 'today',
      body: '{{date}}',
      description: 'Inserts current ISO date (YYYY-MM-DD)',
      builtIn: true,
      updatedAtMs: 0,
    },
    {
      id: 'builtin-now',
      name: 'Date & time',
      trigger: 'now',
      body: '{{date}} {{time}}',
      description: 'Inserts current timestamp',
      builtIn: true,
      updatedAtMs: 0,
    },
    {
      id: 'builtin-meeting',
      name: 'Meeting notes',
      trigger: 'meeting',
      body: '## Meeting: {{args}} ({{date}})\n- Attendees: \n- Decisions:\n  - \n- [ ] Follow-up',
      description: 'Quick meeting section template',
      builtIn: true,
      updatedAtMs: 0,
    },
    {
      id: 'builtin-review',
      name: 'Daily review',
      trigger: 'daily-review',
      body: '### Review {{date}}\n- Key win: {{arg1}}\n- Learned: \n- Tomorrow’s priority: ',
      description: 'Short end-of-day journal reflection',
      builtIn: true,
      updatedAtMs: 0,
    },
  ];
  const mockHash = (src: string): string => {
    let h = 2166136261;
    for (let i = 0; i < src.length; i += 1) {
      h ^= src.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    return `mock-${(h >>> 0).toString(16).padStart(8, '0')}`;
  };
  // Mirrors `extensions_m9b.rs`: the rows are what each built-in plugin's manifest declares
  // (`settings`), the only keys its `brulion.setting` reads; other extensions are refused.
  type MockSettingRow = {
    key: string;
    kind: 'heading' | 'toggle' | 'number' | 'text' | 'choice';
    label: string;
    description: string;
    placeholder: string;
    unit: string;
    value: unknown;
    defaultValue: unknown;
    min?: number;
    max?: number;
    step?: number;
    choices: Array<{ value: string; label: string }>;
  };
  const mockSettingsCid = (extId: string) =>
    extId === 'ext-gym' || extId === 'gym'
      ? 'silownia'
      : extId === 'ext-habits'
        ? 'nawyki'
        : extId === 'ext-flashcards'
          ? 'fiszki'
          : extId === 'ext-assistant'
            ? 'asystent'
            : extId;
  const mockDeclaredSettings = (cid: string): { title: string; rows: MockSettingRow[] } => {
    if (cid === 'silownia') {
      return {
        title: 'Gym',
        rows: [
          { key: 'rest', kind: 'number', label: 'Rest between sets', description: 'When neither the exercise, the workout nor the plan gives one in a rest:: property.', placeholder: '', unit: 's', value: 120, defaultValue: 120, step: 15, choices: [] },
          { key: 'unit', kind: 'choice', label: 'Weight unit', description: 'Body weight and volume in this unit; the weight of a line that names no unit too.', placeholder: '', unit: '', value: 'kg', defaultValue: 'kg', choices: [{ value: 'kg', label: 'kg' }, { value: 'lb', label: 'lb' }] },
        ],
      };
    }
    if (cid === 'asystent') {
      return {
        title: 'AI assistant',
        rows: [
          { key: 'fewerTools', kind: 'toggle', label: 'Fewer tools for small models', description: '', placeholder: '', unit: '', value: false, defaultValue: false, choices: [] },
        ],
      };
    }
    if (cid === 'nawyki') return { title: 'Habits', rows: [] };
    if (cid === 'fiszki') return { title: 'Flashcards', rows: [] };
    throw new RpcCallError(
      `Only the built-in extensions’ settings can be changed here, not those of “${cid}”.`,
      'unsupported',
    );
  };
  const mockSettingRowsFor = (extId: string) => {
    const cid = mockSettingsCid(extId);
    const { title, rows } = mockDeclaredSettings(cid);
    const saved = mockExtSettings.get(cid) ?? {};
    return {
      extensionId: cid,
      title,
      rows: rows.map((r) => ({ ...r, value: r.key in saved ? saved[r.key] : r.defaultValue })),
    };
  };
  const mockCheckSetting = (extId: string, key: string, value: unknown) => {
    const cid = mockSettingsCid(extId);
    const { title, rows } = mockDeclaredSettings(cid);
    const row = rows.find((r) => r.key === key && r.kind !== 'heading');
    if (!row) throw new RpcCallError(`“${key}” is not a setting of ${title}.`, 'invalid_params');
    if (value === null) return;
    const fits =
      row.kind === 'number'
        ? typeof value === 'number' && Number.isFinite(value)
          && (row.min === undefined || value >= row.min) && (row.max === undefined || value <= row.max)
        : row.kind === 'toggle'
          ? typeof value === 'boolean'
          : row.kind === 'choice'
            ? row.choices.some((c) => c.value === value)
            : typeof value === 'string';
    if (!fits) throw new RpcCallError(`${row.label}: the value does not fit this setting.`, 'invalid_params');
  };
  const mockInstalledSemantic = new Set<string>();
  const mockInstalledWhisper = new Set<string>();
  let mockSemanticIndexed = 0;
  let mockOcrIndexed = 0;

  let mockSpellEnabled = true;
  let mockSpellLangs: string[] = ['en', 'pl', 'de'];
  const mockSpellDict = new Set<string>();
  const mockSpellIgnored = new Set<string>();
  const mockCheckSpellText = (
    text: string,
  ): Array<{ from: number; to: number; word: string }> => {
    const known = new Set<string>([
      'hello',
      'world',
      'brulion',
      'note',
      'notes',
      'page',
      'task',
      'tasks',
      'project',
      'today',
      'tomorrow',
      'plan',
      'kitchen',
      'call',
      'dentist',
      'quick',
      'brown',
      'fox',
      'the',
      'and',
      'for',
      'with',
      'this',
      'that',
      'from',
      'have',
      'notatka',
      'zadanie',
      'dziennik',
      'strona',
      'projekt',
      'dziś',
      'jutro',
      'aufgabe',
      'notiz',
      'heute',
      ...mockSpellDict,
      ...mockSpellIgnored,
    ]);
    const marks: Array<{ from: number; to: number; word: string }> = [];
    if (mockSpellEnabled && text) {
      const re = /\b([A-Za-zÀ-ž]{3,})\b/g;
      let m: RegExpExecArray | null;
      while ((m = re.exec(text)) !== null) {
        const word = m[1]!;
        const lower = word.toLowerCase();
        if (!known.has(lower) && /^[a-z]+$/i.test(word)) {
          marks.push({ from: m.index, to: m.index + word.length, word });
        }
      }
    }
    return marks;
  };
  let mockSavedSearches: Array<{
    id: string;
    name: string;
    query: string;
    semantic: boolean;
    createdAt: string;
  }> = [
    {
      id: 'ss-open-rust',
      name: 'Rust tasks',
      query: 'tag:rust',
      semantic: false,
      createdAt: '2026-12-07',
    },
  ];

  let vaultOpen = true;
  let vaultPath = '~/Brulion';
  let vaultName = 'Brulion roboczy';
  let isDocsVault = false;
  let previousUserVaultPath: string | null = '~/Brulion';
  let savedUserPages: Map<string, PageDetail> | null = null;
  const recentVaults: RecentVault[] = [
    { name: 'Brulion roboczy', path: '~/Brulion', lastOpened: 'dziś', syncLabel: 'Syncthing' },
    { name: 'Notatki prywatne', path: '~/Dokumenty/Prywatne', lastOpened: '3 dni temu', syncLabel: 'Lokalny' },
  ];

  let syncStatus: SyncStatus = {
    state: 'synced',
    lastSyncedAt: '13:20',
    conflictCount: 0,
    provider: 'Syncthing',
  };

  const nextAlarm: UpcomingReminder = {
    id: 'rem-1',
    title: 'Sprawdzić połączenie RPC w Tauri v2',
    time: '17:30',
    countdown: 'za 4 godz.',
    isAlarm: true,
    pageId: 'journal-2026-12-07',
    blockId: 'j-today-2',
  };

  const pages = new Map<string, PageDetail>();
  interface UndoSnapshot {
    blocks: EditorBlock[];
    content: string;
    mode: NoteMode;
  }
  const undoStacks = new Map<string, UndoSnapshot[]>();
  const redoStacks = new Map<string, UndoSnapshot[]>();

  let replaceUndo: { token: string; pages: { before: PageDetail; after: string }[] } | null = null;

  const pushUndoSnapshot = (page: PageDetail) => {
    const stack = undoStacks.get(page.id) ?? [];
    stack.push({
      blocks: cloneBlocks(page.blocks),
      content: page.content,
      mode: page.mode,
    });
    if (stack.length > 50) {
      stack.shift();
    }
    undoStacks.set(page.id, stack);
    redoStacks.set(page.id, []);
  };

  const seedPage = (detail: Omit<PageDetail, 'content'> & { content?: string }) => {
    const normalizedBlocks = recomputeBlockMeta(detail.blocks, true);
    pages.set(detail.id, {
      ...detail,
      blocks: normalizedBlocks,
      content: detail.content ?? blocksToMarkdown(normalizedBlocks),
    });
  };

  seedPage({
    id: 'journal-2026-12-07',
    title: 'poniedziałek, 7 grudnia 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '13:22',
    properties: [{ key: 'dzień', value: '2026-12-07' }],
    tags: ['design', 'tauri', 'rust'],
    blocks: [
      {
        id: 'j-today-1',
        indent: 0,
        text: 'Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.',
        links: ['Nocny 2 — założenia'],
        tags: ['design'],
        hasChildren: true,
        collapsed: false,
        ticks: [{ kind: 'edit', label: 'edytujesz', description: 'Editing this block' }],
      },
      {
        id: 'j-today-1a',
        indent: 1,
        text: 'Sprawdzić, że wszystkie panele rozdzielają się odcieniem bez linii 1 px.',
        tags: ['design'],
      },
      {
        id: 'j-today-2',
        indent: 0,
        text: 'Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]]',
        isTask: true,
        done: false,
        reminder: '17:30',
        links: ['Architektura Tauri'],
        tags: ['rust', 'tauri'],
        ticks: [
          {
            kind: 'reminder',
            label: '17:30',
            description: 'Alarm at 17:30: Sprawdzić połączenie RPC w Tauri v2',
            targetId: 'rem-1',
          },
        ],
      },
      {
        id: 'j-today-3',
        indent: 0,
        text: 'Domknąć kontrast etykiet marginesu w obu trybach',
        isTask: true,
        done: false,
        due: 'nd 6 gru',
        overdue: true,
        tags: ['design'],
        ticks: [
          {
            kind: 'overdue',
            label: '−1 d',
            description: 'Overdue task by 1 day',
            targetId: 'task-1',
          },
        ],
      },
      {
        id: 'j-today-4',
        indent: 0,
        text: 'Agent przygotował mapę `--brulion-*` z `brulion-app-ui::palette` #rust',
        tags: ['rust'],
        ticks: [
          {
            kind: 'agent',
            label: 'agent',
            description: 'Updated by coding agent in brulion',
            targetId: 'thread-1',
          },
        ],
      },
    ],
  });

  seedPage({
    id: 'journal-2026-12-06',
    title: 'niedziela, 6 grudnia 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: 'wczoraj',
    properties: [{ key: 'dzień', value: '2026-12-06' }],
    tags: ['notatki', 'czytanie'],
    blocks: [
      {
        id: 'j-yest-1',
        indent: 0,
        text: 'Spokojna sesja czytania i porządkowania [[Lektury i szkice]] #czytanie',
        links: ['Lektury i szkice'],
        tags: ['czytanie'],
      },
      {
        id: 'j-yest-2',
        indent: 0,
        text: 'Zestawienie wymagań do [[Plan wydania 0.35]]',
        links: ['Plan wydania 0.35'],
        hasChildren: true,
        collapsed: true,
        hiddenCount: 2,
      },
      {
        id: 'j-yest-2a',
        indent: 1,
        text: 'Skróty klawiszowe konspektu i zawężanie widoku bloku',
      },
      {
        id: 'j-yest-2b',
        indent: 1,
        text: 'Kopie zapasowe, import/eksport i widok rozszerzeń',
      },
    ],
  });

  seedPage({
    id: 'journal-2026-12-04',
    title: 'piątek, 4 grudnia 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '4 gru',
    properties: [{ key: 'dzień', value: '2026-12-04' }],
    tags: ['sync'],
    blocks: [
      {
        id: 'j-fri-1',
        indent: 0,
        text: 'Test synchronizacji na urządzeniu mobilnym bez konfliktów #sync',
        tags: ['sync'],
      },
    ],
  });

  seedPage({
    id: 'page-nocny2',
    title: 'Nocny 2 — założenia',
    folderId: 'folder-projects',
    folderName: 'Projekty',
    mode: 'outline',
    favorite: true,
    updatedAt: 'dziś 11:40',
    properties: [
      { key: 'status', value: 'aktywny' },
      { key: 'obszar', value: 'interfejs' },
      { key: 'kontrast', value: 'WCAG AA 4.5:1' },
    ],
    tags: ['design', 'design/nocny2'],
    blocks: [
      {
        id: 'p-n2-1',
        indent: 0,
        text: '## Jedno ciepłe światło i żywy margines',
        tags: ['design'],
      },
      {
        id: 'p-n2-2',
        indent: 0,
        text: 'Prawdziwa czerń pod treścią notatki (`#000000`), a pięć stopni powierzchni rozdziela panele bez linii 1 px.',
        blockId: 'nocny-surfaces',
        hasChildren: true,
        collapsed: false,
        ticks: [{ kind: 'edit', label: 'edytujesz', description: 'Editing this block' }],
      },
      {
        id: 'p-n2-3',
        indent: 1,
        text: 'Trzy głosy typografii: Literata do czytania, Inter do obsługi, JetBrains Mono do liczb i dat.',
      },
      {
        id: 'p-n2-4',
        indent: 0,
        text: '## Powiązane dokumenty',
      },
      {
        id: 'p-n2-5',
        indent: 0,
        text: 'Kontrakt powłoki opisany w [[Architektura Tauri]] oraz harmonogram w [[Plan wydania 0.35]] #design/nocny2',
        links: ['Architektura Tauri', 'Plan wydania 0.35'],
        tags: ['design/nocny2'],
      },
    ],
  });

  seedPage({
    id: 'page-tauri',
    title: 'Architektura Tauri',
    folderId: 'folder-projects',
    folderName: 'Projekty',
    mode: 'outline',
    favorite: true,
    updatedAt: 'dziś 10:15',
    properties: [
      { key: 'backend', value: 'Rust 2024' },
      { key: 'frontend', value: 'React 19 + Vite' },
    ],
    tags: ['rust', 'tauri'],
    blocks: [
      {
        id: 'p-t-1',
        indent: 0,
        text: '## Zero duplikacji logiki biznesowej',
      },
      {
        id: 'p-t-2',
        indent: 0,
        text: 'Całe parsowanie Markdown, indeksowanie, zadania, kalendarz, szyfrowanie i AI działają w crate’ach `brulion-*` #rust',
        tags: ['rust'],
      },
      {
        id: 'p-t-3',
        indent: 0,
        text: '## Kontrakt RPC i zdarzeń',
      },
      {
        id: 'p-t-4',
        indent: 0,
        text: 'Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event` — patrz też [[Nocny 2 — założenia]] #tauri',
        links: ['Nocny 2 — założenia'],
        tags: ['tauri'],
        ticks: [
          {
            kind: 'agent',
            label: 'agent',
            description: 'Checked against brulion-app-ui palette.rs',
            targetId: 'thread-1',
          },
        ],
      },
    ],
  });

  seedPage({
    id: 'page-release',
    title: 'Plan wydania 0.35',
    folderId: 'folder-projects',
    folderName: 'Projekty',
    mode: 'outline',
    favorite: false,
    updatedAt: 'wczoraj',
    properties: [
      { key: 'cel', value: 'Faza 9 M1A' },
      { key: 'gałąź', value: 't3/rust-phase9-web-foundation' },
    ],
    tags: ['wydanie', 'rust'],
    blocks: [
      {
        id: 'p-r-1',
        indent: 0,
        text: '## Kamień milowy 1A',
      },
      {
        id: 'p-r-2',
        indent: 0,
        text: 'Zweryfikować bundlowanie 12 fontów UI w Vite',
        isTask: true,
        done: false,
        due: 'sob 5 gru',
        overdue: true,
        tags: ['tauri'],
        ticks: [{ kind: 'overdue', label: '−2 d', description: 'Overdue task by 2 days' }],
      },
      {
        id: 'p-r-3',
        indent: 0,
        text: 'Uruchomić `npm run check && npm run build` w CI #wydanie',
        isTask: true,
        done: false,
        tags: ['wydanie'],
      },
    ],
  });

  seedPage({
    id: 'page-books',
    title: 'Lektury i szkice',
    folderId: 'folder-notes',
    folderName: 'Notatki',
    mode: 'document',
    favorite: false,
    updatedAt: '3 gru',
    properties: [{ key: 'temat', value: 'typografia' }],
    tags: ['czytanie', 'notatki'],
    blocks: [
      {
        id: 'p-b-1',
        indent: 0,
        text: '## Notatki z lektury o składzie tekstu',
      },
      {
        id: 'p-b-2',
        indent: 0,
        text: 'Szerokość kolumny 680 px daje około 70–85 znaków w wierszu i pozwala czytać bez zmęczenia oczu #czytanie #notatki',
        tags: ['czytanie', 'notatki'],
      },
    ],
  });

  seedPage({
    id: 'page-template-daily',
    title: 'Szablon dnia',
    folderId: 'folder-templates',
    folderName: 'Szablony',
    mode: 'outline',
    favorite: false,
    updatedAt: '1 gru',
    properties: [{ key: 'typ', value: 'szablon' }],
    tags: ['notatki'],
    blocks: [
      { id: 'p-tpl-1', indent: 0, text: '## Priorytety na dziś' },
      { id: 'p-tpl-2', indent: 0, text: 'Jedno najważniejsze zadanie', isTask: true, done: false },
      { id: 'p-tpl-3', indent: 0, text: '## Notatki robocze' },
    ],
  });

  let tasks: TaskItem[] = [
    {
      id: 'task-1',
      text: 'Domknąć kontrast etykiet marginesu w obu trybach',
      done: false,
      status: 'todo',
      section: 'overdue',
      dueLabel: 'nd 6 gru, zaległe',
      overdue: true,
      priority: 'high',
      tags: ['design'],
      pageId: 'journal-2026-12-07',
      pageTitle: 'poniedziałek, 7 grudnia 2026',
    },
    {
      id: 'task-2',
      text: 'Zweryfikować bundlowanie 12 fontów UI w Vite',
      done: false,
      status: 'todo',
      section: 'overdue',
      dueLabel: 'sob 5 gru, zaległe',
      overdue: true,
      tags: ['tauri'],
      pageId: 'page-release',
      pageTitle: 'Plan wydania 0.35',
    },
    {
      id: 'task-3',
      text: 'Sprawdzić połączenie RPC w Tauri v2',
      done: false,
      status: 'todo',
      section: 'today',
      dueLabel: 'dziś',
      reminderLabel: '17:30',
      priority: 'high',
      tags: ['rust', 'tauri'],
      pageId: 'journal-2026-12-07',
      pageTitle: 'poniedziałek, 7 grudnia 2026',
    },
    {
      id: 'task-4',
      text: 'Przejrzeć wątek agenta w projekcie brulion',
      done: false,
      status: 'todo',
      section: 'today',
      dueLabel: 'dziś',
      tags: ['agenci'],
      pageId: 'page-tauri',
      pageTitle: 'Architektura Tauri',
    },
    {
      id: 'task-5',
      text: 'Napisać notatkę o synchronizacji WebDAV',
      done: false,
      status: 'todo',
      section: 'tomorrow',
      dueLabel: 'wt 8 gru',
      tags: ['sync'],
      pageId: 'page-release',
      pageTitle: 'Plan wydania 0.35',
    },
    {
      id: 'task-6',
      text: 'Porządek w tagach i linkach zwrotnych',
      done: false,
      status: 'todo',
      section: 'thisWeek',
      dueLabel: 'czw 10 gru',
      recurrenceLabel: 'Co tydzień',
      tags: ['notatki'],
      pageId: 'page-books',
      pageTitle: 'Lektury i szkice',
    },
    {
      id: 'task-7',
      text: 'Szkic mobilnego paska narzędzi edytora',
      done: false,
      status: 'todo',
      section: 'later',
      dueLabel: 'pon 14 gru',
      tags: ['design'],
      pageId: 'page-nocny2',
      pageTitle: 'Nocny 2 — założenia',
    },
    {
      id: 'task-8',
      text: 'Zmapować zmienne CSS z brulion-app-ui::palette',
      done: true,
      status: 'done',
      section: 'today',
      dueLabel: 'dziś',
      tags: ['rust', 'design'],
      pageId: 'page-nocny2',
      pageTitle: 'Nocny 2 — założenia',
    },
  ];

  let calendarItems: CalendarItem[] = [
    {
      id: 'cal-1',
      date: '2026-12-05',
      title: 'Zweryfikować bundlowanie 12 fontów UI',
      kind: 'overdue',
      pageId: 'page-release',
    },
    {
      id: 'cal-2',
      date: '2026-12-06',
      title: 'Domknąć kontrast etykiet marginesu',
      kind: 'overdue',
      pageId: 'journal-2026-12-07',
    },
    {
      id: 'cal-3',
      date: '2026-12-07',
      time: '10:00',
      title: 'Przegląd projektu Nocny 2',
      kind: 'event',
      pageId: 'page-nocny2',
    },
    {
      id: 'cal-4',
      date: '2026-12-07',
      time: '17:30',
      title: 'Sprawdzić połączenie RPC w Tauri v2',
      kind: 'alarm',
      pageId: 'journal-2026-12-07',
    },
    {
      id: 'cal-5',
      date: '2026-12-08',
      time: '09:00',
      title: 'Notatka o synchronizacji WebDAV',
      kind: 'reminder',
      pageId: 'page-release',
    },
    {
      id: 'cal-6',
      date: '2026-12-10',
      time: '14:00',
      title: 'Porządek w tagach i linkach',
      kind: 'task',
      pageId: 'page-books',
    },
    {
      id: 'cal-7',
      date: '2026-12-14',
      time: '11:00',
      title: 'Szkic mobilnego paska narzędzi',
      kind: 'event',
      pageId: 'page-nocny2',
    },
  ];

  const devices: LinkedDevice[] = [
    { id: 'dev-1', name: 'laptop-biuro', kind: 'laptop', online: true, runningCount: 1, waitingCount: 0 },
    { id: 'dev-2', name: 'telefon', kind: 'phone', online: false, runningCount: 0, waitingCount: 0 },
  ];

  const threads: AgentThread[] = [
    {
      id: 'thread-1',
      title: 'Mapowanie tokenów Nocny 2 do zmiennych CSS',
      project: 'brulion',
      branch: 't3/rust-phase9-web-foundation',
      model: 'Claude Sonnet',
      mode: 'build',
      state: 'waiting',
      updatedAgo: '2 min',
      updatedAtMs: Date.UTC(2026, 11, 7, 9, 5),
      unread: true,
      changedFilesCount: 3,
      messages: [
        {
          id: 'm-1',
          role: 'user',
          text: 'Sprawdź zgodność zmiennych `--brulion-*` z `palette.rs` i zweryfikuj budowanie fontów.',
          timestamp: '13:16',
        },
        {
          id: 'm-2',
          role: 'assistant',
          text: 'Zweryfikowałem wszystkie role kolorów w `brulion-app-ui::palette::css_variables()` dla `nocny2` i `papier2`. Zanim uruchomię zestaw testów, potrzebuję zgody na wykonanie polecenia.',
          timestamp: '13:18',
          workLog: 'Przeczytano 3 pliki · zmieniono 3 pliki',
          changedFiles: ['web/src/styles/tokens.css', 'web/src/styles/fonts.css', 'web/vite.config.ts'],
          plan: [
            { id: 's1', label: 'Porównać nazwy zmiennych z palette.rs', status: 'done' },
            { id: 's2', label: 'Uruchomić walidację typów i testy w web/', status: 'waiting' },
            { id: 's3', label: 'Sprawdzić wygenerowane 12 plików TTF', status: 'pending' },
          ],
          approval: {
            id: 'appr-1',
            summary: 'Agent chce uruchomić polecenie',
            reason: 'Weryfikacja TypeScript, oxlint oraz Vitest przed zatwierdzeniem zmian.',
            command: 'npm run check && npm run build',
          },
        },
      ],
    },
    {
      id: 'thread-2',
      title: 'Podsumowanie notatek z tygodnia',
      project: 'Notatki',
      model: 'Gemini Pro',
      mode: 'notes',
      state: 'working',
      updatedAgo: 'teraz',
      updatedAtMs: Date.UTC(2026, 11, 7, 9, 10),
      changedFilesCount: 0,
      messages: [
        {
          id: 'm-3',
          role: 'user',
          text: 'Zbierz otwarte decyzje z ostatnich wpisów w dzienniku i strony Nocny 2.',
          timestamp: '13:21',
        },
        {
          id: 'm-4',
          role: 'assistant',
          text: 'Analizuję wpisy z 4–7 grudnia oraz notatkę `Nocny 2 — założenia`. Najważniejsze wątki to kontrast etykiet na marginesie i kontrakt RPC pod Tauri v2.',
          timestamp: '13:22',
          workLog: 'Przeczytano 4 strony',
        },
      ],
    },
    {
      id: 'thread-3',
      title: 'Przegląd kontraktu RPC dla WASM',
      project: 'brulion',
      branch: 'main',
      model: 'Claude Sonnet',
      mode: 'plan',
      state: 'idle',
      updatedAgo: '2 godz.',
      updatedAtMs: Date.UTC(2026, 11, 7, 9, 15),
      changedFilesCount: 1,
      messages: [
        {
          id: 'm-5',
          role: 'user',
          text: 'Zaproponuj minimalny interfejs transportu dla brulion-wasm.',
          timestamp: '11:10',
        },
        {
          id: 'm-6',
          role: 'assistant',
          text: 'Wystarczy synchroniczne lub asynchroniczne `rpc(method, paramsJson)` oraz `subscribe(listener)` zwracające funkcję wypisującą.',
          timestamp: '11:11',
          workLog: 'Pracował przez 14 s · przeczytano 2 pliki',
        },
      ],
    },
  ];

  let tabs: TabItem[] = [
    { id: 'tab-journal', title: 'Dziennik', target: { destination: 'journal' } },
    {
      id: 'tab-nocny2',
      title: 'Nocny 2 — założenia',
      target: { destination: 'page', pageId: 'page-nocny2' },
    },
  ];
  let activeTabId = 'tab-journal';
  let recentCommandIds: string[] = ['go-tasks', 'toggle-theme'];
  let idCounter = 100;
  const customFolders: Array<{ id: string; name: string; path: string }> = [];

  const validateRelativeFolderPath = (raw: string): string => {
    const trimmed = raw.trim();
    if (trimmed.startsWith('/') || trimmed.startsWith('\\')) {
      throw new Error('Folder path must be relative to the vault root');
    }
    const unified = trimmed.replace(/\\/g, '/');
    const segments = unified
      .split('/')
      .map((s) => s.trim())
      .filter((s) => s.length > 0 && s !== '.');
    if (segments.some((s) => s === '..')) {
      throw new Error("Folder path cannot contain '..' segments");
    }
    if (segments.some((s) => s.startsWith('.'))) {
      throw new Error('Hidden folder names are not allowed');
    }
    return segments.join('/');
  };

  const resolveMockFolder = (rawFolderId: string): { id: string; name: string; path: string } => {
    const trimmed = rawFolderId.trim();
    const stripped = trimmed.startsWith('folder:') ? trimmed.slice('folder:'.length).trim() : trimmed;
    if (
      stripped === '' ||
      stripped === 'root' ||
      stripped === 'pages' ||
      stripped === 'folder-pages' ||
      stripped === 'folder-notes'
    ) {
      return { id: 'folder-notes', name: 'Notatki', path: '' };
    }
    if (stripped === 'folder-projects') {
      return { id: 'folder-projects', name: 'Projekty', path: 'Projekty' };
    }
    if (stripped === 'folder-journals' || stripped === 'journals') {
      return { id: 'folder-journals', name: 'Dziennik', path: 'journals' };
    }
    if (stripped === 'folder-templates' || stripped === 'templates') {
      return { id: 'folder-templates', name: 'Szablony', path: 'templates' };
    }
    const existing = customFolders.find((f) => f.id === stripped || f.path === stripped);
    if (existing) {
      return existing;
    }
    const normalized = validateRelativeFolderPath(stripped);
    if (!normalized) {
      return { id: 'folder-notes', name: 'Notatki', path: '' };
    }
    return { id: normalized, name: normalized, path: normalized };
  };

  let extensions: ExtensionSummary[] = [
    {
      id: 'ext-gym',
      name: 'Siłownia',
      description: 'Dziennik treningów, serie, ciężary i historia progresu w notatkach.',
      enabled: true,
      builtIn: true,
      trusted: true,
      // As the plugins register them (rust/crates/brulion-wasm-plugins/builtin/commands.json).
      commands: [
        { id: 'start', title: 'Siłownia: zacznij trening' },
        { id: 'from-catalog', title: 'Siłownia: ćwiczenie z katalogu' },
        { id: 'weight', title: 'Siłownia: zapisz masę ciała' },
      ],
    },
    {
      id: 'ext-habits',
      name: 'Nawyki',
      description: 'Codzienne nawyki, ciągi dni i przegląd regularności w dzienniku.',
      enabled: true,
      builtIn: true,
      trusted: true,
      commands: [
        { id: 'tick', title: 'Nawyki: odhacz nawyk' },
        { id: 'add', title: 'Nawyki: dodaj nawyk' },
      ],
    },
    {
      id: 'ext-flashcards',
      name: 'Fiszki',
      description: 'Powtórki FSRS tworzone bezpośrednio z bloków notatek.',
      enabled: true,
      builtIn: true,
      trusted: true,
      commands: [],
    },
    {
      id: 'ext-assistant',
      name: 'Asystent',
      description: 'Szablony promptów, makra i skróty robocze dla agentów AI.',
      enabled: true,
      builtIn: true,
      trusted: true,
      commands: [],
    },
    {
      id: 'ext-notebook-scripts',
      name: 'Skrypty brulionu (Luau)',
      description: 'Własne rozszerzenia i makra użytkownika z folderu .brulion/extensions.',
      enabled: false,
      builtIn: false,
      trusted: false,
      commands: [{ id: 'reload-scripts', title: 'Przeładuj skrypty' }],
    },
  ];

  let backupsEnabled = true;
  let backupsFolder = '~/Brulion/.brulion-backups';
  let backupsKeep = 14;
  let backupsInterval: 'off' | 'daily' | 'weekly' = 'daily';
  let backupsSkipIfUnchanged = true;
  let backupsLastAt: string | undefined = '2026-12-07 03:00';
  let backupSeq = 0;
  let backups: BackupEntry[] = [
    {
      name: 'brulion-2026-12-07-0800.tar.zst',
      createdAt: '2026-12-07 08:00',
      sizeBytes: 4_821_504,
      complete: true,
    },
    {
      name: 'brulion-2026-12-06-2100.tar.zst',
      createdAt: '2026-12-06 21:00',
      sizeBytes: 4_790_272,
      complete: true,
    },
    {
      name: 'brulion-2026-12-05-2100.tar.zst',
      createdAt: '2026-12-05 21:00',
      sizeBytes: 4_712_448,
      complete: true,
    },
  ];

  const importFormats: IoFormatEntry[] = [
    {
      id: 'markdown',
      name: 'Markdown (.md)',
      extensions: ['.md', '.markdown'],
      description: 'Standardowe pliki Markdown z metadanymi YAML frontmatter.',
    },
    {
      id: 'obsidian',
      name: 'Obsidian Vault',
      extensions: ['.md', '.canvas'],
      description: 'Import folderu z wikilinkami, tagami oraz załącznikami.',
    },
    {
      id: 'logseq',
      name: 'Logseq Graph',
      extensions: ['.md', '.org'],
      description: 'Konspekt blokowy, zadania i wpisy dziennika.',
    },
    {
      id: 'enex',
      name: 'Evernote (.enex)',
      extensions: ['.enex'],
      description: 'Archiwum Evernote XML wraz z datami i tagami.',
    },
    {
      id: 'csv',
      name: 'CSV (.csv)',
      extensions: ['.csv', '.tsv'],
      description: 'Import arkuszy CSV/TSV z interaktywnym mapowaniem kolumn.',
    },
  ];

  const exportFormats: IoFormatEntry[] = [
    {
      id: 'markdown',
      name: 'Markdown (.md)',
      extensions: ['.md'],
      description: 'Czysty Markdown gotowy do repozytorium Git lub archiwizacji.',
    },
    {
      id: 'html',
      name: 'HTML (samodzielny)',
      extensions: ['.html'],
      description: 'Samodzielna strona HTML ze stylami Nocny 2 / Papier 2.',
    },
    {
      id: 'pdf',
      name: 'PDF do druku',
      extensions: ['.pdf'],
      description: 'Dokument PDF złożony w typografii Literata.',
    },
    {
      id: 'json',
      name: 'JSON (struktura bloków)',
      extensions: ['.json'],
      description: 'Pełny zrzut drzewa bloków, właściwości i powiązań.',
    },
  ];

  const seedProjects: Omit<CodeProjectSummary, 'openThreads'>[] = [
    {
      id: 'proj-brulion',
      name: 'brulion',
      path: '~/src/brulion',
      branch: 't3/rust-phase9-web-m2',
      dirtyCount: 3,
      worktreeCount: 2,
    },
    {
      id: 'proj-atrament',
      name: 'atrament-ui',
      path: '~/src/atrament-ui',
      branch: 'main',
      dirtyCount: 0,
      worktreeCount: 1,
    },
    {
      id: 'proj-notes',
      name: 'Notatki',
      path: '~/Brulion',
      branch: 'main',
      dirtyCount: 1,
      worktreeCount: 1,
    },
  ];

  // --- Wave 7A: Trash, History, Cleanup, Periodic & Templates state ---
  let trashRecords: { item: TrashItemDto; page?: PageDetail }[] = [
    {
      item: {
        trashPath: '.trash/Stary szkic (20261206-181500).md',
        originalPath: 'Stary szkic.md',
        title: 'Stary szkic',
        deletedAt: '2026-12-06 18:15',
        sizeBytes: 384,
      },
    },
  ];

  const historyStore = new Map<string, { entry: HistoryEntryDto; content: string }[]>();
  const recordPageHistory = (pageId: string, content: string, reason: string) => {
    const existing = historyStore.get(pageId) ?? [];
    if (existing[0]?.content === content) return;
    const snapId = `snap-${nextId('h')}`;
    existing.unshift({
      entry: {
        id: snapId,
        timestampMs: Date.now(),
        sizeBytes: content.length,
        reason,
      },
      content,
    });
    historyStore.set(pageId, existing.slice(0, 50));
  };

  historyStore.set('page-nocny2', [
    {
      entry: {
        id: 'snap-nocny2-2',
        timestampMs: Date.UTC(2026, 11, 7, 10, 45, 0),
        sizeBytes: 420,
        reason: 'edit',
      },
      content: [
        '## Jedno ciepłe światło i żywy margines',
        '- Prawdziwa czerń pod treścią notatki (`#000000`), pięć stopni powierzchni.',
        '  - Trzy głosy typografii: Literata, Inter i JetBrains Mono.',
        '## Powiązane dokumenty',
        '- Kontrakt powłoki opisany w [[Architektura Tauri]] #design/nocny2',
      ].join('\n'),
    },
    {
      entry: {
        id: 'snap-nocny2-1',
        timestampMs: Date.UTC(2026, 11, 6, 19, 10, 0),
        sizeBytes: 245,
        reason: 'edit',
      },
      content: [
        '## Jedno ciepłe światło',
        '- Wstępny szkic palety Nocny 2 z akcentem koralowym.',
        '- Brak obramowań 1 px — wyłącznie stopnie powierzchni.',
      ].join('\n'),
    },
  ]);

  const cleanupOrphanAttachments: CleanupItemDto[] = [
    {
      path: 'attachments/nieuzywany-zrzut.png',
      title: 'nieuzywany-zrzut.png',
      kind: 'attachment',
      sizeBytes: 48240,
    },
  ];

  const periodicEntries: PeriodicNoteSummary[] = [
    {
      period: 'weekly',
      date: '2026-11-30',
      label: 'Tydzień 49 (30 listopada – 6 grudnia 2026)',
      path: 'journals/2026-W49.md',
      exists: true,
      pageId: 'journals/2026-W49.md',
    },
    {
      period: 'monthly',
      date: '2026-11-01',
      label: 'Listopad 2026',
      path: 'journals/2026-11.md',
      exists: true,
      pageId: 'journals/2026-11.md',
    },
  ];

  seedPage({
    id: 'journals/2026-W49.md',
    title: 'Tydzień 49 (30 listopada – 6 grudnia 2026)',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '6 gru',
    properties: [{ key: 'okres', value: 'weekly' }],
    tags: ['okresowe'],
    blocks: [
      { id: 'pw-49-1', indent: 0, text: 'Podsumowanie tygodnia 49: wdrożenie bloków bogatych.' },
    ],
  });

  seedPage({
    id: 'journals/2026-11.md',
    title: 'Listopad 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '30 lis',
    properties: [{ key: 'okres', value: 'monthly' }],
    tags: ['okresowe'],
    blocks: [
      { id: 'pm-11-1', indent: 0, text: 'Przegląd listopada: czysto-rustowa migracja powłoki.' },
    ],
  });

  const templateStore = new Map<string, { path: string; name: string; content: string }>([
    [
      'templates/Spotkanie.md',
      {
        path: 'templates/Spotkanie.md',
        name: 'Spotkanie',
        content: [
          '# {{title}}',
          '',
          '- Data: {{date}} {{time}} (tydzień {{week}}, {{month}})',
          '- Uczestnicy:',
          '- Ustalenia:',
          '- [ ] Dalsze kroki',
        ].join('\n'),
      },
    ],
    [
      'templates/Przeglad-projektu.md',
      {
        path: 'templates/Przeglad-projektu.md',
        name: 'Przegląd projektu',
        content: [
          '# {{title}}',
          '',
          '## Cel ({{month}})',
          '- Kluczowy rezultat na tydzień {{week}}',
          '',
          '## Ryzyka i decyzje',
          '- [ ] Zweryfikować założenia',
        ].join('\n'),
      },
    ],
  ]);

  // --- Wave 9: Natural-language dates, Vim mode, comments, theme pages & SVG drawings ---
  let mockVimMode = 'normal';
  let mockVimPending = '';

  const mockComments = new Map<string, CommentItemDto[]>([
    [
      'page-nocny2',
      [
        {
          id: 'cmt-seed-1',
          pageId: 'page-nocny2',
          author: 'Ania',
          body: 'Czy zostawiamy prawdziwą czerń #000000 w Nocny 2?',
          createdAt: '2026-12-07T10:15:00',
          quote: 'Prawdziwa czerń pod treścią notatki',
          resolved: false,
        },
        {
          id: 'cmt-seed-2',
          pageId: 'page-nocny2',
          author: 'Jan',
          body: 'Tak, z pięcioma stopniami powierzchni bez obramowań 1 px.',
          createdAt: '2026-12-07T10:22:00',
          parentId: 'cmt-seed-1',
          resolved: false,
        },
        {
          id: 'cmt-seed-3',
          pageId: 'page-nocny2',
          blockId: 'nocny-surfaces',
          author: 'Kasia',
          body: 'Sprawdzić kontrast pięciu stopni powierzchni na ekranie OLED i LCD — szczególnie żółć i szarości.',
          createdAt: '2026-12-07T11:05:00',
          quote: 'pięć stopni powierzchni',
          resolved: false,
        },
      ],
    ],
  ]);

  const buildMockCommentList = (pageId: string): CommentListResult => {
    const items = mockComments.get(pageId) ?? [];
    const rootById = new Map<string, string>();
    const threadsById = new Map<string, CommentThreadDto>();
    const threads: CommentThreadDto[] = [];
    for (const item of items) {
      const rootId = item.parentId ? rootById.get(item.parentId) : undefined;
      if (!rootId) {
        const thread: CommentThreadDto = {
          root: { ...item },
          replies: [],
          resolved: item.resolved,
        };
        rootById.set(item.id, item.id);
        threadsById.set(item.id, thread);
        threads.push(thread);
      } else {
        rootById.set(item.id, rootId);
        threadsById.get(rootId)?.replies.push({ ...item });
      }
    }
    return {
      pageId,
      openCount: threads.filter((th) => !th.resolved).length,
      threads,
    };
  };

  let activeThemePath: string | undefined;
  const mockThemePages: ThemePageDto[] = [
    {
      path: 'Motyw Sepia.md',
      pageId: 'Motyw Sepia.md',
      name: 'Sepia',
      description: 'Warm parchment & teal accent theme page',
      tokenCount: 5,
      issues: [],
      cssVariables: {
        '--brulion-accent': '#1f8a80',
        '--brulion-bg': '#14110c',
        '--brulion-bg-pane': '#1c1710',
        '--brulion-fg': '#f4ecd8',
        '--brulion-radius': '9px',
      },
    },
    {
      path: 'Motyw Nord.md',
      pageId: 'Motyw Nord.md',
      name: 'Nord Slate',
      description: 'Cool Nordic slate palette',
      tokenCount: 4,
      issues: [],
      cssVariables: {
        '--brulion-accent': '#88c0d0',
        '--brulion-bg': '#1b2029',
        '--brulion-bg-pane': '#232936',
        '--brulion-fg': '#eceff4',
      },
    },
  ];

  const mockDrawings = new Map<string, DrawingSceneDto>([
    [
      'assets/szkic-nocny2.svg',
      {
        path: 'assets/szkic-nocny2.svg',
        width: 800,
        height: 480,
        darkBacking: true,
        elements: [
          {
            id: 'drw-el-1',
            kind: 'rect',
            x: 60,
            y: 60,
            width: 220,
            height: 110,
            points: [],
            strokeColor: '#ff7a66',
            fillColor: '#261816',
            strokeWidth: 2,
          },
          {
            id: 'drw-el-2',
            kind: 'arrow',
            x: 280,
            y: 115,
            width: 140,
            height: 0,
            points: [
              { x: 280, y: 115, pressure: 0.5 },
              { x: 420, y: 115, pressure: 0.5 },
            ],
            strokeColor: '#9fc3e6',
            strokeWidth: 2,
          },
          {
            id: 'drw-el-3',
            kind: 'text',
            x: 84,
            y: 118,
            width: 170,
            height: 28,
            points: [],
            strokeColor: '#f5f5f7',
            strokeWidth: 3,
            text: 'Brulion SVG',
          },
        ],
        hash: 'drawing-1',
      },
    ],
    [
      'Szkic.excalidraw.md',
      {
        path: 'Szkic.excalidraw.md',
        width: 720,
        height: 440,
        darkBacking: false,
        elements: [
          {
            id: 'ex-1',
            kind: 'ellipse',
            x: 120,
            y: 90,
            width: 180,
            height: 110,
            points: [],
            strokeColor: '#1e1e1e',
            strokeWidth: 2,
          },
        ],
        hash: 'drawing-2',
      },
    ],
  ]);
  /** Each write of a drawing is a version of its own. */
  let mockDrawingVersion = 2;

  const cloneDrawingScene = (scene: DrawingSceneDto): DrawingSceneDto => ({
    ...scene,
    elements: scene.elements.map((el) => ({
      ...el,
      points: el.points.map((pt) => ({ ...pt })),
    })),
  });

  // --- Flashcards (FSRS) state ---
  let flashcardsReviewedToday = 3;
  let flashcardsSettings: FlashcardsSettingsDto = {
    newPerDay: 20,
    desiredRetention: 90,
    tags: ['flashcards', 'fiszki'],
    singleLineSeparator: '::',
    singleLineReversedSeparator: ':::',
    multilineSeparator: '?',
    multilineReversedSeparator: '??',
    multilineEndMarker: '',
    clozeHighlights: true,
    clozeBold: false,
    clozeCurly: false,
    foldersAsDecks: false,
    typeAnswer: false,
    openRandomNote: false,
    reviewTags: [],
    tagsToIgnore: [],
    noteTagsToIgnore: [],
    foldersToIgnore: [],
    clozePatterns: [],
    baseEase: 250,
    easyBonus: 1.3,
    lapsesIntervalChange: 0.5,
    maxNoteInterval: 36525,
    loadBalance: true,
    usingCustomWeights: false,
    fsrsWeights: [
      0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
      0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
    ],
  };
  let savedTaskQueries: SavedTaskQuery[] = [];
  // The gym's unit and rest time: the extension's settings, as in the shell.
  const mockGymUnit = (): GymUnit =>
    mockExtSettings.get('silownia')?.unit === 'lb' ? 'lb' : 'kg';
  const mockGymRest = (): number => Number(mockExtSettings.get('silownia')?.rest ?? 120);
  const mockGymCatalog: GymCatalogExerciseDto[] = [
    {
      id: 'back-squat',
      name: 'Przysiad ze sztangą',
      primaryMuscles: ['Quads', 'Glutes'],
      secondaryMuscles: ['Hamstrings', 'Core'],
      equipment: 'barbell',
      category: 'strength',
      level: 'intermediate',
      instructions: [],
    },
    {
      id: 'bench-press',
      name: 'Wyciskanie leżąc',
      primaryMuscles: ['Chest'],
      secondaryMuscles: ['Triceps', 'Shoulders'],
      equipment: 'barbell',
      category: 'strength',
      level: 'intermediate',
      instructions: [],
    },
    {
      id: 'deadlift',
      name: 'Martwy ciąg',
      primaryMuscles: ['Back', 'Hamstrings'],
      secondaryMuscles: ['Glutes'],
      equipment: 'barbell',
      category: 'strength',
      level: 'intermediate',
      instructions: [],
    },
    {
      id: 'pull-up',
      name: 'Podciąganie',
      primaryMuscles: ['Back'],
      secondaryMuscles: ['Biceps'],
      equipment: 'bodyweight',
      category: 'strength',
      level: 'intermediate',
      instructions: [],
    },
  ];
  const mockGymPlans: GymPlanDto[] = [
    {
      pageId: 'page-plan-a',
      title: 'Trening A (FBW)',
      restSeconds: 120,
      exercises: [
        {
          name: 'Przysiad ze sztangą',
          targetSets: 3,
          targetReps: 5,
          suggestedWeight: 102.5,
          progressionStep: 2.5,
        },
        {
          name: 'Wyciskanie leżąc',
          targetSets: 3,
          targetReps: 8,
          suggestedWeight: 72.5,
          progressionStep: 2.5,
        },
      ],
    },
  ];
  let mockGymWorkouts: GymWorkoutDto[] = [
    {
      date: '2026-12-05',
      pageId: 'journal-2026-12-05',
      title: 'Trening A (FBW)',
      planName: 'Trening A (FBW)',
      restSeconds: 120,
      exercises: [
        {
          id: 'journal-2026-12-05#L4',
          name: 'Przysiad ze sztangą',
          pageId: 'journal-2026-12-05',
          line: 4,
          done: true,
          rawSummary: '100 kg 3×5',
          sets: [
            { weight: 100, reps: 5, bodyweight: false },
            { weight: 100, reps: 5, bodyweight: false },
            { weight: 100, reps: 5, bodyweight: false },
          ],
          volume: 1500,
          est1rm: 116.7,
          lastWeight: 100,
          lastReps: 5,
          muscles: ['Quads', 'Glutes'],
        },
      ],
      totalSets: 3,
      totalVolume: 1500,
    },
  ];
  let mockGymWeighIns: GymWeighInDto[] = [
    {
      date: '2026-12-05',
      weight: 81.4,
      trend: 81.4,
      bodyFatPct: 17.8,
      note: 'rano',
      pageId: 'journal-2026-12-05',
    },
    {
      date: '2026-12-07',
      weight: 81.1,
      trend: 81.3,
      bodyFatPct: 17.6,
      note: 'rano',
      pageId: 'journal-2026-12-07',
    },
  ];

  const buildMockGymSummary = (unit: GymUnit = mockGymUnit()): GymSummaryResult => {
    const todayIso = '2026-12-07';
    const todayWorkouts = mockGymWorkouts.filter((w) => w.date === todayIso);
    return {
      today: todayIso,
      unit,
      restSeconds: mockGymRest(),
      todayWorkouts: todayWorkouts.map((w) => ({
        ...w,
        exercises: w.exercises.map((e) => ({ ...e, sets: [...e.sets], muscles: [...e.muscles] })),
      })),
      recentWorkouts: mockGymWorkouts.map((w) => ({
        ...w,
        exercises: w.exercises.map((e) => ({ ...e, sets: [...e.sets], muscles: [...e.muscles] })),
      })),
      plans: mockGymPlans,
      progress: [
        {
          name: 'Przysiad ze sztangą',
          prWeight: 100,
          pr1rm: 116.7,
          sessions: mockGymWorkouts.length,
          lastDate: mockGymWorkouts[mockGymWorkouts.length - 1]?.date ?? '2026-12-05',
          history: mockGymWorkouts.map((w) => ({
            date: w.date,
            topWeight: w.exercises[0]?.lastWeight ?? 100,
            est1rm: w.exercises[0]?.est1rm ?? 116.7,
            volume: w.totalVolume,
            sets: w.totalSets,
            summary: w.exercises[0]?.rawSummary ?? '100 kg 3×5',
          })),
        },
      ],
      volume: [
        {
          muscle: 'Quads',
          thisWeekSets: 6,
          thisWeekVolume: 3000,
          avgWeeklySets: 5,
          avgWeeklyVolume: 2500,
          weeks: [
            { weekLabel: '11-23', sets: 4, volume: 2000 },
            { weekLabel: '11-30', sets: 5, volume: 2500 },
            { weekLabel: '12-07', sets: 6, volume: 3000 },
          ],
        },
      ],
      weighIns: mockGymWeighIns.map((w) => ({ ...w })),
      catalog: mockGymCatalog,
    };
  };

  const occlusionImages: FlashcardOcclusionImage[] = [
    { pageId: 'page-nocny2', image: 'serce.png', imageLine: 4, masks: [] },
  ];
  let dueFlashcards: FlashcardItem[] = [
    {
      id: 'fc-1',
      deck: 'Nocny 2',
      front: 'Jaka zasada rządzi użyciem koloru koralowego w systemie Nocny 2?',
      back: 'Zasada Jednego Ciepłego Światła: koral oznacza wyłącznie dziś, bieżące miejsce, margines i jedną akcję główną (maks. 10% ekranu).',
      pageId: 'page-nocny2',
      intervalDays: 2,
      reps: 3,
      intervalPreviews: [1, 3, 7, 14],
    },
    {
      id: 'fc-2',
      deck: 'Nocny 2',
      front: 'Jakie trzy rodziny fontów tworzą „Trzy Głosy” typografii Brulionu?',
      back: 'Literata do czytania notatek, Inter do interfejsu i sterowania, JetBrains Mono (z tabular-nums) do liczb, dat, ścieżek i kodu.',
      pageId: 'page-nocny2',
      intervalDays: 4,
      reps: 5,
      intervalPreviews: [1, 3, 7, 14],
    },
    {
      id: 'fc-3',
      deck: 'Rust & Tauri',
      front: 'Jak cienki frontend webowy komunikuje się z backendem Rust w Tauri v2?',
      back: 'Przez typowany kontrakt `invoke("rpc", { method, params })` oraz nasłuchiwanie zdarzeń `brulion:event` — cała logika domenowa zostaje w Rust.',
      pageId: 'page-tauri',
      intervalDays: 1,
      reps: 2,
      intervalPreviews: [1, 3, 7, 14],
    },
    {
      id: 'fc-4',
      deck: 'Typografia',
      front: 'Dlaczego kolumna czytania w notatce ma szerokość 680 px?',
      back: 'Daje około 70–85 znaków w wierszu przy 16 px Literata, co minimalizuje zmęczenie wzroku podczas długiego czytania.',
      pageId: 'page-books',
      intervalDays: 6,
      reps: 4,
      intervalPreviews: [1, 3, 7, 14],
    },
  ];

  // --- Habits & Gym tracker state ---
  const HABITS_TODAY = '2026-12-07';

  const computeHabitStreak = (days: boolean[]): number => {
    if (days.length === 0) return 0;
    let idx = days[days.length - 1] ? days.length - 1 : days.length - 2;
    let streak = 0;
    while (idx >= 0 && days[idx]) {
      streak += 1;
      idx -= 1;
    }
    return streak;
  };

  /** A seeded habit: the fields the mock varies; `mockHabit` fills in the rest as Rust would. */
  type HabitSeed = Pick<
    HabitEntry,
    'id' | 'name' | 'targetPerWeek' | 'completedToday' | 'last14Days' | 'streak'
  >;
  const mockHabit = (seed: HabitSeed): HabitEntry => {
    const today = new Date(`${HABITS_TODAY}T00:00:00Z`);
    const completedDates = seed.last14Days.flatMap((done, idx) => {
      if (!done) return [];
      const day = new Date(today);
      day.setUTCDate(today.getUTCDate() - (seed.last14Days.length - 1 - idx));
      return [day.toISOString().slice(0, 10)];
    });
    return {
      ...seed,
      bestStreak: seed.streak,
      completedDates,
      completionRate: Math.round((completedDates.length / 30) * 100),
      completionRate30d: Math.round((completedDates.length / 30) * 100),
      kind: 'boolean',
      scheduleKind: 'timesPerWeek',
      streakUnit: 'weeks',
      skippedDates: [],
      valuesByDate: {},
      weekdays: [],
    };
  };

  let habits: HabitEntry[] = (
    [
    {
      id: 'hab-gym',
      name: 'Trening siłowy (Push / Pull / Legs)',
      targetPerWeek: 4,
      completedToday: false,
      last14Days: [
        true,
        false,
        true,
        false,
        true,
        true,
        false,
        true,
        false,
        true,
        false,
        true,
        true,
        false,
      ],
      streak: 2,
    },
    {
      id: 'hab-journal',
      name: 'Poranny przegląd dziennika',
      targetPerWeek: 7,
      completedToday: true,
      last14Days: [
        true,
        true,
        false,
        true,
        true,
        true,
        true,
        true,
        true,
        true,
        true,
        true,
        true,
        true,
      ],
      streak: 11,
    },
    {
      id: 'hab-reading',
      name: 'Czytanie 30 min przed snem',
      targetPerWeek: 6,
      completedToday: false,
      last14Days: [
        true,
        true,
        true,
        false,
        true,
        true,
        true,
        false,
        true,
        true,
        true,
        true,
        true,
        false,
      ],
      streak: 5,
    },
    {
      id: 'hab-walk',
      name: 'Spacer 8 000 kroków',
      targetPerWeek: 5,
      completedToday: true,
      last14Days: [
        false,
        true,
        true,
        true,
        false,
        true,
        false,
        true,
        true,
        false,
        true,
        true,
        true,
        true,
      ],
      streak: 4,
    },
    ] satisfies HabitSeed[]
  ).map((entry) =>
    mockHabit({
      ...entry,
      completedToday: Boolean(entry.last14Days[entry.last14Days.length - 1]),
      streak: computeHabitStreak(entry.last14Days),
    }),
  );

  // --- JSON Canvas state ---
  const cloneCanvas = (doc: CanvasDocument): CanvasDocument => ({
    id: doc.id,
    title: doc.title,
    nodes: doc.nodes.map((n) => ({ ...n })),
    edges: doc.edges.map((e) => ({ ...e })),
  });

  const canvases = new Map<string, CanvasDocument>([
    [
      'canvas-main',
      {
        id: 'canvas-main',
        title: 'Mapa architektury Nocny 2',
        nodes: [
          {
            id: 'cn-1',
            x: 60,
            y: 60,
            width: 240,
            height: 112,
            text: 'Nocny 2 — tokeny powierzchni i żywy margines',
            color: 'accent',
            pageId: 'page-nocny2',
          },
          {
            id: 'cn-2',
            x: 380,
            y: 50,
            width: 250,
            height: 112,
            text: 'Architektura Tauri v2 + RPC brulion-app-shell',
            color: 'link',
            pageId: 'page-tauri',
          },
          {
            id: 'cn-3',
            x: 380,
            y: 230,
            width: 250,
            height: 108,
            text: 'Plan wydania 0.35 — widoki produktywności (M3)',
            color: 'agent',
            pageId: 'page-release',
          },
          {
            id: 'cn-4',
            x: 60,
            y: 235,
            width: 240,
            height: 104,
            text: 'Typografia Literata · Inter · JetBrains Mono',
            color: 'success',
            pageId: 'page-books',
          },
        ],
        edges: [
          { id: 'ce-1', fromNode: 'cn-1', toNode: 'cn-2', label: 'cssVars' },
          { id: 'ce-2', fromNode: 'cn-2', toNode: 'cn-3', label: 'RPC' },
          { id: 'ce-3', fromNode: 'cn-1', toNode: 'cn-4', label: 'Trzy głosy' },
        ],
      },
    ],
  ]);

  // --- Wave 10 Obsidian parity state (Bases, Properties, Bookmarks, Snippets, Hotkeys, Workspaces, Graph Config) ---
  const mockBases = new Map<string, string>([
    [
      'Projekty.base',
      'views:\n  - type: table\n    name: Tabela\n    order:\n      - file.name\n      - note.status\n  - type: kanban\n    name: Tablica\n    groupBy: status\n',
    ],
  ]);
  const mockPropertyTypes = new Map<string, string>([
    ['status', 'text'],
    ['tags', 'tags'],
    ['priority', 'text'],
  ]);
  let mockBookmarks: BookmarkItemDto[] = [
    {
      id: 'bm-group-1',
      kind: 'group',
      title: 'Ważne',
      items: [
        {
          id: 'bm-1',
          kind: 'file',
          title: 'Nocny 2 — założenia',
          path: 'page-nocny2',
        },
      ],
    },
  ];
  const mockSnippets = new Map<string, CssSnippetDto>([
    [
      'readable-headers',
      {
        name: 'readable-headers',
        enabled: false,
        css: '.page-title { letter-spacing: -0.02em; }\n',
        source: 'brulion',
      },
    ],
  ]);
  const mockHotkeys = new Map<string, string>();
  const mockWorkspaces = new Map<string, WorkspaceLayoutDto>([
    [
      'Default',
      {
        name: 'Default',
        stateJson: '{"split":false}',
        updatedAt: '2026-12-08 10:00',
      },
    ],
  ]);
  let mockGraphConfig: GraphConfigDto = {
    colorGroups: [],
    showTags: false,
    showAttachments: false,
    showOrphans: true,
    showArrows: false,
    centerStrength: 0.45,
    repelStrength: 10,
    linkStrength: 0.8,
    linkDistance: 140,
  };

  const buildMockBaseBlock = (path: string | undefined, yaml: string, viewIndex = 0): RichBaseBlock => {
    const allPages = Array.from(pages.values());
    const hasKanban = /type:\s*(kanban|board)/i.test(yaml);
    const kind = viewIndex === 1 && hasKanban ? 'board' : /type:\s*(cards|gallery)/i.test(yaml) ? 'gallery' : /type:\s*list/i.test(yaml) ? 'list' : /type:\s*calendar/i.test(yaml) ? 'calendar' : hasKanban && viewIndex === 0 && !/type:\s*table/i.test(yaml) ? 'board' : 'table';
    const rows = allPages.slice(0, 12).map((p) => {
      const statusProp = p.properties.find((pr) => pr.key.toLowerCase() === 'status')?.value ?? 'active';
      return {
        path: p.id,
        title: p.title,
        cells: [
          { text: p.title, markdown: `[[${p.title}]]`, empty: false, error: false, pageId: p.id },
          { text: statusProp, markdown: statusProp, empty: false, error: false },
          { text: p.tags.join(', '), markdown: p.tags.map((t) => `#${t}`).join(' '), empty: p.tags.length === 0, error: false },
        ],
      };
    });
    const statusBuckets = new Map<string, number[]>();
    rows.forEach((r, idx) => {
      const st = r.cells[1]?.text || 'active';
      const arr = statusBuckets.get(st) ?? [];
      arr.push(idx);
      statusBuckets.set(st, arr);
    });
    const groups = Array.from(statusBuckets.entries()).map(([k, rIdxs]) => ({
      key: k.toLowerCase(),
      label: k,
      value: k,
      rows: rIdxs,
      droppable: true,
    }));
    return {
      index: 0,
      startLine: 0,
      title: path ? path.replace(/\.base$/i, '') : 'All Notes',
      ...(path ? { path } : {}),
      activeView: viewIndex,
      views: [
        { index: 0, name: 'Tabela', kind: 'table' },
        { index: 1, name: 'Tablica', kind: 'board' },
      ],
      kind,
      columns: [
        { id: 'file.name', label: 'Strona', property: 'file.name', typeName: '', editable: false },
        { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
        { id: 'file.tags', label: 'Tagi', property: 'tags', typeName: 'tags', editable: true },
      ],
      rows,
      groups,
      total: rows.length,
      limited: false,
      groupProperty: 'status',
    };
  };

  const buildMockPropertySummaries = (): VaultPropertySummaryDto[] => {
    const acc = new Map<string, { key: string; pages: string[] }>();
    for (const p of pages.values()) {
      for (const prop of p.properties) {
        const lower = prop.key.toLowerCase();
        const cur = acc.get(lower) ?? { key: prop.key, pages: [] };
        if (!cur.pages.includes(p.id)) cur.pages.push(p.id);
        acc.set(lower, cur);
      }
    }
    for (const k of mockPropertyTypes.keys()) {
      if (!acc.has(k)) acc.set(k, { key: k, pages: [] });
    }
    return Array.from(acc.entries()).map(([lower, v]) => ({
      key: v.key,
      valueType: mockPropertyTypes.get(lower) ?? 'text',
      count: v.pages.length,
      pageIds: v.pages,
    }));
  };

  // --- Sync Conflicts state ---
  let conflicts: ConflictEntry[] = [
    {
      id: 'conf-1',
      path: 'Dziennik/2026-12-07.md',
      localUpdatedAt: '2026-12-07 13:22 (laptop-biuro)',
      remoteUpdatedAt: '2026-12-07 13:19 (telefon)',
      basePreview:
        '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [ ] Sprawdzić połączenie RPC w Tauri v2\n- [ ] Domknąć kontrast etykiet marginesu',
      localPreview:
        '- Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.\n- [ ] Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]] ⏰ 17:30\n- [ ] Domknąć kontrast etykiet marginesu w obu trybach #design',
      remotePreview:
        '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [x] Sprawdzić połączenie RPC w Tauri v2 (przetestowano na Androidzie)\n- [ ] Domknąć kontrast etykiet marginesu\n- Dodać widok fiszek FSRS do szuflady mobilnej',
      baseContent:
        '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [ ] Sprawdzić połączenie RPC w Tauri v2\n- [ ] Domknąć kontrast etykiet marginesu',
      localContent:
        '- Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.\n- [ ] Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]] ⏰ 17:30\n- [ ] Domknąć kontrast etykiet marginesu w obu trybach #design',
      remoteContent:
        '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [x] Sprawdzić połączenie RPC w Tauri v2 (przetestowano na Androidzie)\n- [ ] Domknąć kontrast etykiet marginesu\n- Dodać widok fiszek FSRS do szuflady mobilnej',
      hunks: [
        {
          kind: 'conflict',
          base: ['- Poranny przegląd tokenów z [[Nocny 2 — założenia]]'],
          local: ['- Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.'],
          remote: ['- Poranny przegląd tokenów z [[Nocny 2 — założenia]]'],
        },
        {
          kind: 'conflict',
          base: ['- [ ] Sprawdzić połączenie RPC w Tauri v2'],
          local: ['- [ ] Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]] ⏰ 17:30'],
          remote: ['- [x] Sprawdzić połączenie RPC w Tauri v2 (przetestowano na Androidzie)'],
        },
        {
          kind: 'conflict',
          base: ['- [ ] Domknąć kontrast etykiet marginesu'],
          local: ['- [ ] Domknąć kontrast etykiet marginesu w obu trybach #design'],
          remote: [
            '- [ ] Domknąć kontrast etykiet marginesu',
            '- Dodać widok fiszek FSRS do szuflady mobilnej',
          ],
        },
      ],
    },
    {
      id: 'conf-2',
      path: 'Projekty/Architektura Tauri.md',
      localUpdatedAt: '2026-12-07 12:48 (laptop-biuro)',
      remoteUpdatedAt: '2026-12-07 12:41 (telefon)',
      basePreview:
        '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`',
      localPreview:
        '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event`\n- Dodano metody `flashcards.*`, `habits.*`, `canvas.*`, `conflicts.*`',
      remotePreview:
        '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`\n- Dodać fallback WASM dla przeglądarek mobilnych #tauri',
      baseContent:
        '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`',
      localContent:
        '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event`\n- Dodano metody `flashcards.*`, `habits.*`, `canvas.*`, `conflicts.*`',
      remoteContent:
        '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`\n- Dodać fallback WASM dla przeglądarek mobilnych #tauri',
      hunks: [
        {
          kind: 'ok',
          lines: ['## Kontrakt RPC i zdarzeń'],
        },
        {
          kind: 'conflict',
          base: ['- Frontend wywołuje `invoke("rpc", { method, params })`'],
          local: [
            '- Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event`',
            '- Dodano metody `flashcards.*`, `habits.*`, `canvas.*`, `conflicts.*`',
          ],
          remote: [
            '- Frontend wywołuje `invoke("rpc", { method, params })`',
            '- Dodać fallback WASM dla przeglądarek mobilnych #tauri',
          ],
        },
      ],
    },
  ];

  if (options.seedConflictStatus) {
    syncStatus = {
      ...syncStatus,
      state: 'conflict',
      conflictCount: conflicts.length,
    };
  }

  // --- Vault Encryption / App Lock state ---
  let mockPassphrase: string | null = 'brulion';
  let lockEnabled = true;
  let isLocked = Boolean(options.startLocked);
  let encryptedVault = true;
  let autoLockMinutes = 15;
  let lockOnBackground = false;
  let lockHint: string | undefined;
  let failedAttempts = 0;
  let retryUntilMs = 0;
  let inBackground = false;
  let lastActivityMs = Date.now();
  const MOCK_RETRY_DELAYS_MS = [30_000, 60_000, 120_000, 300_000, 900_000];

  interface MockEncryptedNote {
    password: string;
    hint: string;
    plaintext: string;
  }
  interface MockInlineSecret {
    password: string;
    plaintext: string;
    hint: string;
    hidden: boolean;
  }

  const encryptedNotes = new Map<string, MockEncryptedNote>();
  const unlockedNotes = new Set<string>();
  const dismissedMissedIds = new Set<string>();
  const sessionKeyring = new Map<string, string>();
  const inlineSecrets = new Map<string, MockInlineSecret>();
  const revealedFragments = new Map<string, string>();
  let inlinePayloadSeq = 1;

  const makeMockPayload = (): string => {
    const seq = String(inlinePayloadSeq++).padStart(4, '0');
    return `AQADW2AA${seq}QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVowMTIzNDU2Nzg5QUJDREVGR0hJSktMTU5P`;
  };

  const buildInlineFragment = (
    payload: string,
    hint: string,
    hidden: boolean,
  ): string => {
    const cleanHint = hint.trim();
    const hintPart = cleanHint ? `💡${cleanHint}💡` : '';
    return hidden ? `%%🔐γ ${hintPart}${payload} 🔐%%` : `🔐γ ${hintPart}${payload} 🔐`;
  };

  const findMockInlineSpans = (content: string) => {
    const regex =
      /(%%🔐γ\s+(?:💡([^💡\r\n]*)💡)?([A-Za-z0-9+/=]{16,})\s+🔐%%)|(🔐γ\s+(?:💡([^💡\r\n]*)💡)?([A-Za-z0-9+/=]{16,})\s+🔐)/gu;
    const found: Array<{
      index: number;
      start: number;
      end: number;
      hint: string;
      payload: string;
      hidden: boolean;
    }> = [];
    let match: RegExpExecArray | null;
    while ((match = regex.exec(content)) !== null) {
      const hidden = Boolean(match[1]);
      const hint = (hidden ? match[2] : match[5]) ?? '';
      const payload = (hidden ? match[3] : match[6]) ?? '';
      found.push({
        index: found.length,
        start: match.index,
        end: match.index + match[0].length,
        hint,
        payload,
        hidden,
      });
    }
    return found;
  };

  const holdsSecrets = () =>
    sessionKeyring.size > 0 || unlockedNotes.size > 0 || revealedFragments.size > 0;

  /** A lock that was not by hand: a window may keep a quick capture's draft for the note's unlock. */
  let windowsHideDrafts = false;

  /** Every encrypted note locks; the windows are told when one was open, or they keep such a draft. */
  const lockEveryNote = (byHand = false) => {
    const held = holdsSecrets() || (byHand && windowsHideDrafts);
    windowsHideDrafts = !byHand && (held || windowsHideDrafts);
    unlockedNotes.clear();
    sessionKeyring.clear();
    revealedFragments.clear();
    if (held) emit({ type: 'encryption.locked', ...(byHand ? { byHand } : {}) });
  };

  /** The app locks or opens; the windows are told of a change. */
  const setLocked = (locked: boolean) => {
    const changed = isLocked !== locked;
    isLocked = locked;
    if (locked) lockEveryNote();
    if (changed) emit({ type: 'lock.changed', locked });
  };

  const buildLockStatus = (): LockStatus => {
    const now = Date.now();
    const retryAfterMs = retryUntilMs > now ? retryUntilMs - now : 0;
    const pinConfigured = mockPassphrase !== null;
    return {
      enabled: lockEnabled || pinConfigured || isLocked,
      locked: isLocked,
      encryptedVault: encryptedVault || encryptedNotes.size > 0,
      autoLockMinutes,
      configured: pinConfigured,
      pinConfigured,
      idleTimeoutMinutes: autoLockMinutes,
      lockOnBackground,
      retryAfterMs,
      failedAttempts,
      ...(lockHint ? { hint: lockHint } : {}),
      keyringCount: sessionKeyring.size,
      encryptedNotesOpen: holdsSecrets(),
    };
  };

  // Seed one locked `.mdenc` encrypted note and one page with a hidden inline Meld Encrypt fragment.
  const seededMdencId = 'page-secret.mdenc';
  const seededMdencPlaintext =
    '# Sejf haseł\n\n- Klucz odzyskiwania: BRULION-VAULT-2026\n- Szyfrowane w formacie Meld Encrypt 3.0\n';
  encryptedNotes.set(seededMdencId, {
    password: 'brulion',
    hint: 'Hasło demo',
    plaintext: seededMdencPlaintext,
  });
  pages.set(seededMdencId, {
    id: seededMdencId,
    title: 'Sejf haseł',
    folderId: 'folder-notes',
    folderName: 'Notatki',
    mode: 'document',
    favorite: false,
    updatedAt: 'dzisiaj',
    properties: [],
    tags: [],
    blocks: [],
    content: '',
    encrypted: true,
    unlocked: false,
    encryptionHint: 'Hasło demo',
  });

  const seededInlinePayload = makeMockPayload();
  inlineSecrets.set(seededInlinePayload, {
    password: 'brulion',
    plaintext: 'Poufny kod dostępu: 4829',
    hint: 'demo',
    hidden: true,
  });
  const seededInlineFrag = buildInlineFragment(seededInlinePayload, 'demo', true);
  const seededInlineContent = `- Publiczny wstęp do notatki\n- ${seededInlineFrag}\n`;
  pages.set('page-inline-secret', {
    id: 'page-inline-secret',
    title: 'Notatki prywatne',
    folderId: 'folder-notes',
    folderName: 'Notatki',
    mode: 'outline',
    favorite: false,
    updatedAt: 'dzisiaj',
    properties: [],
    tags: [],
    blocks: recomputeBlockMeta(markdownToBlocks('page-inline-secret', seededInlineContent)),
    content: seededInlineContent,
  });

  // --- Attachments / Media & PDF state ---
  const attachments: AttachmentItem[] = [
    {
      id: 'att-nocny2-layers',
      path: 'assets/nocny2-layers-diagram.svg',
      name: 'nocny2-layers-diagram.svg',
      kind: 'image',
      sizeBytes: 184_320,
      updatedAt: '2026-12-07 11:35',
      referencedBy: [
        { pageId: 'page-nocny2', pageTitle: 'Nocny 2 — założenia' },
        { pageId: 'journal-2026-12-07', pageTitle: 'poniedziałek, 7 grudnia 2026' },
      ],
      previewUrl: PREVIEW_SVG_NOCNY2,
    },
    {
      id: 'att-tauri-rpc',
      path: 'assets/tauri-rpc-architecture.svg',
      name: 'tauri-rpc-architecture.svg',
      kind: 'image',
      sizeBytes: 242_688,
      updatedAt: '2026-12-07 10:12',
      referencedBy: [{ pageId: 'page-tauri', pageTitle: 'Architektura Tauri' }],
      previewUrl: PREVIEW_SVG_TAURI_RPC,
    },
    {
      id: 'att-redesign-spec-pdf',
      path: 'assets/brulion-nocny2-spec.pdf',
      name: 'brulion-nocny2-spec.pdf',
      kind: 'pdf',
      sizeBytes: 2_845_120,
      updatedAt: '2026-12-06 19:40',
      referencedBy: [
        { pageId: 'page-nocny2', pageTitle: 'Nocny 2 — założenia' },
        { pageId: 'page-release', pageTitle: 'Plan wydania 0.35' },
      ],
      pageCount: 12,
      ocrSnippet:
        'Nocny 2 — specyfikacja powierzchni i typografii. Prawdziwa czerń #000000 pod notatką, pięć warstw szarości bez linii 1 px między panelami. Kontrast tekstu >= 4.5:1 dla każdego poziomu oraz żywy margines po lewej stronie tekstu.',
    },
    {
      id: 'att-typography-pdf',
      path: 'assets/literata-typografia-sklad.pdf',
      name: 'literata-typografia-sklad.pdf',
      kind: 'pdf',
      sizeBytes: 1_512_960,
      updatedAt: '2026-12-03 15:20',
      referencedBy: [{ pageId: 'page-books', pageTitle: 'Lektury i szkice' }],
      pageCount: 6,
      ocrSnippet:
        'Rozdział 3: Szerokość łamu 680 px daje optymalne 70–85 znaków w wierszu. Literata do treści, Inter do interfejsu, JetBrains Mono z cyframi tabelarycznymi (tnum) dla pomiarów i dat.',
    },
    {
      id: 'att-voice-standup',
      path: 'assets/notatka-glosowa-2026-12-07.m4a',
      name: 'notatka-glosowa-2026-12-07.m4a',
      kind: 'audio',
      sizeBytes: 942_080,
      updatedAt: '2026-12-07 09:05',
      referencedBy: [{ pageId: 'journal-2026-12-07', pageTitle: 'poniedziałek, 7 grudnia 2026' }],
      ocrSnippet:
        'Transkrypcja: Sprawdzić globalne wyszukiwanie i zamianę pod Ctrl+Shift+H oraz blokadę szyfrowanego brulionu z poziomu paska stanu.',
    },
    {
      id: 'att-release-checklist-csv',
      path: 'assets/release-0.35-checklist.csv',
      name: 'release-0.35-checklist.csv',
      kind: 'other',
      sizeBytes: 48_128,
      updatedAt: '2026-12-05 16:15',
      referencedBy: [{ pageId: 'page-release', pageTitle: 'Plan wydania 0.35' }],
    },
  ];

  // --- Notifications state ---
  let notifications: NotificationItem[] = [
    {
      id: 'notif-1',
      kind: 'reminder',
      title: 'Alarm o 17:30: Sprawdzić połączenie RPC w Tauri v2',
      body: 'Dziennik · poniedziałek, 7 grudnia 2026',
      timestamp: '13:25',
      read: false,
      target: { destination: 'calendar' },
    },
    {
      id: 'notif-2',
      kind: 'agent',
      title: 'Agent czeka na Twoją decyzję',
      body: 'brulion · Zezwól na uruchomienie testów brulion-app-shell',
      timestamp: '13:18',
      read: false,
      target: { destination: 'agents', threadId: 'thread-1' },
    },
    {
      id: 'notif-3',
      kind: 'sync',
      title: 'Syncthing: wykryto 2 konflikty w notatkach',
      body: 'Dziennik/2026-12-07.md i Projekty/Architektura Tauri.md',
      timestamp: '13:12',
      read: false,
      target: { destination: 'settings' },
    },
    {
      id: 'notif-4',
      kind: 'backup',
      title: 'Utworzono automatyczną kopię zapasową',
      body: 'brulion-2026-12-07-0800.tar.zst · 4.62 MB',
      timestamp: '08:00',
      read: true,
      target: { destination: 'settings' },
    },
    {
      id: 'notif-5',
      kind: 'system',
      title: 'Zaindeksowano załączniki PDF i obrazy',
      body: '6 plików gotowych do podglądu w galerii Załączników',
      timestamp: 'wczoraj',
      read: true,
      target: { destination: 'attachments' },
    },
  ];

  const nextId = (prefix: string) => {
    idCounter += 1;
    return `${prefix}-${idCounter}`;
  };

  const computeTaskCounts = (): TaskCounts => {
    const open = tasks.filter((t) => !t.done);
    return {
      all: tasks.length,
      open: open.length,
      overdue: open.filter((t) => t.overdue).length,
      today: open.filter((t) => t.section === 'today').length,
      reminder: open.filter((t) => Boolean(t.reminderLabel)).length,
      done: tasks.filter((t) => t.done).length,
    };
  };

  const countAgents = () => ({
    waitingCount: threads.filter((th) => th.state === 'waiting').length,
    runningCount: threads.filter((th) => th.state === 'working').length,
  });

  const buildTree = (): RpcResult<'tree.list'> => {
    const pageToRef = (p: PageDetail): TreePageRef => {
      const isEnc = encryptedNotes.has(p.id);
      const pageTasks = isEnc ? [] : tasks.filter((t) => t.pageId === p.id && !t.done);
      return {
        id: p.id,
        title: p.title,
        folderId: p.folderId,
        folderName: p.folderName,
        favorite: p.favorite,
        openTasks: pageTasks.length,
        overdueTasks: pageTasks.filter((t) => t.overdue).length,
        updatedAt: p.updatedAt,
        isJournal: p.folderId === 'folder-journals',
        ...(isEnc ? { encrypted: true } : {}),
      };
    };

    const folderOrder: Array<{
      id: string;
      name: string;
      systemKind?: TreeFolder['systemKind'];
    }> = [
      { id: 'folder-projects', name: 'Projekty', systemKind: 'pages' },
      { id: 'folder-notes', name: 'Notatki', systemKind: 'pages' },
      ...customFolders
        .filter(
          (cf) =>
            cf.id !== 'folder-projects' &&
            cf.id !== 'folder-notes' &&
            cf.id !== 'folder-journals' &&
            cf.id !== 'folder-templates',
        )
        .map((cf) => ({ id: cf.id, name: cf.name })),
      { id: 'folder-journals', name: 'Dziennik', systemKind: 'journals' },
      { id: 'folder-templates', name: 'Szablony', systemKind: 'templates' },
    ];

    const allRefs = Array.from(pages.values()).map(pageToRef);
    const folders: TreeFolder[] = folderOrder.map((f) => {
      const folderPages = allRefs.filter((p) => p.folderId === f.id);
      return {
        id: f.id,
        name: f.name,
        systemKind: f.systemKind,
        pageCount: folderPages.length,
        pages: folderPages,
      };
    });

    const counts = computeTaskCounts();
    return {
      folders,
      favorites: allRefs.filter((p) => p.favorite),
      recent: allRefs.filter((p) => !p.isJournal).slice(0, 4),
      totalPages: allRefs.length,
      openTasks: counts.open,
      overdueTasks: counts.overdue,
    };
  };

  const buildJournal = (): RpcResult<'journal.list'> => {
    const journalIds = ['journal-2026-12-07', 'journal-2026-12-06', 'journal-2026-12-04'];
    const shortDates: Record<string, string> = {
      'journal-2026-12-07': '2026-12-07',
      'journal-2026-12-06': '2026-12-06',
      'journal-2026-12-04': '2026-12-04',
    };
    const days: JournalDay[] = [];
    for (const id of journalIds) {
      const page = pages.get(id);
      if (!page) continue;
      const date = shortDates[id] ?? '2026-12-07';
      days.push({
        date,
        pageId: page.id,
        heading: page.title,
        shortDate: date,
        isToday: id === 'journal-2026-12-07',
        blocks: page.blocks.map((b) => ({ ...b })),
      });
    }
    const counts = computeTaskCounts();
    const agentCounts = countAgents();
    return {
      days,
      totalDaysWithNotes: 42,
      todaySummary: {
        date: '2026-12-07',
        nextAlarm,
        overdueCount: counts.overdue,
        waitingAgentsCount: agentCounts.waitingCount,
      },
    };
  };

  const buildTasksList = (p: TasksListParams = {}): RpcResult<'tasks.list'> => {
    const filter: TaskFilter = p.filter ?? 'all';
    const query = p.query ?? '';
    const normQuery = normalizeForMatch(query.trim());
    const availableTags = Array.from(new Set(tasks.flatMap((t) => t.tags))).sort();
    const pageMap = new Map<string, TaskPageOption>();
    for (const item of tasks) {
      const existing = pageMap.get(item.pageId);
      if (existing) {
        existing.count += 1;
      } else {
        pageMap.set(item.pageId, { id: item.pageId, title: item.pageTitle, count: 1 });
      }
    }
    const availablePages = Array.from(pageMap.values());

    const filtered = tasks.filter((item) => {
      const status = item.status ?? (item.done ? 'done' : 'todo');
      if (p.statuses && p.statuses.length > 0) {
        if (!p.statuses.includes(status)) return false;
      } else if (filter === 'done') {
        if (!item.done) return false;
      } else {
        if (item.done) return false;
        if (filter === 'overdue' && !item.overdue) return false;
        if (filter === 'today' && item.section !== 'today') return false;
        if (filter === 'reminder' && !item.reminderLabel) return false;
      }
      if (p.priorities && p.priorities.length > 0) {
        if (!item.priority || !p.priorities.includes(item.priority)) return false;
      }
      if (p.tags && p.tags.length > 0) {
        const hit = p.tags.some((wt) => item.tags.some((t) => t.toLowerCase() === wt.toLowerCase()));
        if (!hit) return false;
      }
      if (p.pages && p.pages.length > 0 && !p.pages.includes(item.pageId)) {
        return false;
      }
      if (normQuery.length > 0) {
        const hay = normalizeForMatch(`${item.text} ${item.pageTitle} ${item.tags.join(' ')}`);
        if (!hay.includes(normQuery)) return false;
      }
      return true;
    });

    const sectionOrder: Array<{ key: TaskSectionKey; dateRange?: string }> = [
      { key: 'overdue' },
      { key: 'today', dateRange: 'pon 7 gru' },
      { key: 'tomorrow', dateRange: 'wt 8 gru' },
      { key: 'thisWeek', dateRange: 'śr 9 gru – nd 13 gru' },
      { key: 'later', dateRange: 'od pon 14 gru' },
    ];

    let sections: TaskSection[];
    if (p.groupBy === 'page') {
      const byPage = new Map<string, TaskItem[]>();
      for (const item of filtered) {
        const arr = byPage.get(item.pageTitle) ?? [];
        arr.push(item);
        byPage.set(item.pageTitle, arr);
      }
      sections = Array.from(byPage.entries()).map(([label, items]) => ({
        key: 'later',
        label,
        items,
      }));
    } else if (p.groupBy === 'priority') {
      const order: Array<{ val: TaskItem['priority']; label: string }> = [
        { val: 'high', label: 'High priority' },
        { val: 'medium', label: 'Medium priority' },
        { val: 'low', label: 'Low priority' },
        { val: undefined, label: 'No priority' },
      ];
      sections = order
        .map((o) => ({
          key: 'later' as TaskSectionKey,
          label: o.label,
          items: filtered.filter((item) => item.priority === o.val),
        }))
        .filter((s) => s.items.length > 0);
    } else if (p.groupBy === 'tag') {
      const byTag = new Map<string, TaskItem[]>();
      for (const item of filtered) {
        if (item.tags.length === 0) {
          const arr = byTag.get('Untagged') ?? [];
          arr.push(item);
          byTag.set('Untagged', arr);
        } else {
          for (const tag of item.tags) {
            const arr = byTag.get(`#${tag}`) ?? [];
            arr.push(item);
            byTag.set(`#${tag}`, arr);
          }
        }
      }
      sections = Array.from(byTag.entries()).map(([label, items]) => ({
        key: 'later',
        label,
        items,
      }));
    } else {
      sections = sectionOrder
        .map((s) => ({
          key: s.key,
          dateRange: s.dateRange,
          items: filtered.filter((item) => item.section === s.key),
        }))
        .filter((s) => s.items.length > 0);
    }

    const qParts = ['type:tasks', filter === 'done' ? 'status:done' : 'status:open'];
    if (filter === 'overdue') qParts.push('due:overdue');
    if (filter === 'today') qParts.push('due:today');
    if (filter === 'reminder') qParts.push('has:reminder');
    for (const pr of p.priorities ?? []) qParts.push(`priority:${pr}`);
    for (const tg of p.tags ?? []) qParts.push(`tag:${tg}`);
    if (query.trim()) qParts.push(query.trim());

    return {
      sections,
      counts: computeTaskCounts(),
      availableTags,
      availablePages,
      queryText: qParts.join(' '),
    };
  };

  const buildCommands = (): CommandEntry[] => {
    const isPl = settings.language === 'pl';
    const isDe = settings.language === 'de';
    return [
      {
        id: 'go-journal',
        title: isPl ? 'Przejdź do Dziennika' : isDe ? 'Zum Tagebuch wechseln' : 'Go to Journal',
        description: isPl ? 'Dzisiejszy wpis i margines' : isDe ? 'Heutiger Eintrag' : 'Today and live margin',
        group: 'goTo',
        shortcut: 'Ctrl+J',
        keywords: ['dziennik', 'journal', 'today', 'dzis', 'tagebuch'],
      },
      {
        id: 'go-tasks',
        title: isPl ? 'Przejdź do Zadań' : isDe ? 'Zu Aufgaben wechseln' : 'Go to Tasks',
        description: isPl ? 'Zaległe, dziś i przypomnienia' : isDe ? 'Überfällig & Heute' : 'Overdue, today and reminders',
        group: 'goTo',
        keywords: ['zadania', 'tasks', 'todo', 'aufgaben'],
      },
      {
        id: 'go-calendar',
        title: isPl ? 'Przejdź do Kalendarza' : isDe ? 'Zum Kalender wechseln' : 'Go to Calendar',
        group: 'goTo',
        keywords: ['kalendarz', 'calendar', 'agenda', 'kalender'],
      },
      {
        id: 'go-flashcards',
        title: isPl ? 'Otwórz Fiszki (FSRS)' : isDe ? 'Lernkarten (FSRS) öffnen' : 'Open Flashcards (FSRS)',
        description: isPl ? 'Powtórki interwałowe z notatek' : isDe ? 'Spaced-Repetition-Wiederholung' : 'Spaced repetition card review',
        group: 'goTo',
        keywords: ['fiszki', 'flashcards', 'fsrs', 'srs', 'lernkarten', 'powtorki', 'review'],
      },
      {
        id: 'go-habits',
        title: isPl ? 'Otwórz Nawyki' : isDe ? 'Gewohnheiten öffnen' : 'Open Habits',
        description: isPl ? 'Mapa regularności, serie i cele' : isDe ? 'Übersicht, Serien & Ziele' : 'Heatmap, streaks and targets',
        group: 'goTo',
        keywords: ['nawyki', 'habits', 'streak', 'gewohnheiten'],
      },
      {
        id: 'go-gym',
        title: isPl ? 'Otwórz Siłownię' : isDe ? 'Training öffnen' : 'Open Gym',
        description: isPl ? 'Treningi, plany, 1RM i waga' : isDe ? 'Workouts, Pläne, 1RM & Gewicht' : 'Workouts, plans, 1RM and weight',
        group: 'goTo',
        keywords: ['silownia', 'siłownia', 'gym', 'trening', 'workout'],
      },
      {
        id: 'go-canvas',
        title: isPl ? 'Otwórz Tablicę (Canvas i Szkic)' : isDe ? 'Canvas & Skizze öffnen' : 'Open Canvas & Sketch',
        description: isPl ? 'JSON Canvas oraz tablica rysunkowa SVG' : isDe ? 'JSON Canvas & SVG-Zeichenbrett' : 'JSON Canvas board and freehand sketch',
        group: 'goTo',
        keywords: ['canvas', 'tablica', 'szkic', 'drawing', 'excalidraw', 'skizze', 'board'],
      },
      {
        id: 'go-agents',
        title: isPl ? 'Otwórz Agenci' : isDe ? 'Agenten öffnen' : 'Open Agents',
        description: isPl ? 'Czat AI i wątki kodu' : isDe ? 'KI-Chat & Code-Threads' : 'AI chat and code threads',
        group: 'goTo',
        shortcut: 'Ctrl+Shift+L',
        keywords: ['agenci', 'agents', 'ai', 'chat', 'code'],
      },
      {
        id: 'go-projects',
        title: isPl ? 'Otwórz Projekty' : isDe ? 'Projekte öffnen' : 'Open Projects',
        description: isPl ? 'Repozytoria Git i worktree' : isDe ? 'Git-Repositories & Worktrees' : 'Git repositories and worktrees',
        group: 'goTo',
        keywords: ['projekty', 'projects', 'projekte', 'git', 'code', 'repo'],
      },
      {
        id: 'go-extensions',
        title: isPl ? 'Otwórz Rozszerzenia' : isDe ? 'Erweiterungen öffnen' : 'Open Extensions',
        description: isPl ? 'Siłownia, Nawyki, Fiszki, Asystent' : isDe ? 'Module & Makros' : 'Built-in & notebook extensions',
        group: 'goTo',
        keywords: ['rozszerzenia', 'extensions', 'erweiterungen', 'plugins', 'silownia', 'fiszki', 'nawyki'],
      },
      {
        id: 'go-settings',
        title: isPl ? 'Otwórz Ustawienia' : isDe ? 'Einstellungen öffnen' : 'Open Settings',
        group: 'goTo',
        keywords: ['ustawienia', 'settings', 'einstellungen', 'wyglad'],
      },
      {
        id: 'go-attachments',
        title: isPl
          ? 'Otwórz Załączniki i PDF'
          : isDe
            ? 'Anhänge & PDFs öffnen'
            : 'Open Attachments & PDFs',
        description: isPl
          ? 'Galeria obrazów, PDF z OCR i linków zwrotnych'
          : isDe
            ? 'Medien, Bilder, PDFs mit OCR und Rückverweisen'
            : 'Images, PDFs with OCR preview, and backlinks',
        group: 'goTo',
        keywords: ['zalaczniki', 'attachments', 'anhange', 'media', 'pdf', 'obrazy', 'images'],
      },
      {
        id: 'new-page',
        title: isPl ? 'Nowa strona' : isDe ? 'Neue Seite' : 'New page',
        description: isPl ? 'Wpisz tytuł po nazwie polecenia' : isDe ? 'Titel nach dem Befehl eingeben' : 'Type a title after the command',
        group: 'create',
        shortcut: 'Ctrl+N',
        acceptsArgument: true,
        keywords: ['nowa strona', 'new page', 'neue seite', 'create', 'utworz'],
      },
      {
        id: 'new-folder',
        title: isPl ? 'Nowy folder' : isDe ? 'Neuer Ordner' : 'New folder',
        description: isPl
          ? 'Utwórz folder na strony w notesie'
          : isDe
            ? 'Einen Ordner für Seiten im Notizbuch erstellen'
            : 'Create a folder for pages in the notebook',
        group: 'create',
        acceptsArgument: true,
        keywords: ['nowy folder', 'folder', 'katalog', 'new folder', 'create folder', 'directory', 'neuer ordner', 'ordner'],
      },
      {
        id: 'new-tab',
        title: isPl ? 'Nowa karta' : isDe ? 'Neuer Tab' : 'New tab',
        description: isPl
          ? 'Otwórz nową kartę w pasku kart'
          : isDe
            ? 'Einen neuen Tab in der Tableiste öffnen'
            : 'Open a new tab in the tab bar',
        group: 'actions',
        shortcut: 'Ctrl+T',
        keywords: ['nowa karta', 'karta', 'new tab', 'tab', 'neuer tab'],
      },
      {
        id: 'move-page',
        title: isPl ? 'Przenieś stronę…' : isDe ? 'Seite verschieben…' : 'Move page to folder…',
        description: isPl
          ? 'Przenieś bieżącą stronę do innego folderu'
          : isDe
            ? 'Aktuelle Seite in einen anderen Ordner verschieben'
            : 'Move the current page into another folder',
        group: 'actions',
        keywords: ['przenies', 'przenieś', 'folder', 'move', 'move page', 'relocate', 'verschieben', 'seite verschieben'],
      },
      {
        id: 'toggle-theme',
        title: settings.dark
          ? isPl
            ? 'Przełącz na jasny motyw (Papier 2)'
            : isDe
              ? 'Zu hellem Design wechseln (Papier 2)'
              : 'Switch to light theme (Papier 2)'
          : isPl
            ? 'Przełącz na ciemny motyw (Nocny 2)'
            : isDe
              ? 'Zu dunklem Design wechseln (Nocny 2)'
              : 'Switch to dark theme (Nocny 2)',
        group: 'appearance',
        keywords: ['theme', 'motyw', 'dark', 'light', 'ciemny', 'jasny', 'nocny', 'papier', 'design'],
      },
      {
        id: 'toggle-outline-style',
        title:
          settings.outlineStyle === 'dots'
            ? isPl
              ? 'Styl konspektu: Linie'
              : isDe
                ? 'Gliederungsstil: Linien'
                : 'Outline style: Lines'
            : isPl
              ? 'Styl konspektu: Kropki'
              : isDe
                ? 'Gliederungsstil: Punkte'
                : 'Outline style: Dots',
        group: 'appearance',
        keywords: ['linie', 'lines', 'kropki', 'dots', 'outline', 'konspekt'],
      },
      {
        id: 'toggle-focus',
        title: isPl ? 'Tryb skupienia' : isDe ? 'Fokusmodus' : 'Focus mode',
        group: 'appearance',
        shortcut: 'F8',
        keywords: ['focus', 'skupienie', 'zen', 'f8'],
      },
      {
        id: 'sync-now',
        title: isPl ? 'Synchronizuj teraz' : isDe ? 'Jetzt synchronisieren' : 'Sync now',
        group: 'actions',
        keywords: ['sync', 'synchronizuj', 'syncthing'],
      },
      {
        id: 'switch-vault',
        title: isPl
          ? 'Przełącz lub utwórz brulion…'
          : isDe
            ? 'Notizbuch wechseln oder erstellen…'
            : 'Switch or create notebook…',
        description: isPl
          ? 'Ostatnie bruliony, dodawanie i usuwanie notatników'
          : isDe
            ? 'Notizbücher wechseln, hinzufügen oder löschen'
            : 'Recent notebooks, create new or remove existing',
        group: 'actions',
        keywords: [
          'vault',
          'brulion',
          'notatnik',
          'notebook',
          'notizbuch',
          'switch',
          'przelacz',
          'utworz',
          'dodaj',
          'usun',
          'create',
          'add',
          'delete',
          'remove',
          'loschen',
        ],
      },
      {
        id: 'open-docs',
        title: isDocsVault
          ? isPl
            ? 'Wróć do mojego notatnika'
            : isDe
              ? 'Zurück zu meinem Notizbuch'
              : 'Back to my notebook'
          : isPl
            ? 'Dokumentacja Brulionu'
            : isDe
              ? 'Brulion-Dokumentation'
              : 'Brulion Documentation',
        description: isDocsVault
          ? isPl
            ? 'Zamknij dokumentację i wróć do własnych notatek'
            : isDe
              ? 'Dokumentation schließen und zu eigenen Notizen zurückkehren'
              : 'Leave documentation and return to your own notes'
          : isPl
            ? 'Wbudowany poradnik offline z żywymi przykładami'
            : isDe
              ? 'Eingebaute Offline-Anleitung mit lebenden Beispielen'
              : 'Built-in offline guide with live examples',
        group: 'goTo',
        shortcut: 'Ctrl+Shift+B',
        keywords: [
          'dokumentacja',
          'pomoc',
          'poradnik',
          'documentation',
          'docs',
          'guide',
          'help',
          'dokumentation',
          'hilfe',
          'anleitung',
        ],
      },
      {
        id: 'global-replace',
        title: isPl
          ? 'Globalne szukaj i zamień…'
          : isDe
            ? 'Global suchen & ersetzen…'
            : 'Global search & replace…',
        description: isPl
          ? 'Podgląd zmian we wszystkich stronach i zamiana zbiorcza'
          : isDe
            ? 'Vorschau über alle Seiten und Sammelersetzung'
            : 'Live preview and replace across all pages',
        group: 'actions',
        shortcut: 'Ctrl+Shift+H',
        keywords: ['zamien', 'replace', 'ersetzen', 'szukaj', 'find', 'search', 'global', 'regex'],
      },
      {
        id: 'lock-vault',
        title: isPl
          ? 'Zablokuj brulion (ekran hasła)'
          : isDe
            ? 'Notizbuch sperren (Passwortbildschirm)'
            : 'Lock notebook (App Lock)',
        description: isPl
          ? 'Natychmiastowa blokada szyfrowanego brulionu'
          : isDe
            ? 'Verschlüsseltes Notizbuch sofort sperren'
            : 'Immediately lock encrypted vault',
        group: 'actions',
        keywords: ['lock', 'zablokuj', 'sperren', 'haslo', 'passphrase', 'encrypt', 'szyfrowanie'],
      },
      {
        id: 'open-notifications',
        title: isPl
          ? 'Centrum powiadomień'
          : isDe
            ? 'Benachrichtigungen öffnen'
            : 'Open Notification Center',
        description: isPl
          ? 'Przypomnienia, synchronizacja, kopie i agenci'
          : isDe
            ? 'Erinnerungen, Sync, Sicherungen & Agenten'
            : 'Reminders, sync alerts, backups, and agent updates',
        group: 'actions',
        keywords: ['powiadomienia', 'notifications', 'benachrichtigungen', 'bell', 'alerts'],
      },
      {
        id: 'resolve-conflicts',
        title: isPl
          ? 'Rozwiąż konflikty synchronizacji'
          : isDe
            ? 'Synchronisationskonflikte lösen'
            : 'Resolve sync conflicts',
        description: isPl
          ? 'Porównaj wersję lokalną i zdalną obok siebie'
          : isDe
            ? 'Lokale und entfernte Version vergleichen'
            : 'Compare local and remote versions side by side',
        group: 'actions',
        keywords: ['konflikt', 'conflict', 'conflicts', 'konflikte', 'sync', 'diff', 'merge'],
      },
      {
        id: 'show-shortcuts',
        title: isPl ? 'Skróty klawiszowe' : isDe ? 'Tastenkürzel anzeigen' : 'Keyboard shortcuts',
        description: isPl
          ? 'Ściągawka skrótów nawigacji, konspektu i fiszek'
          : isDe
            ? 'Übersicht für Navigation, Editor und Lernkarten'
            : 'Cheat sheet for navigation, outliner, and flashcards',
        group: 'actions',
        shortcut: '?',
        keywords: ['skroty', 'shortcuts', 'keyboard', 'klawiatura', 'tastenkuerzel', 'help', '?'],
      },
    ];
  };

  /** The look fields Rust writes in `BootstrapResult`, `ThemeResponse` and `theme.changed`. */
  const lookFields = () => ({
    dark: settings.dark,
    newLook: settings.newLook,
    accent: settings.accent,
    outlineStyle: settings.outlineStyle,
    reduceMotion: settings.reduceMotion,
    themeMode: settings.themeMode,
    customAccent: settings.customAccent,
    lightSurface: settings.lightSurface,
    darkSurface: settings.darkSurface,
    interfaceScale: settings.interfaceScale,
    density: settings.density,
    uiFont: settings.uiFont,
    readingFont: settings.readingFont,
    monoFont: settings.monoFont,
  });

  const getPageOrThrow = (pageId: string): PageDetail => {
    const page = pages.get(pageId);
    if (!page) {
      throw new Error(`Page not found: ${pageId}`);
    }
    return page;
  };

  /** A week's (`journals/2026-W50.md`) or a month's (`journals/2026-12.md`) note, by its path. */
  const PERIODIC_PATH = /^journals\/(\d{4})-(?:W(\d{2})|(\d{2}))\.md$/;

  /**
   * A journal day, or a week's or month's note, that has no note yet, as the shell reads it: an
   * empty page marked `unwritten`. Nothing is kept of it until its first change
   * (`editor.command`, `page.write`).
   */
  const unwrittenDay = (pageId: string): PageDetail | null => {
    const date =
      /^journal-(\d{4}-\d{2}-\d{2})$/.exec(pageId)?.[1] ??
      (PERIODIC_PATH.test(pageId) ? pageId.slice('journals/'.length, -'.md'.length) : undefined);
    if (!date) return null;
    return {
      id: pageId,
      title: date,
      folderId: 'folder-journals',
      folderName: 'Dziennik',
      mode: 'outline',
      favorite: false,
      updatedAt: '',
      properties: [],
      tags: [],
      blocks: [],
      content: '',
      unwritten: true,
    };
  };

  /** A week's or month's note was written: the list of such notes knows it from now on. */
  const notePeriodicWritten = (path: string) => {
    const match = PERIODIC_PATH.exec(path);
    if (!match || periodicEntries.some((entry) => entry.path === path)) return;
    const [, year, week, month] = match;
    periodicEntries.unshift({
      period: week ? 'weekly' : 'monthly',
      date: week ? (path === 'journals/2026-W50.md' ? '2026-12-07' : `${year}-01-01`) : `${year}-${month}-01`,
      label: path.slice('journals/'.length, -'.md'.length),
      path,
      exists: true,
      pageId: path,
    });
  };

  /** The page, or — for what a page view asks before a day is written — that day, empty. */
  const getPageOrUnwrittenDay = (pageId: string): PageDetail => {
    const page = pages.get(pageId) ?? unwrittenDay(pageId);
    if (!page) {
      throw new Error(`Page not found: ${pageId}`);
    }
    return page;
  };

  const call = async <M extends RpcMethodName>(
    method: M,
    params: RpcParams<M>,
  ): Promise<RpcResult<M>> => {
    // `method` does not narrow `M`, so each case states its method: the value is checked against
    // that method's generated result type, then handed back as the generic `RpcResult<M>`.
    const reply = <K extends RpcMethodName>(value: RpcResult<K>): RpcResult<M> =>
      value as unknown as RpcResult<M>;
    const lockedWidgets =
      method === 'widgets.snapshot' && (params as RpcParams<'widgets.snapshot'>).locked === true;
    if (isLocked && !lockedWidgets && !ANSWERED_WHILE_LOCKED.has(method)) {
      throw new RpcCallError(
        'Application is locked. Unlock before accessing vault data or changing settings.',
        'locked',
      );
    }
    switch (method) {
      case 'app.bootstrap': {
        const result: RpcResult<'app.bootstrap'> = {
          platform: options.platform ?? 'web',
          language: settings.language,
          themeCssVars: computeMockCssVars(settings.dark, settings.accent),
          ...lookFields(),
          vaultPath,
          vaultName,
          recentVaults: recentVaults.map((v) => ({ ...v })),
          ...(isDocsVault ? { isDocsVault: true } : {}),
          ...(isDocsVault && previousUserVaultPath ? { previousVaultPath: previousUserVaultPath } : {}),
        };
        return reply<'app.bootstrap'>(result);
      }

      case 'theme.getCssVariables': {
        const p = params as RpcParams<'theme.getCssVariables'>;
        const dark = p.dark ?? settings.dark;
        const accent = p.accent ?? settings.accent;
        const lightSurface = p.lightSurface ?? settings.lightSurface ?? 'papier2';
        const darkSurface = p.darkSurface ?? settings.darkSurface ?? 'nocny2';
        const customAccent = p.customAccent ?? settings.customAccent ?? '';
        const surface = dark ? darkSurface : lightSurface;
        const result: RpcResult<'theme.getCssVariables'> = {
          cssVars: computeMockCssVars(dark, accent, customAccent, surface),
          dark,
          newLook: p.newLook ?? settings.newLook,
          accent,
          outlineStyle: settings.outlineStyle,
          reduceMotion: settings.reduceMotion,
          themeMode: settings.themeMode,
          customAccent,
          lightSurface,
          darkSurface,
          interfaceScale: settings.interfaceScale,
          density: settings.density,
          uiFont: settings.uiFont,
          readingFont: settings.readingFont,
          monoFont: settings.monoFont,
          accentContrast: 5.2,
        };
        return reply<'theme.getCssVariables'>(result);
      }

      case 'theme.setAppearance': {
        const p = params as RpcParams<'theme.setAppearance'>;
        const nextMode =
          p.themeMode ??
          (p.dark !== undefined
            ? p.dark
              ? 'dark'
              : 'light'
            : settings.themeMode);
        const nextDark =
          p.themeMode === 'light'
            ? false
            : p.themeMode === 'dark'
              ? true
              : (p.dark ?? settings.dark);
        const nextLightSurface = p.lightSurface ?? settings.lightSurface ?? 'papier2';
        const nextDarkSurface = p.darkSurface ?? settings.darkSurface ?? 'nocny2';
        const nextNewLook =
          p.newLook ??
          (nextDark ? nextDarkSurface === 'nocny2' : nextLightSurface === 'papier2');
        settings = {
          ...settings,
          dark: nextDark,
          themeMode: nextMode,
          newLook: nextNewLook,
          accent: p.accent ?? settings.accent,
          customAccent: p.customAccent ?? settings.customAccent,
          lightSurface: nextLightSurface,
          darkSurface: nextDarkSurface,
          outlineStyle: p.outlineStyle ?? settings.outlineStyle,
          reduceMotion: p.reduceMotion ?? settings.reduceMotion,
          interfaceScale:
            p.interfaceScale !== undefined
              ? Math.min(125, Math.max(85, Math.round(p.interfaceScale)))
              : settings.interfaceScale,
          density: p.density ?? settings.density,
          uiFont: p.uiFont ?? settings.uiFont,
          readingFont: p.readingFont ?? settings.readingFont,
          monoFont: p.monoFont ?? settings.monoFont,
        };
        const activeSurface = settings.dark ? settings.darkSurface : settings.lightSurface;
        const cssVars = computeMockCssVars(
          settings.dark,
          settings.accent,
          settings.customAccent,
          activeSurface,
        );
        const result: RpcResult<'theme.setAppearance'> = {
          cssVars,
          dark: settings.dark,
          newLook: settings.newLook,
          accent: settings.accent,
          outlineStyle: settings.outlineStyle,
          reduceMotion: settings.reduceMotion,
          themeMode: settings.themeMode,
          customAccent: settings.customAccent,
          lightSurface: settings.lightSurface,
          darkSurface: settings.darkSurface,
          interfaceScale: settings.interfaceScale,
          density: settings.density,
          uiFont: settings.uiFont,
          readingFont: settings.readingFont,
          monoFont: settings.monoFont,
          accentContrast: 5.2,
        };
        emit({
          type: 'theme.changed',
          cssVars,
          dark: settings.dark,
          newLook: settings.newLook,
          accent: settings.accent,
          outlineStyle: settings.outlineStyle,
          reduceMotion: settings.reduceMotion,
          themeMode: settings.themeMode,
          customAccent: settings.customAccent,
          lightSurface: settings.lightSurface,
          darkSurface: settings.darkSurface,
          interfaceScale: settings.interfaceScale,
          density: settings.density,
          uiFont: settings.uiFont,
          readingFont: settings.readingFont,
          monoFont: settings.monoFont,
        });
        return reply<'theme.setAppearance'>(result);
      }

      case 'theme.resetLook': {
        settings = {
          ...settings,
          dark: true,
          themeMode: 'system',
          newLook: true,
          accent: 'coral',
          customAccent: '',
          lightSurface: 'papier2',
          darkSurface: 'nocny2',
          outlineStyle: 'dots',
          reduceMotion: false,
          interfaceScale: 100,
          density: 'comfortable',
          uiFont: '',
          readingFont: '',
          monoFont: '',
        };
        const cssVars = computeMockCssVars(true, 'coral', '', 'nocny2');
        emit({
          type: 'theme.changed',
          cssVars,
          dark: true,
          newLook: true,
          accent: 'coral',
          outlineStyle: 'dots',
          reduceMotion: false,
          themeMode: 'system',
          customAccent: '',
          lightSurface: 'papier2',
          darkSurface: 'nocny2',
          interfaceScale: 100,
          density: 'comfortable',
          uiFont: '',
          readingFont: '',
          monoFont: '',
        });
        return reply<'theme.resetLook'>({
          cssVars,
          dark: true,
          newLook: true,
          accent: 'coral',
          outlineStyle: 'dots',
          reduceMotion: false,
          themeMode: 'system',
          customAccent: '',
          lightSurface: 'papier2',
          darkSurface: 'nocny2',
          interfaceScale: 100,
          density: 'comfortable',
          uiFont: '',
          readingFont: '',
          monoFont: '',
          accentContrast: 6.4,
        });
      }

      case 'vault.status': {
        const result: RpcResult<'vault.status'> = {
          open: vaultOpen,
          path: vaultPath,
          name: vaultName,
          pageCount: pages.size,
          recentVaults: recentVaults.map((v) => ({ ...v })),
          ...(isDocsVault ? { isDocsVault: true } : {}),
          ...(isDocsVault && previousUserVaultPath ? { previousVaultPath: previousUserVaultPath } : {}),
        };
        return reply<'vault.status'>(result);
      }

      case 'vault.open': {
        replaceUndo = null;
        const p = params as RpcParams<'vault.open'>;
        if (isDocsVault && savedUserPages) {
          pages.clear();
          for (const [k, v] of savedUserPages) pages.set(k, v);
          savedUserPages = null;
        }
        isDocsVault = false;
        vaultOpen = true;
        vaultPath = p.path;
        previousUserVaultPath = p.path;
        const existingIdx = recentVaults.findIndex((v) => v.path === p.path);
        const nowLabel =
          settings.language === 'en' ? 'now' : settings.language === 'de' ? 'jetzt' : 'teraz';
        if (existingIdx >= 0) {
          const [existing] = recentVaults.splice(existingIdx, 1);
          if (existing) {
            vaultName = existing.name;
            recentVaults.unshift({ ...existing, lastOpened: nowLabel });
          }
        } else {
          vaultName = p.path.split('/').filter(Boolean).pop() ?? 'Brulion';
          recentVaults.unshift({
            name: vaultName,
            path: p.path,
            lastOpened: nowLabel,
            syncLabel:
              settings.language === 'en' ? 'Local' : settings.language === 'de' ? 'Lokal' : 'Lokalny',
          });
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'opened' });
        const result: RpcResult<'vault.open'> = {
          open: vaultOpen,
          path: vaultPath,
          name: vaultName,
          pageCount: pages.size,
          recentVaults: recentVaults.map((v) => ({ ...v })),
        };
        return reply<'vault.open'>(result);
      }

      case 'vault.create': {
        replaceUndo = null;
        const p = params as RpcParams<'vault.create'>;
        if (isDocsVault && savedUserPages) {
          pages.clear();
          for (const [k, v] of savedUserPages) pages.set(k, v);
          savedUserPages = null;
        }
        isDocsVault = false;
        const cleanName = p.name.trim() || 'Brulion';
        const cleanPath = p.path.trim() || `~/${cleanName}`;
        vaultOpen = true;
        vaultPath = cleanPath;
        vaultName = cleanName;
        previousUserVaultPath = cleanPath;
        const nowLabel =
          settings.language === 'en' ? 'now' : settings.language === 'de' ? 'jetzt' : 'teraz';
        const existingIdx = recentVaults.findIndex((v) => v.path === cleanPath);
        if (existingIdx >= 0) {
          recentVaults.splice(existingIdx, 1);
        }
        recentVaults.unshift({
          name: cleanName,
          path: cleanPath,
          lastOpened: nowLabel,
          syncLabel:
            settings.language === 'en' ? 'Local' : settings.language === 'de' ? 'Lokal' : 'Lokalny',
        });
        // (The folder of a known notebook is not made anew.)
        emit({ type: 'vault.changed', vaultPath, reason: existingIdx >= 0 ? 'opened' : 'created' });
        const result: RpcResult<'vault.create'> = {
          open: vaultOpen,
          path: vaultPath,
          name: vaultName,
          pageCount: pages.size,
          recentVaults: recentVaults.map((v) => ({ ...v })),
        };
        return reply<'vault.create'>(result);
      }

      case 'vault.close': {
        replaceUndo = null;
        vaultOpen = false;
        emit({ type: 'vault.changed', vaultPath, reason: 'closed' });
        return reply<'vault.close'>({ closed: true });
      }

      case 'vault.delete': {
        const p = params as RpcParams<'vault.delete'>;
        const targetPath = p.path.trim();
        if (!targetPath) {
          throw new Error('Vault path cannot be empty');
        }
        const idx = recentVaults.findIndex((v) => v.path === targetPath);
        if (idx >= 0) {
          recentVaults.splice(idx, 1);
        }
        if (previousUserVaultPath === targetPath) {
          previousUserVaultPath = recentVaults[0]?.path ?? null;
        }
        const wasActive = !isDocsVault && vaultPath === targetPath;
        emit({
          type: 'vault.changed',
          vaultPath: targetPath,
          reason: p.deleteFiles ? 'deleted' : 'removed',
        });
        if (wasActive) {
          const next = recentVaults[0];
          if (next) {
            vaultOpen = true;
            vaultPath = next.path;
            vaultName = next.name;
            previousUserVaultPath = next.path;
            emit({ type: 'vault.changed', vaultPath, reason: 'opened' });
          } else {
            vaultOpen = false;
            vaultPath = '';
            vaultName = '';
          }
        }
        const status: VaultStatus = {
          open: vaultOpen,
          path: vaultPath,
          name: vaultName,
          pageCount: vaultOpen ? pages.size : 0,
          recentVaults: recentVaults.map((v) => ({ ...v })),
          ...(isDocsVault ? { isDocsVault: true } : {}),
          ...(isDocsVault && previousUserVaultPath ? { previousVaultPath: previousUserVaultPath } : {}),
        };
        const result: RpcResult<'vault.delete'> = {
          deletedPath: targetPath,
          filesDeleted: Boolean(p.deleteFiles),
          status,
        };
        return reply<'vault.delete'>(result);
      }

      case 'vault.openDocs': {
        replaceUndo = null;
        const p = (params ?? {}) as RpcParams<'vault.openDocs'>;
        if (p.toggle && isDocsVault) {
          if (savedUserPages) {
            pages.clear();
            for (const [k, v] of savedUserPages) pages.set(k, v);
            savedUserPages = null;
          }
          isDocsVault = false;
          const backPath = previousUserVaultPath ?? recentVaults[0]?.path ?? '';
          const backEntry = recentVaults.find((v) => v.path === backPath) ?? recentVaults[0];
          if (backEntry) {
            vaultOpen = true;
            vaultPath = backEntry.path;
            vaultName = backEntry.name;
            previousUserVaultPath = backEntry.path;
            emit({ type: 'vault.changed', vaultPath, reason: 'opened' });
          } else {
            vaultOpen = false;
            vaultPath = '';
            vaultName = '';
            emit({ type: 'vault.changed', vaultPath: '', reason: 'closed' });
          }
          const status: VaultStatus = {
            open: vaultOpen,
            path: vaultPath,
            name: vaultName,
            pageCount: vaultOpen ? pages.size : 0,
            recentVaults: recentVaults.map((v) => ({ ...v })),
          };
          const result: RpcResult<'vault.openDocs'> = {
            isDocsVault: false,
            status,
          };
          return reply<'vault.openDocs'>(result);
        }

        if (!isDocsVault) {
          savedUserPages = new Map(pages);
          if (vaultOpen && vaultPath) {
            previousUserVaultPath = vaultPath;
          }
        }
        const targetLang = p.language ?? settings.language;
        const docsFolder =
          targetLang === 'pl'
            ? 'Dokumentacja Brulionu'
            : targetLang === 'de'
              ? 'Brulion-Dokumentation'
              : 'Brulion Documentation';
        const welcomeId =
          targetLang === 'pl'
            ? 'Spis treści.md'
            : targetLang === 'de'
              ? 'Inhalt.md'
              : 'Contents.md';
        const gettingStartedId =
          targetLang === 'pl'
            ? 'Pierwsze kroki.md'
            : targetLang === 'de'
              ? 'Erste Schritte.md'
              : 'Getting started.md';
        const tocBody =
          targetLang === 'pl'
            ? `# Dokumentacja Brulionu\n\nTa dokumentacja jest wbudowanym poradnikiem offline dostępnym w każdej aplikacji Brulion.\n\n## Od czego zacząć\n- [[Pierwsze kroki|Pierwsze kroki]] — notatniki, pierwszy wpis, wyszukiwanie.\n`
            : targetLang === 'de'
              ? `# Brulion-Dokumentation\n\nDiese Dokumentation ist die eingebaute Offline-Anleitung in jeder Brulion-App.\n\n## Wo anfangen\n- [[Erste Schritte|Erste Schritte]] — Notizbücher, erster Eintrag, Suche.\n`
              : `# Brulion Documentation\n\nThis documentation is the built-in offline guide available in every Brulion app.\n\n## Where to start\n- [[Getting started|Getting started]] — notebooks, first entry, search.\n`;
        const gsBody =
          targetLang === 'pl'
            ? `# Pierwsze kroki\n\nDodawaj i usuwaj notatniki w przełączniku notatników. Wróć do [[Spis treści|Spisu treści]].\n`
            : targetLang === 'de'
              ? `# Erste Schritte\n\nNotizbücher im Wechsler hinzufügen und löschen. Zurück zu [[Inhalt|Inhalt]].\n`
              : `# Getting started\n\nAdd and delete notebooks in the notebook switcher. Back to [[Contents|Contents]].\n`;

        pages.clear();
        const tocPage: PageDetail = {
          id: welcomeId,
          title: docsFolder,
          folderId: 'pages',
          folderName: targetLang === 'pl' ? 'Strony' : targetLang === 'de' ? 'Seiten' : 'Pages',
          mode: 'document',
          favorite: false,
          updatedAt: 'teraz',
          properties: [{ key: 'brulion', value: 'document' }],
          tags: [targetLang === 'pl' ? 'dokumentacja' : targetLang === 'de' ? 'dokumentation' : 'documentation'],
          blocks: recomputeBlockMeta(markdownToBlocks(welcomeId, tocBody)),
          content: tocBody,
        };
        const gsPage: PageDetail = {
          id: gettingStartedId,
          title: gettingStartedId.replace(/\.md$/, ''),
          folderId: 'pages',
          folderName: targetLang === 'pl' ? 'Strony' : targetLang === 'de' ? 'Seiten' : 'Pages',
          mode: 'document',
          favorite: false,
          updatedAt: 'teraz',
          properties: [{ key: 'brulion', value: 'document' }],
          tags: [targetLang === 'pl' ? 'dokumentacja' : targetLang === 'de' ? 'dokumentation' : 'documentation'],
          blocks: recomputeBlockMeta(markdownToBlocks(gettingStartedId, gsBody)),
          content: gsBody,
        };
        pages.set(tocPage.id, tocPage);
        pages.set(gsPage.id, gsPage);

        isDocsVault = true;
        vaultOpen = true;
        vaultPath = `/brulion-docs/${docsFolder}`;
        vaultName = docsFolder;
        emit({ type: 'vault.changed', vaultPath, reason: 'opened' });
        const status: VaultStatus = {
          open: true,
          path: vaultPath,
          name: vaultName,
          pageCount: pages.size,
          recentVaults: recentVaults.map((v) => ({ ...v })),
          isDocsVault: true,
          ...(previousUserVaultPath ? { previousVaultPath: previousUserVaultPath } : {}),
        };
        const result: RpcResult<'vault.openDocs'> = {
          isDocsVault: true,
          welcomePageId: welcomeId,
          ...(previousUserVaultPath ? { previousVaultPath: previousUserVaultPath } : {}),
          status,
        };
        return reply<'vault.openDocs'>(result);
      }

      case 'tree.list': {
        return reply<'tree.list'>(buildTree());
      }

      case 'folder.create': {
        const p = params as RpcParams<'folder.create'>;
        const cleanName = validateRelativeFolderPath(p.name);
        if (!cleanName) {
          throw new Error('Folder name cannot be empty');
        }
        let parentPath = '';
        if (p.parentFolderId && p.parentFolderId.trim().length > 0) {
          parentPath = resolveMockFolder(p.parentFolderId).path;
        }
        const fullPath = parentPath ? `${parentPath}/${cleanName}` : cleanName;
        const folderId = fullPath;
        const folderName = fullPath;
        if (!customFolders.some((f) => f.id === folderId)) {
          customFolders.push({ id: folderId, name: folderName, path: fullPath });
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'folder.create'>({ folderId, folderName, path: fullPath });
      }

      case 'journal.list': {
        return reply<'journal.list'>(buildJournal());
      }

      case 'journal.dayPage': {
        const p = params as RpcParams<'journal.dayPage'>;
        const date = p.date.trim();
        if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) {
          throw new Error(`Not a date (YYYY-MM-DD): ${date}`);
        }
        const pageId = `journal-${date}`;
        return reply<'journal.dayPage'>({ date, pageId, exists: pages.has(pageId) });
      }

      case 'page.read': {
        const p = params as RpcParams<'page.read'>;
        const page = getPageOrUnwrittenDay(p.pageId);
        const enc = encryptedNotes.get(page.id);
        if (enc) {
          if (!unlockedNotes.has(page.id)) {
            return reply<'page.read'>({
              ...page,
              vaultPath,
              content: '',
              blocks: [],
              properties: [],
              tags: [],
              encrypted: true,
              unlocked: false,
              ...(enc.hint ? { encryptionHint: enc.hint } : {}),
            });
          }
          const blocks = recomputeBlockMeta(markdownToBlocks(page.id, enc.plaintext));
          return reply<'page.read'>({
            ...page,
            vaultPath,
            content: enc.plaintext,
            blocks,
            encrypted: true,
            unlocked: true,
            ...(enc.hint ? { encryptionHint: enc.hint } : {}),
          });
        }
        return reply<'page.read'>({ ...page, vaultPath });
      }

      case 'page.write': {
        const p = params as RpcParams<'page.write'>;
        if (p.vaultPath !== undefined && p.vaultPath !== vaultPath) {
          throw new RpcCallError(
            'The notebook this note is in is not open: nothing was written',
            'other_vault',
          );
        }
        // A day without a note is written by this, its first change.
        const { unwritten: wasUnwritten, ...page } = getPageOrUnwrittenDay(p.pageId);
        const enc = encryptedNotes.get(page.id);
        if (enc && !unlockedNotes.has(page.id)) {
          throw new RpcCallError('Encrypted note must be unlocked before editing', 'note_locked');
        }
        if (p.baseContent !== undefined) {
          const current = enc ? enc.plaintext : page.content;
          if (!sameNoteText(p.baseContent, current)) {
            throw new RpcCallError(
              'The note changed since it was read; nothing was written',
              'conflict',
              { pageId: page.id, currentContent: current },
            );
          }
        }
        if (enc) {
          enc.plaintext = p.content;
          const updatedBlocks = recomputeBlockMeta(markdownToBlocks(page.id, p.content));
          const updated: PageDetail = {
            ...page,
            title: p.title?.trim() || page.title,
            content: p.content,
            blocks: updatedBlocks,
            updatedAt: 'teraz',
            encrypted: true,
            unlocked: true,
            ...(enc.hint ? { encryptionHint: enc.hint } : {}),
          };
          pages.set(page.id, updated);
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
          return reply<'page.write'>({ ...updated, vaultPath });
        }
        if (page.content !== p.content) {
          recordPageHistory(page.id, page.content, 'edit');
        }
        const updatedBlocks = recomputeBlockMeta(markdownToBlocks(page.id, p.content));
        const updated: PageDetail = {
          ...page,
          title: p.title?.trim() || page.title,
          content: p.content,
          blocks: updatedBlocks,
          updatedAt: 'teraz',
        };
        pages.set(page.id, updated);
        if (wasUnwritten) notePeriodicWritten(page.id);
        emit({
          type: 'vault.changed',
          vaultPath,
          reason: page.folderId === 'folder-journals' ? 'journal' : 'pages',
        });
        return reply<'page.write'>({ ...updated, vaultPath });
      }

      case 'page.append': {
        const p = params as RpcParams<'page.append'>;
        if (!p.text.trim()) {
          throw new RpcCallError('page.append requires non-empty text', 'invalid_params');
        }
        const before = await call('page.read', { pageId: p.pageId });
        const created = before.unwritten === true;
        const next = appendText(before.content, p.text, (p.separator ?? 'blankLine') === 'blankLine');
        const page = await call('page.write', {
          pageId: p.pageId,
          content: next.content,
          baseContent: before.content,
        });
        return reply<'page.append'>({
          page,
          created,
          undo: {
            pageId: page.id,
            appended: next.appended,
            replaced: next.replaced,
            ...(created ? { deleteIfRestoredTo: before.content } : {}),
          },
        });
      }

      case 'page.unappend': {
        const p = params as RpcParams<'page.unappend'>;
        const current = await call('page.read', { pageId: p.pageId });
        const restored = current.unwritten
          ? null
          : removeAppended(current.content, p.appended, p.replaced ?? '');
        if (restored === null) {
          throw new RpcCallError(
            'The appended text was changed or removed since; nothing was undone',
            'conflict',
            { pageId: p.pageId, currentContent: current.content },
          );
        }
        if (p.deleteIfRestoredTo !== undefined && sameNoteText(p.deleteIfRestoredTo, restored)) {
          const deleted = await call('page.delete', { pageId: p.pageId });
          return reply<'page.unappend'>({ pageId: deleted.pageId, deleted: true });
        }
        const page = await call('page.write', {
          pageId: p.pageId,
          content: restored,
          baseContent: current.content,
        });
        return reply<'page.unappend'>({ pageId: page.id, deleted: false, page });
      }

      case 'page.create': {
        const p = params as RpcParams<'page.create'>;
        const id = nextId('page');
        const resolvedFolder = p.folderId ? resolveMockFolder(p.folderId) : { id: 'folder-notes', name: 'Notatki', path: '' };
        const folderId = resolvedFolder.id;
        const title =
          p.title?.trim() ||
          (settings.language === 'en' ? 'Untitled' : settings.language === 'de' ? 'Unbenannt' : 'Bez tytułu');
        const blocks: EditorBlock[] = [{ id: `${id}-b1`, indent: 0, text: '' }];
        const created: PageDetail = {
          id,
          title,
          folderId,
          folderName: resolvedFolder.name,
          mode: p.mode ?? settings.defaultNoteMode,
          favorite: false,
          updatedAt: 'teraz',
          properties: [],
          tags: [],
          blocks,
          content: '',
        };
        pages.set(id, created);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.create'>({ ...created, vaultPath });
      }

      case 'page.followLink': {
        const p = params as RpcParams<'page.followLink'>;
        const name = ((p.target.split('|')[0] ?? '').split('#')[0] ?? '')
          .replace(/\\$/, '')
          .replace(/\.md$/i, '')
          .trim();
        if (!name) throw new Error('Link target cannot be empty');
        const fold = (text: string) =>
          text.normalize('NFD').replace(/\p{M}/gu, '').toLocaleLowerCase('pl');
        const existing = [...pages.values()].find(
          (page) => fold(page.title) === fold(name) || fold(page.id) === fold(name),
        );
        if (existing) {
          return reply<'page.followLink'>({ pageId: existing.id, title: existing.title, created: false });
        }
        if (/\.(?!md$)[a-z][a-z0-9]{1,4}$/i.test(name)) {
          throw new Error(`Attachment not found: ${name}`);
        }
        const id = nextId('page');
        const created: PageDetail = {
          id,
          title: name,
          folderId: 'folder-notes',
          folderName: 'Notatki',
          mode: settings.defaultNoteMode,
          favorite: false,
          updatedAt: 'teraz',
          properties: [],
          tags: [],
          blocks: [{ id: `${id}-b1`, indent: 0, text: '' }],
          content: '',
        };
        pages.set(id, created);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.followLink'>({ pageId: id, title: name, created: true });
      }

      case 'page.rename': {
        const p = params as RpcParams<'page.rename'>;
        const page = getPageOrThrow(p.pageId);
        const trimmed = p.title.trim() || page.title;
        const updated: PageDetail = { ...page, title: trimmed, updatedAt: 'teraz' };
        pages.set(page.id, updated);
        tabs = tabs.map((tab) =>
          tab.target.destination === 'page' && tab.target.pageId === page.id
            ? { ...tab, title: trimmed }
            : tab,
        );
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.rename'>({ ...updated, vaultPath });
      }

      case 'page.move': {
        const p = params as RpcParams<'page.move'>;
        const page = getPageOrThrow(p.pageId);
        const target = resolveMockFolder(p.folderId);
        if (
          target.path &&
          target.id !== 'folder-projects' &&
          target.id !== 'folder-notes' &&
          target.id !== 'folder-journals' &&
          target.id !== 'folder-templates' &&
          !customFolders.some((f) => f.id === target.id)
        ) {
          customFolders.push({ id: target.id, name: target.name, path: target.path });
        }
        const updated: PageDetail = {
          ...page,
          folderId: target.id,
          folderName: target.name,
          updatedAt: 'teraz',
        };
        pages.set(page.id, updated);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.move'>({ ...updated, vaultPath });
      }

      case 'page.delete': {
        const p = params as RpcParams<'page.delete'>;
        const existing = pages.get(p.pageId);
        const deleted = pages.delete(p.pageId);
        if (deleted && existing) {
          const trashPath = `.trash/${existing.title} (20261207-140000).md`;
          trashRecords.unshift({
            item: {
              trashPath,
              originalPath: `${existing.title}.md`,
              title: existing.title,
              deletedAt: '2026-12-07 14:00',
              sizeBytes: Math.max(32, existing.content.length),
            },
            page: existing,
          });
        }
        // Rust `page_delete`: when the active tab showed the deleted page, its left neighbour
        // (or the first tab) becomes active.
        const activeRemovedPos = tabs.findIndex(
          (tab) =>
            tab.id === activeTabId &&
            tab.target.destination === 'page' &&
            tab.target.pageId === p.pageId,
        );
        tabs = tabs.filter((tab) => !(tab.target.destination === 'page' && tab.target.pageId === p.pageId));
        if (activeRemovedPos >= 0 && tabs.length > 0) {
          activeTabId = tabs[Math.min(Math.max(0, activeRemovedPos - 1), tabs.length - 1)]!.id;
        }
        if (tabs.length === 0) {
          tabs = [{ id: 'tab-journal', title: 'Dziennik', target: { destination: 'journal' } }];
          activeTabId = 'tab-journal';
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.delete'>({ deleted, pageId: p.pageId });
      }

      case 'page.backlinks': {
        const p = params as RpcParams<'page.backlinks'>;
        const target = getPageOrUnwrittenDay(p.pageId);
        const linked: BacklinkItem[] = [];
        const unlinked: BacklinkItem[] = [];
        const normTitle = normalizeForMatch(target.title);
        for (const candidate of pages.values()) {
          if (candidate.id === target.id) continue;
          for (const block of candidate.blocks) {
            if (block.text.includes(`[[${target.title}]]`)) {
              linked.push({
                pageId: candidate.id,
                pageTitle: candidate.title,
                blockId: block.id,
                snippet: block.text,
                updatedAt: candidate.updatedAt,
              });
            } else if (normTitle.length > 3 && normalizeForMatch(block.text).includes(normTitle)) {
              unlinked.push({
                pageId: candidate.id,
                pageTitle: candidate.title,
                blockId: block.id,
                snippet: block.text,
                updatedAt: candidate.updatedAt,
              });
            }
          }
        }
        return reply<'page.backlinks'>({ linked, unlinked });
      }

      case 'page.outline': {
        const p = params as RpcParams<'page.outline'>;
        const page = getPageOrUnwrittenDay(p.pageId);
        // As the shell: a locked note has no headings to show.
        const locked = encryptedNotes.has(page.id) && !unlockedNotes.has(page.id);
        return reply<'page.outline'>({ items: locked ? [] : extractHeadings(page) });
      }

      case 'page.richBlocks': {
        const p = params as RpcParams<'page.richBlocks'>;
        const page = getPageOrUnwrittenDay(p.pageId);
        return reply<'page.richBlocks'>(computeMockRichBlocks(page, pages, settings.dark));
      }

      case 'page.toggleFavorite': {
        const p = params as RpcParams<'page.toggleFavorite'>;
        const page = getPageOrThrow(p.pageId);
        const favorite = !page.favorite;
        pages.set(page.id, { ...page, favorite, updatedAt: 'teraz' });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.toggleFavorite'>({ pageId: page.id, favorite });
      }

      case 'page.setProperty': {
        const p = params as RpcParams<'page.setProperty'>;
        const page = getPageOrThrow(p.pageId);
        const key = p.key.trim();
        if (!key) {
          return reply<'page.setProperty'>({ properties: [...page.properties] });
        }
        const value = p.value.trim();
        const existingIdx = page.properties.findIndex(
          (prop) => normalizeForMatch(prop.key) === normalizeForMatch(key),
        );
        if (p.onlyNew && existingIdx >= 0) {
          throw new RpcCallError(`The note already has a property '${key}'`, 'exists');
        }
        const nextProperties = [...page.properties];
        if (existingIdx >= 0) {
          nextProperties[existingIdx] = { key: nextProperties[existingIdx]!.key, value };
        } else {
          nextProperties.push({ key, value });
        }
        pages.set(page.id, { ...page, properties: nextProperties, updatedAt: 'teraz' });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.setProperty'>({ properties: nextProperties });
      }

      case 'page.deleteProperty': {
        const p = params as RpcParams<'page.deleteProperty'>;
        const page = getPageOrThrow(p.pageId);
        const nextProperties = page.properties.filter(
          (prop) => normalizeForMatch(prop.key) !== normalizeForMatch(p.key),
        );
        pages.set(page.id, { ...page, properties: nextProperties, updatedAt: 'teraz' });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.deleteProperty'>({ properties: nextProperties });
      }

      case 'editor.open': {
        const p = params as RpcParams<'editor.open'>;
        const { unwritten: _unwritten, ...page } = getPageOrUnwrittenDay(p.pageId);
        if (p.mode && p.mode !== page.mode) {
          pages.set(page.id, { ...page, mode: p.mode });
        }
        const current = getPageOrUnwrittenDay(p.pageId);
        return reply<'editor.open'>({
          pageId: current.id,
          mode: current.mode,
          blocks: current.blocks.map((b) => ({ ...b })),
          source: current.content,
        });
      }

      case 'editor.blocks': {
        const p = params as RpcParams<'editor.blocks'>;
        const page = getPageOrUnwrittenDay(p.pageId);
        return reply<'editor.blocks'>({
          pageId: page.id,
          mode: page.mode,
          blocks: page.blocks.map((b) => ({ ...b })),
          source: page.content,
        });
      }

      case 'editor.command': {
        const p = params as RpcParams<'editor.command'>;
        const { unwritten: wasUnwritten, ...page } = getPageOrUnwrittenDay(p.pageId);
        let blocks = cloneBlocks(page.blocks);
        let mode = page.mode;
        let content = page.content;
        let draftKeptAs: string | undefined;
        let pasteFocus: { blockId: string; offset: number } | undefined;
        const cmd = p.command;

        if (cmd.type === 'undo') {
          const stack = undoStacks.get(page.id) ?? [];
          const previous = stack.pop();
          if (previous) {
            const redo = redoStacks.get(page.id) ?? [];
            redo.push({
              blocks: cloneBlocks(page.blocks),
              content: page.content,
              mode: page.mode,
            });
            redoStacks.set(page.id, redo);
            blocks = recomputeBlockMeta(previous.blocks);
            content = previous.content;
            mode = previous.mode;
          }
        } else if (cmd.type === 'redo') {
          const redo = redoStacks.get(page.id) ?? [];
          const nextSnap = redo.pop();
          if (nextSnap) {
            const stack = undoStacks.get(page.id) ?? [];
            stack.push({
              blocks: cloneBlocks(page.blocks),
              content: page.content,
              mode: page.mode,
            });
            undoStacks.set(page.id, stack);
            blocks = recomputeBlockMeta(nextSnap.blocks);
            content = nextSnap.content;
            mode = nextSnap.mode;
          }
        } else {
          const isUndoable = cmd.type !== 'toggleBlockFold' && cmd.type !== 'setMode';
          let mutated = false;

          // Mock only: the common shapes of Rust's `PasteMarkdown` (`editor.rs`). Lines of the
          // Markdown are blocks ("- " / "  - " list markers dropped, relative depth kept); one
          // line goes in as text (behind other text a plain paste keeps its dash); the first
          // joins the text before the caret, the text after it goes to the end of the last.
          const pasteIntoBlock = (
            idx: number,
            textNow: string,
            fromAt: number,
            toAt: number,
            markdown: string,
            plain: boolean,
          ) => {
            const anchor = blocks[idx]!;
            const from = Math.max(0, Math.min(textNow.length, fromAt));
            const to = Math.max(from, Math.min(textNow.length, toAt));
            const marker = /^(\s*)(?:[-*+]|\d{1,9}[.)])\s+(.*)$/;
            // As the shell reads it: blank lines part paragraphs; lines with list markers are
            // items; lines with none, with no blank line between them, are one text block.
            const items: Array<{ depth: number; text: string; marked: boolean }> = [];
            for (const chunk of markdown.replace(/\r\n?/g, '\n').replace(/\n+$/, '').split(/\n[ \t]*\n/)) {
              const lines = chunk.split('\n').filter((line) => line.trim().length > 0);
              if (lines.length === 0) continue;
              if (!lines.some((line) => marker.test(line))) {
                items.push({ depth: 0, text: lines.join('\n'), marked: false });
                continue;
              }
              for (const line of lines) {
                const m = marker.exec(line);
                items.push(
                  m
                    ? { depth: Math.floor(m[1]!.replace(/\t/g, '  ').length / 2), text: m[2]!, marked: true }
                    : { depth: 0, text: line, marked: false },
                );
              }
            }
            const before = textNow.slice(0, from);
            const after = textNow.slice(to);
            if (items.length <= 1) {
              const one = items[0];
              const inserted = one ? (plain && one.marked && from > 0 ? markdown : one.text) : '';
              blocks[idx] = { ...anchor, text: `${before}${inserted}${after}` };
              pasteFocus = { blockId: anchor.id, offset: before.length + inserted.length };
            } else {
              blocks[idx] = { ...anchor, text: `${before}${items[0]!.text}` };
              let at = idx;
              for (const item of items.slice(1)) {
                at += 1;
                blocks.splice(at, 0, {
                  id: nextId('blk'),
                  indent: Math.min(6, anchor.indent + item.depth - items[0]!.depth),
                  text: item.text,
                  isTask: false,
                  done: false,
                });
              }
              const last = blocks[at]!;
              pasteFocus = { blockId: last.id, offset: last.text.length };
              blocks[at] = { ...last, text: `${last.text}${after}` };
            }
          };

          const focusNewBlock = (idx: number, paste?: BlockPaste) => {
            const { id, text: own } = blocks[idx]!;
            pasteFocus = { blockId: id, offset: own.length };
            if (paste) pasteIntoBlock(idx, own, paste.at, paste.at, paste.markdown, paste.plain === true);
          };

          const removeBlock = (idx: number) => {
            const removed = blocks[idx]!;
            blocks.splice(idx, 1);
            for (let j = idx; j < blocks.length && blocks[j]!.indent > removed.indent; j += 1) {
              blocks[j] = { ...blocks[j]!, indent: Math.max(0, blocks[j]!.indent - 1) };
            }
          };
          const takeOut = (old: ReplacedBlock | undefined) => {
            const idx = blocks.findIndex((b) => b.id === old?.blockId && b.text === old.reads);
            if (idx >= 0) removeBlock(idx);
          };

          switch (cmd.type) {
            case 'appendBlock': {
              // As the shell: an empty text appends an empty block (a rich-text paste into the
              // add-a-block row pastes into it).
              const text = cmd.text.trim();
              {
                pushUndoSnapshot(page);
                takeOut(cmd.insteadOf);
                blocks.push({
                  id: nextId('blk'),
                  indent: Math.max(0, Math.min(6, cmd.indent ?? 0)),
                  text,
                  isTask: cmd.isTask ?? false,
                  done: false,
                  ticks: [{ kind: 'edit', label: 'edytujesz', description: 'Editing this block' }],
                });
                focusNewBlock(blocks.length - 1, cmd.paste);
                mutated = true;
              }
              break;
            }
            case 'updateBlock': {
              const index = blocks.findIndex((b) => b.id === cmd.blockId);
              const target = blocks[index];
              if (
                target &&
                cmd.baseText !== undefined &&
                target.text !== cmd.baseText &&
                target.text !== cmd.text
              ) {
                // The block changed under the typing (it no longer reads `baseText`): it stays
                // as it is, and what was typed becomes a block of its own below its subtree.
                pushUndoSnapshot(page);
                draftKeptAs = nextId('blk');
                blocks.splice(findSubtreeEnd(blocks, index) + 1, 0, {
                  id: draftKeptAs,
                  indent: target.indent,
                  text: cmd.text,
                  isTask: Boolean(target.isTask),
                  done: false,
                });
                mutated = true;
              } else if (target && target.text !== cmd.text) {
                pushUndoSnapshot(page);
                blocks = blocks.map((b) =>
                  b.id === cmd.blockId ? { ...b, text: cmd.text } : b,
                );
                mutated = true;
              }
              break;
            }
            case 'insertBlockAfter': {
              pushUndoSnapshot(page);
              takeOut(cmd.insteadOf);
              const idx = blocks.findIndex((b) => b.id === cmd.afterBlockId);
              const ref = idx >= 0 ? blocks[idx] : blocks[blocks.length - 1];
              const insertAt = idx >= 0 ? idx + 1 : blocks.length;
              blocks.splice(insertAt, 0, {
                id: nextId('blk'),
                indent: Math.max(0, Math.min(6, cmd.indent ?? ref?.indent ?? 0)),
                text: cmd.text ?? '',
                isTask: cmd.isTask ?? false,
                done: false,
              });
              focusNewBlock(insertAt, cmd.paste);
              mutated = true;
              break;
            }
            case 'insertBlockBefore': {
              const idx = blocks.findIndex((b) => b.id === cmd.beforeBlockId);
              if (idx < 0) throw new Error(`Block not found: ${cmd.beforeBlockId}`);
              pushUndoSnapshot(page);
              blocks.splice(idx, 0, {
                id: nextId('blk'),
                indent: Math.max(0, Math.min(6, cmd.indent ?? blocks[idx]!.indent)),
                text: cmd.text ?? '',
                isTask: cmd.isTask ?? false,
                done: false,
              });
              focusNewBlock(idx);
              mutated = true;
              break;
            }
            case 'splitBlock': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                pushUndoSnapshot(page);
                const current = blocks[idx]!;
                const clamped = Math.max(0, Math.min(current.text.length, cmd.offset));
                const before = current.text.slice(0, clamped);
                const after = current.text.slice(clamped);
                // (Mock only: code is what follows an odd number of fence lines.)
                const isLone = !current.text.includes('\n');
                const isOpen = (before.match(/^```/gm) ?? []).length % 2 === 1;
                if (isOpen && (!isLone || after.trim() === '')) {
                  const text = isLone ? `${before}\n\n\`\`\`` : `${before}\n${after}`;
                  blocks[idx] = { ...current, text };
                  pasteFocus = { blockId: current.id, offset: clamped + 1 };
                  mutated = true;
                  break;
                }
                // (As the shell: at the start of a text the new block is an empty one above it.)
                const isAtStart = clamped === 0 && after !== '';
                if (!isAtStart) blocks[idx] = { ...current, text: before };
                const below = current.collapsed ? findSubtreeEnd(blocks, idx) + 1 : idx + 1;
                blocks.splice(isAtStart ? idx : below, 0, {
                  id: nextId('blk'),
                  indent: current.indent,
                  text: isAtStart ? '' : after,
                  isTask: Boolean(current.isTask),
                  done: false,
                });
                mutated = true;
              }
              break;
            }
            case 'mergeWithPrevious': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx > 0) {
                pushUndoSnapshot(page);
                const prev = blocks[idx - 1]!;
                const curr = blocks[idx]!;
                blocks[idx - 1] = {
                  ...prev,
                  text: `${prev.text}${curr.text}`,
                };
                blocks.splice(idx, 1);
                // Keep descendants valid relative to previous block's indent
                const maxAllowed = prev.indent + 1;
                for (let j = idx; j < blocks.length; j += 1) {
                  if (blocks[j]!.indent > curr.indent) {
                    if (blocks[j]!.indent > maxAllowed) {
                      blocks[j] = { ...blocks[j]!, indent: maxAllowed };
                    }
                  } else {
                    break;
                  }
                }
                mutated = true;
              }
              break;
            }
            case 'deleteBlock': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                pushUndoSnapshot(page);
                if (blocks.length === 1) {
                  blocks[0] = { ...blocks[0]!, text: '', isTask: false, done: false };
                } else {
                  removeBlock(idx);
                }
                mutated = true;
              }
              break;
            }
            case 'indentBlock': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx > 0) {
                const prev = blocks[idx - 1]!;
                const curr = blocks[idx]!;
                const maxIndent = Math.min(6, prev.indent + 1);
                if (curr.indent < maxIndent) {
                  pushUndoSnapshot(page);
                  const end = findSubtreeEnd(blocks, idx);
                  for (let j = idx; j <= end; j += 1) {
                    blocks[j] = { ...blocks[j]!, indent: Math.min(6, blocks[j]!.indent + 1) };
                  }
                  if (prev.collapsed) {
                    blocks[idx - 1] = { ...prev, collapsed: false };
                  }
                  mutated = true;
                }
              }
              break;
            }
            case 'outdentBlock': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0 && blocks[idx]!.indent > 0) {
                pushUndoSnapshot(page);
                const end = findSubtreeEnd(blocks, idx);
                for (let j = idx; j <= end; j += 1) {
                  blocks[j] = { ...blocks[j]!, indent: Math.max(0, blocks[j]!.indent - 1) };
                }
                mutated = true;
              }
              break;
            }
            case 'moveBlock': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                const currIndent = blocks[idx]!.indent;
                const end = findSubtreeEnd(blocks, idx);
                const subtree = blocks.slice(idx, end + 1);

                if (cmd.direction === 'up' && idx > 0) {
                  let targetIdx = idx - 1;
                  while (targetIdx > 0 && blocks[targetIdx]!.indent > currIndent) {
                    targetIdx -= 1;
                  }
                  if (blocks[targetIdx]!.indent === currIndent) {
                    pushUndoSnapshot(page);
                    blocks.splice(idx, subtree.length);
                    blocks.splice(targetIdx, 0, ...subtree);
                    mutated = true;
                  }
                } else if (cmd.direction === 'down' && end < blocks.length - 1) {
                  const nextStart = end + 1;
                  if (blocks[nextStart]!.indent === currIndent) {
                    const nextEnd = findSubtreeEnd(blocks, nextStart);
                    pushUndoSnapshot(page);
                    const nextSubtree = blocks.slice(nextStart, nextEnd + 1);
                    blocks.splice(idx, subtree.length + nextSubtree.length, ...nextSubtree, ...subtree);
                    mutated = true;
                  }
                }
              }
              break;
            }
            case 'moveBlockTo': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                const end = findSubtreeEnd(blocks, idx);
                if (cmd.targetGap <= idx || cmd.targetGap > end + 1) {
                  pushUndoSnapshot(page);
                  const oldIndent = blocks[idx]!.indent;
                  const delta = Math.max(0, cmd.targetDepth) - oldIndent;
                  const subtree = blocks.slice(idx, end + 1).map((b) => ({
                    ...b,
                    indent: Math.max(0, b.indent + delta),
                  }));
                  blocks.splice(idx, subtree.length);
                  const insertAt = cmd.targetGap > idx ? cmd.targetGap - subtree.length : cmd.targetGap;
                  blocks.splice(Math.max(0, Math.min(blocks.length, insertAt)), 0, ...subtree);
                  mutated = true;
                }
              }
              break;
            }
            case 'moveRange': {
              const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
              const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
              if (a >= 0 && b >= 0) {
                const first = Math.min(a, b);
                const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
                if (cmd.targetGap <= first || cmd.targetGap > lastEnd + 1) {
                  pushUndoSnapshot(page);
                  const oldIndent = blocks[first]!.indent;
                  const delta = Math.max(0, cmd.targetDepth) - oldIndent;
                  const slice = blocks.slice(first, lastEnd + 1).map((item) => ({
                    ...item,
                    indent: Math.max(0, item.indent + delta),
                  }));
                  blocks.splice(first, slice.length);
                  const insertAt = cmd.targetGap > first ? cmd.targetGap - slice.length : cmd.targetGap;
                  blocks.splice(Math.max(0, Math.min(blocks.length, insertAt)), 0, ...slice);
                  mutated = true;
                }
              }
              break;
            }
            case 'removeRange': {
              const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
              const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
              if (a >= 0 && b >= 0) {
                const first = Math.min(a, b);
                const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
                pushUndoSnapshot(page);
                blocks.splice(first, lastEnd - first + 1);
                mutated = true;
              }
              break;
            }
            case 'indentRange': {
              const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
              const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
              if (a >= 0 && b >= 0) {
                const first = Math.min(a, b);
                const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
                if (first > 0) {
                  pushUndoSnapshot(page);
                  for (let i = first; i <= lastEnd; i += 1) {
                    blocks[i] = { ...blocks[i]!, indent: Math.min(6, blocks[i]!.indent + 1) };
                  }
                  mutated = true;
                }
              }
              break;
            }
            case 'outdentRange': {
              const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
              const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
              if (a >= 0 && b >= 0) {
                const first = Math.min(a, b);
                const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
                pushUndoSnapshot(page);
                for (let i = first; i <= lastEnd; i += 1) {
                  blocks[i] = { ...blocks[i]!, indent: Math.max(0, blocks[i]!.indent - 1) };
                }
                mutated = true;
              }
              break;
            }
            case 'setTaskStatus': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                pushUndoSnapshot(page);
                const st = cmd.status.toLowerCase();
                if (!st || st === 'none') {
                  blocks[idx] = { ...blocks[idx]!, isTask: false, done: false, taskStatus: undefined };
                } else {
                  blocks[idx] = {
                    ...blocks[idx]!,
                    isTask: true,
                    done: st === 'done' || st === 'cancelled',
                    taskStatus: st,
                  };
                }
                mutated = true;
              }
              break;
            }
            case 'setBlockPriority': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                pushUndoSnapshot(page);
                const pr = cmd.priority.toLowerCase();
                blocks[idx] = {
                  ...blocks[idx]!,
                  priority: pr === 'a' || pr === 'b' || pr === 'c' ? pr : undefined,
                };
                mutated = true;
              }
              break;
            }
            case 'setBlockDate': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                pushUndoSnapshot(page);
                const cur = blocks[idx]!;
                const kind = cmd.kind.toLowerCase();
                const dateVal = cmd.date?.trim() || undefined;
                const timeVal = cmd.time?.trim() || undefined;
                const recVal = cmd.recurrence !== undefined ? (cmd.recurrence.trim() || undefined) : cur.recurrence;
                if (kind === 'due') {
                  blocks[idx] = { ...cur, due: dateVal, dueIso: dateVal, recurrence: recVal };
                } else if (kind === 'scheduled') {
                  blocks[idx] = { ...cur, scheduled: dateVal, scheduledIso: dateVal, recurrence: recVal };
                } else if (kind === 'start') {
                  blocks[idx] = { ...cur, start: dateVal, startIso: dateVal, recurrence: recVal };
                } else if (kind === 'reminder') {
                  blocks[idx] = {
                    ...cur,
                    reminder: dateVal ? (timeVal ? `${dateVal} ${timeVal}` : dateVal) : undefined,
                    reminderIso: dateVal,
                    reminderTime: timeVal,
                    reminderAlarm: dateVal ? Boolean(cmd.alarm) : undefined,
                    recurrence: recVal,
                  };
                } else if (kind === 'recurrence') {
                  blocks[idx] = { ...cur, recurrence: recVal };
                }
                mutated = true;
              }
              break;
            }
            case 'setBlockDependency': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx >= 0) {
                pushUndoSnapshot(page);
                let depId = cmd.dependencyId.trim();
                if (cmd.action === 'add' && !depId && cmd.targetBlockId) {
                  const tIdx = blocks.findIndex((b) => b.id === cmd.targetBlockId);
                  if (tIdx >= 0) {
                    depId = blocks[tIdx]!.taskId || `t${Math.random().toString(36).slice(2, 6)}`;
                    blocks[tIdx] = { ...blocks[tIdx]!, taskId: depId };
                  }
                }
                const prevDeps = blocks[idx]!.dependsOn ?? [];
                const nextDeps =
                  cmd.action === 'remove'
                    ? prevDeps.filter((d) => d !== depId)
                    : depId && !prevDeps.includes(depId)
                      ? [...prevDeps, depId]
                      : prevDeps;
                blocks[idx] = {
                  ...blocks[idx]!,
                  dependsOn: nextDeps.length > 0 ? nextDeps : undefined,
                  blocked: nextDeps.length > 0 ? true : undefined,
                };
                mutated = true;
              }
              break;
            }
            case 'ensureBlockId': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx < 0) {
                throw new RpcCallError(`Block not found: ${cmd.blockId}`, 'not_found');
              }
              if (!blocks[idx]!.blockId) {
                pushUndoSnapshot(page);
                const newId = `b${idx + 1}x9k`;
                blocks[idx] = { ...blocks[idx]!, blockId: newId };
                mutated = true;
              }
              break;
            }
            case 'pasteMarkdown': {
              const idx = blocks.findIndex((b) => b.id === cmd.blockId);
              if (idx < 0) throw new Error(`Block not found: ${cmd.blockId}`);
              pushUndoSnapshot(page);
              pasteIntoBlock(idx, cmd.text, cmd.from, cmd.to, cmd.markdown, cmd.plain === true);
              mutated = true;
              break;
            }
            case 'toggleBlockFold': {
              blocks = blocks.map((b) =>
                b.id === cmd.blockId ? { ...b, collapsed: !b.collapsed } : b,
              );
              break;
            }
            case 'toggleBlockTask': {
              const target = blocks.find((b) => b.id === cmd.blockId);
              if (target) {
                pushUndoSnapshot(page);
                blocks = blocks.map((b) =>
                  b.id === cmd.blockId
                    ? b.isTask
                      ? { ...b, done: !b.done }
                      : { ...b, isTask: true, done: false }
                    : b,
                );
                mutated = true;
              }
              break;
            }
            case 'setMode': {
              mode = cmd.mode;
              break;
            }
            case 'replaceSource': {
              pushUndoSnapshot(page);
              content = cmd.source;
              blocks = markdownToBlocks(page.id, content);
              mutated = true;
              break;
            }
          }

          blocks = recomputeBlockMeta(blocks);
          if (mutated && cmd.type !== 'replaceSource') {
            content = blocksToMarkdown(blocks);
          } else if (!isUndoable) {
            content = page.content;
          }
        }

        if (wasUnwritten && content === page.content && mode === page.mode) {
          // A day without a note stays one until something is written into it.
          return reply<'editor.command'>({ pageId: page.id, mode, blocks, source: content });
        }
        if (wasUnwritten) notePeriodicWritten(page.id);
        pages.set(page.id, {
          ...page,
          mode,
          blocks,
          content,
          updatedAt: 'teraz',
        });
        emit({
          type: 'vault.changed',
          vaultPath,
          reason: page.folderId === 'folder-journals' ? 'journal' : 'pages',
        });
        return reply<'editor.command'>({
          pageId: page.id,
          mode,
          blocks,
          source: content,
          ...(draftKeptAs ? { draftKeptAs } : {}),
          ...(pasteFocus ? { focus: pasteFocus } : {}),
          changes: blockChanges(page.blocks, blocks),
        });
      }

      case 'tasks.list': {
        const p = params as RpcParams<'tasks.list'>;
        return reply<'tasks.list'>(buildTasksList(p));
      }

      case 'tasks.toggle': {
        const p = params as RpcParams<'tasks.toggle'>;
        let toggled: TaskItem | null = null;
        tasks = tasks.map((item) => {
          if (item.id !== p.taskId) return item;
          const nextDone = p.done ?? !item.done;
          toggled = { ...item, done: nextDone };
          return toggled;
        });
        if (!toggled) {
          throw new Error(`Task not found: ${p.taskId}`);
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'tasks' });
        return reply<'tasks.toggle'>({ task: toggled, counts: computeTaskCounts() });
      }

      case 'tasks.add': {
        const p = params as RpcParams<'tasks.add'>;
        const text = p.text.trim();
        const isoDue =
          p.due && /^\d{4}-\d{2}-\d{2}$/.test(p.due.trim())
            ? p.due.trim()
            : p.due === 'tomorrow'
              ? '2026-12-08'
              : '2026-12-07';
        const section: TaskSectionKey =
          isoDue === '2026-12-08' ? 'tomorrow' : isoDue > '2026-12-08' ? 'thisWeek' : 'today';
        const dueLabel =
          isoDue === '2026-12-07' ? 'dziś' : isoDue === '2026-12-08' ? 'wt 8 gru' : isoDue;
        const tags = Array.from(text.matchAll(/#([\p{L}\p{N}_/-]+)/gu), (m) => m[1] ?? '');
        const targetDate =
          p.journalDate && /^\d{4}-\d{2}-\d{2}$/.test(p.journalDate.trim())
            ? p.journalDate.trim()
            : isoDue;
        const pageId = p.pageId ?? `journal-${targetDate}`;
        const pageTitle = pages.get(pageId)?.title ?? targetDate;
        const item: TaskItem = {
          id: nextId('task'),
          text,
          done: false,
          section,
          dueLabel,
          reminderLabel: p.reminder,
          priority: p.priority,
          status: 'todo',
          tags,
          pageId,
          pageTitle,
        };
        tasks = [item, ...tasks];
        const remTimeMatch = p.reminder?.match(/(\d{2}:\d{2})/);
        const calKind: CalendarItem['kind'] = p.reminder
          ? p.alarm
            ? 'alarm'
            : 'reminder'
          : 'task';
        calendarItems = [
          ...calendarItems,
          {
            id: nextId('cal'),
            date: isoDue,
            ...(remTimeMatch?.[1] ? { time: remTimeMatch[1] } : {}),
            title: text,
            kind: calKind,
            pageId,
            done: false,
          },
        ];
        emit({ type: 'vault.changed', vaultPath, reason: 'tasks' });
        return reply<'tasks.add'>({ task: item, counts: computeTaskCounts() });
      }

      case 'calendar.range': {
        const p = params as RpcParams<'calendar.range'>;
        const items = calendarItems.filter((item) => item.date >= p.start && item.date <= p.end);
        return reply<'calendar.range'>({
          start: p.start,
          end: p.end,
          today: '2026-12-07',
          items,
        });
      }

      case 'search.query': {
        const p = params as RpcParams<'search.query'>;
        const trimmed = p.query.trim();
        const rawTokens = trimmed.split(/\s+/).filter(Boolean);
        const compiledRegexes: RegExp[] = [];
        const plainTerms: string[] = [];
        const compileMockRegex = (pattern: string) => {
          try {
            return new RegExp(pattern, p.caseSensitive ? 'u' : 'iu');
          } catch (err) {
            const detail = err instanceof Error ? err.message : String(err);
            throw new RpcCallError(`Invalid regular expression: ${detail}`, 'invalid_params');
          }
        };
        for (const tok of rawTokens) {
          const body = tok.startsWith('-') && tok.length > 1 ? tok.slice(1) : tok;
          if (body.length >= 3 && body.startsWith('/') && body.endsWith('/')) {
            compiledRegexes.push(compileMockRegex(body.slice(1, -1)));
          } else if (p.regex) {
            compiledRegexes.push(compileMockRegex(body));
          } else {
            const folded = normalizeForMatch(tok);
            if (folded) plainTerms.push(folded);
          }
        }
        const results: SearchResult[] = [];
        const hasConditions = compiledRegexes.length > 0 || plainTerms.length > 0;

        for (const page of pages.values()) {
          const matchesText = (rawText: string) => {
            if (!hasConditions) return false;
            const hay = p.caseSensitive ? rawText : normalizeForMatch(rawText);
            return (
              plainTerms.every((term) => hay.includes(term)) &&
              compiledRegexes.every((re) => re.test(rawText))
            );
          };
          const matchingBlocks = page.blocks.filter((b) =>
            matchesText(`${page.title} ${b.text} ${(b.tags ?? []).join(' ')}`),
          );
          const titleMatches = matchesText(page.title);
          if (titleMatches || matchingBlocks.length > 0) {
            const first = matchingBlocks[0] ?? page.blocks[0];
            results.push({
              id: `sr-${page.id}`,
              pageId: page.id,
              pageTitle: page.title,
              folderName: page.folderName,
              kind: page.folderId === 'folder-journals' ? 'journal' : first?.isTask ? 'task' : 'page',
              snippet: first?.text || page.title,
              matchedTerms: rawTokens,
              tags: page.tags,
              extraMatches: Math.max(0, matchingBlocks.length - 1),
            });
          }
        }
        return reply<'search.query'>({
          query: p.query,
          total: results.length,
          results: results.slice(0, p.limit ?? 25),
        });
      }

      case 'tags.list': {
        const tagMap = new Map<string, Set<string>>();
        for (const page of pages.values()) {
          for (const tag of page.tags) {
            const set = tagMap.get(tag) ?? new Set<string>();
            set.add(page.id);
            tagMap.set(tag, set);
          }
          for (const block of page.blocks) {
            for (const tag of block.tags ?? []) {
              const set = tagMap.get(tag) ?? new Set<string>();
              set.add(page.id);
              tagMap.set(tag, set);
            }
          }
        }
        const entries: TagEntry[] = Array.from(tagMap.entries())
          .map(([name, pageSet]) => {
            const slash = name.lastIndexOf('/');
            return {
              name,
              count: pageSet.size,
              parent: slash > 0 ? name.slice(0, slash) : undefined,
              pageIds: Array.from(pageSet),
            };
          })
          .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
        return reply<'tags.list'>({ tags: entries });
      }

      case 'graph.data': {
        const pageList = Array.from(pages.values());
        const byTitle = new Map<string, PageDetail>();
        for (const page of pageList) {
          byTitle.set(normalizeForMatch(page.title), page);
        }
        const edges: GraphEdge[] = [];
        const edgeKeys = new Set<string>();
        const degree = new Map<string, number>();

        for (const page of pageList) {
          for (const block of page.blocks) {
            for (const linkTitle of block.links ?? []) {
              const target = byTitle.get(normalizeForMatch(linkTitle));
              if (target && target.id !== page.id) {
                const key = [page.id, target.id].sort().join('::');
                if (!edgeKeys.has(key)) {
                  edgeKeys.add(key);
                  edges.push({ source: page.id, target: target.id });
                  degree.set(page.id, (degree.get(page.id) ?? 0) + 1);
                  degree.set(target.id, (degree.get(target.id) ?? 0) + 1);
                }
              }
            }
          }
        }

        const total = Math.max(1, pageList.length);
        const nodes: GraphNode[] = pageList.map((page, index) => {
          const angle = (index / total) * Math.PI * 2 - Math.PI / 2;
          const radius = page.id === 'journal-2026-12-07' ? 0 : 120;
          return {
            id: page.id,
            title: page.title,
            isToday: page.id === 'journal-2026-12-07',
            isJournal: page.folderId === 'folder-journals',
            connections: degree.get(page.id) ?? 0,
            x: Math.round(220 + Math.cos(angle) * radius),
            y: Math.round(160 + Math.sin(angle) * radius),
          };
        });
        return reply<'graph.data'>({ nodes, edges });
      }

      case 'commands.list': {
        const p = params as RpcParams<'commands.list'>;
        const isExtOn = (id: string) => {
          const found = extensions.find(
            (e) =>
              e.id === id ||
              (id === 'nawyki' && e.id === 'ext-habits') ||
              (id === 'fiszki' && e.id === 'ext-flashcards') ||
              (id === 'silownia' && e.id === 'ext-gym'),
          );
          return found ? found.enabled : true;
        };
        const all = buildCommands().filter((cmd) => {
          if (cmd.id === 'go-habits') return isExtOn('nawyki');
          if (cmd.id === 'go-flashcards') return isExtOn('fiszki');
          if (cmd.id === 'go-gym') return isExtOn('silownia');
          return true;
        });
        const q = normalizeForMatch((p.query ?? '').trim());
        const filtered =
          q.length === 0
            ? all
            : all.filter((cmd) => {
                const hay = normalizeForMatch(
                  `${cmd.title} ${cmd.description ?? ''} ${(cmd.keywords ?? []).join(' ')}`,
                );
                return hay.includes(q);
              });
        return reply<'commands.list'>({ commands: filtered, recentIds: [...recentCommandIds] });
      }

      case 'commands.run': {
        const p = params as RpcParams<'commands.run'>;
        recentCommandIds = [p.commandId, ...recentCommandIds.filter((id) => id !== p.commandId)].slice(0, 4);
        switch (p.commandId) {
          case 'go-journal':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'journal' } });
          case 'go-tasks':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'tasks' } });
          case 'go-calendar':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'calendar' } });
          case 'go-flashcards':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'flashcards' } });
          case 'go-habits':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'habits' } });
          case 'go-gym':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'gym' } });
          case 'go-canvas':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'canvas', canvasId: 'canvas-main' } });
          case 'go-agents':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'agents' } });
          case 'go-projects':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'projects' } });
          case 'go-extensions':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'extensions' } });
          case 'go-settings':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'settings' } });
          case 'go-attachments':
            return reply<'commands.run'>({ ok: true, navigate: { destination: 'attachments' } });
          case 'new-page': {
            const created = await call('page.create', { title: p.argument });
            return reply<'commands.run'>({
              ok: true,
              navigate: { destination: 'page', pageId: created.id },
            });
          }
          case 'new-folder': {
            if (p.argument?.trim()) {
              const created = await call('folder.create', { name: p.argument.trim() });
              return reply<'commands.run'>({ ok: true, message: created.path });
            }
            return reply<'commands.run'>({ ok: true });
          }
          case 'new-tab': {
            const target = { destination: 'allPages' as const };
            await call('tabs.open', { target, activate: true });
            return reply<'commands.run'>({ ok: true, navigate: target });
          }
          case 'move-page': {
            return reply<'commands.run'>({ ok: true });
          }
          case 'toggle-theme': {
            await call('theme.setAppearance', { dark: !settings.dark });
            return reply<'commands.run'>({ ok: true });
          }
          case 'toggle-outline-style': {
            await call('theme.setAppearance', {
              outlineStyle: settings.outlineStyle === 'dots' ? 'lines' : 'dots',
            });
            return reply<'commands.run'>({ ok: true });
          }
          case 'sync-now': {
            await call('sync.trigger', {});
            return reply<'commands.run'>({ ok: true });
          }
          case 'open-docs':
            throw new RpcCallError(
              'The documentation is a notebook of its own: open it with vault.openDocs',
              'refused',
            );
          default:
            return reply<'commands.run'>({ ok: true });
        }
      }

      case 'tabs.state': {
        return reply<'tabs.state'>({ tabs: [...tabs], activeTabId });
      }

      case 'tabs.open': {
        const p = params as RpcParams<'tabs.open'>;
        const existing = tabs.find((t) => sameTabTarget(t.target, p.target));
        if (existing) {
          if (p.activate !== false) {
            activeTabId = existing.id;
          }
          return reply<'tabs.open'>({ tabs: [...tabs], activeTabId });
        }
        const resolvedTitle =
          p.title ??
          (p.target.pageId ? pages.get(p.target.pageId)?.title : undefined) ??
          p.target.destination;
        if (p.replace === true) {
          const activeIdx = tabs.findIndex((t) => t.id === activeTabId);
          const activeTab = activeIdx >= 0 ? tabs[activeIdx] : undefined;
          if (activeTab && !activeTab.pinned) {
            const updated: TabItem = {
              ...activeTab,
              title: resolvedTitle,
              target: p.target,
            };
            tabs = tabs.map((t, i) => (i === activeIdx ? updated : t));
            return reply<'tabs.open'>({ tabs: [...tabs], activeTabId });
          }
        }
        const tab: TabItem = {
          id: nextId('tab'),
          title: resolvedTitle,
          target: p.target,
        };
        tabs = [...tabs, tab];
        if (p.activate !== false) {
          activeTabId = tab.id;
        }
        return reply<'tabs.open'>({ tabs: [...tabs], activeTabId });
      }

      case 'tabs.close': {
        const p = params as RpcParams<'tabs.close'>;
        const idx = tabs.findIndex((t) => t.id === p.tabId);
        // Rust `tabs_close`: a pinned tab is never closed; the state comes back unchanged.
        if (idx >= 0 && !tabs[idx]!.pinned) {
          tabs = tabs.filter((t) => t.id !== p.tabId);
          if (tabs.length === 0) {
            tabs = [
              {
                id: 'tab-journal',
                title: JOURNAL_TAB_TITLE[settings.language],
                target: { destination: 'journal' },
              },
            ];
          }
          if (activeTabId === p.tabId) {
            activeTabId = (tabs[Math.max(0, idx - 1)] ?? tabs[0])!.id;
          }
        }
        return reply<'tabs.close'>({ tabs: [...tabs], activeTabId });
      }

      case 'tabs.select': {
        const p = params as RpcParams<'tabs.select'>;
        if (tabs.some((t) => t.id === p.tabId)) {
          activeTabId = p.tabId;
        }
        return reply<'tabs.select'>({ tabs: [...tabs], activeTabId });
      }

      case 'sync.status': {
        return reply<'sync.status'>({ ...syncStatus });
      }

      case 'sync.trigger': {
        syncStatus = {
          ...syncStatus,
          state: 'synced',
          lastSyncedAt: 'teraz',
          conflictCount: 0,
        };
        emit({ type: 'sync.status', status: { ...syncStatus } });
        emit({
          type: 'toast',
          id: nextId('toast'),
          message:
            settings.language === 'en'
              ? 'Synchronization complete'
              : settings.language === 'de'
                ? 'Synchronisierung abgeschlossen'
                : 'Synchronizacja zakończona',
          tone: 'success',
        });
        return reply<'sync.trigger'>({ ...syncStatus });
      }

      case 'agents.list': {
        const counts = countAgents();
        return reply<'agents.list'>({
          threads: threads.map((th) => ({ ...th, messages: th.messages.map((m) => ({ ...m })) })),
          waitingCount: counts.waitingCount,
          runningCount: counts.runningCount,
          devices: [...devices],
        });
      }

      case 'agents.send': {
        const p = params as RpcParams<'agents.send'>;
        const nonEmptyTrimmed = (raw?: string): string | undefined => {
          if (raw === undefined) return undefined;
          const t = raw.trim();
          return t.length > 0 ? t : undefined;
        };
        const applyOptTrimmed = <
          K extends
            | 'branch'
            | 'acpAgentId'
            | 'acpSessionId'
            | 'worktreePath'
            | 'envMode'
            | 'targetDeviceId',
        >(
          target: AgentThread,
          key: K,
          incoming: string | undefined,
        ) => {
          if (incoming === undefined) return;
          const trimmed = incoming.trim();
          if (trimmed.length > 0) {
            target[key] = trimmed;
          } else {
            delete target[key];
          }
        };
        let thread = p.threadId ? threads.find((th) => th.id === p.threadId) : undefined;
        if (thread) {
          const nextProject = nonEmptyTrimmed(p.project);
          if (nextProject) thread.project = nextProject;
          const nextModel = nonEmptyTrimmed(p.model);
          if (nextModel) thread.model = nextModel;
          if (p.mode !== undefined) thread.mode = p.mode;
          if (p.notesAccess !== undefined) thread.notesAccess = p.notesAccess;
          applyOptTrimmed(thread, 'branch', p.branch);
          applyOptTrimmed(thread, 'acpAgentId', p.acpAgentId);
          applyOptTrimmed(thread, 'acpSessionId', p.acpSessionId);
          applyOptTrimmed(thread, 'worktreePath', p.worktreePath);
          applyOptTrimmed(thread, 'envMode', p.envMode);
          applyOptTrimmed(thread, 'targetDeviceId', p.targetDeviceId);
        } else {
          const mode = p.mode ?? 'notes';
          const notesAccess =
            p.notesAccess !== undefined ? p.notesAccess : mode === 'notes' ? true : undefined;
          const branch = nonEmptyTrimmed(p.branch);
          const acpAgentId = nonEmptyTrimmed(p.acpAgentId);
          const acpSessionId = nonEmptyTrimmed(p.acpSessionId);
          const worktreePath = nonEmptyTrimmed(p.worktreePath);
          const envMode = nonEmptyTrimmed(p.envMode);
          const targetDeviceId = nonEmptyTrimmed(p.targetDeviceId);
          thread = {
            id: nextId('thread'),
            title: (p.message ?? 'Nowy wątek').slice(0, 48),
            project: nonEmptyTrimmed(p.project) ?? 'Notatki',
            model: nonEmptyTrimmed(p.model) ?? 'Claude Sonnet',
            mode,
            state: 'idle',
            updatedAgo: 'teraz',
            updatedAtMs: Date.now(),
            changedFilesCount: 0,
            messages: [],
            ...(notesAccess !== undefined ? { notesAccess } : {}),
            ...(branch ? { branch } : {}),
            ...(acpAgentId ? { acpAgentId } : {}),
            ...(acpSessionId ? { acpSessionId } : {}),
            ...(worktreePath ? { worktreePath } : {}),
            ...(envMode ? { envMode } : {}),
            ...(targetDeviceId ? { targetDeviceId } : {}),
          };
          threads.unshift(thread);
        }

        if (p.approvalDecision) {
          const { approvalId, decision } = p.approvalDecision;
          thread.messages = thread.messages.map((msg) => {
            if (msg.approval?.id !== approvalId) return msg;
            return {
              ...msg,
              approval: { ...msg.approval, resolved: decision },
              plan: msg.plan?.map((step) =>
                step.status === 'waiting'
                  ? { ...step, status: decision === 'reject' ? 'failed' : 'done' }
                  : step,
              ),
            };
          });
          thread.state = 'idle';
          thread.unread = false;
          thread.updatedAgo = 'teraz';
          thread.messages.push({
            id: nextId('msg'),
            role: 'assistant',
            text:
              decision === 'reject'
                ? 'Zatrzymałem polecenie zgodnie z decyzją użytkownika.'
                : 'Polecenie zakończyło się powodzeniem: wszystkie testy i budowanie przeszły bez błędów.',
            timestamp: 'teraz',
            workLog: decision === 'reject' ? 'Anulowano' : 'Pracował przez 6 s · uruchomiono check',
          });
        } else if (p.message && p.message.trim().length > 0) {
          const text = p.message.trim();
          thread.messages.push({
            id: nextId('msg'),
            role: 'user',
            text,
            timestamp: 'teraz',
          });
          thread.messages.push({
            id: nextId('msg'),
            role: 'assistant',
            text: `Przyjąłem polecenie w kontekście „${thread.project}”: ${text}`,
            timestamp: 'teraz',
            workLog: 'Pracował przez 2 s',
          });
          thread.state = 'idle';
          thread.unread = false;
          thread.updatedAgo = 'teraz';
        }

        const counts = countAgents();
        emit({
          type: 'agent.status',
          threadId: thread.id,
          state: thread.state,
          waitingCount: counts.waitingCount,
          runningCount: counts.runningCount,
        });
        return reply<'agents.send'>({ thread: { ...thread, messages: [...thread.messages] } });
      }

      case 'agents.fork': {
        const p = params as RpcParams<'agents.fork'>;
        const parent = threads.find((th) => th.id === p.threadId);
        if (!parent) {
          throw new Error(`Thread not found: ${p.threadId}`);
        }
        let messages = parent.messages.map((m) => ({ ...m }));
        if (p.fromMessageId) {
          const idx = messages.findIndex((m) => m.id === p.fromMessageId);
          if (idx >= 0) {
            messages = messages.slice(0, idx + 1);
          }
        }
        const forked: AgentThread = {
          ...parent,
          id: nextId('thread'),
          title: p.title?.trim() || `${parent.title} (fork)`,
          state: 'idle',
          updatedAgo: 'teraz',
          unread: false,
          messages,
          parentThreadId: parent.id,
          ...(p.fromMessageId ? { forkFromMessageId: p.fromMessageId } : {}),
          branchLabel: parent.title,
          updatedAtMs: Date.now(),
        };
        threads.unshift(forked);
        return reply<'agents.fork'>({ thread: { ...forked, messages: [...forked.messages] } });
      }

      case 'agents.rename': {
        const p = params as RpcParams<'agents.rename'>;
        const thread = threads.find((th) => th.id === p.threadId);
        if (!thread) {
          throw new Error(`Thread not found: ${p.threadId}`);
        }
        const nextTitle = p.title.trim();
        if (nextTitle) {
          thread.title = nextTitle;
          thread.updatedAtMs = Date.now();
        }
        return reply<'agents.rename'>({ thread: { ...thread, messages: [...thread.messages] } });
      }

      case 'agents.delete': {
        const p = params as RpcParams<'agents.delete'>;
        const idx = threads.findIndex((th) => th.id === p.threadId);
        const deleted = idx >= 0;
        if (deleted) {
          threads.splice(idx, 1);
        }
        return reply<'agents.delete'>({ deleted, threadId: p.threadId });
      }

      case 'agents.recordTurn': {
        const p = params as RpcParams<'agents.recordTurn'>;
        const nonEmptyTrimmed = (raw?: string): string | undefined => {
          if (raw === undefined) return undefined;
          const t = raw.trim();
          return t.length > 0 ? t : undefined;
        };
        const applyOptTrimmed = <
          K extends
            | 'acpAgentId'
            | 'acpSessionId'
            | 'worktreePath'
            | 'branch'
            | 'envMode'
            | 'targetDeviceId'
            | 'parentThreadId'
            | 'forkFromMessageId'
            | 'branchLabel',
        >(
          target: AgentThread,
          key: K,
          incoming: string | undefined,
        ) => {
          if (incoming === undefined) return;
          const trimmed = incoming.trim();
          if (trimmed.length > 0) {
            target[key] = trimmed;
          } else {
            delete target[key];
          }
        };
        let thread = p.threadId ? threads.find((th) => th.id === p.threadId) : undefined;
        if (thread) {
          const nextTitle = nonEmptyTrimmed(p.title);
          if (nextTitle) thread.title = nextTitle.slice(0, 80);
          const nextProject = nonEmptyTrimmed(p.project);
          if (nextProject) thread.project = nextProject;
          const nextModel = nonEmptyTrimmed(p.model);
          if (nextModel) thread.model = nextModel;
          if (p.mode !== undefined) thread.mode = p.mode;
          if (p.notesAccess !== undefined) thread.notesAccess = p.notesAccess;
          applyOptTrimmed(thread, 'acpAgentId', p.acpAgentId);
          applyOptTrimmed(thread, 'acpSessionId', p.acpSessionId);
          applyOptTrimmed(thread, 'worktreePath', p.worktreePath);
          applyOptTrimmed(thread, 'branch', p.branch);
          applyOptTrimmed(thread, 'envMode', p.envMode);
          applyOptTrimmed(thread, 'targetDeviceId', p.targetDeviceId);
          applyOptTrimmed(thread, 'parentThreadId', p.parentThreadId);
          applyOptTrimmed(thread, 'forkFromMessageId', p.forkFromMessageId);
          applyOptTrimmed(thread, 'branchLabel', p.branchLabel);
        } else {
          const mode = p.mode ?? 'notes';
          const notesAccess =
            p.notesAccess !== undefined ? p.notesAccess : mode === 'notes' ? true : undefined;
          const acpAgentId = nonEmptyTrimmed(p.acpAgentId);
          const acpSessionId = nonEmptyTrimmed(p.acpSessionId);
          const worktreePath = nonEmptyTrimmed(p.worktreePath);
          const branch = nonEmptyTrimmed(p.branch);
          const envMode = nonEmptyTrimmed(p.envMode);
          const targetDeviceId = nonEmptyTrimmed(p.targetDeviceId);
          const parentThreadId = nonEmptyTrimmed(p.parentThreadId);
          const forkFromMessageId = nonEmptyTrimmed(p.forkFromMessageId);
          const branchLabel = nonEmptyTrimmed(p.branchLabel);
          thread = {
            id: nonEmptyTrimmed(p.threadId) ?? nextId('thread'),
            title: (nonEmptyTrimmed(p.title) ?? nonEmptyTrimmed(p.userMessage) ?? 'Nowy wątek').slice(
              0,
              80,
            ),
            project: nonEmptyTrimmed(p.project) ?? 'Notatki',
            model: nonEmptyTrimmed(p.model) ?? 'Claude Sonnet',
            mode,
            state: 'idle',
            updatedAgo: 'teraz',
            changedFilesCount: 0,
            messages: [],
            updatedAtMs: Date.now(),
            ...(notesAccess !== undefined ? { notesAccess } : {}),
            ...(acpAgentId ? { acpAgentId } : {}),
            ...(acpSessionId ? { acpSessionId } : {}),
            ...(worktreePath ? { worktreePath } : {}),
            ...(branch ? { branch } : {}),
            ...(envMode ? { envMode } : {}),
            ...(targetDeviceId ? { targetDeviceId } : {}),
            ...(parentThreadId ? { parentThreadId } : {}),
            ...(forkFromMessageId ? { forkFromMessageId } : {}),
            ...(branchLabel ? { branchLabel } : {}),
          };
          threads.unshift(thread);
        }
        if (p.userMessage && p.userMessage.trim().length > 0) {
          thread.messages.push({
            id: nextId('msg'),
            role: 'user',
            text: p.userMessage.trim(),
            timestamp: 'teraz',
          });
        }
        if (
          p.assistantMessage !== undefined ||
          (p.proposedChanges && p.proposedChanges.length > 0) ||
          p.question ||
          (p.drawings && p.drawings.length > 0)
        ) {
          thread.messages.push({
            id: nextId('msg'),
            role: 'assistant',
            text: p.assistantMessage ?? '',
            timestamp: 'teraz',
            ...(p.thinking ? { thinking: p.thinking } : {}),
            ...(p.workLog ? { workLog: p.workLog } : {}),
            ...(p.changedFiles ? { changedFiles: p.changedFiles } : {}),
            ...(p.proposedChanges ? { proposedChanges: p.proposedChanges.map(mockProposedChange) } : {}),
            ...(p.question ? { question: mockQuestionCard(p.question) } : {}),
            ...(p.drawings ? { drawings: p.drawings } : {}),
          });
        }
        if (p.changeStatusUpdate) {
          const upd = p.changeStatusUpdate;
          for (const m of thread.messages) {
            if (m.id === upd.messageId && m.proposedChanges) {
              m.proposedChanges = m.proposedChanges.map((c) =>
                c.id === upd.changeId ? { ...c, status: upd.status } : c,
              );
            }
          }
        }
        if (p.questionAnswerUpdate) {
          const upd = p.questionAnswerUpdate;
          for (const m of thread.messages) {
            if (m.id === upd.messageId && m.question) {
              m.question = {
                ...m.question,
                ...(upd.optionId !== undefined ? { selectedOptionId: upd.optionId } : {}),
                ...(upd.customAnswer !== undefined ? { customAnswer: upd.customAnswer } : {}),
              };
            }
          }
        }
        thread.state = p.question ? 'waiting' : 'idle';
        thread.updatedAgo = 'teraz';
        thread.updatedAtMs = Date.now();
        return reply<'agents.recordTurn'>({ thread: { ...thread, messages: [...thread.messages] } });
      }

      case 'settings.get': {
        return reply<'settings.get'>({ ...settings });
      }

      case 'settings.set': {
        const p = params as RpcParams<'settings.set'>;
        const prevDark = settings.dark;
        const prevAccent = settings.accent;
        const prevOutline = settings.outlineStyle;
        const prevNewLook = settings.newLook;
        const prevReduceMotion = settings.reduceMotion;

        // Sound configs are read with Rust's defaults (`mode: 'default'`, empty uri and title).
        const { reminderSound, alarmSound, ...patch } = p.patch;
        const next: AppSettingsSnapshot = { ...settings, ...patch };
        if (typeof p.patch.snoozeMinutes === 'number') {
          next.snoozeMinutes = Math.min(120, Math.max(1, Math.round(p.patch.snoozeMinutes)));
        }
        if (typeof p.patch.alarmRingMinutes === 'number') {
          next.alarmRingMinutes = Math.min(60, Math.max(1, Math.round(p.patch.alarmRingMinutes)));
        }
        if (typeof p.patch.backgroundCheckMinutes === 'number') {
          const v = Math.round(p.patch.backgroundCheckMinutes);
          if (v <= 0) {
            next.backgroundCheckMinutes = 0;
          } else {
            let best = 15;
            for (const c of [15, 30, 60]) {
              if (Math.abs(c - v) <= Math.abs(best - v)) best = c;
            }
            next.backgroundCheckMinutes = best;
          }
        }
        if (reminderSound) {
          const uri = (reminderSound.uri ?? '').trim();
          const title = (reminderSound.title ?? '').trim().replace(/\s+/g, ' ');
          const requested = reminderSound.mode ?? 'default';
          const mode = requested === 'custom' && !uri ? 'default' : requested;
          next.reminderSound = { mode, uri, title };
        }
        if (alarmSound) {
          const uri = (alarmSound.uri ?? '').trim();
          const title = (alarmSound.title ?? '').trim().replace(/\s+/g, ' ');
          const requested = alarmSound.mode ?? 'default';
          const mode = requested === 'custom' && !uri ? 'default' : requested;
          next.alarmSound = { mode, uri, title };
        }
        settings = next;

        if (
          settings.dark !== prevDark ||
          settings.accent !== prevAccent ||
          settings.outlineStyle !== prevOutline ||
          settings.newLook !== prevNewLook ||
          settings.reduceMotion !== prevReduceMotion
        ) {
          emit({
            type: 'theme.changed',
            cssVars: computeMockCssVars(settings.dark, settings.accent),
            ...lookFields(),
          });
        }
        emit({
          type: 'settings.changed',
          settings: { ...settings },
        });
        return reply<'settings.set'>({ ...settings });
      }

      case 'extensions.list': {
        return reply<'extensions.list'>({
          extensions: extensions.map((ext) => ({
            ...ext,
            ...(mockExtSources.has(ext.id) ? { customized: true } : {}),
            commands: ext.commands.map((c) => ({ ...c })),
          })),
          overlay: {
            revision: 1,
            destinations: [],
            commands: extensions
              .filter((ext) => !ext.builtIn && ext.enabled && ext.trusted)
              .flatMap((ext) =>
                ext.commands.map((c) => ({
                  extension: ext.id,
                  extensionTitle: ext.name,
                  commandId: c.id,
                  label: c.title,
                })),
              ),
            live: [],
            replaced: [],
            contributions: [],
            themeVars: {},
            inputRules: [],
            tagStyles: [],
            viewReplacements: [],
          },
        });
      }

      case 'extensions.toggle': {
        const p = params as RpcParams<'extensions.toggle'>;
        let updated: ExtensionSummary | null = null;
        extensions = extensions.map((ext) => {
          if (ext.id !== p.id) return ext;
          updated = { ...ext, enabled: p.enabled, commands: ext.commands.map((c) => ({ ...c })) };
          return updated;
        });
        if (!updated) {
          throw new Error(`Extension not found: ${p.id}`);
        }
        emit({ type: 'extensions.changed', revision: Date.now() });
        return reply<'extensions.toggle'>({ extension: updated });
      }

      case 'extensions.runCommand': {
        const p = params as RpcParams<'extensions.runCommand'>;
        const ext = extensions.find((item) => item.id === p.extensionId);
        if (!ext) {
          return reply<'extensions.runCommand'>({ ok: false, message: `Unknown extension: ${p.extensionId}` });
        }
        if (!ext.enabled) {
          return reply<'extensions.runCommand'>({
            ok: false,
            message:
              settings.language === 'en'
                ? `${ext.name} is disabled`
                : settings.language === 'de'
                  ? `${ext.name} ist deaktiviert`
                  : `Rozszerzenie ${ext.name} jest wyłączone`,
          });
        }
        const cmd = ext.commands.find((c) => c.id === p.commandId);
        if (!cmd) {
          return reply<'extensions.runCommand'>({ ok: false, message: `Unknown command: ${p.commandId}` });
        }
        const message =
          settings.language === 'en'
            ? `${ext.name}: ran “${cmd.title}”`
            : settings.language === 'de'
              ? `${ext.name}: „${cmd.title}” ausgeführt`
              : `${ext.name}: wykonano „${cmd.title}”`;
        return reply<'extensions.runCommand'>({ ok: true, message });
      }

      case 'backups.list': {
        return reply<'backups.list'>({
          enabled: backupsEnabled,
          folder: backupsFolder,
          keep: backupsKeep,
          interval: backupsInterval,
          skipIfUnchanged: backupsSkipIfUnchanged,
          ...(backupsLastAt ? { lastBackupAt: backupsLastAt } : {}),
          backups: backups.map((b) => ({ ...b })),
        });
      }

      case 'backups.create': {
        backupSeq += 1;
        const hh = String(14).padStart(2, '0');
        const mm = String(Math.min(59, backupSeq)).padStart(2, '0');
        const created: BackupEntry = {
          name: `brulion-2026-12-07-${hh}${mm}.zip`,
          createdAt: `2026-12-07 ${hh}:${mm}`,
          sizeBytes: 4_850_000 + backupSeq * 4096,
          complete: true,
        };
        backups = [created, ...backups].slice(0, backupsKeep);
        backupsLastAt = created.createdAt;
        const message =
          settings.language === 'en'
            ? `Backup created: ${created.name}`
            : settings.language === 'de'
              ? `Sicherung erstellt: ${created.name}`
              : `Utworzono kopię zapasową: ${created.name}`;
        return reply<'backups.create'>({ created: true, backup: { ...created }, message });
      }

      case 'backups.saveConfig': {
        const p = params as RpcParams<'backups.saveConfig'>;
        if (typeof p.enabled === 'boolean') backupsEnabled = p.enabled;
        if (p.interval === 'off' || p.interval === 'daily' || p.interval === 'weekly') {
          backupsInterval = p.interval;
          if (p.interval === 'off') backupsEnabled = false;
        }
        if (typeof p.keep === 'number' && Number.isFinite(p.keep)) {
          backupsKeep = Math.min(100, Math.max(1, Math.floor(p.keep)));
        }
        if (typeof p.folder === 'string') {
          const trimmed = p.folder.trim();
          backupsFolder = trimmed.length > 0 ? trimmed : '~/Brulion/.brulion-backups';
        }
        if (typeof p.skipIfUnchanged === 'boolean') {
          backupsSkipIfUnchanged = p.skipIfUnchanged;
        }
        return reply<'backups.saveConfig'>({
          enabled: backupsEnabled,
          folder: backupsFolder,
          keep: backupsKeep,
          interval: backupsInterval,
          skipIfUnchanged: backupsSkipIfUnchanged,
          ...(backupsLastAt ? { lastBackupAt: backupsLastAt } : {}),
          backups: backups.map((b) => ({ ...b })),
        });
      }

      case 'backups.delete': {
        const p = params as RpcParams<'backups.delete'>;
        const before = backups.length;
        backups = backups.filter((b) => b.name !== p.backupName);
        return reply<'backups.delete'>({
          deleted: backups.length < before,
          list: {
            enabled: backupsEnabled,
            folder: backupsFolder,
            keep: backupsKeep,
            interval: backupsInterval,
            skipIfUnchanged: backupsSkipIfUnchanged,
            ...(backupsLastAt ? { lastBackupAt: backupsLastAt } : {}),
            backups: backups.map((b) => ({ ...b })),
          },
        });
      }

      case 'backups.runScheduled': {
        if (!backupsEnabled || backupsInterval === 'off') {
          return reply<'backups.runScheduled'>({
            decision: 'off',
            created: false,
            message: 'Automatic backups are off',
          });
        }
        backupSeq += 1;
        const created: BackupEntry = {
          name: `brulion-auto-2026-12-07-03${String(backupSeq).padStart(2, '0')}.zip`,
          createdAt: '2026-12-07 03:00',
          sizeBytes: 4_900_000 + backupSeq * 1024,
          complete: true,
        };
        backups = [created, ...backups].slice(0, backupsKeep);
        backupsLastAt = created.createdAt;
        return reply<'backups.runScheduled'>({
          decision: 'create',
          created: true,
          backup: { ...created },
          message: `Scheduled backup created: ${created.name}`,
        });
      }

      case 'backups.restoreFromFile': {
        const p = params as RpcParams<'backups.restoreFromFile'>;
        const foreignVault = p.filePath.includes('foreign');
        if (foreignVault && !p.dryRun && !p.allowForeignVault) {
          return reply<'backups.restoreFromFile'>({
            ok: false,
            dryRun: false,
            restoredFiles: 0,
            trashedFiles: 0,
            addedFiles: 2,
            overwrittenFiles: pages.size,
            foreignVault: true,
            message: 'Archive belongs to a different notebook',
          });
        }
        const safetyBackupName =
          !p.dryRun && p.createSafetyBackup !== false
            ? `pre-restore-2026-12-07-${String(++backupSeq).padStart(4, '0')}.zip`
            : undefined;
        if (safetyBackupName) {
          backups = [
            {
              name: safetyBackupName,
              createdAt: '2026-12-07 15:00',
              sizeBytes: 4_800_000,
              complete: true,
            },
            ...backups,
          ];
        }
        return reply<'backups.restoreFromFile'>({
          ok: true,
          dryRun: Boolean(p.dryRun),
          restoredFiles: pages.size,
          trashedFiles: 1,
          addedFiles: 2,
          overwrittenFiles: Math.max(0, pages.size - 2),
          foreignVault,
          ...(safetyBackupName ? { safetyBackupName } : {}),
          message: `Restored ${p.filePath}`,
        });
      }

      case 'io.formats': {
        return reply<'io.formats'>({
          importFormats: importFormats.map((f) => ({ ...f, extensions: [...f.extensions] })),
          exportFormats: exportFormats.map((f) => ({ ...f, extensions: [...f.extensions] })),
        });
      }

      case 'io.exportPlan': {
        const p = params as RpcParams<'io.exportPlan'>;
        const fmt = exportFormats.find((f) => f.id === p.format) ?? exportFormats[0]!;
        const ext = fmt.extensions[0] ?? '.md';
        if (p.scope === 'page') {
          const page = (p.pageId ? pages.get(p.pageId) : undefined) ?? Array.from(pages.values())[0];
          const slug = normalizeForMatch(page?.title ?? 'notatka')
            .replace(/[^a-z0-9]+/g, '-')
            .replace(/^-|-$/g, '') || 'notatka';
          const previewPath = `~/Eksport/${slug}${ext}`;
          const summary =
            settings.language === 'en'
              ? `Single page “${page?.title ?? 'Untitled'}” -> ${fmt.name}`
              : settings.language === 'de'
                ? `Einzelne Seite „${page?.title ?? 'Unbenannt'}” -> ${fmt.name}`
                : `Pojedyncza strona „${page?.title ?? 'Bez tytułu'}” -> ${fmt.name}`;
          return reply<'io.exportPlan'>({ fileCount: 1, previewPath, summary });
        }
        const fileCount = pages.size;
        const previewPath =
          fmt.id === 'markdown'
            ? '~/Eksport/brulion-vault/'
            : `~/Eksport/brulion-vault${ext}`;
        const summary =
          settings.language === 'en'
            ? `Full notebook (${fileCount} pages) -> ${fmt.name}`
            : settings.language === 'de'
              ? `Ganzes Notizbuch (${fileCount} Seiten) -> ${fmt.name}`
              : `Cały brulion (${fileCount} stron) -> ${fmt.name}`;
        return reply<'io.exportPlan'>({ fileCount, previewPath, summary });
      }

      case 'projects.list': {
        const projects: CodeProjectSummary[] = seedProjects.map((proj) => ({
          ...proj,
          openThreads: threads.filter((th) => th.project === proj.name).length,
        }));
        return reply<'projects.list'>({ projects });
      }

      case 'flashcards.due': {
        return reply<'flashcards.due'>({
          dueCount: dueFlashcards.length,
          reviewedToday: flashcardsReviewedToday,
          cards: dueFlashcards.map((card) => ({ ...card })),
          decks: [],
          occlusionImages: occlusionImages.map((img) => ({
            ...img,
            masks: img.masks.map((m) => ({ ...m })),
          })),
        });
      }

      case 'flashcards.saveOcclusion': {
        const p = params as RpcParams<'flashcards.saveOcclusion'>;
        const masks = p.masks.map((m) => ({ ...m, label: m.label ?? '', hint: m.hint ?? '' }));
        const at = occlusionImages.findIndex(
          (img) => img.pageId === p.pageId && img.imageLine === p.imageLine && img.image === p.image,
        );
        if (at < 0) {
          throw new Error(`The picture is no longer on that line of the note: ${p.image}`);
        }
        occlusionImages[at] = { ...occlusionImages[at]!, masks };
        return reply<'flashcards.saveOcclusion'>({
          pageId: p.pageId,
          imageLine: p.imageLine,
          masks: masks.length,
          changed: true,
        });
      }

      case 'flashcards.review': {
        const p = params as RpcParams<'flashcards.review'>;
        const cardIndex = dueFlashcards.findIndex((c) => c.id === p.cardId);
        if (cardIndex < 0) {
          throw new Error(`Flashcard not found: ${p.cardId}`);
        }
        const card = dueFlashcards[cardIndex]!;
        const baseDays = Math.max(1, card.intervalDays);
        const nextIntervalDays =
          p.rating === 1
            ? 1
            : p.rating === 2
              ? Math.max(2, Math.round(baseDays * 1.3))
              : p.rating === 3
                ? Math.max(3, Math.round(baseDays * 2.5))
                : Math.max(6, Math.round(baseDays * 4));
        dueFlashcards = dueFlashcards.filter((c) => c.id !== p.cardId);
        flashcardsReviewedToday += 1;
        return reply<'flashcards.review'>({
          cardId: p.cardId,
          nextIntervalDays,
          remaining: dueFlashcards.length,
        });
      }

      case 'habits.summary': {
        return reply<'habits.summary'>({
          today: HABITS_TODAY,
          habits: habits.map((h) => ({ ...h, last14Days: [...h.last14Days] })),
        });
      }

      case 'habits.toggle': {
        const p = params as RpcParams<'habits.toggle'>;
        let updated: HabitEntry | null = null;
        habits = habits.map((entry) => {
          if (entry.id !== p.habitId) return entry;
          const nextDays = [...entry.last14Days];
          let targetIdx = nextDays.length - 1;
          if (p.date) {
            const todayMs = Date.parse(`${HABITS_TODAY}T00:00:00Z`);
            const targetMs = Date.parse(`${p.date}T00:00:00Z`);
            if (!Number.isNaN(todayMs) && !Number.isNaN(targetMs)) {
              const diffDays = Math.round((todayMs - targetMs) / 86_400_000);
              const candidate = nextDays.length - 1 - diffDays;
              if (candidate >= 0 && candidate < nextDays.length) {
                targetIdx = candidate;
              }
            }
          }
          nextDays[targetIdx] = !nextDays[targetIdx];
          const completedToday = Boolean(nextDays[nextDays.length - 1]);
          const streak = computeHabitStreak(nextDays);
          updated = {
            ...entry,
            completedToday,
            streak,
            last14Days: nextDays,
          };
          return updated;
        });
        if (!updated) {
          throw new Error(`Habit not found: ${p.habitId}`);
        }
        return reply<'habits.toggle'>({ habit: { ...(updated as HabitEntry), last14Days: [...(updated as HabitEntry).last14Days] } });
      }

      case 'canvas.read': {
        const p = params as RpcParams<'canvas.read'>;
        const existing = canvases.get(p.canvasId);
        if (existing) {
          return reply<'canvas.read'>(cloneCanvas(existing));
        }
        const fresh: CanvasDocument = {
          id: p.canvasId,
          title: p.canvasId,
          nodes: [],
          edges: [],
        };
        canvases.set(fresh.id, fresh);
        return reply<'canvas.read'>(cloneCanvas(fresh));
      }

      case 'canvas.save': {
        const p = params as RpcParams<'canvas.save'>;
        if (p.vaultPath !== undefined && p.vaultPath !== vaultPath) {
          throw new RpcCallError(
            'The notebook this board is in is not open: nothing was written',
            'other_vault',
          );
        }
        const saved = cloneCanvas(p.canvas);
        const change = canvases.has(saved.id) ? 'changed' : 'created';
        canvases.set(saved.id, saved);
        return reply<'canvas.save'>({ canvas: cloneCanvas(saved), change });
      }

      case 'conflicts.list': {
        return reply<'conflicts.list'>({
          conflicts: conflicts.map((c) => ({ ...c })),
        });
      }

      case 'conflicts.resolve': {
        const p = params as RpcParams<'conflicts.resolve'>;
        const exists = conflicts.some((c) => c.id === p.conflictId);
        if (!exists) {
          return reply<'conflicts.resolve'>({ resolved: false, remaining: conflicts.length });
        }
        conflicts = conflicts.filter((c) => c.id !== p.conflictId);
        if (syncStatus.state === 'conflict' || syncStatus.conflictCount > 0) {
          syncStatus = {
            ...syncStatus,
            conflictCount: conflicts.length,
            state: conflicts.length > 0 ? 'conflict' : 'synced',
          };
          emit({ type: 'sync.status', status: { ...syncStatus } });
        }
        const choiceLabel =
          p.choice === 'local'
            ? settings.language === 'en'
              ? 'Kept local version'
              : settings.language === 'de'
                ? 'Lokale Version behalten'
                : 'Zachowano wersję lokalną'
            : p.choice === 'remote'
              ? settings.language === 'en'
                ? 'Kept remote version'
                : settings.language === 'de'
                  ? 'Entfernte Version behalten'
                  : 'Zachowano wersję zdalną'
              : p.choice === 'merged'
                ? settings.language === 'en'
                  ? 'Saved merged conflict resolution'
                  : settings.language === 'de'
                    ? 'Zusammengeführte Konfliktlösung gespeichert'
                    : 'Zapisano scalony plik'
                : settings.language === 'en'
                  ? 'Kept both versions'
                  : settings.language === 'de'
                    ? 'Beide Versionen behalten'
                    : 'Zachowano obie wersje';
        emit({
          type: 'toast',
          id: nextId('toast'),
          message: choiceLabel,
          tone: 'success',
        });
        return reply<'conflicts.resolve'>({ resolved: true, remaining: conflicts.length });
      }

      case 'replace.preview': {
        const p = params as RpcParams<'replace.preview'>;
        const re = compileReplaceRegex(p.find, Boolean(p.caseSensitive), Boolean(p.regex));
        if (!re) {
          return reply<'replace.preview'>({ totalMatches: 0, files: [] });
        }
        const files: ReplaceFileMatch[] = [];
        let totalMatches = 0;

        for (const page of pages.values()) {
          let pageMatches = 0;
          const samples: { line: number; before: string; after: string }[] = [];

          page.blocks.forEach((block, idx) => {
            const count = countRegexMatches(block.text, re);
            if (count > 0) {
              pageMatches += count;
              if (samples.length < 5) {
                samples.push({
                  line: idx + 1,
                  before: block.text,
                  after: applyTextReplacement(block.text, re, p.replace, Boolean(p.regex)),
                });
              }
            }
          });

          if (pageMatches > 0) {
            totalMatches += pageMatches;
            files.push({
              pageId: page.id,
              pageTitle: page.title,
              count: pageMatches,
              hash: mockContentHash(page.content),
              samples,
            });
          }
        }

        return reply<'replace.preview'>({ totalMatches, files });
      }

      case 'replace.apply': {
        const p = params as RpcParams<'replace.apply'>;
        const re = compileReplaceRegex(p.find, Boolean(p.caseSensitive), Boolean(p.regex));
        if (!re) {
          return reply<'replace.apply'>({
            replacedCount: 0,
            modifiedPages: 0,
            changed: [],
            failed: [],
            undoToken: null,
          });
        }
        const changed: ReplacePageRef[] = [];
        const replaced: NonNullable<typeof replaceUndo>['pages'] = [];
        const allowedIds = p.pageIds !== undefined ? new Set(p.pageIds) : null;
        let replacedCount = 0;
        let modifiedPages = 0;

        for (const page of pages.values()) {
          if (allowedIds && !allowedIds.has(page.id)) {
            continue;
          }
          let pageHits = 0;
          const nextBlocks = page.blocks.map((block) => {
            const count = countRegexMatches(block.text, re);
            if (count === 0) return block;
            pageHits += count;
            return {
              ...block,
              text: applyTextReplacement(block.text, re, p.replace, Boolean(p.regex)),
            };
          });

          const expected = p.expectedHashes?.[page.id];
          if (expected !== undefined && expected !== mockContentHash(page.content)) {
            changed.push({ pageId: page.id, pageTitle: page.title });
            continue;
          }
          if (pageHits > 0) {
            pushUndoSnapshot(page);
            const normalized = recomputeBlockMeta(nextBlocks);
            const updated: PageDetail = {
              ...page,
              blocks: normalized,
              content: blocksToMarkdown(normalized),
              updatedAt: 'teraz',
            };
            pages.set(page.id, updated);
            replaced.push({ before: page, after: updated.content });
            replacedCount += pageHits;
            modifiedPages += 1;
          }
        }

        if (modifiedPages > 0) {
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        }

        if (replaced.length > 0) {
          replaceUndo = { token: nextId('replace'), pages: replaced };
        }
        return reply<'replace.apply'>({
          replacedCount,
          modifiedPages,
          changed,
          failed: [],
          undoToken: replaced.length > 0 ? (replaceUndo?.token ?? null) : null,
        });
      }

      case 'replace.undo': {
        const p = params as RpcParams<'replace.undo'>;
        if (!replaceUndo || replaceUndo.token !== p.token) {
          throw new RpcCallError('This replace can no longer be undone', 'not_found');
        }
        const left: ReplacePageRef[] = [];
        let restoredPages = 0;
        for (const { before, after } of replaceUndo.pages) {
          if (pages.get(before.id)?.content === after) {
            pages.set(before.id, before);
            restoredPages += 1;
          } else {
            left.push({ pageId: before.id, pageTitle: before.title });
          }
        }
        replaceUndo = null;
        if (restoredPages > 0) {
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        }
        return reply<'replace.undo'>({ restoredPages, changed: left, failed: [] });
      }

      case 'attachments.list': {
        const p = params as RpcParams<'attachments.list'>;
        const kind = p.kind ?? 'all';
        const q = normalizeForMatch((p.query ?? '').trim());
        const filtered = attachments.filter((item) => {
          if (kind !== 'all' && item.kind !== kind) {
            return false;
          }
          if (q.length > 0) {
            const hay = normalizeForMatch(
              `${item.name} ${item.path} ${item.ocrSnippet ?? ''} ${item.referencedBy.map((r) => r.pageTitle).join(' ')}`,
            );
            if (!hay.includes(q)) return false;
          }
          return true;
        });
        const totalBytes = filtered.reduce((acc, item) => acc + item.sizeBytes, 0);
        return reply<'attachments.list'>({
          items: filtered.map((item) => ({
            ...item,
            referencedBy: item.referencedBy.map((ref) => ({ ...ref })),
          })),
          totalBytes,
        });
      }

      case 'lock.status': {
        return reply<'lock.status'>(buildLockStatus());
      }

      case 'lock.lock': {
        replaceUndo = null;
        setLocked(true);
        return reply<'lock.lock'>({ locked: true });
      }

      case 'lock.unlock': {
        const p = params as RpcParams<'lock.unlock'>;
        const now = Date.now();
        if (mockPassphrase === null) {
          setLocked(false);
          failedAttempts = 0;
          retryUntilMs = 0;
          lastActivityMs = now;
          return reply<'lock.unlock'>({ unlocked: true, retryAfterMs: 0, failedAttempts: 0 });
        }
        if (retryUntilMs > now) {
          const waitMs = retryUntilMs - now;
          const secs = Math.ceil(waitMs / 1000);
          const msg =
            settings.language === 'en'
              ? `Too many failed attempts. Wait ${secs} s before trying again.`
              : settings.language === 'de'
                ? `Zu viele Fehlversuche. Bitte ${secs} s bis zum nächsten Versuch warten.`
                : `Zbyt wiele prób. Odczekaj ${secs} s przed kolejną próbą.`;
          return reply<'lock.unlock'>({
            unlocked: false,
            error: msg,
            message: msg,
            retryAfterMs: waitMs,
            failedAttempts,
          });
        }
        if (p.biometricVerified && settings.biometricUnlock) {
          setLocked(false);
          failedAttempts = 0;
          retryUntilMs = 0;
          lastActivityMs = now;
          return reply<'lock.unlock'>({ unlocked: true, retryAfterMs: 0, failedAttempts: 0 });
        }
        const candidate = (p.passphrase ?? '').trim();
        if (candidate === mockPassphrase) {
          setLocked(false);
          failedAttempts = 0;
          retryUntilMs = 0;
          lastActivityMs = now;
          return reply<'lock.unlock'>({ unlocked: true, retryAfterMs: 0, failedAttempts: 0 });
        }
        failedAttempts += 1;
        const delayIdx = failedAttempts - 5;
        const waitMs =
          delayIdx >= 0
            ? (MOCK_RETRY_DELAYS_MS[Math.min(delayIdx, MOCK_RETRY_DELAYS_MS.length - 1)] ?? 30_000)
            : 0;
        retryUntilMs = waitMs > 0 ? now + waitMs : 0;
        const error =
          waitMs > 0
            ? settings.language === 'en'
              ? `Too many failed attempts. Wait ${Math.ceil(waitMs / 1000)} s before trying again.`
              : settings.language === 'de'
                ? `Zu viele Fehlversuche. Bitte ${Math.ceil(waitMs / 1000)} s bis zum nächsten Versuch warten.`
                : `Zbyt wiele prób. Odczekaj ${Math.ceil(waitMs / 1000)} s przed kolejną próbą.`
            : settings.language === 'en'
              ? 'Incorrect passphrase. Try again.'
              : settings.language === 'de'
                ? 'Falsches Passwort. Bitte erneut versuchen.'
                : 'Nieprawidłowe hasło. Spróbuj ponownie.';
        return reply<'lock.unlock'>({
          unlocked: false,
          error,
          message: error,
          retryAfterMs: waitMs,
          failedAttempts,
        });
      }

      case 'lock.configure': {
        const p = params as RpcParams<'lock.configure'>;
        if (isLocked) {
          throw new Error('Unlock Brulion before modifying App Lock settings');
        }
        const wantsRemove = Boolean(p.removePin);
        const newSecret = p.newPassphrase?.trim() ? p.newPassphrase : undefined;
        if ((wantsRemove || newSecret) && mockPassphrase !== null) {
          if ((p.currentPassphrase ?? '') !== mockPassphrase) {
            throw new Error(
              settings.language === 'en'
                ? 'Incorrect current PIN or passphrase.'
                : settings.language === 'de'
                  ? 'Aktuelle PIN oder Passwort ist falsch.'
                  : 'Nieprawidłowy obecny PIN lub hasło.',
            );
          }
        }
        if (p.idleTimeoutMinutes !== undefined) {
          autoLockMinutes = Math.max(0, Math.min(24 * 60, Math.floor(p.idleTimeoutMinutes)));
        }
        if (p.lockOnBackground !== undefined) {
          lockOnBackground = Boolean(p.lockOnBackground);
        }
        if (p.hint !== undefined) {
          lockHint = p.hint.trim() || undefined;
        }
        if (wantsRemove) {
          mockPassphrase = null;
          lockEnabled = false;
          lockHint = undefined;
          failedAttempts = 0;
          retryUntilMs = 0;
        } else if (newSecret) {
          if (newSecret.length < 4) {
            throw new Error('PIN or passphrase must be at least 4 characters.');
          }
          mockPassphrase = newSecret;
          lockEnabled = true;
          failedAttempts = 0;
          retryUntilMs = 0;
          lastActivityMs = Date.now();
        }
        return reply<'lock.configure'>(buildLockStatus());
      }

      case 'lock.activity': {
        const p = params as RpcParams<'lock.activity'>;
        const now = Date.now();
        if (p.event === 'activity') {
          lastActivityMs = now;
        } else if (p.event === 'background') {
          if (mockPassphrase !== null && lockOnBackground) {
            inBackground = true;
          }
        } else if (p.event === 'foreground') {
          if (inBackground && mockPassphrase !== null && lockOnBackground) {
            inBackground = false;
            setLocked(true);
          } else {
            inBackground = false;
            lastActivityMs = now;
          }
        } else if (p.event === 'tick') {
          if (
            mockPassphrase !== null &&
            !isLocked &&
            autoLockMinutes > 0 &&
            now - lastActivityMs >= autoLockMinutes * 60_000
          ) {
            setLocked(true);
          }
        }
        return reply<'lock.activity'>(buildLockStatus());
      }

      case 'encryption.status': {
        const p = params as RpcParams<'encryption.status'>;
        const page = getPageOrUnwrittenDay(p.pageId);
        const enc = encryptedNotes.get(page.id);
        const isUnlocked = enc ? unlockedNotes.has(page.id) : false;
        const readableText = enc ? (isUnlocked ? enc.plaintext : '') : page.content;
        const spans = readableText ? findMockInlineSpans(readableText) : [];
        const inlineSpans: InlineEncryptedSpanDto[] = spans.map((span) => {
          const cacheKey = `${page.id}::${span.payload}`;
          let decryptedText = revealedFragments.get(cacheKey);
          if (decryptedText === undefined) {
            const secret = inlineSecrets.get(span.payload);
            const remembered = sessionKeyring.get(page.id);
            if (secret && remembered && secret.password === remembered) {
              decryptedText = secret.plaintext;
              revealedFragments.set(cacheKey, decryptedText);
            }
          }
          return {
            index: span.index,
            start: span.start,
            end: span.end,
            hint: span.hint,
            version: 'v3',
            hidden: span.hidden,
            ...(decryptedText !== undefined ? { decryptedText } : {}),
          };
        });
        return reply<'encryption.status'>({
          pageId: page.id,
          path: page.id,
          isEncryptedNote: Boolean(enc),
          isUnlocked,
          hint: enc?.hint ?? '',
          inlineSpans,
          keyringCount: sessionKeyring.size,
        });
      }

      case 'encryption.unlockNote': {
        const p = params as RpcParams<'encryption.unlockNote'>;
        const page = getPageOrThrow(p.pageId);
        const enc = encryptedNotes.get(page.id);
        if (!enc) {
          throw new Error(`Page is not an encrypted .mdenc note: ${p.pageId}`);
        }
        if (p.password !== enc.password) {
          const error =
            settings.language === 'en'
              ? 'Wrong password (or the encrypted text was changed).'
              : settings.language === 'de'
                ? 'Falsches Passwort (oder der verschlüsselte Text wurde geändert).'
                : 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';
          return reply<'encryption.unlockNote'>({
            ok: false,
            error,
            keyringCount: sessionKeyring.size,
          });
        }
        unlockedNotes.add(page.id);
        sessionKeyring.set(page.id, p.password);
        const detail: PageDetail = {
          ...page,
          content: enc.plaintext,
          blocks: recomputeBlockMeta(markdownToBlocks(page.id, enc.plaintext)),
          encrypted: true,
          unlocked: true,
          ...(enc.hint ? { encryptionHint: enc.hint } : {}),
        };
        pages.set(page.id, detail);
        return reply<'encryption.unlockNote'>({
          ok: true,
          page: { ...detail },
          keyringCount: sessionKeyring.size,
        });
      }

      case 'encryption.lockNote': {
        const p = params as RpcParams<'encryption.lockNote'>;
        const target = p.pageId?.trim();
        if (target) {
          unlockedNotes.delete(target);
          sessionKeyring.delete(target);
          for (const key of Array.from(revealedFragments.keys())) {
            if (key.startsWith(`${target}::`)) {
              revealedFragments.delete(key);
            }
          }
        } else {
          lockEveryNote(true);
        }
        if (target) emit({ type: 'encryption.locked', pageId: target, byHand: true });
        return reply<'encryption.lockNote'>({ ok: true, keyringCount: sessionKeyring.size });
      }

      case 'encryption.encryptNote': {
        const p = params as RpcParams<'encryption.encryptNote'>;
        const page = getPageOrThrow(p.pageId);
        if (!p.password) {
          throw new Error('Encryption password cannot be empty');
        }
        if (encryptedNotes.has(page.id)) {
          throw new Error(`Note is already encrypted: ${page.id}`);
        }
        const hint = p.hint?.trim() ?? '';
        const baseId = page.id.replace(/\.md$/i, '');
        const targetId = `${baseId}.mdenc`;
        encryptedNotes.set(targetId, {
          password: p.password,
          hint,
          plaintext: page.content,
        });
        unlockedNotes.add(targetId);
        sessionKeyring.set(targetId, p.password);
        encryptedVault = true;
        pages.delete(page.id);
        const detail: PageDetail = {
          ...page,
          id: targetId,
          updatedAt: 'teraz',
          encrypted: true,
          unlocked: true,
          ...(hint ? { encryptionHint: hint } : {}),
        };
        pages.set(targetId, detail);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'encryption.encryptNote'>({
          ok: true,
          pageId: targetId,
          path: targetId,
          page: { ...detail },
        });
      }

      case 'encryption.decryptNotePermanently': {
        const p = params as RpcParams<'encryption.decryptNotePermanently'>;
        const page = getPageOrThrow(p.pageId);
        const enc = encryptedNotes.get(page.id);
        if (!enc) {
          throw new Error(`Note is not an encrypted .mdenc note: ${p.pageId}`);
        }
        if (p.password !== enc.password) {
          const error =
            settings.language === 'en'
              ? 'Wrong password (or the encrypted text was changed).'
              : settings.language === 'de'
                ? 'Falsches Passwort (oder der verschlüsselte Text wurde geändert).'
                : 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';
          return reply<'encryption.decryptNotePermanently'>({
            ok: false,
            pageId: page.id,
            path: page.id,
            error,
          });
        }
        const targetId = page.id.replace(/\.(mdenc|encrypted)$/i, '') || `${page.id}-plain`;
        const plainBlocks = recomputeBlockMeta(markdownToBlocks(targetId, enc.plaintext));
        const restored: PageDetail = {
          ...page,
          id: targetId,
          content: enc.plaintext,
          blocks: plainBlocks,
          updatedAt: 'teraz',
          encrypted: undefined,
          unlocked: undefined,
          encryptionHint: undefined,
        };
        encryptedNotes.delete(page.id);
        unlockedNotes.delete(page.id);
        sessionKeyring.delete(page.id);
        pages.delete(page.id);
        pages.set(targetId, restored);
        emit({ type: 'encryption.decrypted', pageId: page.id });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'encryption.decryptNotePermanently'>({
          ok: true,
          pageId: targetId,
          path: targetId,
          page: { ...restored },
        });
      }

      case 'encryption.encryptInline': {
        const p = params as RpcParams<'encryption.encryptInline'>;
        const page = getPageOrThrow(p.pageId);
        if (!p.text) {
          throw new Error('Text to encrypt cannot be empty');
        }
        if (!p.password) {
          throw new Error('Encryption password cannot be empty');
        }
        const enc = encryptedNotes.get(page.id);
        if (enc && !unlockedNotes.has(page.id)) {
          throw new Error('Encrypted note must be unlocked before editing');
        }
        const currentContent = enc ? enc.plaintext : page.content;
        const hint = p.hint?.trim() ?? '';
        const hidden = p.hidden ?? true;
        const payload = makeMockPayload();
        inlineSecrets.set(payload, {
          password: p.password,
          plaintext: p.text,
          hint,
          hidden,
        });
        const fragment = buildInlineFragment(payload, hint, hidden);
        let updatedContent: string;
        if (p.start !== undefined && p.end !== undefined && p.start <= p.end) {
          updatedContent =
            currentContent.slice(0, p.start) + fragment + currentContent.slice(p.end);
        } else if (!currentContent) {
          updatedContent = `${fragment}\n`;
        } else if (currentContent.endsWith('\n')) {
          updatedContent = `${currentContent}${fragment}\n`;
        } else {
          updatedContent = `${currentContent}\n${fragment}\n`;
        }
        if (enc) {
          enc.plaintext = updatedContent;
        }
        const updatedPage: PageDetail = {
          ...page,
          content: updatedContent,
          blocks: recomputeBlockMeta(markdownToBlocks(page.id, updatedContent)),
          updatedAt: 'teraz',
        };
        pages.set(page.id, updatedPage);
        sessionKeyring.set(page.id, p.password);
        revealedFragments.set(`${page.id}::${payload}`, p.text);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'encryption.encryptInline'>({
          ok: true,
          fragment,
          page: { ...updatedPage },
        });
      }

      case 'encryption.decryptInline': {
        const p = params as RpcParams<'encryption.decryptInline'>;
        const page = getPageOrThrow(p.pageId);
        const enc = encryptedNotes.get(page.id);
        if (enc && !unlockedNotes.has(page.id)) {
          throw new Error('Encrypted note must be unlocked before decrypting passages');
        }
        const currentContent = enc ? enc.plaintext : page.content;
        const spans = findMockInlineSpans(currentContent);
        const span = spans[p.spanIndex];
        if (!span) {
          throw new Error(`Encrypted fragment ${p.spanIndex} not found in '${p.pageId}'`);
        }
        const secret = inlineSecrets.get(span.payload);
        const candidatePw = p.password?.length ? p.password : sessionKeyring.get(page.id);
        if (!candidatePw) {
          const error =
            settings.language === 'en'
              ? 'Enter a password to decrypt this passage.'
              : settings.language === 'de'
                ? 'Gib ein Passwort ein, um diesen Abschnitt zu entschlüsseln.'
                : 'Podaj hasło, aby odszyfrować ten fragment.';
          return reply<'encryption.decryptInline'>({ ok: false, error });
        }
        if (!secret || secret.password !== candidatePw) {
          const error =
            settings.language === 'en'
              ? 'Wrong password (or the encrypted text was changed).'
              : settings.language === 'de'
                ? 'Falsches Passwort (oder der verschlüsselte Text wurde geändert).'
                : 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';
          return reply<'encryption.decryptInline'>({ ok: false, error });
        }
        sessionKeyring.set(page.id, candidatePw);
        if (p.permanent) {
          const updatedContent =
            currentContent.slice(0, span.start) +
            secret.plaintext +
            currentContent.slice(span.end);
          if (enc) {
            enc.plaintext = updatedContent;
          }
          const updatedPage: PageDetail = {
            ...page,
            content: updatedContent,
            blocks: recomputeBlockMeta(markdownToBlocks(page.id, updatedContent)),
            updatedAt: 'teraz',
          };
          pages.set(page.id, updatedPage);
          revealedFragments.delete(`${page.id}::${span.payload}`);
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
          return reply<'encryption.decryptInline'>({
            ok: true,
            plaintext: secret.plaintext,
            page: { ...updatedPage },
          });
        }
        revealedFragments.set(`${page.id}::${span.payload}`, secret.plaintext);
        return reply<'encryption.decryptInline'>({
          ok: true,
          plaintext: secret.plaintext,
        });
      }

      case 'notifications.list': {
        const unreadCount = notifications.filter((n) => !n.read).length;
        return reply<'notifications.list'>({
          unreadCount,
          items: notifications.map((n) => ({
            ...n,
            target: n.target ? { ...n.target } : undefined,
          })),
        });
      }

      case 'notifications.markAllRead': {
        notifications = notifications.map((n) => ({ ...n, read: true }));
        return reply<'notifications.markAllRead'>({ unreadCount: 0 });
      }

      case 'trash.list': {
        return reply<'trash.list'>({
          items: trashRecords.map((rec) => ({ ...rec.item })),
        });
      }

      case 'trash.restore': {
        const p = params as RpcParams<'trash.restore'>;
        const idx = trashRecords.findIndex((rec) => rec.item.trashPath === p.trashPath);
        if (idx === -1) {
          throw new Error(`Trashed item not found: ${p.trashPath}`);
        }
        const [removed] = trashRecords.splice(idx, 1);
        const restoredPath = removed!.item.originalPath;
        let restoredPageId: string | undefined;
        if (removed!.page) {
          pages.set(removed!.page.id, removed!.page);
          restoredPageId = removed!.page.id;
        } else if (restoredPath.endsWith('.md')) {
          const newId = nextId('page-restored');
          const content = `# ${removed!.item.title}\n\nPrzywrócono z kosza.`;
          pages.set(newId, {
            id: newId,
            title: removed!.item.title,
            folderId: 'folder-notes',
            folderName: 'Notatki',
            mode: 'outline',
            favorite: false,
            updatedAt: 'teraz',
            properties: [],
            tags: [],
            blocks: recomputeBlockMeta(markdownToBlocks(newId, content)),
            content,
          });
          restoredPageId = newId;
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'trash.restore'>({
          restoredPath,
          ...(restoredPageId ? { pageId: restoredPageId } : {}),
        });
      }

      case 'trash.deletePermanent': {
        const p = params as RpcParams<'trash.deletePermanent'>;
        const idx = trashRecords.findIndex((rec) => rec.item.trashPath === p.trashPath);
        if (idx === -1) {
          throw new Error(`Trashed item not found: ${p.trashPath}`);
        }
        trashRecords.splice(idx, 1);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'trash.deletePermanent'>({ ok: true });
      }

      case 'trash.empty': {
        const removedCount = trashRecords.length;
        trashRecords = [];
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'trash.empty'>({ removedCount });
      }

      case 'history.list': {
        const p = params as RpcParams<'history.list'>;
        const page = getPageOrThrow(p.pageId);
        const list = historyStore.get(page.id) ?? [];
        return reply<'history.list'>({
          pageId: page.id,
          path: page.id,
          entries: list.map((s) => ({ ...s.entry })),
        });
      }

      case 'history.read': {
        const p = params as RpcParams<'history.read'>;
        const page = getPageOrThrow(p.pageId);
        const list = historyStore.get(page.id) ?? [];
        const found = list.find((s) => s.entry.id === p.snapshotId);
        if (!found) {
          throw new Error(`Snapshot not found: ${p.snapshotId}`);
        }
        return reply<'history.read'>({
          snapshotId: found.entry.id,
          content: found.content,
          currentContent: page.content,
          diffLines: computeMockLineDiff(found.content, page.content),
        });
      }

      case 'history.restore': {
        const p = params as RpcParams<'history.restore'>;
        const page = getPageOrThrow(p.pageId);
        const list = historyStore.get(page.id) ?? [];
        const found = list.find((s) => s.entry.id === p.snapshotId);
        if (!found) {
          throw new Error(`Snapshot not found: ${p.snapshotId}`);
        }
        recordPageHistory(page.id, page.content, 'restore');
        const restoredBlocks = recomputeBlockMeta(markdownToBlocks(page.id, found.content));
        const updated: PageDetail = {
          ...page,
          content: found.content,
          blocks: restoredBlocks,
          updatedAt: 'teraz',
        };
        pages.set(page.id, updated);
        emit({
          type: 'vault.changed',
          vaultPath,
          reason: page.folderId === 'folder-journals' ? 'journal' : 'pages',
        });
        return reply<'history.restore'>({ ...updated });
      }

      case 'cleanup.scan': {
        const items: CleanupItemDto[] = [];
        for (const extra of cleanupOrphanAttachments) {
          items.push({ ...extra });
        }
        for (const candidate of pages.values()) {
          if (candidate.folderId === 'folder-journals' || candidate.folderId === 'folder-templates') {
            continue;
          }
          const hasOutgoing = candidate.blocks.some(
            (b) => (b.links?.length ?? 0) > 0 || /\[\[[^\]]+\]\]/.test(b.text),
          );
          if (hasOutgoing) continue;
          let hasIncoming = false;
          for (const other of pages.values()) {
            if (other.id === candidate.id) continue;
            if (other.blocks.some((b) => b.text.includes(`[[${candidate.title}]]`))) {
              hasIncoming = true;
              break;
            }
          }
          if (!hasIncoming) {
            items.push({
              path: candidate.id,
              title: candidate.title,
              kind: 'orphanPage',
              sizeBytes: Math.max(64, candidate.content.length),
            });
          }
        }
        const totalBytes = items.reduce((sum, item) => sum + item.sizeBytes, 0);
        return reply<'cleanup.scan'>({
          items,
          totalBytes,
          unread: [],
          lockedNotes: 0,
          withheld: 0,
          uncertain: false,
        });
      }

      case 'cleanup.trash': {
        const p = params as RpcParams<'cleanup.trash'>;
        const trashedPaths: string[] = [];
        for (const targetPath of p.paths) {
          const attIdx = cleanupOrphanAttachments.findIndex((a) => a.path === targetPath);
          if (attIdx !== -1) {
            const [att] = cleanupOrphanAttachments.splice(attIdx, 1);
            trashRecords.unshift({
              item: {
                trashPath: `.trash/${att!.title} (20261207-140500)`,
                originalPath: att!.path,
                title: att!.title,
                deletedAt: '2026-12-07 14:05',
                sizeBytes: att!.sizeBytes,
              },
            });
            trashedPaths.push(targetPath);
            continue;
          }
          const orphanPage = pages.get(targetPath);
          if (orphanPage) {
            pages.delete(targetPath);
            trashRecords.unshift({
              item: {
                trashPath: `.trash/${orphanPage.title} (20261207-140500).md`,
                originalPath: `${orphanPage.title}.md`,
                title: orphanPage.title,
                deletedAt: '2026-12-07 14:05',
                sizeBytes: Math.max(64, orphanPage.content.length),
              },
              page: orphanPage,
            });
            trashedPaths.push(targetPath);
          }
        }
        if (trashedPaths.length > 0) {
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        }
        return reply<'cleanup.trash'>({
          trashedCount: trashedPaths.length,
          trashedPaths,
          failedPaths: [],
          needsConfirmation: false,
          keptPaths: p.paths.filter((path) => pages.has(path) && !trashedPaths.includes(path)),
        });
      }

      case 'periodic.list': {
        const p = (params ?? {}) as RpcParams<'periodic.list'>;
        const weeklyLabel =
          settings.language === 'en'
            ? 'Week 50 (Dec 7–13, 2026)'
            : settings.language === 'de'
              ? 'Woche 50 (7.–13. Dez. 2026)'
              : 'Tydzień 50 (7–13 grudnia 2026)';
        const monthlyLabel =
          settings.language === 'en'
            ? 'December 2026'
            : settings.language === 'de'
              ? 'Dezember 2026'
              : 'Grudzień 2026';

        const currentWeeklyPath = 'journals/2026-W50.md';
        const currentMonthlyPath = 'journals/2026-12.md';
        const currentWeeklyExists = pages.has(currentWeeklyPath);
        const currentMonthlyExists = pages.has(currentMonthlyPath);

        const currentWeekly: PeriodicNoteSummary = {
          period: 'weekly',
          date: '2026-12-07',
          label: weeklyLabel,
          path: currentWeeklyPath,
          exists: currentWeeklyExists,
          ...(currentWeeklyExists ? { pageId: currentWeeklyPath } : {}),
        };
        const currentMonthly: PeriodicNoteSummary = {
          period: 'monthly',
          date: '2026-12-01',
          label: monthlyLabel,
          path: currentMonthlyPath,
          exists: currentMonthlyExists,
          ...(currentMonthlyExists ? { pageId: currentMonthlyPath } : {}),
        };

        const weeklyList = p.period === 'monthly' ? [] : periodicEntries.filter((e) => e.period === 'weekly');
        const monthlyList = p.period === 'weekly' ? [] : periodicEntries.filter((e) => e.period === 'monthly');

        return reply<'periodic.list'>({
          currentWeekly,
          currentMonthly,
          weekly: weeklyList.map((e) => ({ ...e })),
          monthly: monthlyList.map((e) => ({ ...e })),
        });
      }

      case 'periodic.open': {
        const p = params as RpcParams<'periodic.open'>;
        const isWeekly = p.period === 'weekly';
        const dateKey = p.date?.trim() || (isWeekly ? '2026-12-07' : '2026-12-01');
        const path = isWeekly
          ? dateKey === '2026-12-07'
            ? 'journals/2026-W50.md'
            : `journals/${dateKey.slice(0, 4)}-W${dateKey.slice(5, 7)}.md`
          : `journals/${dateKey.slice(0, 7)}.md`;
        const label = isWeekly
          ? settings.language === 'en'
            ? `Week 50 (${dateKey})`
            : settings.language === 'de'
              ? `Woche 50 (${dateKey})`
              : `Tydzień 50 (${dateKey})`
          : settings.language === 'en'
            ? `December 2026`
            : settings.language === 'de'
              ? `Dezember 2026`
              : `Grudzień 2026`;
        // Opening makes nothing: a period without a note is read as an unwritten page, and its
        // first change writes it (as the shell does).
        return reply<'periodic.open'>({
          pageId: path,
          path,
          label,
          period: p.period,
          created: false,
        });
      }

      case 'templates.list': {
        const templates: TemplateEntryDto[] = Array.from(templateStore.values()).map((tpl) => ({
          path: tpl.path,
          name: tpl.name,
          preview: tpl.content
            .replace(/^---\n[\s\S]*?\n---\n?/, '')
            .replace(/\s+/g, ' ')
            .trim()
            .slice(0, 140),
        }));
        return reply<'templates.list'>({ templates });
      }

      case 'templates.createPage': {
        const p = params as RpcParams<'templates.createPage'>;
        const tpl = templateStore.get(p.templatePath);
        if (!tpl) {
          throw new Error(`Template not found: ${p.templatePath}`);
        }
        const title = p.title.trim();
        if (!title) {
          throw new Error('Page title cannot be empty');
        }
        const monthName =
          settings.language === 'en'
            ? 'December'
            : settings.language === 'de'
              ? 'Dezember'
              : 'grudzień';
        const expanded = tpl.content
          .replace(/\{\{\s*title\s*\}\}/gi, title)
          .replace(/\{\{\s*date\s*\}\}/gi, '2026-12-07')
          .replace(/\{\{\s*time\s*\}\}/gi, '14:00')
          .replace(/\{\{\s*week\s*\}\}/gi, '50')
          .replace(/\{\{\s*month\s*\}\}/gi, monthName);
        const pageId = nextId('page-tpl');
        const folderId = p.folder ?? 'folder-notes';
        const blocks = recomputeBlockMeta(markdownToBlocks(pageId, expanded));
        pages.set(pageId, {
          id: pageId,
          title,
          folderId,
          folderName: folderId === 'folder-projects' ? 'Projekty' : 'Notatki',
          mode: settings.defaultNoteMode,
          favorite: false,
          updatedAt: 'teraz',
          properties: [],
          tags: [],
          blocks,
          content: expanded,
        });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'templates.createPage'>({ pageId, path: `${title}.md` });
      }

      case 'templates.saveFromPage': {
        const p = params as RpcParams<'templates.saveFromPage'>;
        const page = getPageOrThrow(p.pageId);
        const cleanName = p.templateName
          .trim()
          .replace(/\.md$/i, '')
          .replace(/[\\/:*?"<>|]+/g, ' ')
          .replace(/\s+/g, ' ')
          .trim();
        if (!cleanName) {
          throw new Error('Template name cannot be empty');
        }
        const templatePath = `templates/${cleanName}.md`;
        templateStore.set(templatePath, {
          path: templatePath,
          name: cleanName,
          content: page.content,
        });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'templates.saveFromPage'>({ templatePath, name: cleanName });
      }

      case 'stats.summary': {
        const p = (params ?? {}) as RpcParams<'stats.summary'>;
        let pageStats: PageStatsDto | undefined;
        if (p.pageId) {
          const target = getPageOrUnwrittenDay(p.pageId);
          const counted = countMockMarkdownStats(target.content);
          let backlinks = 0;
          for (const other of pages.values()) {
            if (other.id === target.id) continue;
            if (other.blocks.some((b) => b.text.includes(`[[${target.title}]]`))) {
              backlinks += 1;
            }
          }
          const outgoingLinks = target.blocks.reduce(
            (sum, b) => sum + (b.links?.length ?? 0),
            0,
          );
          const openTasks = target.blocks.filter((b) => b.isTask && !b.done).length;
          const doneTasks = target.blocks.filter((b) => b.isTask && b.done).length;
          pageStats = {
            pageId: target.id,
            title: target.title,
            words: counted.words,
            characters: counted.characters,
            charactersNoSpaces: counted.charactersNoSpaces,
            readingMinutes: counted.readingMinutes,
            lines: target.content.length === 0 ? 0 : target.content.split('\n').length,
            openTasks,
            doneTasks,
            outgoingLinks,
            backlinks,
          };
        }

        let totalWords = 0;
        let totalChars = 0;
        let totalCharsNoSpaces = 0;
        let totalJournalDays = 0;
        const tagSet = new Set<string>();
        for (const candidate of pages.values()) {
          const counted = countMockMarkdownStats(candidate.content);
          totalWords += counted.words;
          totalChars += counted.characters;
          totalCharsNoSpaces += counted.charactersNoSpaces;
          if (candidate.id.startsWith('journal-')) {
            totalJournalDays += 1;
          }
          for (const tag of candidate.tags) {
            tagSet.add(tag);
          }
        }
        const totalTasksOpen = tasks.filter((t) => !t.done).length;
        const totalTasksDone = tasks.filter((t) => t.done).length;
        const vaultStats: VaultStatsDto = {
          totalPages: pages.size,
          totalJournalDays,
          totalWords,
          totalChars,
          totalCharsNoSpaces,
          totalReadingMinutes: totalWords === 0 ? 0 : Math.max(1, Math.round(totalWords / 200)),
          totalTasksOpen,
          totalTasksDone,
          totalTags: tagSet.size,
          totalAttachments: attachments.length,
          currentJournalStreakDays: 2,
          longestJournalStreakDays: 4,
        };
        return reply<'stats.summary'>({
          ...(pageStats ? { page: pageStats } : {}),
          vault: vaultStats,
        });
      }

      case 'page.qr': {
        const p = params as RpcParams<'page.qr'>;
        const page = getPageOrThrow(p.pageId);
        let baseContent = page.content;
        if (typeof p.blockIndex === 'number') {
          const lines = page.content.split('\n').filter((l) => l.trim().length > 0);
          baseContent = lines[p.blockIndex] ?? page.title;
        }
        const fullText =
          p.format === 'plain'
            ? baseContent.replace(/[#*_`[\]]/g, '').trim()
            : `# ${page.title}\n\n${baseContent}`.trim();
        const chunkLimit = 1800;
        const chunks: string[] = [];
        for (let i = 0; i < fullText.length; i += chunkLimit) {
          chunks.push(fullText.slice(i, i + chunkLimit));
        }
        if (chunks.length === 0) {
          chunks.push(page.title);
        }
        const truncated = chunks.length > 20;
        const bounded = chunks.slice(0, 20);
        const qrResult: PageQrResult = {
          pageId: page.id,
          title: page.title,
          truncated,
          parts: bounded.map((chunk, idx) => buildMockQrPart(chunk, idx + 1, bounded.length)),
        };
        return reply<'page.qr'>(qrResult);
      }

      case 'dates.parse': {
        const p = params as RpcParams<'dates.parse'>;
        const phrase = p.phrase.trim();
        const lower = phrase.toLowerCase();
        const pad = (n: number) => String(n).padStart(2, '0');
        const addDaysIso = (offset: number) => {
          const base = new Date(Date.UTC(2026, 11, 7 + offset));
          return `${base.getUTCFullYear()}-${pad(base.getUTCMonth() + 1)}-${pad(base.getUTCDate())}`;
        };

        let isoDate: string | undefined;
        let labelDay = '';
        const isoMatch = /\b(\d{4}-\d{2}-\d{2})\b/.exec(lower);
        const inDaysMatch = /(?:za|in)\s+(\d+)\s+(?:dni|dzień|dzien|day|days|tage|tagen)\b/.exec(
          lower,
        );
        if (isoMatch) {
          isoDate = isoMatch[1];
          labelDay = isoDate!;
        } else if (/\b(?:pojutrze|übermorgen|ubermorgen)\b/.test(lower)) {
          isoDate = addDaysIso(2);
          labelDay = isoDate;
        } else if (/\b(?:jutro|tomorrow|morgen)\b/.test(lower)) {
          isoDate = addDaysIso(1);
          labelDay = p.locale === 'en' ? 'tomorrow' : p.locale === 'de' ? 'morgen' : 'jutro';
        } else if (/\b(?:dziś|dzis|dzisiaj|today|heute)\b/.test(lower)) {
          isoDate = addDaysIso(0);
          labelDay = p.locale === 'en' ? 'today' : p.locale === 'de' ? 'heute' : 'dziś';
        } else if (inDaysMatch) {
          const days = Number(inDaysMatch[1] ?? '0');
          isoDate = addDaysIso(days);
          labelDay = isoDate;
        } else if (/(?:next\s+friday|przyszły\s+piątek|przyszly\s+piatek|nächsten\s+freitag)/.test(lower)) {
          isoDate = '2026-12-11';
          labelDay = p.locale === 'en' ? 'Fri, Dec 11' : p.locale === 'de' ? 'Fr., 11. Dez.' : 'pt 11 gru';
        }

        let time: string | undefined;
        const hhmm = /\b(\d{1,2}):(\d{2})\b/.exec(lower);
        const ampm = /\b(\d{1,2})\s*(am|pm)\b/.exec(lower);
        const bareHour = /\b(?:o|at|um)\s+(\d{1,2})\b/.exec(lower);
        if (hhmm) {
          const h = Math.min(23, Number(hhmm[1]));
          const m = Math.min(59, Number(hhmm[2]));
          time = `${pad(h)}:${pad(m)}`;
        } else if (ampm) {
          let h = Number(ampm[1]);
          if (ampm[2] === 'pm' && h < 12) h += 12;
          if (ampm[2] === 'am' && h === 12) h = 0;
          time = `${pad(h)}:00`;
        } else if (bareHour) {
          const h = Math.min(23, Number(bareHour[1]));
          time = `${pad(h)}:00`;
        }

        if (!isoDate && time) {
          isoDate = addDaysIso(0);
          labelDay = p.locale === 'en' ? 'today' : p.locale === 'de' ? 'heute' : 'dziś';
        }

        if (!isoDate) {
          const empty: DatesParseResult = {
            matched: false,
            label: '',
            markdownToken: '',
            reminderToken: '',
            alarmToken: '',
          };
          return reply<'dates.parse'>(empty);
        }

        const res: DatesParseResult = {
          matched: true,
          isoDate,
          ...(time ? { time } : {}),
          label: time ? `${labelDay} ${time}` : labelDay,
          markdownToken: `[[${isoDate}]]`,
          reminderToken: time ? `⏰ ${isoDate} ${time}` : `⏰ ${isoDate}`,
          alarmToken: time ? `⏰! ${isoDate} ${time}` : `⏰! ${isoDate} 09:00`,
        };
        return reply<'dates.parse'>(res);
      }

      case 'vim.feed': {
        const p = params as RpcParams<'vim.feed'>;
        if (p.mode) {
          mockVimMode = p.mode;
        }
        const lines = p.text.split('\n');
        let line = Math.max(0, Math.min(lines.length - 1, p.line));
        let col = Math.max(0, Math.min((lines[line] ?? '').length, p.column));
        let handled = true;

        if (mockVimMode === 'insert') {
          if (p.key === 'Escape' || p.key === 'Esc' || (p.ctrl && p.key === '[')) {
            mockVimMode = 'normal';
            mockVimPending = '';
            col = Math.max(0, col - 1);
          } else {
            handled = false;
          }
        } else {
          if (p.key === 'Escape' || p.key === 'Esc') {
            mockVimMode = 'normal';
            mockVimPending = '';
          } else if (p.key === 'i') {
            mockVimMode = 'insert';
            mockVimPending = '';
          } else if (p.key === 'a') {
            mockVimMode = 'insert';
            mockVimPending = '';
            col = Math.min((lines[line] ?? '').length, col + 1);
          } else if (p.key === 'v') {
            mockVimMode = mockVimMode === 'visual' ? 'normal' : 'visual';
            mockVimPending = '';
          } else if (p.key === 'h') {
            col = Math.max(0, col - 1);
            mockVimPending = '';
          } else if (p.key === 'l') {
            const curLine = lines[line] ?? '';
            col = Math.min(Math.max(0, curLine.length - 1), col + 1);
            mockVimPending = '';
          } else if (p.key === 'j') {
            line = Math.min(lines.length - 1, line + 1);
            col = Math.min(Math.max(0, (lines[line] ?? '').length - 1), col);
            mockVimPending = '';
          } else if (p.key === 'k') {
            line = Math.max(0, line - 1);
            col = Math.min(Math.max(0, (lines[line] ?? '').length - 1), col);
            mockVimPending = '';
          } else if (p.key === 'w') {
            const curLine = lines[line] ?? '';
            const rest = curLine.slice(col);
            const match = /^\S*\s+/.exec(rest);
            col = match ? Math.min(curLine.length, col + match[0].length) : curLine.length;
            mockVimPending = '';
          } else if (p.key === 'x') {
            const curLine = lines[line] ?? '';
            if (col < curLine.length) {
              lines[line] = curLine.slice(0, col) + curLine.slice(col + 1);
              col = Math.min(col, Math.max(0, lines[line]!.length - 1));
            }
            mockVimPending = '';
          } else if (p.key === 'd') {
            if (mockVimPending === 'd') {
              lines.splice(line, 1);
              if (lines.length === 0) lines.push('');
              line = Math.min(line, lines.length - 1);
              col = 0;
              mockVimPending = '';
            } else {
              mockVimPending = 'd';
            }
          } else if (p.key === '0') {
            col = 0;
            mockVimPending = '';
          } else if (p.key === '$') {
            col = Math.max(0, (lines[line] ?? '').length - 1);
            mockVimPending = '';
          } else {
            mockVimPending = '';
          }
        }

        const statusText =
          mockVimMode === 'insert'
            ? '-- INSERT --'
            : mockVimMode === 'visual'
              ? '-- VISUAL --'
              : mockVimPending
                ? `NORMAL (${mockVimPending})`
                : 'NORMAL';

        return reply<'vim.feed'>({
          text: lines.join('\n'),
          line,
          column: col,
          mode: mockVimMode,
          statusText,
          commandBuffer: mockVimPending,
          handled,
        });
      }

      case 'vim.reset': {
        const p = (params ?? {}) as RpcParams<'vim.reset'>;
        mockVimMode = p.mode?.toLowerCase() === 'insert' ? 'insert' : 'normal';
        mockVimPending = '';
        return reply<'vim.reset'>({ mode: mockVimMode });
      }

      case 'comments.list': {
        const p = params as RpcParams<'comments.list'>;
        return reply<'comments.list'>(buildMockCommentList(p.pageId));
      }

      case 'comments.add': {
        const p = params as RpcParams<'comments.add'>;
        const body = p.body.trim();
        if (!body) {
          throw new RpcCallError('Comment body cannot be empty', 'invalid_params');
        }
        const rawBlockId = p.blockId?.trim() ?? '';
        let blockId: string | undefined;
        if (rawBlockId) {
          const stripped = rawBlockId.startsWith('^') ? rawBlockId.slice(1) : rawBlockId;
          if (!/^[A-Za-z0-9-]+$/.test(stripped)) {
            throw new RpcCallError(`Invalid blockId: ${rawBlockId}`, 'invalid_params');
          }
          blockId = stripped;
        }
        const parentId = p.parentId?.trim() || undefined;
        const quote = p.quote?.replace(/[\r\n]/g, ' ').trim() || undefined;
        const existing = mockComments.get(p.pageId) ?? [];
        const entry: CommentItemDto = {
          id: nextId('cmt'),
          pageId: p.pageId,
          ...(blockId ? { blockId } : {}),
          author: p.author?.trim() || 'Brulion',
          body,
          createdAt: '2026-12-07T14:05:00',
          ...(parentId ? { parentId } : {}),
          ...(quote ? { quote } : {}),
          resolved: false,
        };
        existing.push(entry);
        mockComments.set(p.pageId, existing);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'comments.add'>(buildMockCommentList(p.pageId));
      }

      case 'comments.resolve': {
        const p = params as RpcParams<'comments.resolve'>;
        const existing = mockComments.get(p.pageId) ?? [];
        const target = existing.find((item) => item.id === p.commentId);
        if (!target) {
          throw new RpcCallError(`Comment not found: ${p.commentId}`, 'not_found');
        }
        target.resolved = p.resolved;
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'comments.resolve'>(buildMockCommentList(p.pageId));
      }

      case 'comments.delete': {
        const p = params as RpcParams<'comments.delete'>;
        const existing = mockComments.get(p.pageId) ?? [];
        const toDelete = new Set<string>([p.commentId]);
        let grew = true;
        while (grew) {
          grew = false;
          for (const item of existing) {
            if (item.parentId && toDelete.has(item.parentId) && !toDelete.has(item.id)) {
              toDelete.add(item.id);
              grew = true;
            }
          }
        }
        const filtered = existing.filter((item) => !toDelete.has(item.id));
        mockComments.set(p.pageId, filtered);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'comments.delete'>(buildMockCommentList(p.pageId));
      }

      case 'themes.list': {
        return reply<'themes.list'>({
          ...(activeThemePath ? { activeThemePath } : {}),
          pages: mockThemePages.map((tp) => ({
            ...tp,
            issues: [...tp.issues],
            cssVariables: { ...tp.cssVariables },
          })),
        });
      }

      case 'themes.apply': {
        const p = (params ?? {}) as RpcParams<'themes.apply'>;
        const requested = p.themePath?.trim();
        const base = computeMockCssVars(settings.dark, settings.accent);
        if (!requested) {
          activeThemePath = undefined;
          emit({
            type: 'theme.changed',
            cssVars: base,
            ...lookFields(),
          });
          return reply<'themes.apply'>({
            appliedTokens: 0,
            cssVariables: base,
          });
        }
        const found = mockThemePages.find((tp) => tp.path === requested);
        if (!found) {
          throw new Error(`Theme page not found: ${requested}`);
        }
        activeThemePath = found.path;
        const merged = { ...base, ...found.cssVariables };
        emit({
          type: 'theme.changed',
          cssVars: merged,
          ...lookFields(),
        });
        return reply<'themes.apply'>({
          activeThemePath: found.path,
          appliedTokens: found.tokenCount,
          cssVariables: merged,
        });
      }

      case 'drawing.list': {
        const drawings: DrawingSummaryDto[] = Array.from(mockDrawings.values()).map((scene) => {
          const isExcalidraw =
            scene.path.toLowerCase().endsWith('.excalidraw') ||
            scene.path.toLowerCase().endsWith('.excalidraw.md');
          const base = scene.path.split('/').pop() ?? scene.path;
          const name = base.replace(/\.(excalidraw\.md|excalidraw|svg)$/i, '');
          return {
            path: scene.path,
            name,
            isExcalidraw,
            elementCount: scene.elements.length,
            sizeBytes: Math.max(256, scene.elements.length * 412),
          };
        });
        return reply<'drawing.list'>({ drawings });
      }

      case 'drawing.read': {
        const p = params as RpcParams<'drawing.read'>;
        if (p.path.includes('..') || p.path.startsWith('/')) {
          throw new RpcCallError(`Invalid path: ${p.path}`, 'invalid_params');
        }
        const scene = mockDrawings.get(p.path);
        if (!scene) {
          throw new RpcCallError(`Drawing not found: ${p.path}`, 'not_found');
        }
        return reply<'drawing.read'>(cloneDrawingScene(scene));
      }

      case 'drawing.save': {
        const p = params as RpcParams<'drawing.save'>;
        if (p.vaultPath !== undefined && p.vaultPath !== vaultPath) {
          throw new RpcCallError(
            'The notebook this drawing is in is not open: nothing was written',
            'other_vault',
          );
        }
        // Whole percent (`Option<i32>`), as the shell takes it.
        const odd = p.elements.find((el) => el.opacity !== undefined && !Number.isInteger(el.opacity));
        if (odd) {
          throw new RpcCallError(`Invalid RPC params: ${odd.opacity}, expected i32`, 'invalid_params');
        }
        const rawPath = p.path?.trim();
        let targetPath: string;
        if (rawPath) {
          const allowed = /\.excalidraw(\.md)?$/i.test(rawPath)
            ? !/(^|\/)\./.test(rawPath)
            : /^assets\/.*\.svg$/i.test(rawPath);
          if (rawPath.includes('..') || rawPath.startsWith('/') || !allowed) {
            throw new RpcCallError(`Invalid drawing path: ${rawPath}`, 'drawing_misplaced');
          }
          targetPath = rawPath;
        } else {
          const suffix = /\.(svg|excalidraw\.md|excalidraw)$/i.exec(p.name?.trim() ?? '')?.[0];
          const slug = (p.name?.trim() || 'drawing')
            .replace(/\.(svg|excalidraw\.md|excalidraw)$/i, '')
            .replace(/[^a-zA-Z0-9_-]+/g, '-')
            .replace(/^-+|-+$/g, '') || 'drawing';
          targetPath = `assets/${slug}${suffix?.toLowerCase() ?? '.svg'}`;
        }
        const there = mockDrawings.get(targetPath);
        if (there && p.onlyNew) {
          throw new RpcCallError(`There is a file named ${targetPath} already`, 'exists');
        }
        if (there && p.expectedHash !== undefined && p.expectedHash !== there.hash) {
          throw new RpcCallError(`${targetPath} changed since it was read`, 'conflict');
        }
        mockDrawingVersion += 1;
        const savedScene: DrawingSceneDto = {
          path: targetPath,
          width: p.width,
          height: p.height,
          darkBacking: p.darkBacking ?? false,
          elements: p.elements.map((el) => ({
            ...el,
            points: (el.points ?? []).map((pt) => ({ ...pt })),
          })),
          hash: `drawing-${mockDrawingVersion}`,
        };
        mockDrawings.set(targetPath, savedScene);
        if (p.insertIntoPageId && pages.has(p.insertIntoPageId)) {
          const page = pages.get(p.insertIntoPageId)!;
          const embed = `![[${targetPath}]]`;
          if (!page.content.includes(embed)) {
            const updatedContent = `${page.content.trimEnd()}\n- ${embed}\n`;
            page.content = updatedContent;
            page.blocks = recomputeBlockMeta(markdownToBlocks(page.id, updatedContent));
          }
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'drawing.save'>({
          path: targetPath,
          sizeBytes: Math.max(512, p.elements.length * 420),
          elementCount: p.elements.length,
          hash: savedScene.hash,
        });
      }

      case 'drawing.importExcalidraw': {
        const p = params as RpcParams<'drawing.importExcalidraw'>;
        if (p.sourcePath.includes('..') || p.sourcePath.startsWith('/')) {
          throw new RpcCallError(`Invalid path: ${p.sourcePath}`, 'invalid_params');
        }
        const src = mockDrawings.get(p.sourcePath);
        if (!src) {
          throw new RpcCallError(`Excalidraw file not found: ${p.sourcePath}`, 'not_found');
        }
        const baseName =
          p.targetName?.trim() ||
          (p.sourcePath.split('/').pop() ?? 'imported').replace(
            /\.(excalidraw\.md|excalidraw)$/i,
            '',
          );
        const slug = baseName.replace(/[^a-zA-Z0-9_-]+/g, '-').replace(/^-+|-+$/g, '') || 'imported';
        let targetPath = `assets/${slug}.svg`;
        for (let n = 2; mockDrawings.has(targetPath); n += 1) {
          targetPath = `assets/${slug} ${n}.svg`;
        }
        mockDrawings.set(targetPath, {
          ...cloneDrawingScene(src),
          path: targetPath,
        });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'drawing.importExcalidraw'>({
          path: targetPath,
          elementCount: src.elements.length,
        });
      }

      case 'canvas.list': {
        return reply<'canvas.list'>({
          canvases: Array.from(canvases.values()).map((c) => ({
            id: c.id,
            path: c.id.endsWith('.canvas') ? c.id : `${c.id}.canvas`,
            title: c.title,
            nodeCount: c.nodes.length,
            edgeCount: c.edges.length,
            updatedAt: 'teraz',
          })),
        });
      }

      case 'bases.list': {
        return reply<'bases.list'>({
          bases: Array.from(mockBases.entries()).map(([path, yaml]) => ({
            path,
            name: path.replace(/\.base$/i, ''),
            viewCount: (yaml.match(/^\s*-\s*type:/gm) ?? []).length || 1,
            updatedAt: 'teraz',
          })),
        });
      }

      case 'bases.evaluate': {
        const p = (params ?? {}) as RpcParams<'bases.evaluate'>;
        const path = p.path?.trim() || (p.yaml ? undefined : 'Projekty.base');
        const yaml = p.yaml ?? (path ? mockBases.get(path) : undefined) ?? 'views:\n  - type: table\n    name: Tabela\n';
        const viewIdx = p.viewIndex ?? (p.viewName?.toLowerCase().includes('tablica') ? 1 : 0);
        const diskHash = p.yaml === undefined && path && mockBases.has(path) ? mockContentHash(yaml) : undefined;
        return reply<'bases.evaluate'>({
          ...(path ? { path } : {}),
          yaml,
          ...(diskHash ? { hash: diskHash } : {}),
          result: buildMockBaseBlock(path, yaml, viewIdx),
        });
      }

      case 'bases.save': {
        const p = params as RpcParams<'bases.save'>;
        if (p.rowPageId && p.property) {
          const page = getPageOrThrow(p.rowPageId);
          const cleanKey = p.property.replace(/^note\./, '');
          const current =
            page.properties.find((pr) => pr.key.toLowerCase() === cleanKey.toLowerCase())?.value ?? '';
          const wanted = p.value ?? '';
          if (p.expectedValue !== undefined && current !== p.expectedValue && current !== wanted) {
            throw new RpcCallError(
              `The property '${cleanKey}' changed since you opened this cell; nothing was written`,
              'conflict',
            );
          }
          const nextProps = page.properties.filter((pr) => pr.key.toLowerCase() !== cleanKey.toLowerCase());
          if (p.value !== undefined && p.value.trim() !== '') {
            nextProps.push({ key: cleanKey, value: p.value });
          }
          page.properties = nextProps;
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
          return reply<'bases.save'>({ ok: true, path: page.id, message: 'Property updated' });
        }
        const rawTarget = (p.path?.trim() || 'Nowa.base').normalize('NFC');
        const fullTarget = /\.base$/i.test(rawTarget) ? rawTarget : `${rawTarget}.base`;
        const targetKey = fullTarget.toLowerCase();
        const existingKey = Array.from(mockBases.keys()).find(
          (k) => k.normalize('NFC').toLowerCase() === targetKey,
        );
        if (p.onlyNew && existingKey) {
          throw new RpcCallError(
            `Nothing was written: there is a base named ${existingKey} already`,
            'exists',
          );
        }
        if (p.expectedHash !== undefined) {
          if (!existingKey) {
            throw new RpcCallError(
              `Nothing was written: ${fullTarget} was deleted since it was opened`,
              'not_found',
            );
          }
          if (mockContentHash(mockBases.get(existingKey) ?? '') !== p.expectedHash) {
            throw new RpcCallError(
              `Nothing was written: ${existingKey} changed since it was opened`,
              'conflict',
            );
          }
        }
        const target = existingKey ?? fullTarget;
        const savedYaml = p.yaml ?? 'views:\n  - type: table\n    name: Table\n';
        mockBases.set(target, savedYaml);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'bases.save'>({
          ok: true,
          path: target,
          message: 'Base saved',
          hash: mockContentHash(savedYaml),
        });
      }

      case 'bases.saveCells': {
        const p = params as RpcParams<'bases.saveCells'>;
        const modifiedPageIds = new Set<string>();
        const results = p.cells.map((cell, index) => {
          const rowPageId = cell.rowPageId.trim();
          const cleanKey = cell.property.trim().replace(/^note\./, '').trim();
          if (!rowPageId) {
            return {
              index,
              rowPageId: cell.rowPageId,
              property: cell.property,
              ok: false,
              error: 'Row page ID is required',
            };
          }
          if (!cleanKey) {
            return {
              index,
              rowPageId: cell.rowPageId,
              property: cell.property,
              ok: false,
              error: 'Property name is required',
            };
          }
          const page = pages.get(rowPageId);
          if (!page) {
            return {
              index,
              rowPageId: cell.rowPageId,
              property: cell.property,
              ok: false,
              code: 'not_found',
              error: `Page not found: ${rowPageId}`,
            };
          }
          const prevProps = page.properties;
          const current =
            prevProps.find((pr) => pr.key.toLowerCase() === cleanKey.toLowerCase())?.value ?? '';
          const nextValue = cell.value !== undefined && cell.value.trim() !== '' ? cell.value : undefined;
          const wanted = nextValue ?? '';
          if (cell.expectedValue !== undefined && current !== cell.expectedValue && current !== wanted) {
            return {
              index,
              rowPageId: cell.rowPageId,
              property: cell.property,
              ok: false,
              code: 'conflict',
              error: `The property '${cleanKey}' changed since you opened this cell; nothing was written`,
            };
          }
          const nextProps = prevProps.filter((pr) => pr.key.toLowerCase() !== cleanKey.toLowerCase());
          if (nextValue !== undefined) {
            nextProps.push({ key: cleanKey, value: nextValue });
          }
          const changed =
            prevProps.length !== nextProps.length ||
            prevProps.some((pr, i) => pr.key !== nextProps[i]?.key || pr.value !== nextProps[i]?.value);
          if (changed) {
            page.properties = nextProps;
            modifiedPageIds.add(page.id);
          }
          return {
            index,
            rowPageId: cell.rowPageId,
            property: cell.property,
            ok: true,
          };
        });
        const savedCount = results.filter((r) => r.ok).length;
        const refusedCount = results.length - savedCount;
        const modifiedPages = modifiedPageIds.size;
        if (modifiedPages > 0) {
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        }
        return reply<'bases.saveCells'>({
          ok: refusedCount === 0,
          results,
          savedCount,
          refusedCount,
          modifiedPages,
        });
      }

      case 'properties.list': {
        return reply<'properties.list'>({ properties: buildMockPropertySummaries() });
      }

      case 'properties.manage': {
        const p = params as RpcParams<'properties.manage'>;
        let modifiedPages = 0;
        const act = p.action.toLowerCase();
        if (act === 'settype' || act === 'set_type' || act === 'type') {
          if (p.valueType) mockPropertyTypes.set(p.key.toLowerCase(), p.valueType);
        } else if (act === 'rename' && p.newKey) {
          for (const page of pages.values()) {
            let changed = false;
            page.properties = page.properties.map((pr) => {
              if (pr.key.toLowerCase() === p.key.toLowerCase()) {
                changed = true;
                return { ...pr, key: p.newKey! };
              }
              return pr;
            });
            if (changed) modifiedPages += 1;
          }
        } else if (act === 'delete') {
          for (const page of pages.values()) {
            const before = page.properties.length;
            page.properties = page.properties.filter((pr) => pr.key.toLowerCase() !== p.key.toLowerCase());
            if (page.properties.length !== before) modifiedPages += 1;
          }
          mockPropertyTypes.delete(p.key.toLowerCase());
        }
        return reply<'properties.manage'>({
          ok: true,
          modifiedPages,
          properties: buildMockPropertySummaries(),
        });
      }

      case 'bookmarks.list': {
        return reply<'bookmarks.list'>({ items: mockBookmarks });
      }

      case 'bookmarks.save': {
        const p = params as RpcParams<'bookmarks.save'>;
        if (p.baseItems) {
          const baseIds = new Set<string>();
          const collectIds = (items: BookmarkItemDto[]) => {
            for (const item of items) {
              baseIds.add(item.id);
              if (item.items?.length) collectIds(item.items);
            }
          };
          collectIds(p.baseItems);
          const nextById = new Map(p.items.map((item) => [item.id, item]));
          const emitted = new Set<string>();
          const merged: BookmarkItemDto[] = [];
          for (const d of mockBookmarks) {
            const n = nextById.get(d.id);
            if (n) {
              merged.push({ ...n });
              emitted.add(d.id);
            } else if (!baseIds.has(d.id)) {
              merged.push({ ...d });
              emitted.add(d.id);
            }
          }
          for (const n of p.items) {
            if (!emitted.has(n.id) && !baseIds.has(n.id)) {
              merged.push({ ...n });
              emitted.add(n.id);
            }
          }
          mockBookmarks = merged;
        } else {
          mockBookmarks = p.items.map((item) => ({ ...item }));
        }
        return reply<'bookmarks.save'>({ items: mockBookmarks });
      }

      case 'page.merge': {
        const p = params as RpcParams<'page.merge'>;
        const src = getPageOrThrow(p.sourcePageId);
        const dst = getPageOrThrow(p.targetPageId);
        const mergedContent = `${dst.content.trimEnd()}\n\n## ${src.title}\n\n${src.content}`;
        dst.content = mergedContent;
        dst.blocks = recomputeBlockMeta(markdownToBlocks(dst.id, mergedContent));
        dst.updatedAt = 'teraz';
        const deletedSource = p.deleteSource !== false;
        if (deletedSource) {
          pages.delete(src.id);
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.merge'>({
          targetPage: { ...dst },
          updatedLinks: 1,
          deletedSource,
        });
      }

      case 'page.extract': {
        const p = params as RpcParams<'page.extract'>;
        const src = getPageOrThrow(p.sourcePageId);
        const newId = `page-extract-${Date.now()}`;
        const created: PageDetail = {
          id: newId,
          title: p.title,
          folderId: p.folderId ?? src.folderId,
          folderName: src.folderName,
          mode: 'document',
          favorite: false,
          updatedAt: 'teraz',
          properties: [],
          tags: [],
          content: p.selection,
          blocks: recomputeBlockMeta(markdownToBlocks(newId, p.selection)),
        };
        pages.set(newId, created);
        const replacement = p.embed ? `![[${p.title}]]` : `[[${p.title}]]`;
        src.content = src.content.includes(p.selection)
          ? src.content.replace(p.selection, replacement)
          : `${src.content.trimEnd()}\n${replacement}\n`;
        src.blocks = recomputeBlockMeta(markdownToBlocks(src.id, src.content));
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.extract'>({
          sourcePage: { ...src },
          createdPage: { ...created },
        });
      }

      case 'page.createUnique': {
        const p = (params ?? {}) as RpcParams<'page.createUnique'>;
        const stamp = '202612090015';
        const title = p.titleSuffix?.trim() ? `${stamp} ${p.titleSuffix.trim()}` : stamp;
        const newId = `page-zk-${stamp}`;
        const created: PageDetail = {
          id: newId,
          title,
          folderId: p.folder ?? 'folder-pages',
          folderName: p.folder ?? 'Strony',
          mode: 'document',
          favorite: false,
          updatedAt: 'teraz',
          properties: [],
          tags: [],
          content: `# ${title}\n`,
          blocks: recomputeBlockMeta(markdownToBlocks(newId, `# ${title}\n`)),
        };
        pages.set(newId, created);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'page.createUnique'>({ ...created });
      }

      case 'page.random': {
        const p = (params ?? {}) as RpcParams<'page.random'>;
        const candidates = Array.from(pages.values()).filter((pg) => pg.id !== p.excludePageId);
        const picked = candidates[0];
        return reply<'page.random'>((picked ? { pageId: picked.id, title: picked.title } : {}));
      }

      case 'page.linkMention': {
        const p = params as RpcParams<'page.linkMention'>;
        return reply<'page.linkMention'>({ linked: true, sourcePageId: p.sourcePageId });
      }

      case 'page.saveAttachment': {
        const p = params as RpcParams<'page.saveAttachment'>;
        // (As the shell: the link goes into that page.)
        if (p.pageId && !pages.has(p.pageId)) {
          throw new RpcCallError(`Page not found: ${p.pageId}`, 'not_found');
        }
        // (As the shell: that page has to take the link its caller adds.)
        if (p.forPageId) {
          const page = pages.get(p.forPageId) ?? unwrittenDay(p.forPageId);
          if (!page) throw new RpcCallError(`Page not found: ${p.forPageId}`, 'not_found');
          if (page.encrypted && page.unlocked === false) {
            throw new RpcCallError(`Page is locked: ${p.forPageId}`, 'note_locked');
          }
        }
        const path = `assets/${p.filename}`;
        return reply<'page.saveAttachment'>({
          path,
          embedMarkdown: `![[${path}]]`,
          sizeBytes: Math.max(1, Math.floor((p.base64Data.length * 3) / 4)),
        });
      }

      case 'templates.insert': {
        const p = params as RpcParams<'templates.insert'>;
        const expanded = `# ${p.title ?? 'Untitled'} (2026-12-09)\n\n`;
        return reply<'templates.insert'>({ expanded, cursorOffset: expanded.length });
      }

      case 'snippets.list': {
        return reply<'snippets.list'>({ snippets: Array.from(mockSnippets.values()) });
      }

      case 'snippets.save': {
        const p = params as RpcParams<'snippets.save'>;
        const stem = p.name.replace(/\.css$/i, '').trim();
        const prev = mockSnippets.get(stem);
        mockSnippets.set(stem, {
          name: stem,
          enabled: p.enabled ?? prev?.enabled ?? true,
          css: p.css,
          source: 'brulion',
        });
        return reply<'snippets.save'>({ snippets: Array.from(mockSnippets.values()) });
      }

      case 'snippets.toggle': {
        const p = params as RpcParams<'snippets.toggle'>;
        const stem = p.name.replace(/\.css$/i, '').trim();
        const prev = mockSnippets.get(stem);
        if (prev) {
          mockSnippets.set(stem, { ...prev, enabled: p.enabled });
        }
        return reply<'snippets.toggle'>({ snippets: Array.from(mockSnippets.values()) });
      }

      case 'snippets.delete': {
        const p = params as RpcParams<'snippets.delete'>;
        const stem = p.name.replace(/\.css$/i, '').trim();
        mockSnippets.delete(stem);
        return reply<'snippets.delete'>({ snippets: Array.from(mockSnippets.values()) });
      }

      case 'hotkeys.list': {
        const bindings: HotkeyBindingDto[] = Array.from(mockHotkeys.entries()).map(
          ([commandId, keys]) => ({ commandId, keys }),
        );
        return reply<'hotkeys.list'>({ bindings });
      }

      case 'hotkeys.set': {
        const p = params as RpcParams<'hotkeys.set'>;
        if (p.keys?.trim()) {
          mockHotkeys.set(p.commandId, p.keys.trim());
        } else {
          mockHotkeys.delete(p.commandId);
        }
        const bindings: HotkeyBindingDto[] = Array.from(mockHotkeys.entries()).map(
          ([commandId, keys]) => ({ commandId, keys }),
        );
        return reply<'hotkeys.set'>({ bindings });
      }

      case 'workspaces.list': {
        return reply<'workspaces.list'>({ workspaces: Array.from(mockWorkspaces.values()) });
      }

      case 'workspaces.save': {
        const p = params as RpcParams<'workspaces.save'>;
        if (p.delete) {
          mockWorkspaces.delete(p.name);
        } else {
          mockWorkspaces.set(p.name, {
            name: p.name,
            stateJson: p.stateJson ?? '{}',
            updatedAt: 'teraz',
          });
        }
        return reply<'workspaces.save'>({ workspaces: Array.from(mockWorkspaces.values()) });
      }

      case 'graph.saveConfig': {
        const p = params as RpcParams<'graph.saveConfig'>;
        // Rust reads a left-out key as its zero value (`GraphConfigDto`'s `#[serde(default)]`).
        mockGraphConfig = {
          centerStrength: p.config.centerStrength ?? 0,
          colorGroups: [...(p.config.colorGroups ?? [])],
          linkDistance: p.config.linkDistance ?? 0,
          linkStrength: p.config.linkStrength ?? 0,
          repelStrength: p.config.repelStrength ?? 0,
          showArrows: p.config.showArrows ?? false,
          showAttachments: p.config.showAttachments ?? false,
          showOrphans: p.config.showOrphans ?? false,
          showTags: p.config.showTags ?? false,
        };
        return reply<'graph.saveConfig'>(mockGraphConfig);
      }

      case 'format.convert': {
        const p = (params ?? {}) as RpcParams<'format.convert'>;
        return reply<'format.convert'>({
          modifiedPages: 1,
          changes: 2,
          dryRun: Boolean(p.dryRun),
          samplePaths: ['page-nocny2'],
        });
      }

      case 'tabs.pin': {
        const p = params as RpcParams<'tabs.pin'>;
        tabs = tabs.map((t) => (t.id === p.tabId ? { ...t, pinned: p.pinned || undefined } : t));
        tabs.sort((a, b) => Number(!a.pinned) - Number(!b.pinned));
        return reply<'tabs.pin'>({ tabs: tabs.map((t) => ({ ...t })), activeTabId });
      }

      case 'backups.restore': {
        const p = params as RpcParams<'backups.restore'>;
        const safetyBackupName = !p.dryRun
          ? `pre-restore-2026-12-07-${String(++backupSeq).padStart(4, '0')}.zip`
          : undefined;
        if (safetyBackupName) {
          backups = [
            {
              name: safetyBackupName,
              createdAt: '2026-12-07 15:00',
              sizeBytes: 4_800_000,
              complete: true,
            },
            ...backups,
          ];
        }
        return reply<'backups.restore'>({
          ok: true,
          dryRun: Boolean(p.dryRun),
          restoredFiles: pages.size,
          trashedFiles: 1,
          addedFiles: 2,
          overwrittenFiles: Math.max(0, pages.size - 2),
          foreignVault: false,
          ...(safetyBackupName ? { safetyBackupName } : {}),
          message: `Restored ${p.backupName}`,
        });
      }

      case 'tasks.update': {
        const p = params as RpcParams<'tasks.update'>;
        let updated: TaskItem | null = null;
        tasks = tasks.map((item) => {
          if (item.id !== p.taskId) return item;
          const next = { ...item };
          if (p.due !== undefined) {
            if (p.due === '') {
              delete next.dueDate;
              delete next.dueLabel;
              delete next.overdue;
              next.section = 'later';
            } else if (p.due === 'tomorrow' || p.due === '2026-12-08') {
              next.dueDate = '2026-12-08';
              next.dueLabel = 'wt 8 gru';
              next.overdue = false;
              next.section = 'tomorrow';
            } else if (p.due === 'today' || p.due === '2026-12-07') {
              next.dueDate = '2026-12-07';
              next.dueLabel = 'dziś';
              next.overdue = false;
              next.section = 'today';
            } else {
              next.dueDate = p.due;
              next.dueLabel = p.due;
              next.overdue = false;
              next.section = p.due <= '2026-12-13' ? 'thisWeek' : 'later';
            }
          }
          if (p.scheduled !== undefined) {
            if (p.scheduled === '') delete next.scheduledDate;
            else next.scheduledDate = p.scheduled;
          }
          if (p.reminder !== undefined) {
            if (p.reminder === '') delete next.reminderLabel;
            else next.reminderLabel = p.reminder;
          }
          if (p.status !== undefined) {
            next.status = p.status;
            next.done = p.status === 'done' || p.status === 'cancelled';
          }
          if (p.priority !== undefined) {
            if (p.priority === 'high' || p.priority === 'medium' || p.priority === 'low') {
              next.priority = p.priority;
            } else {
              delete next.priority;
            }
          }
          if (p.clockAction === 'start') {
            next.clockRunning = true;
            next.clockedSeconds = (next.clockedSeconds ?? 0) + 60;
          } else if (p.clockAction === 'stop') {
            next.clockRunning = false;
          }
          updated = next;
          return next;
        });
        if (!updated) {
          throw new Error(`Task not found: ${p.taskId}`);
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'tasks' });
        return reply<'tasks.update'>({ task: updated, counts: computeTaskCounts() });
      }

      case 'tasks.timeSummary': {
        const clocked = tasks.filter((t) => (t.clockedSeconds ?? 0) > 0);
        const totalSeconds = clocked.reduce((acc, t) => acc + (t.clockedSeconds ?? 0), 0);
        return reply<'tasks.timeSummary'>({
          rows: clocked.map((t) => ({
            key: t.id,
            label: t.text,
            seconds: t.clockedSeconds ?? 0,
            duration: `${Math.max(1, Math.round((t.clockedSeconds ?? 0) / 60))} min`,
            tasks: 1,
            path: t.pageId,
            line: 1,
          })),
          totalSeconds,
          totalLabel: totalSeconds > 0 ? `${Math.max(1, Math.round(totalSeconds / 60))} min` : '0 min',
          tasks: clocked.length,
        });
      }

      case 'tasks.savedQueries': {
        return reply<'tasks.savedQueries'>({ queries: savedTaskQueries.map((q) => ({ ...q })) });
      }

      case 'tasks.saveQuery': {
        const p = params as RpcParams<'tasks.saveQuery'>;
        const id = p.id?.trim() || nextId('tq');
        const next: SavedTaskQuery = {
          id,
          name: p.name.trim(),
          queryText: p.queryText?.trim() ?? 'type:tasks status:open',
          filter: p.filter ?? 'all',
          search: p.search ?? '',
          statuses: p.statuses ?? [],
          priorities: p.priorities ?? [],
          tags: p.tags ?? [],
          pages: p.pages ?? [],
          groupBy: p.groupBy ?? 'date',
          sortBy: p.sortBy ?? 'due',
        };
        const exists = savedTaskQueries.some((q) => q.id === id);
        savedTaskQueries = exists
          ? savedTaskQueries.map((q) => (q.id === id ? next : q))
          : [...savedTaskQueries, next];
        return reply<'tasks.saveQuery'>({ queries: savedTaskQueries.map((q) => ({ ...q })) });
      }

      case 'tasks.deleteQuery': {
        const p = params as RpcParams<'tasks.deleteQuery'>;
        const before = savedTaskQueries.length;
        savedTaskQueries = savedTaskQueries.filter((q) => q.id !== p.id);
        return reply<'tasks.deleteQuery'>({
          deleted: savedTaskQueries.length < before,
          queries: savedTaskQueries.map((q) => ({ ...q })),
        });
      }

      case 'habits.create': {
        const p = params as RpcParams<'habits.create'>;
        const entry: HabitEntry = {
          id: nextId('hab'),
          name: p.name.trim(),
          targetPerWeek:
            p.scheduleKind === 'weekdays'
              ? Math.max(1, p.weekdays?.length ?? 3)
              : p.scheduleKind === 'timesPerWeek'
                ? Math.max(1, Math.min(7, p.targetPerWeek ?? 3))
                : 7,
          streak: 0,
          completedToday: false,
          last14Days: Array(14).fill(false) as boolean[],
          scheduleKind: p.scheduleKind ?? 'daily',
          weekdays: p.weekdays ?? [],
          kind: p.kind ?? 'boolean',
          ...(p.kind === 'numeric'
            ? { targetValue: p.targetValue ?? 1, unit: p.unit ?? '', todayValue: 0 }
            : {}),
          bestStreak: 0,
          completionRate: null,
          completionRate30d: 0,
          streakUnit:
            p.scheduleKind === 'timesPerWeek'
              ? 'weeks'
              : p.scheduleKind === 'weekdays'
                ? 'times'
                : 'days',
          completedDates: [],
          skippedDates: [],
          valuesByDate: {},
        };
        habits = [...habits, entry];
        return reply<'habits.create'>({ habit: { ...entry, last14Days: [...entry.last14Days] } });
      }

      case 'habits.update': {
        const p = params as RpcParams<'habits.update'>;
        let updated: HabitEntry | null = null;
        habits = habits.map((h) => {
          if (h.id !== p.habitId) return h;
          const next: HabitEntry = {
            ...h,
            ...(p.name !== undefined ? { name: p.name.trim() } : {}),
            ...(p.scheduleKind !== undefined ? { scheduleKind: p.scheduleKind } : {}),
            ...(p.targetPerWeek !== undefined ? { targetPerWeek: p.targetPerWeek } : {}),
            ...(p.weekdays !== undefined ? { weekdays: [...p.weekdays] } : {}),
            ...(p.kind !== undefined ? { kind: p.kind } : {}),
            ...(p.targetValue !== undefined ? { targetValue: p.targetValue } : {}),
            ...(p.unit !== undefined ? { unit: p.unit } : {}),
          };
          updated = next;
          return next;
        });
        if (!updated) throw new Error(`Habit not found: ${p.habitId}`);
        return reply<'habits.update'>({ habit: updated });
      }

      case 'habits.delete': {
        const p = params as RpcParams<'habits.delete'>;
        const before = habits.length;
        habits = habits.filter((h) => h.id !== p.habitId);
        return reply<'habits.delete'>({ deleted: habits.length < before, habitId: p.habitId });
      }

      case 'habits.log': {
        const p = params as RpcParams<'habits.log'>;
        const targetIso = p.date?.trim() || HABITS_TODAY;
        let updated: HabitEntry | null = null;
        habits = habits.map((h) => {
          if (h.id !== p.habitId) return h;
          const completed = new Set(h.completedDates ?? []);
          const skipped = new Set(h.skippedDates ?? []);
          const values = { ...h.valuesByDate };
          if (typeof p.value === 'number' && Number.isFinite(p.value)) {
            if (p.value <= 0) {
              delete values[targetIso];
              completed.delete(targetIso);
            } else {
              values[targetIso] = p.value;
              skipped.delete(targetIso);
              if (p.value >= (h.targetValue ?? 1)) completed.add(targetIso);
              else completed.delete(targetIso);
            }
          } else if (p.state === 'done') {
            skipped.delete(targetIso);
            completed.add(targetIso);
          } else if (p.state === 'skipped') {
            completed.delete(targetIso);
            delete values[targetIso];
            skipped.add(targetIso);
          } else if (p.state === 'clear') {
            completed.delete(targetIso);
            skipped.delete(targetIso);
            delete values[targetIso];
          } else {
            skipped.delete(targetIso);
            if (completed.has(targetIso)) completed.delete(targetIso);
            else completed.add(targetIso);
          }
          const nextDays = [...h.last14Days];
          const todayMs = Date.parse(`${HABITS_TODAY}T00:00:00Z`);
          const targetMs = Date.parse(`${targetIso}T00:00:00Z`);
          const diffDays = Math.round((todayMs - targetMs) / 86_400_000);
          const idx = nextDays.length - 1 - diffDays;
          if (idx >= 0 && idx < nextDays.length) {
            nextDays[idx] = completed.has(targetIso);
          }
          const next: HabitEntry = {
            ...h,
            last14Days: nextDays,
            completedToday: Boolean(nextDays[nextDays.length - 1]),
            streak: computeHabitStreak(nextDays),
            todayValue: values[HABITS_TODAY],
            completedDates: Array.from(completed).sort(),
            skippedDates: Array.from(skipped).sort(),
            valuesByDate: values,
          };
          updated = next;
          return next;
        });
        if (!updated) throw new Error(`Habit not found: ${p.habitId}`);
        return reply<'habits.log'>({ habit: updated });
      }

      case 'flashcards.stats': {
        return reply<'flashcards.stats'>({
          totalCards: dueFlashcards.length + flashcardsReviewedToday,
          dueCount: dueFlashcards.length,
          newCount: Math.max(0, dueFlashcards.length - 1),
          learningCount: 1,
          reviewCount: flashcardsReviewedToday,
          reviewedToday: flashcardsReviewedToday,
          retention30dPct: 88.5,
          totalReviews30d: 42 + flashcardsReviewedToday,
          streakDays: 5,
          dailyReviews: [
            { date: '2026-12-05', again: 1, hard: 2, good: 6, easy: 2 },
            { date: '2026-12-06', again: 0, hard: 1, good: 8, easy: 3 },
            { date: '2026-12-07', again: 0, hard: 1, good: flashcardsReviewedToday, easy: 1 },
          ],
          forecast7d: [
            { date: '2026-12-07', count: dueFlashcards.length },
            { date: '2026-12-08', count: 3 },
            { date: '2026-12-09', count: 5 },
            { date: '2026-12-10', count: 2 },
            { date: '2026-12-11', count: 4 },
            { date: '2026-12-12', count: 1 },
            { date: '2026-12-13', count: 2 },
          ],
          usingCustomWeights: flashcardsSettings.usingCustomWeights,
          loggedReviews: 42 + flashcardsReviewedToday,
          minReviewsForFit: 64,
        });
      }

      case 'flashcards.getSettings': {
        return reply<'flashcards.getSettings'>({ ...flashcardsSettings, tags: [...flashcardsSettings.tags], fsrsWeights: [...flashcardsSettings.fsrsWeights] });
      }

      case 'flashcards.saveSettings': {
        const p = params as RpcParams<'flashcards.saveSettings'>;
        flashcardsSettings = {
          ...flashcardsSettings,
          ...(p.newPerDay !== undefined ? { newPerDay: Math.min(999, Math.max(0, Math.round(p.newPerDay))) } : {}),
          ...(p.desiredRetention !== undefined ? { desiredRetention: Math.min(97, Math.max(70, Math.round(p.desiredRetention))) } : {}),
          ...(p.tags !== undefined ? { tags: [...p.tags] } : {}),
          ...(p.singleLineSeparator !== undefined ? { singleLineSeparator: p.singleLineSeparator } : {}),
          ...(p.singleLineReversedSeparator !== undefined
            ? { singleLineReversedSeparator: p.singleLineReversedSeparator }
            : {}),
          ...(p.multilineSeparator !== undefined ? { multilineSeparator: p.multilineSeparator } : {}),
          ...(p.multilineReversedSeparator !== undefined
            ? { multilineReversedSeparator: p.multilineReversedSeparator }
            : {}),
          ...(p.multilineEndMarker !== undefined ? { multilineEndMarker: p.multilineEndMarker } : {}),
          ...(p.clozeHighlights !== undefined ? { clozeHighlights: p.clozeHighlights } : {}),
          ...(p.clozeBold !== undefined ? { clozeBold: p.clozeBold } : {}),
          ...(p.clozeCurly !== undefined ? { clozeCurly: p.clozeCurly } : {}),
          ...(p.foldersAsDecks !== undefined ? { foldersAsDecks: p.foldersAsDecks } : {}),
          ...(p.typeAnswer !== undefined ? { typeAnswer: p.typeAnswer } : {}),
          ...(p.openRandomNote !== undefined ? { openRandomNote: p.openRandomNote } : {}),
          ...(p.reviewTags !== undefined ? { reviewTags: [...p.reviewTags] } : {}),
          ...(p.tagsToIgnore !== undefined ? { tagsToIgnore: [...p.tagsToIgnore] } : {}),
          ...(p.noteTagsToIgnore !== undefined ? { noteTagsToIgnore: [...p.noteTagsToIgnore] } : {}),
          ...(p.foldersToIgnore !== undefined ? { foldersToIgnore: [...p.foldersToIgnore] } : {}),
          ...(p.clozePatterns !== undefined ? { clozePatterns: [...p.clozePatterns] } : {}),
          ...(p.baseEase !== undefined ? { baseEase: Math.min(1000, Math.max(130, Math.round(p.baseEase))) } : {}),
          ...(p.easyBonus !== undefined ? { easyBonus: Math.min(5, Math.max(1, p.easyBonus)) } : {}),
          ...(p.lapsesIntervalChange !== undefined ? { lapsesIntervalChange: Math.min(1, Math.max(0.1, p.lapsesIntervalChange)) } : {}),
          ...(p.maxNoteInterval !== undefined ? { maxNoteInterval: Math.min(36525, Math.max(1, Math.round(p.maxNoteInterval))) } : {}),
          ...(p.loadBalance !== undefined ? { loadBalance: p.loadBalance } : {}),
        };
        return reply<'flashcards.saveSettings'>({ ...flashcardsSettings, tags: [...flashcardsSettings.tags], fsrsWeights: [...flashcardsSettings.fsrsWeights] });
      }

      case 'flashcards.fitFsrs': {
        const p = params as RpcParams<'flashcards.fitFsrs'>;
        if (p.resetToDefaults) {
          flashcardsSettings = { ...flashcardsSettings, usingCustomWeights: false };
          return reply<'flashcards.fitFsrs'>({
            fitted: false,
            saved: true,
            reset: true,
            cards: 0,
            reviews: 0,
            needed: 64,
            lossBefore: 0,
            lossAfter: 0,
            improvementPct: 0,
            weights: [...flashcardsSettings.fsrsWeights],
            summary: 'Restored default FSRS-6 parameters.',
          });
        }
        return reply<'flashcards.fitFsrs'>({
          fitted: false,
          saved: false,
          reset: false,
          cards: 4,
          reviews: 42 + flashcardsReviewedToday,
          needed: 64,
          lossBefore: 0.41,
          lossAfter: 0.41,
          improvementPct: 0,
          weights: [...flashcardsSettings.fsrsWeights],
          summary: `Not enough reviews yet: ${42 + flashcardsReviewedToday} of 64 needed.`,
        });
      }

      case 'gym.summary': {
        const p = params as RpcParams<'gym.summary'>;
        return reply<'gym.summary'>(buildMockGymSummary(p.unit ?? mockGymUnit()));
      }

      case 'gym.logSet': {
        const p = params as RpcParams<'gym.logSet'>;
        const todayIso = p.date ?? '2026-12-07';
        const unit = p.unit ?? mockGymUnit();
        const setsN = p.setsCount ?? 1;
        const newSets = Array.from({ length: setsN }, () => ({
          weight: p.weight,
          reps: p.reps ?? 8,
          rpe: p.rpe,
          bodyweight: p.bodyweight ?? false,
        }));
        let workout = mockGymWorkouts.find((w) => w.date === todayIso);
        if (!workout) {
          workout = {
            date: todayIso,
            pageId: `journal-${todayIso}`,
            title: p.workoutTitle ?? 'Trening',
            restSeconds: mockGymRest(),
            exercises: [],
            totalSets: 0,
            totalVolume: 0,
          };
          mockGymWorkouts = [...mockGymWorkouts, workout];
        }
        const existingEx = workout.exercises.find(
          (e) => e.name.toLowerCase() === p.exercise.trim().toLowerCase(),
        );
        const addedVol = (p.weight ?? 0) * (p.reps ?? 8) * setsN;
        if (existingEx && !existingEx.done && (p.done ?? true)) {
          // The first set done of a planned exercise: nobody did the sets it planned.
          workout.totalSets -= existingEx.sets.length;
          workout.totalVolume -= existingEx.volume;
          Object.assign(existingEx, { done: true, sets: [], volume: 0 });
        }
        if (existingEx) {
          existingEx.sets = [...existingEx.sets, ...newSets];
          existingEx.volume += addedVol;
          existingEx.lastWeight = p.weight ?? existingEx.lastWeight;
          existingEx.lastReps = p.reps ?? existingEx.lastReps;
          existingEx.rawSummary = `${existingEx.lastWeight ?? 0} ${unit} ${existingEx.sets.length}×${existingEx.lastReps ?? 8}`;
        } else {
          workout.exercises = [
            ...workout.exercises,
            {
              id: `journal-${todayIso}#L${workout.exercises.length + 2}`,
              name: p.exercise.trim(),
              pageId: `journal-${todayIso}`,
              line: workout.exercises.length + 2,
              done: p.done ?? true,
              rawSummary: `${p.weight ?? 0} ${unit} ${setsN}×${p.reps ?? 8}`,
              sets: newSets,
              volume: addedVol,
              est1rm: p.weight ? Math.round(p.weight * (1 + (p.reps ?? 8) / 30) * 10) / 10 : undefined,
              lastWeight: p.weight,
              lastReps: p.reps ?? 8,
              muscles: ['Quads'],
            },
          ];
        }
        workout.totalSets += setsN;
        workout.totalVolume += addedVol;
        emit({ type: 'vault.changed', vaultPath, reason: 'journal' });
        return reply<'gym.logSet'>({
          ok: true,
          pageId: workout.pageId,
          summary: buildMockGymSummary(unit),
          restSeconds: workout.restSeconds,
        });
      }

      case 'gym.startPlan': {
        const p = params as RpcParams<'gym.startPlan'>;
        const plan = mockGymPlans.find((pl) => pl.pageId === p.planPageId) ?? mockGymPlans[0]!;
        const todayIso = p.date ?? '2026-12-07';
        const workout: GymWorkoutDto = {
          date: todayIso,
          pageId: `journal-${todayIso}`,
          title: plan.title,
          planName: plan.title,
          restSeconds: plan.restSeconds,
          exercises: plan.exercises.map((ex, idx) => ({
            id: `journal-${todayIso}#L${idx + 3}`,
            name: ex.name,
            pageId: `journal-${todayIso}`,
            line: idx + 3,
            done: false,
            rawSummary: `${ex.suggestedWeight ?? 60} ${mockGymUnit()} ${ex.targetSets}×${ex.targetReps}`,
            sets: Array.from({ length: ex.targetSets }, () => ({
              weight: ex.suggestedWeight ?? 60,
              reps: ex.targetReps,
              bodyweight: false,
            })),
            volume: (ex.suggestedWeight ?? 60) * ex.targetSets * ex.targetReps,
            est1rm: ex.suggestedWeight
              ? Math.round(ex.suggestedWeight * (1 + ex.targetReps / 30) * 10) / 10
              : undefined,
            lastWeight: ex.suggestedWeight ?? 60,
            lastReps: ex.targetReps,
            muscles: ['Quads'],
          })),
          totalSets: plan.exercises.reduce((s, e) => s + e.targetSets, 0),
          totalVolume: 0,
        };
        mockGymWorkouts = [...mockGymWorkouts, workout];
        emit({ type: 'vault.changed', vaultPath, reason: 'journal' });
        return reply<'gym.startPlan'>({
          ok: true,
          pageId: workout.pageId,
          summary: buildMockGymSummary(p.unit ?? mockGymUnit()),
        });
      }

      case 'gym.toggleExercise': {
        const p = params as RpcParams<'gym.toggleExercise'>;
        mockGymWorkouts = mockGymWorkouts.map((w) => ({
          ...w,
          exercises: w.exercises.map((e) =>
            e.pageId === p.pageId && e.line === p.line
              ? { ...e, done: p.done ?? !e.done }
              : e,
          ),
        }));
        return reply<'gym.toggleExercise'>({
          ok: true,
          pageId: p.pageId,
          summary: buildMockGymSummary(),
        });
      }

      case 'gym.logWeight': {
        const p = params as RpcParams<'gym.logWeight'>;
        const todayIso = p.date ?? '2026-12-07';
        const prev = mockGymWeighIns[mockGymWeighIns.length - 1];
        const trend = prev
          ? Math.round((prev.trend + 0.1 * (p.weight - prev.trend)) * 10) / 10
          : p.weight;
        const entry: GymWeighInDto = {
          date: todayIso,
          weight: p.weight,
          trend,
          ...(p.bodyFatPct !== undefined ? { bodyFatPct: p.bodyFatPct } : {}),
          note: p.note ?? '',
          pageId: `journal-${todayIso}`,
        };
        mockGymWeighIns = [...mockGymWeighIns.filter((w) => w.date !== todayIso), entry];
        return reply<'gym.logWeight'>({
          ok: true,
          pageId: entry.pageId,
          summary: buildMockGymSummary(p.unit ?? mockGymUnit()),
        });
      }

      case 'gym.exercises': {
        // A stand-in for the shell's search of the bundled catalog: the mock's few exercises,
        // matched ignoring case and diacritics.
        const p = (params ?? {}) as RpcParams<'gym.exercises'>;
        const fold = (text: string) =>
          text
            .normalize('NFD')
            .replace(/\p{M}/gu, '')
            .replace(/ł/g, 'l')
            .replace(/Ł/g, 'L')
            .toLowerCase();
        const words = fold(p.query ?? '')
          .split(/\s+/)
          .filter(Boolean);
        const muscles = p.muscles ?? [];
        const equipment = p.equipment ?? [];
        const matches = mockGymCatalog.filter(
          (item) =>
            words.every((w) =>
              fold(
                [
                  item.id,
                  item.name,
                  ...item.primaryMuscles,
                  ...item.secondaryMuscles,
                  item.equipment,
                ].join(' '),
              ).includes(w),
            ) &&
            (muscles.length === 0 || item.primaryMuscles.some((m) => muscles.includes(m))) &&
            (equipment.length === 0 || equipment.includes(item.equipment)),
        );
        const facet = (values: string[]) =>
          Array.from(new Set(values))
            .sort()
            .map((id) => ({
              id,
              label: id,
              count: values.filter((v) => v === id).length,
            }));
        return reply<'gym.exercises'>({
          total: matches.length,
          locale: p.locale ?? 'pl',
          muscles: facet(mockGymCatalog.flatMap((item) => item.primaryMuscles)),
          equipment: facet(mockGymCatalog.map((item) => item.equipment)),
          items: matches.slice(0, Math.max(1, p.limit ?? 40)).map((item) => ({
            id: item.id,
            name: item.name,
            namePl: item.name,
            nameEn: item.name,
            aliases: [],
            primaryMuscles: item.primaryMuscles,
            primaryMuscleLabels: item.primaryMuscles,
            secondaryMuscles: item.secondaryMuscles,
            secondaryMuscleLabels: item.secondaryMuscles,
            equipment: item.equipment,
            equipmentLabel: item.equipment,
            category: item.category,
            categoryLabel: item.category,
            level: item.level,
            levelLabel: item.level,
            instructions: item.instructions,
            ...(item.pictures?.length ? { pictures: item.pictures } : {}),
          })),
        });
      }

      case 'qr.encode': {
        const p = params as RpcParams<'qr.encode'>;
        const text = p.text.trim() || 'empty';
        const limit = Math.max(64, Math.min(1800, p.maxPartBytes ?? 1800));
        const chunks: string[] = [];
        for (let i = 0; i < text.length; i += limit) {
          chunks.push(text.slice(i, i + limit));
        }
        const bounded = chunks.slice(0, 20);
        return reply<'qr.encode'>({
          pageId: '__qr_custom__',
          title: (p.title ?? '').trim() || 'QR',
          truncated: chunks.length > 20,
          parts: bounded.map((chunk, idx) => buildMockQrPart(chunk, idx + 1, bounded.length)),
        });
      }

      case 'qr.receive': {
        const p = params as RpcParams<'qr.receive'>;
        const body = p.text.trim();
        if (!body) {
          throw new Error('Scanned QR text is empty');
        }
        if (p.target === 'journal') {
          const jId = 'journal-2026-12-07';
          const existing = pages.get(jId);
          if (existing) {
            existing.content = `${existing.content.trimEnd()}\n\n${body}`;
            existing.updatedAt = new Date().toISOString();
          }
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
          return reply<'qr.receive'>({
            ok: true,
            pageId: jId,
            path: 'journals/2026-12-07.md',
            title: '2026-12-07',
          });
        }
        const title = (p.title?.trim() || body.split('\n')[0]?.replace(/^#+\s*/, '').trim() || 'QR Note').slice(0, 48);
        const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'qr-note';
        const pageId = `page-qr-${slug}`;
        const path = `${title}.md`;
        pages.set(pageId, {
          id: pageId,
          title,
          folderId: '',
          folderName: '',
          mode: 'outline',
          favorite: false,
          content: body,
          properties: [],
          tags: [],
          blocks: [],
          updatedAt: new Date().toISOString(),
        });
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'qr.receive'>({ ok: true, pageId, path, title });
      }

      case 'io.analyzeCsv': {
        const p = params as RpcParams<'io.analyzeCsv'>;
        const files = p.files.map((f) => {
          let decoded = '';
          try {
            decoded = atob(f.contentBase64.replace(/\s+/g, ''));
          } catch {
            decoded = '';
          }
          const sep = p.options?.separator || (decoded.includes(';') && !decoded.includes(',') ? ';' : ',');
          const lines = decoded.split(/\r?\n/).filter((l) => l.trim().length > 0);
          const parsedRows = lines.map((l) => l.split(sep).map((c) => c.trim().replace(/^"|"$/g, '')));
          const hasHeader = p.options?.header !== false;
          const headers = hasHeader
            ? (parsedRows[0] ?? [])
            : (parsedRows[0] ?? []).map((_, idx) => `Column ${idx + 1}`);
          const dataRows = hasHeader ? parsedRows.slice(1) : parsedRows;
          const columns = headers.map((name, colIdx) => {
            const sample = dataRows[0]?.[colIdx] ?? '';
            const inferred = /^\d+(\.\d+)?$/.test(sample)
              ? 'number'
              : /^\d{4}-\d{2}-\d{2}$/.test(sample)
                ? 'date'
                : /^(true|false|yes|no)$/i.test(sample)
                  ? 'checkbox'
                  : 'text';
            const prop = name.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '') || `col_${colIdx + 1}`;
            return {
              name,
              property: p.options?.columns?.[name]?.property ?? prop,
              inferred,
              kind: p.options?.columns?.[name]?.kind ?? inferred,
              listSeparator: ',',
              attachments: false,
              filled: dataRows.filter((r) => Boolean(r[colIdx]?.trim())).length,
              sample,
            };
          });
          return {
            path: f.path,
            name: f.path.split('/').pop() ?? f.path,
            encoding: p.options?.encoding || 'UTF-8',
            encodingDetected: !p.options?.encoding,
            separator: sep,
            header: hasHeader,
            columns,
            rows: dataRows.slice(0, 8),
            rowCount: dataRows.length,
            titleColumn: p.options?.titleColumn ?? headers[0] ?? '',
            bodyColumn: p.options?.bodyColumn ?? '',
            titles: dataRows.slice(0, 5).map((r) => r[0] ?? 'Row'),
            samplePage: '',
            truncated: dataRows.length > 8,
          };
        });
        return reply<'io.analyzeCsv'>({ files, warnings: [] });
      }

      case 'io.importFiles': {
        const p = params as RpcParams<'io.importFiles'>;
        const targetFolder = (p.targetFolder?.trim() || 'Imported').replace(/^\/+|\/+$/g, '');
        const samplePaths: string[] = [];
        let importedPages = 0;
        let importedAssets = 0;
        for (const f of p.files) {
          const base = f.path.split('/').pop() ?? 'Imported.md';
          const outPath = targetFolder ? `${targetFolder}/${base.replace(/\.(csv|txt|html)$/i, '.md')}` : base;
          samplePaths.push(outPath);
          if (outPath.toLowerCase().endsWith('.md')) {
            importedPages += 1;
            if (!p.dryRun) {
              const title = base.replace(/\.[^.]+$/, '');
              const pid = `page-imp-${title.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`;
              let body = '';
              try {
                body = atob(f.contentBase64.replace(/\s+/g, ''));
              } catch {
                body = '';
              }
              pages.set(pid, {
                id: pid,
                title,
                folderId: targetFolder,
                folderName: targetFolder,
                mode: 'outline',
                favorite: false,
                content: body,
                properties: [],
                tags: [],
                blocks: [],
                updatedAt: new Date().toISOString(),
              });
            }
          } else {
            importedAssets += 1;
          }
        }
        if (!p.dryRun && (importedPages > 0 || importedAssets > 0)) {
          emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        }
        return reply<'io.importFiles'>({
          importerId: p.importerId,
          dryRun: Boolean(p.dryRun),
          importedPages,
          importedAssets,
          skipped: 0,
          samplePaths,
          warnings: [],
          targetFolder,
        });
      }

      case 'io.exportPage': {
        const p = params as RpcParams<'io.exportPage'>;
        const page = getPageOrThrow(p.pageId);
        const fmt = p.format.toLowerCase();
        const isProtected = fmt === 'html-single' && Boolean(p.password);
        const ext =
          fmt === 'pdf'
            ? '.pdf'
            : fmt === 'html-single'
              ? '.html'
              : fmt === 'docx'
                ? '.docx'
                : fmt === 'json'
                  ? '.json'
                  : fmt === 'pandoc'
                    ? '.zip'
                    : '.md';
        const mime =
          fmt === 'pdf'
            ? 'application/pdf'
            : fmt === 'html-single'
              ? 'text/html; charset=utf-8'
              : fmt === 'json'
                ? 'application/json'
                : 'text/markdown; charset=utf-8';
        const rawPayload =
          fmt === 'pdf'
            ? `%PDF-1.4\n% Mock PDF for ${page.title}\n%%EOF\n`
            : isProtected
              ? `<!doctype html><!-- brulion-sealed BRL1 ${p.passwordHint ?? ''} --><html><body>Locked</body></html>`
              : page.content;
        const b64 = btoa(unescape(encodeURIComponent(rawPayload)));
        return reply<'io.exportPage'>({
          format: fmt,
          fileName: `${page.title}${ext}`,
          mimeType: mime,
          sizeBytes: rawPayload.length,
          contentBase64: b64,
          protected: isProtected,
          warnings: [],
        });
      }

      case 'spell.check': {
        const p = params as RpcParams<'spell.check'>;
        return reply<'spell.check'>({
          enabled: mockSpellEnabled,
          languages: p.languages ?? mockSpellLangs,
          marks: mockCheckSpellText(p.text),
          dictionaryWords: Array.from(mockSpellDict),
        });
      }

      case 'spell.checkBatch': {
        const p = params as RpcParams<'spell.checkBatch'>;
        if (!Array.isArray(p.texts)) {
          throw new RpcCallError('Invalid RPC params: missing field `texts`', 'invalid_params');
        }
        if (p.texts.length > 256) {
          throw new RpcCallError(
            'Spellcheck batch exceeds maximum of 256 texts',
            'invalid_params',
          );
        }
        const encoder = new TextEncoder();
        let totalBytes = 0;
        for (const text of p.texts) {
          totalBytes += encoder.encode(text).length;
          if (totalBytes > 512 * 1024) {
            throw new RpcCallError(
              'Spellcheck batch exceeds maximum size of 524288 bytes',
              'invalid_params',
            );
          }
        }
        return reply<'spell.checkBatch'>({
          enabled: mockSpellEnabled,
          languages: p.languages ?? mockSpellLangs,
          results: p.texts.map((text) => mockCheckSpellText(text)),
          dictionaryWords: Array.from(mockSpellDict),
        });
      }

      case 'spell.suggest': {
        const p = params as RpcParams<'spell.suggest'>;
        const word = p.word.trim();
        if (!word) throw new RpcCallError('Word must not be empty', 'invalid_params');
        const lower = word.toLowerCase();
        const suggestions = !mockSpellEnabled
          ? []
          : lower === 'wrold'
            ? ['world']
            : lower === 'teh'
              ? ['the']
              : ['note', 'work'];
        return reply<'spell.suggest'>({ word, suggestions });
      }

      case 'spell.addWord': {
        const p = params as RpcParams<'spell.addWord'>;
        const w = p.word.trim().toLowerCase();
        if (w) mockSpellDict.add(w);
        return reply<'spell.addWord'>({
          enabled: mockSpellEnabled,
          languages: mockSpellLangs,
          dictionaryWords: Array.from(mockSpellDict),
          available: true,
          dictionaries: [
            { language: 'en', available: true, dictionaryName: 'en_US' },
            { language: 'pl', available: true, dictionaryName: 'pl_PL' },
            { language: 'de', available: true, dictionaryName: 'de_DE' },
          ],
        });
      }

      case 'spell.ignoreWord': {
        const p = params as RpcParams<'spell.ignoreWord'>;
        const w = p.word.trim().toLowerCase();
        if (w) mockSpellIgnored.add(w);
        return reply<'spell.ignoreWord'>({
          enabled: mockSpellEnabled,
          languages: mockSpellLangs,
          dictionaryWords: Array.from(mockSpellDict),
          available: true,
          dictionaries: [
            { language: 'en', available: true, dictionaryName: 'en_US' },
            { language: 'pl', available: true, dictionaryName: 'pl_PL' },
            { language: 'de', available: true, dictionaryName: 'de_DE' },
          ],
        });
      }

      case 'spell.getConfig': {
        return reply<'spell.getConfig'>({
          enabled: mockSpellEnabled,
          languages: mockSpellLangs,
          dictionaryWords: Array.from(mockSpellDict),
          available: true,
          dictionaries: [
            { language: 'en', available: true, dictionaryName: 'en_US' },
            { language: 'pl', available: true, dictionaryName: 'pl_PL' },
            { language: 'de', available: true, dictionaryName: 'de_DE' },
          ],
        });
      }

      case 'spell.setConfig': {
        const p = params as RpcParams<'spell.setConfig'>;
        if (typeof p.enabled === 'boolean') mockSpellEnabled = p.enabled;
        if (Array.isArray(p.languages) && p.languages.length > 0) mockSpellLangs = p.languages;
        if (Array.isArray(p.dictionaryWords)) {
          mockSpellDict.clear();
          for (const raw of p.dictionaryWords) {
            const w = raw.trim().toLowerCase();
            if (w) mockSpellDict.add(w);
          }
        }
        return reply<'spell.setConfig'>({
          enabled: mockSpellEnabled,
          languages: mockSpellLangs,
          dictionaryWords: Array.from(mockSpellDict),
          available: true,
          dictionaries: [
            { language: 'en', available: true, dictionaryName: 'en_US' },
            { language: 'pl', available: true, dictionaryName: 'pl_PL' },
            { language: 'de', available: true, dictionaryName: 'de_DE' },
          ],
        });
      }

      case 'writing.presets': {
        return reply<'writing.presets'>({
          presets: [
            { id: 'shorter', instruction: 'Make it shorter: say the same in fewer words.' },
            { id: 'clearer', instruction: 'Make it clearer and easier to read, without changing what it says.' },
            { id: 'grammar', instruction: 'Fix its spelling, grammar and punctuation; change nothing else.' },
            { id: 'formal', instruction: 'Make its tone more formal.' },
            { id: 'casual', instruction: 'Make its tone more casual and friendly.' },
            { id: 'english', instruction: 'Translate it into English.' },
            { id: 'polish', instruction: 'Translate it into Polish.' },
          ],
          maxText: 20000,
          maxContext: 1500,
        });
      }

      case 'writing.diff': {
        const p = params as RpcParams<'writing.diff'>;
        const changes: Array<{ kind: 'same' | 'removed' | 'added'; text: string }> = [];
        if (p.before === p.after) {
          if (p.before) changes.push({ kind: 'same', text: p.before });
        } else {
          if (p.before) changes.push({ kind: 'removed', text: p.before });
          if (p.after) changes.push({ kind: 'added', text: p.after });
        }
        return reply<'writing.diff'>({ changes });
      }

      case 'writing.request': {
        // The mock has no prompt builder (it lives in Rust, `brulion-writing`): it names the
        // one problem a request can have and hands the text on, so nothing here looks like a
        // model's work.
        const p = params as RpcParams<'writing.request'>;
        return reply<'writing.request'>({
          problem: (p.text ?? '').trim() ? '' : 'there is no text to work on',
          system: 'mock transport: no writing prompt',
          message: p.text ?? '',
          maxTokens: 1000,
          effort: 'low',
        });
      }

      case 'writing.finish': {
        const p = params as RpcParams<'writing.finish'>;
        const result = (p.answer ?? '').trim();
        const text = p.text ?? '';
        return reply<'writing.finish'>({
          problem: '',
          result,
          replacement: p.action === 'continue' && result ? `${text} ${result}` : result || text,
          diff: result ? [{ kind: 'added', text: result }] : [],
        });
      }

      case 'editor.blockRefs': {
        const p = (params ?? {}) as RpcParams<'editor.blockRefs'>;
        const q = (p.query ?? '').trim().toLowerCase();
        const limit = p.limit ?? 24;
        const items: Array<{
          pageId: string;
          pageTitle: string;
          blockId: string;
          explicitId?: string;
          text: string;
          line: number;
        }> = [];
        for (const pg of pages.values()) {
          if (p.pageId && pg.id !== p.pageId) continue;
          pg.blocks.forEach((blk, idx) => {
            if (!blk.text.trim()) return;
            if (q && !blk.text.toLowerCase().includes(q) && !pg.title.toLowerCase().includes(q)) {
              return;
            }
            items.push({
              pageId: pg.id,
              pageTitle: pg.title,
              blockId: blk.id,
              explicitId: blk.blockId,
              text: blk.text.slice(0, 160),
              line: idx,
            });
          });
        }
        return reply<'editor.blockRefs'>({ items: items.slice(0, limit) });
      }

      case 'editor.headings': {
        const p = (params ?? {}) as RpcParams<'editor.headings'>;
        const pf = (p.pageTitle ?? '').trim().toLowerCase();
        const q = (p.query ?? '').trim().toLowerCase();
        const items: Array<{
          pageId: string;
          pageTitle: string;
          heading: string;
          level: number;
          alias?: string;
        }> = [];
        for (const pg of pages.values()) {
          if (pf && !pg.title.toLowerCase().includes(pf)) continue;
          const aliasProp = pg.properties.find(
            (pr) => pr.key.toLowerCase() === 'aliases' || pr.key.toLowerCase() === 'alias',
          );
          for (const line of pg.content.split('\n')) {
            const hm = /^(#{1,6})\s+(.+)$/.exec(line.trim());
            if (!hm) continue;
            const heading = hm[2]!.trim();
            if (q && !heading.toLowerCase().includes(q)) continue;
            items.push({
              pageId: pg.id,
              pageTitle: pg.title,
              heading,
              level: hm[1]!.length,
              alias: aliasProp?.value,
            });
          }
        }
        return reply<'editor.headings'>({ items: items.slice(0, 40) });
      }

      case 'editor.pasteHtml': {
        // Mock only: a small DOMParser subset of Rust's `pasted_html_to_markdown` (paragraphs,
        // headings, lists, bold, italic, links to http(s)/mailto, absolute http(s) pictures) so
        // the editor's paste paths can be exercised without the shell. The real converter and its
        // sanitising are `brulion-io` (tested there).
        const p = params as RpcParams<'editor.pasteHtml'>;
        const text = p.text ?? '';
        const limit = 4 * 1024 * 1024;
        const bytes = (value: string) => new TextEncoder().encode(value).length;
        if (bytes(p.html) > limit || bytes(text) > limit) {
          return reply<'editor.pasteHtml'>({ outcome: 'tooLarge', droppedImages: 0 });
        }
        if (p.html.includes('<meta name="generator" content="Brulion">')) {
          return reply<'editor.pasteHtml'>({ outcome: 'ownCopy', droppedImages: 0 });
        }
        if (/(^|\n)[ \t]*([-*+] |\d{1,9}[.)] |#{1,6} |>|```)|\[\[|\]\(|\*\*|`/.test(text)) {
          return reply<'editor.pasteHtml'>({ outcome: 'textIsMarkdown', droppedImages: 0 });
        }
        let droppedImages = 0;
        const escape = (value: string) =>
          value.replace(/\s+/g, ' ').replace(/([\\`*_[\]])/g, '\\$1').replace(/<(?=[A-Za-z/!?])/g, '\\<');
        const inline = (node: Node): string => {
          if (node.nodeType === Node.TEXT_NODE) return escape(node.textContent ?? '');
          if (!(node instanceof Element)) return '';
          const inner = () => Array.from(node.childNodes).map(inline).join('');
          switch (node.tagName.toLowerCase()) {
            case 'script':
            case 'style':
              return '';
            case 'b':
            case 'strong':
              return `**${inner()}**`;
            case 'i':
            case 'em':
              return `*${inner()}*`;
            case 'br':
              return '\n';
            case 'a': {
              const href = (node.getAttribute('href') ?? '').trim();
              return /^(https?:\/\/[^\s]+|mailto:[^\s]+)$/i.test(href) ? `[${inner()}](${href})` : inner();
            }
            case 'img': {
              const src = (node.getAttribute('src') ?? '').trim();
              if (/^https?:\/\/[^\s]+$/i.test(src)) return `![${escape(node.getAttribute('alt') ?? '')}](${src})`;
              droppedImages += 1;
              return '';
            }
            default:
              return inner();
          }
        };
        const blocks: string[] = [];
        const walk = (node: Node, depth: number) => {
          if (!(node instanceof Element)) {
            const t = inline(node).trim();
            if (t) blocks.push(t);
            return;
          }
          const tag = node.tagName.toLowerCase();
          if (tag === 'ul' || tag === 'ol') {
            let n = 0;
            for (const li of Array.from(node.children)) {
              n += 1;
              const own = Array.from(li.childNodes)
                .filter((c) => !(c instanceof Element && /^(ul|ol)$/i.test(c.tagName)))
                .map(inline)
                .join('')
                .trim();
              blocks.push(`${'  '.repeat(depth)}${tag === 'ol' ? `${n}.` : '-'} ${own}`);
              for (const sub of Array.from(li.children)) {
                if (/^(ul|ol)$/i.test(sub.tagName)) walk(sub, depth + 1);
              }
            }
          } else if (/^h[1-6]$/.test(tag)) {
            blocks.push(`${'#'.repeat(Number(tag[1]))} ${inline(node).trim()}`);
          } else if (tag === 'p' || tag === 'div' || tag === 'li') {
            const hasBlocks = Array.from(node.children).some((c) =>
              /^(p|div|ul|ol|h[1-6])$/i.test(c.tagName),
            );
            if (hasBlocks) {
              for (const child of Array.from(node.childNodes)) walk(child, depth);
            } else {
              const t = inline(node).trim();
              if (t) blocks.push(t);
            }
          } else if (tag !== 'script' && tag !== 'style') {
            const t = inline(node).trim();
            if (t) blocks.push(t);
          }
        };
        const doc = new DOMParser().parseFromString(p.html, 'text/html');
        // Inline nodes side by side are one paragraph.
        let line = '';
        const endLine = () => {
          if (line.trim()) blocks.push(line.trim());
          line = '';
        };
        for (const child of Array.from(doc.body.childNodes)) {
          if (child instanceof Element && /^(p|div|ul|ol|li|h[1-6])$/i.test(child.tagName)) {
            endLine();
            walk(child, 0);
          } else {
            line += inline(child);
          }
        }
        endLine();
        const markdown = blocks.join('\n').trim();
        if (!markdown) return reply<'editor.pasteHtml'>({ outcome: 'empty', droppedImages });
        const words = (value: string) => value.replace(/\\([!-/:-@[-`{-~])/g, '$1').split(/\s+/).filter(Boolean).join(' ');
        if (words(markdown) === words(text)) {
          return reply<'editor.pasteHtml'>({ outcome: 'noStructure', droppedImages });
        }
        return reply<'editor.pasteHtml'>({ outcome: 'converted', markdown, droppedImages });
      }

      case 'editor.inputRule': {
        const p = params as RpcParams<'editor.inputRule'>;
        const before = p.text.slice(0, Math.min(p.cursor, p.text.length));
        const pairs: Array<[string, string]> = [
          ['<->', '↔'],
          ['->', '→'],
          ['<-', '←'],
          ['=>', '⇒'],
          ['!=', '≠'],
          ['<=', '≤'],
          ['>=', '≥'],
          ['...', '…'],
          ['--', '—'],
        ];
        const inCode = (before.match(/`/g)?.length ?? 0) % 2 === 1;
        if (!inCode) {
          for (const [pat, rep] of pairs) {
            if (before.endsWith(pat)) {
              return reply<'editor.inputRule'>({
                matched: true,
                from: before.length - pat.length,
                to: before.length,
                replace: rep,
              });
            }
          }
        }
        return reply<'editor.inputRule'>({ matched: false, from: 0, to: 0, replace: '' });
      }

      case 'table.mutate': {
        const p = params as RpcParams<'table.mutate'>;
        const page = getPageOrThrow(p.pageId);
        const lines = page.content.split('\n');
        // Locate table blocks in Markdown
        const tables: Array<{ start: number; end: number }> = [];
        let li = 0;
        while (li < lines.length) {
          if (
            lines[li]!.trim().startsWith('|') &&
            li + 1 < lines.length &&
            /^\|[\s:-]+\|/.test(lines[li + 1]!.trim())
          ) {
            const start = li;
            li += 2;
            while (li < lines.length && lines[li]!.trim().startsWith('|')) li += 1;
            tables.push({ start, end: li });
          } else {
            li += 1;
          }
        }
        const span = tables[p.tableIndex];
        if (!span) {
          const richBlocks = computeMockRichBlocks(page, pages, settings.dark);
          return reply<'table.mutate'>({ page, richBlocks });
        }
        const parseRow = (line: string) =>
          line
            .trim()
            .replace(/^\|/, '')
            .replace(/\|$/, '')
            .split('|')
            .map((c) => c.trim());
        const header = parseRow(lines[span.start]!);
        const aligns = parseRow(lines[span.start + 1]!).map((sep) => {
          const s = sep.trim();
          if (s.startsWith(':') && s.endsWith(':')) return 'center';
          if (s.endsWith(':')) return 'right';
          return 'left';
        });
        const rows = lines.slice(span.start + 2, span.end).map(parseRow);
        const cols = Math.max(1, header.length, aligns.length);
        while (header.length < cols) header.push('');
        while (aligns.length < cols) aligns.push('left');
        for (const r of rows) {
          while (r.length < cols) r.push('');
        }
        const op = p.op;
        if (op.type === 'setCell') {
          // (Tables of the mock change by its own calls only: `op.base` is never out of date.)
          if (op.row < 0) header[op.col] = op.value;
          else if (rows[op.row]) rows[op.row]![op.col] = op.value;
        } else if (op.type === 'addRow') {
          rows.splice(op.at ?? rows.length, 0, Array(header.length).fill(''));
        } else if (op.type === 'deleteRow') {
          rows.splice(op.row, 1);
        } else if (op.type === 'moveRow') {
          const [moved] = rows.splice(op.from, 1);
          if (moved) rows.splice(op.to, 0, moved);
        } else if (op.type === 'addColumn') {
          const at = op.at ?? header.length;
          header.splice(at, 0, op.header || `Column ${header.length + 1}`);
          aligns.splice(at, 0, 'left');
          rows.forEach((r) => r.splice(at, 0, ''));
        } else if (op.type === 'deleteColumn' && header.length > 1) {
          header.splice(op.col, 1);
          aligns.splice(op.col, 1);
          rows.forEach((r) => r.splice(op.col, 1));
        } else if (op.type === 'moveColumn') {
          const [h] = header.splice(op.from, 1);
          const [a] = aligns.splice(op.from, 1);
          if (h !== undefined) header.splice(op.to, 0, h);
          if (a !== undefined) aligns.splice(op.to, 0, a);
          rows.forEach((r) => {
            const [c] = r.splice(op.from, 1);
            if (c !== undefined) r.splice(op.to, 0, c);
          });
        } else if (op.type === 'setAlignment') {
          aligns[op.col] = op.align === 'center' || op.align === 'right' ? op.align : 'left';
        } else if (op.type === 'sortByColumn') {
          rows.sort((a, b) => {
            const va = (a[op.col] ?? '').trim();
            const vb = (b[op.col] ?? '').trim();
            const na = Number(va);
            const nb = Number(vb);
            const cmp =
              !Number.isNaN(na) && !Number.isNaN(nb) && va !== '' && vb !== ''
                ? na - nb
                : va.localeCompare(vb);
            return op.ascending ? cmp : -cmp;
          });
        }
        const sepRow = aligns.map((a) => (a === 'center' ? ':---:' : a === 'right' ? '---:' : ':---'));
        const serialized = [
          `| ${header.join(' | ')} |`,
          `| ${sepRow.join(' | ')} |`,
          ...rows.map((r) => `| ${r.join(' | ')} |`),
        ];
        const nextLines = [...lines.slice(0, span.start), ...serialized, ...lines.slice(span.end)];
        const updatedPage: PageDetail = {
          ...page,
          content: nextLines.join('\n'),
          updatedAt: 'teraz',
        };
        pages.set(page.id, updatedPage);
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        const richBlocks = computeMockRichBlocks(updatedPage, pages, settings.dark);
        return reply<'table.mutate'>({ page: updatedPage, richBlocks });
      }

      case 'table.exportCsv': {
        const p = params as RpcParams<'table.exportCsv'>;
        const page = getPageOrThrow(p.pageId);
        const rich = computeMockRichBlocks(page, pages, settings.dark);
        const tbl = rich.tables[p.tableIndex];
        const sep = p.separator || ',';
        if (!tbl) return reply<'table.exportCsv'>({ csv: '', rows: 0, cols: 0 });
        const esc = (v: string) =>
          v.includes(sep) || v.includes('"') || v.includes('\n')
            ? `"${v.replace(/"/g, '""')}"`
            : v;
        const outLines = [
          tbl.headers.map(esc).join(sep),
          ...tbl.evaluatedCells.map((r) => r.map((c) => esc(c.value)).join(sep)),
        ];
        return reply<'table.exportCsv'>({
          csv: `${outLines.join('\r\n')}\r\n`,
          rows: tbl.rows.length,
          cols: tbl.headers.length,
        });
      }

      case 'journal.capture': {
        // Quick capture as the shell reads it, in small: "jutro" / "tomorrow" / "morgen" (with
        // "o 18", "at 9", "um 18 Uhr") makes the line a task with a due date or a reminder; any
        // other line is a note of today's journal (the mock's today: 2026-12-07).
        const p = params as RpcParams<'journal.capture'>;
        const raw = p.text.trim();
        if (!raw) throw new Error('capture requires non-empty text');
        const phrase =
          /(?:^|\s)(?:jutro|tomorrow|morgen)(?:\s+(?:o|at|um)\s+(\d{1,2})(?::(\d{2}))?(?:\s+Uhr)?)?(?=\s|$)/iu.exec(
            raw,
          );
        const time =
          phrase?.[1] !== undefined
            ? `${phrase[1].padStart(2, '0')}:${phrase[2] ?? '00'}`
            : '';
        const kind = phrase ? (time ? 'reminder' : 'due') : 'note';
        const text = phrase
          ? `${raw.slice(0, phrase.index)} ${raw.slice(phrase.index + phrase[0].length)}`
              .replace(/\s+/g, ' ')
              .trim()
          : raw;
        const when = phrase ? (time ? `2026-12-08 ${time}` : '2026-12-08') : '';
        const journal = getPageOrUnwrittenDay('journal-2026-12-07');
        const line = journal.blocks.length;
        await call('editor.command', {
          pageId: journal.id,
          command: {
            type: 'appendBlock',
            text: kind === 'reminder' ? `${text} ⏰ ${when}` : kind === 'due' ? `${text} 📅 ${when}` : text,
            isTask: kind !== 'note',
          },
        });
        return reply<'journal.capture'>({
          kind,
          text,
          date: phrase ? '2026-12-08' : '2026-12-07',
          time,
          when,
          line,
          path: journal.id,
        });
      }

      case 'journal.dayContext': {
        const p = (params ?? {}) as RpcParams<'journal.dayContext'>;
        const date = p.date || '2026-12-07';
        const yearAgo = [
          {
            pageId: 'page-nocny2',
            title: '2025-12-07',
            date: `2025-${date.slice(5)}`,
            yearsAgo: 1,
            excerpt: 'Zeszłoroczne notatki architektoniczne Nocny 2 i testy wydajności.',
            blockCount: 4,
          },
        ];
        const dayPlan = [
          {
            id: 'plan-1',
            time: '09:30',
            title: 'Przegląd sprintu Tauri v2',
            kind: 'reminder',
            pageId: 'page-nocny2',
            pageTitle: 'Nocny 2 — założenia',
            done: false,
            alarm: true,
          },
          {
            id: 'plan-2',
            time: '14:00',
            title: 'Synchronizacja notatnika i kopie zapasowe',
            kind: 'task',
            pageId: 'page-arch',
            pageTitle: 'Architektura Tauri',
            done: false,
            alarm: false,
          },
        ];
        const dayTasks = Array.from(pages.values())
          .flatMap((pg) =>
            pg.blocks
              .filter((b) => b.isTask)
              .map((b) => ({
                id: `${pg.id}:${b.id}`,
                text: b.text,
                done: Boolean(b.done),
                overdue: Boolean(b.overdue),
                priority: b.priority,
                due: b.due,
                reminder: b.reminder,
                pageId: pg.id,
                pageTitle: pg.title,
              })),
          )
          .slice(0, 8);
        const missedReminders = [
          {
            id: 'missed-1',
            text: 'Wyślij raport kwartalny',
            when: 'wczoraj 17:00',
            alarm: true,
            pageId: 'page-nocny2',
            pageTitle: 'Nocny 2 — założenia',
            line: 2,
            taskId: 'task-1',
          },
        ].filter((m) => !dismissedMissedIds.has(m.id));
        return reply<'journal.dayContext'>({ date, yearAgo, dayPlan, dayTasks, missedReminders });
      }

      case 'pages.listMeta': {
        const p = (params ?? {}) as RpcParams<'pages.listMeta'>;
        const q = (p.query ?? '').trim().toLowerCase();
        const all = Array.from(pages.values());
        const list = all
          .filter(
            (pg) =>
              !q ||
              pg.title.toLowerCase().includes(q) ||
              pg.tags.some((tg) => tg.toLowerCase().includes(q)),
          )
          .map((pg, idx) => {
            const backlinks = all.filter(
              (other) => other.id !== pg.id && other.content.includes(`[[${pg.title}`),
            ).length;
            const outgoing = (pg.content.match(/\[\[[^\]]+\]\]/g) ?? []).length;
            return {
              id: pg.id,
              title: pg.title,
              folderId: pg.folderId,
              folderName: pg.folderName,
              updatedAt: pg.updatedAt,
              updatedMs: Date.now() - idx * 3600_000,
              wordCount: pg.content.trim() ? pg.content.trim().split(/\s+/).length : 0,
              backlinkCount: backlinks,
              outgoingLinkCount: outgoing,
              isOrphan: backlinks === 0 && outgoing === 0,
              encrypted: Boolean(pg.encrypted),
              favorite: pg.favorite,
              tags: pg.tags,
              openTasks: pg.blocks.filter((b) => b.isTask && !b.done).length,
            };
          });
        return reply<'pages.listMeta'>({ pages: list });
      }

      case 'pages.bulkAction': {
        const p = params as RpcParams<'pages.bulkAction'>;
        let affected = 0;
        const deletedPageIds: string[] = [];
        for (const pid of p.pageIds) {
          const pg = pages.get(pid);
          if (!pg) continue;
          if (p.action === 'favorite' || p.action === 'unfavorite') {
            pages.set(pid, { ...pg, favorite: p.action === 'favorite' });
            affected += 1;
          } else if (p.action === 'addTag' && p.tag) {
            const clean = p.tag.trim().replace(/^#/, '');
            if (clean && !pg.tags.includes(clean)) {
              pages.set(pid, {
                ...pg,
                tags: [...pg.tags, clean],
                content: `${pg.content.trimEnd()}\n- #${clean}\n`,
              });
              affected += 1;
            }
          } else if (p.action === 'delete') {
            pages.delete(pid);
            deletedPageIds.push(pid);
            affected += 1;
          }
        }
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'pages.bulkAction'>({
          affected,
          deletedPageIds,
          message: `Updated ${affected} pages`,
        });
      }

      case 'tags.rename': {
        const p = params as RpcParams<'tags.rename'>;
        const oldT = p.oldTag.trim().replace(/^#/, '');
        const newT = p.newTag.trim().replace(/^#/, '');
        let updatedPages = 0;
        let replacements = 0;
        if (oldT && newT && oldT !== newT) {
          const rx = new RegExp(`#${oldT.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?=/|\\b)`, 'gi');
          for (const [id, pg] of pages.entries()) {
            const matches = pg.content.match(rx)?.length ?? 0;
            if (matches > 0 || pg.tags.some((tg) => tg === oldT || tg.startsWith(`${oldT}/`))) {
              const nextContent = pg.content.replace(rx, `#${newT}`);
              const nextTags = pg.tags.map((tg) =>
                tg === oldT ? newT : tg.startsWith(`${oldT}/`) ? `${newT}${tg.slice(oldT.length)}` : tg,
              );
              pages.set(id, { ...pg, content: nextContent, tags: nextTags });
              updatedPages += 1;
              replacements += Math.max(1, matches);
            }
          }
        }
        const tagCounts = new Map<string, number>();
        for (const pg of pages.values()) {
          for (const tg of pg.tags) tagCounts.set(tg, (tagCounts.get(tg) ?? 0) + 1);
        }
        const tagsOut = Array.from(tagCounts.entries()).map(([name, count]) => ({
          name,
          count,
          parent: name.includes('/') ? name.split('/').slice(0, -1).join('/') : undefined,
          pageIds: Array.from(pages.values())
            .filter((pg) => pg.tags.includes(name))
            .map((pg) => pg.id),
        }));
        emit({ type: 'vault.changed', vaultPath, reason: 'pages' });
        return reply<'tags.rename'>({ updatedPages, replacements, tags: tagsOut });
      }

      case 'tags.blocks': {
        const p = params as RpcParams<'tags.blocks'>;
        const wanted = p.tag.trim().replace(/^#/, '').toLowerCase();
        const items: Array<{
          pageId: string;
          pageTitle: string;
          blockId: string;
          line: number;
          text: string;
          tags: string[];
        }> = [];
        for (const pg of pages.values()) {
          pg.blocks.forEach((b, idx) => {
            const bTags = (b.tags ?? []).map((x) => x.toLowerCase());
            if (
              bTags.some((x) => x === wanted || x.startsWith(`${wanted}/`)) ||
              b.text.toLowerCase().includes(`#${wanted}`)
            ) {
              items.push({
                pageId: pg.id,
                pageTitle: pg.title,
                blockId: b.id,
                line: idx,
                text: b.text.slice(0, 200),
                tags: b.tags ?? [wanted],
              });
            }
          });
        }
        const offset = Math.max(0, p.offset ?? 0);
        const limit = p.limit ?? 50;
        return reply<'tags.blocks'>({
          items: items.slice(offset, offset + limit),
          total: items.length,
        });
      }

      case 'search.savedList': {
        return reply<'search.savedList'>({ items: [...mockSavedSearches] });
      }

      case 'search.save': {
        const p = params as RpcParams<'search.save'>;
        const id = `ss-${p.name.toLowerCase().replace(/[^a-z0-9]+/g, '-') || Date.now()}`;
        const entry = {
          id,
          name: p.name.trim(),
          query: p.query.trim(),
          semantic: Boolean(p.semantic),
          createdAt: '2026-12-09',
        };
        mockSavedSearches = [entry, ...mockSavedSearches.filter((s) => s.id !== id)];
        return reply<'search.save'>({ items: [...mockSavedSearches] });
      }

      case 'search.delete': {
        const p = params as RpcParams<'search.delete'>;
        mockSavedSearches = mockSavedSearches.filter((s) => s.id !== p.id);
        return reply<'search.delete'>({ items: [...mockSavedSearches] });
      }

      case 'vault.getConfig': {
        return reply<'vault.getConfig'>({ ...mockVaultConfig, warnings: [...mockVaultConfig.warnings] });
      }

      case 'vault.setConfig': {
        const p = params as RpcParams<'vault.setConfig'>;
        const warnings: string[] = [];
        const next = { ...mockVaultConfig };
        if (p.journalsFolder !== undefined) next.journalsFolder = p.journalsFolder.trim();
        if (p.journalFileFormat !== undefined) {
          const fmt = p.journalFileFormat.trim();
          if (fmt && fmt.includes('d') && fmt.includes('M') && fmt.includes('y')) {
            next.journalFileFormat = fmt;
          } else {
            warnings.push(`Invalid journal format: "${fmt}"`);
          }
        }
        if (p.journalTemplate !== undefined) next.journalTemplate = p.journalTemplate.trim();
        if (p.weeklyFolder !== undefined) next.weeklyFolder = p.weeklyFolder.trim();
        if (p.weeklyFileFormat !== undefined) next.weeklyFileFormat = p.weeklyFileFormat.trim();
        if (p.weeklyTemplate !== undefined) next.weeklyTemplate = p.weeklyTemplate.trim();
        if (p.monthlyFolder !== undefined) next.monthlyFolder = p.monthlyFolder.trim();
        if (p.monthlyFileFormat !== undefined) next.monthlyFileFormat = p.monthlyFileFormat.trim();
        if (p.monthlyTemplate !== undefined) next.monthlyTemplate = p.monthlyTemplate.trim();
        if (p.templatesFolder !== undefined) next.templatesFolder = p.templatesFolder.trim();
        if (p.attachmentsFolder !== undefined) next.attachmentsFolder = p.attachmentsFolder.trim();
        if (p.newPagesFolder !== undefined) next.newPagesFolder = p.newPagesFolder.trim();
        if (p.defaultReminderTime !== undefined) next.defaultReminderTime = p.defaultReminderTime.trim();
        if (p.weekStartsOn !== undefined) next.weekStartsOn = p.weekStartsOn === 0 ? 7 : p.weekStartsOn;
        if (p.journalMode !== undefined) next.journalMode = p.journalMode;
        if (p.pageMode !== undefined) next.pageMode = p.pageMode;
        if (p.saveObsidianSettings !== undefined) next.saveObsidianSettings = p.saveObsidianSettings;
        if (p.followsOutsideLinks !== undefined) next.followsOutsideLinks = p.followsOutsideLinks;
        const jFolder = next.journalsFolder.replace(/^\/+|\/+$/g, '');
        next.journalPreview = jFolder ? `${jFolder}/2026-12-09.md` : '2026-12-09.md';
        const wFolder = next.weeklyFolder.replace(/^\/+|\/+$/g, '');
        next.weeklyPreview = wFolder ? `${wFolder}/2026-W50.md` : '2026-W50.md';
        const mFolder = next.monthlyFolder.replace(/^\/+|\/+$/g, '');
        next.monthlyPreview = mFolder ? `${mFolder}/2026-12.md` : '2026-12.md';
        next.warnings = warnings;
        mockVaultConfig = next;
        return reply<'vault.setConfig'>({ ...mockVaultConfig, warnings: [...mockVaultConfig.warnings] });
      }

      case 'layout.get': {
        const isExtOn = (id: string) => {
          const found = extensions.find(
            (e) =>
              e.id === id ||
              (id === 'nawyki' && e.id === 'ext-habits') ||
              (id === 'fiszki' && e.id === 'ext-flashcards') ||
              (id === 'silownia' && e.id === 'ext-gym'),
          );
          return found ? found.enabled : true;
        };
        const allowedId = (id: string) => {
          if (id === 'habits') return isExtOn('nawyki');
          if (id === 'flashcards') return isExtOn('fiszki');
          if (id === 'gym') return isExtOn('silownia');
          return true;
        };
        return reply<'layout.get'>({
          ...mockLayout,
          sidebarSections: mockLayout.sidebarSections.map((s) => ({ ...s })),
          railItems: mockLayout.railItems.filter((r) => allowedId(r.id)).map((r) => ({ ...r })),
          bottomNavTabs: mockLayout.bottomNavTabs.filter(allowedId),
          moreHidden: [...mockLayout.moreHidden],
          warnings: [...mockLayout.warnings],
          availableMoreIds: [...mockLayout.availableMoreIds],
        });
      }

      case 'layout.set': {
        const p = params as RpcParams<'layout.set'>;
        const next = {
          ...mockLayout,
          ...(p.sidebarHidden !== undefined ? { sidebarHidden: p.sidebarHidden } : {}),
          ...(p.sidebarSections !== undefined
            ? {
                sidebarSections: p.sidebarSections.map((s) => ({
                  id: s.id,
                  visible: s.visible,
                  separatorAfter: Boolean(s.separatorAfter),
                })),
              }
            : {}),
          ...(p.railItems !== undefined
            ? {
                railItems: p.railItems.map((r) => ({
                  id: r.id,
                  visible: r.visible,
                  separatorAfter: Boolean(r.separatorAfter),
                })),
              }
            : {}),
          ...(p.railExpands !== undefined ? { railExpands: p.railExpands } : {}),
          ...(p.bottomNavTabs !== undefined
            ? { bottomNavTabs: p.bottomNavTabs.slice(0, 5) }
            : {}),
          ...(p.moreHidden !== undefined ? { moreHidden: [...p.moreHidden] } : {}),
          ...(p.tabBar !== undefined ? { tabBar: p.tabBar } : {}),
          ...(p.layoutFollowsNotebook !== undefined
            ? { layoutFollowsNotebook: p.layoutFollowsNotebook }
            : {}),
        };
        next.dslText = p.dslText !== undefined ? p.dslText : buildMockLayoutDsl(next);
        mockLayout = next;
        return reply<'layout.set'>({
          ...mockLayout,
          sidebarSections: mockLayout.sidebarSections.map((s) => ({ ...s })),
          railItems: mockLayout.railItems.map((r) => ({ ...r })),
          bottomNavTabs: [...mockLayout.bottomNavTabs],
          moreHidden: [...mockLayout.moreHidden],
          warnings: [...mockLayout.warnings],
          availableMoreIds: [...mockLayout.availableMoreIds],
        });
      }

      case 'layout.reset': {
        mockLayout = createDefaultMockLayout();
        return reply<'layout.reset'>({
          ...mockLayout,
          sidebarSections: mockLayout.sidebarSections.map((s) => ({ ...s })),
          railItems: mockLayout.railItems.map((r) => ({ ...r })),
          bottomNavTabs: [...mockLayout.bottomNavTabs],
          moreHidden: [...mockLayout.moreHidden],
          warnings: [...mockLayout.warnings],
          availableMoreIds: [...mockLayout.availableMoreIds],
        });
      }

      case 'extensions.getSource': {
        const p = params as RpcParams<'extensions.getSource'>;
        const ext = extensions.find((e) => e.id === p.id);
        if (!ext) {
          throw new Error(`Extension not found: ${p.id}`);
        }
        const defaultSource = `-- Built-in Luau extension: ${ext.name}\nreturn {\n  id = "${ext.id}",\n  name = "${ext.name}",\n}\n`;
        const override = mockExtSources.get(ext.id);
        return reply<'extensions.getSource'>({
          id: ext.id,
          name: ext.name,
          builtIn: ext.builtIn,
          customized: override !== undefined,
          source: override ?? defaultSource,
          defaultSource,
          filePath: ext.builtIn ? `.brulion/extensions/${ext.id}.luau` : undefined,
        });
      }

      case 'extensions.saveSource': {
        const p = params as RpcParams<'extensions.saveSource'>;
        const ext = extensions.find((e) => e.id === p.id);
        if (!ext) {
          throw new Error(`Extension not found: ${p.id}`);
        }
        if (!p.source.trim()) {
          throw new Error('Extension source cannot be empty');
        }
        const defaultSource = `-- Built-in Luau extension: ${ext.name}\nreturn {\n  id = "${ext.id}",\n  name = "${ext.name}",\n}\n`;
        mockExtSources.set(ext.id, p.source);
        return reply<'extensions.saveSource'>({
          id: ext.id,
          name: ext.name,
          builtIn: ext.builtIn,
          customized: p.source !== defaultSource,
          source: p.source,
          defaultSource,
          filePath: ext.builtIn ? `.brulion/extensions/${ext.id}.luau` : undefined,
        });
      }

      case 'extensions.restoreBuiltIn': {
        const p = params as RpcParams<'extensions.restoreBuiltIn'>;
        const ext = extensions.find((e) => e.id === p.id);
        if (!ext || !ext.builtIn) {
          throw new Error(`Extension "${p.id}" is not a built-in extension`);
        }
        mockExtSources.delete(ext.id);
        const defaultSource = `-- Built-in Luau extension: ${ext.name}\nreturn {\n  id = "${ext.id}",\n  name = "${ext.name}",\n}\n`;
        return reply<'extensions.restoreBuiltIn'>({
          id: ext.id,
          name: ext.name,
          builtIn: true,
          customized: false,
          source: defaultSource,
          defaultSource,
          filePath: `.brulion/extensions/${ext.id}.luau`,
        });
      }

      case 'hotkeys.resetAll': {
        mockHotkeys.clear();
        return reply<'hotkeys.resetAll'>({ bindings: [] });
      }

      case 'media.modelsStatus': {
        return reply<'media.modelsStatus'>({
          semanticModels: [
            {
              id: 'bge-small-en-v1.5-q4',
              kind: 'semantic',
              name: 'BGE Small v1.5 (Q4 GGUF)',
              sizeMb: 24,
              installed: mockInstalledSemantic.has('bge-small-en-v1.5-q4'),
              active: settings.semanticModel === 'bge-small-en-v1.5-q4',
              languages: 'en',
            },
            {
              id: 'multilingual-e5-small-q4',
              kind: 'semantic',
              name: 'Multilingual E5 Small (Q4 GGUF)',
              sizeMb: 82,
              installed: mockInstalledSemantic.has('multilingual-e5-small-q4'),
              active: settings.semanticModel === 'multilingual-e5-small-q4',
              languages: 'pl, en, de, 90+',
            },
            {
              id: 'nomic-embed-text-v1.5-q4',
              kind: 'semantic',
              name: 'Nomic Embed Text v1.5 (Q4 GGUF)',
              sizeMb: 84,
              installed: mockInstalledSemantic.has('nomic-embed-text-v1.5-q4'),
              active: settings.semanticModel === 'nomic-embed-text-v1.5-q4',
              languages: 'en, pl, de',
            },
          ],
          whisperModels: [
            {
              id: 'tiny',
              kind: 'whisper',
              name: 'Whisper Tiny (ggml-tiny.bin)',
              sizeMb: 75,
              installed: mockInstalledWhisper.has('tiny'),
              active: settings.whisperModel === 'tiny',
              languages: 'multilingual',
            },
            {
              id: 'base',
              kind: 'whisper',
              name: 'Whisper Base (ggml-base.bin)',
              sizeMb: 142,
              installed: mockInstalledWhisper.has('base'),
              active: settings.whisperModel === 'base',
              languages: 'multilingual',
            },
            {
              id: 'small',
              kind: 'whisper',
              name: 'Whisper Small (ggml-small.bin)',
              sizeMb: 466,
              installed: mockInstalledWhisper.has('small'),
              active: settings.whisperModel === 'small',
              languages: 'multilingual',
            },
            {
              id: 'medium',
              kind: 'whisper',
              name: 'Whisper Medium (ggml-medium.bin)',
              sizeMb: 1530,
              installed: mockInstalledWhisper.has('medium'),
              active: settings.whisperModel === 'medium',
              languages: 'multilingual',
            },
          ],
          ocrIndexedCount: mockOcrIndexed,
          semanticIndexedCount: mockSemanticIndexed,
          totalNotes: pages.size,
          message: '',
        });
      }

      case 'media.modelAction': {
        const p = params as RpcParams<'media.modelAction'>;
        let msg = '';
        if (p.kind === 'semantic') {
          const id = p.modelId || settings.semanticModel || 'bge-small-en-v1.5-q4';
          if (p.action === 'download') {
            mockInstalledSemantic.add(id);
            mockSemanticIndexed = pages.size;
            msg = `Model ${id} ready`;
          } else if (p.action === 'delete') {
            mockInstalledSemantic.delete(id);
            if (mockInstalledSemantic.size === 0) mockSemanticIndexed = 0;
            msg = `Removed model ${id}`;
          } else {
            mockSemanticIndexed = pages.size;
            msg = `Indexed ${pages.size} notes`;
          }
        } else if (p.kind === 'whisper') {
          const id = p.modelId || settings.whisperModel || 'small';
          if (p.action === 'download') {
            mockInstalledWhisper.add(id);
            msg = `Speech model ${id} ready`;
          } else if (p.action === 'delete') {
            mockInstalledWhisper.delete(id);
            msg = `Removed speech model ${id}`;
          }
        } else if (p.kind === 'ocr') {
          mockOcrIndexed = 2;
          msg = 'Scanned 2 attachments for OCR';
        }
        const status = (await call('media.modelsStatus', {})) as RpcResult<'media.modelsStatus'>;
        return reply<'media.modelAction'>({ ...status, message: msg });
      }

      case 'widgets.snapshot': {
        const p = params as RpcParams<'widgets.snapshot'>;
        const locked = Boolean(p.locked ?? isLocked);
        const built = new Date().toISOString();
        const today = built.slice(0, 10);
        const openTasks = locked
          ? []
          : Array.from(pages.values()).flatMap((pg) =>
              pg.blocks
                .filter((b) => b.isTask && !b.done && b.taskStatus !== 'done')
                .map((b, idx) => ({
                  key: `${pg.id}:${b.line ?? idx + 1}`,
                  text: b.text,
                  status: b.taskStatus ?? 'todo',
                  priority: 0,
                  path: pg.id,
                  line: b.line ?? idx + 1,
                  page: pg.title,
                  due: b.dueIso ?? b.due ?? '',
                  scheduled: b.scheduledIso ?? b.scheduled ?? '',
                  start: b.startIso ?? b.start ?? '',
                  reminder: b.reminderIso ?? b.reminder ?? '',
                  alarm: Boolean(b.reminderAlarm),
                  recurring: Boolean(b.recurrence),
                  section: 'today',
                })),
            );
        const snapshot = {
          version: 1,
          built,
          today,
          weekStart: 1,
          locale: settings.language,
          locked,
          reminders: settings.remindersEnabled,
          vault: locked
            ? null
            : { id: 'mock-vault', name: vaultName, root: vaultPath },
          tasks: openTasks,
          calendar: { from: today, to: today, days: {} },
          notes: {
            favorites: locked
              ? []
              : Array.from(pages.values())
                  .filter((pg) => pg.favorite)
                  .slice(0, 8)
                  .map((pg) => ({ path: pg.id, title: pg.title })),
            recent: locked
              ? []
              : Array.from(pages.values())
                  .slice(0, 8)
                  .map((pg) => ({ path: pg.id, title: pg.title })),
          },
          capture: { days: [] },
        };
        return reply<'widgets.snapshot'>({
          snapshotJson: JSON.stringify(snapshot),
          version: 1,
          builtAt: built,
          locked,
          taskCount: openTasks.length,
          overdueCount: 0,
          todayCount: openTasks.length,
          calendarDayCount: 0,
          favoritesCount: snapshot.notes.favorites.length,
          recentCount: snapshot.notes.recent.length,
        });
      }

      case 'widgets.applyInbox': {
        const p = params as RpcParams<'widgets.applyInbox'>;
        let parsedActions: Array<{ id?: string; kind?: string; text?: string }> = [];
        try {
          const raw = p.actionsJson ? JSON.parse(p.actionsJson) : [];
          if (Array.isArray(raw)) {
            parsedActions = raw as Array<{ id?: string; kind?: string; text?: string }>;
          }
        } catch {
          parsedActions = [];
        }
        const addedIds = parsedActions
          .filter((item) => (item.text ?? '').trim())
          .map((item) => item.id ?? '');
        const added = addedIds.length;
        const doneIds = [
          ...(p.doneItems ?? []).map((item) => item.id),
          ...(p.doneKeys ?? []).filter((k) => k.trim().length > 0),
        ];
        const doneToggled = doneIds.length;
        return reply<'widgets.applyInbox'>({
          applied: added,
          doneToggled,
          failed: 0,
          message:
            added > 0 || doneToggled > 0
              ? `Applied ${added + doneToggled} widget items`
              : '',
          modifiedPaths: [],
          appliedIds: [...addedIds, ...doneIds],
          failedIds: [],
        });
      }

      case 'macros.list': {
        return reply<'macros.list'>({ macros: mockUserMacros.map((m) => ({ ...m })) });
      }

      case 'macros.save': {
        const p = params as RpcParams<'macros.save'>;
        const name = (p.name ?? '').trim();
        if (!name) throw new Error('Macro name is required');
        const trigger = ((p.trigger ?? name)
          .toLowerCase()
          .replace(/[^a-z0-9_-]+/g, '-')
          .replace(/^-+|-+$/g, '')) || 'macro';
        const existingIdx = mockUserMacros.findIndex(
          (m) => (!m.builtIn && p.id && m.id === p.id) || (!m.builtIn && m.trigger === trigger),
        );
        const entry = {
          id: existingIdx >= 0 ? mockUserMacros[existingIdx]!.id : `macro-${trigger}-${Date.now()}`,
          name,
          trigger,
          body: p.body ?? '',
          description: (p.description ?? '').trim(),
          builtIn: false,
          updatedAtMs: Date.now(),
        };
        if (existingIdx >= 0) {
          mockUserMacros[existingIdx] = entry;
        } else {
          mockUserMacros.unshift(entry);
        }
        return reply<'macros.save'>({
          macro: { ...entry },
          macros: mockUserMacros.map((m) => ({ ...m })),
        });
      }

      case 'macros.delete': {
        const p = params as RpcParams<'macros.delete'>;
        const idx = mockUserMacros.findIndex((m) => !m.builtIn && (m.id === p.id || m.trigger === p.id));
        const deleted = idx >= 0;
        if (deleted) mockUserMacros.splice(idx, 1);
        return reply<'macros.delete'>({
          deleted,
          id: p.id,
          macros: mockUserMacros.map((m) => ({ ...m })),
        });
      }

      case 'macros.expand': {
        const p = params as RpcParams<'macros.expand'>;
        const raw = (p.source ?? '').trim();
        const inner = raw.replace(/^\{\{/, '').replace(/\}\}$/, '').trim();
        const todayIso = new Date().toISOString().slice(0, 10);
        const timeHm = new Date().toTimeString().slice(0, 5);
        if (inner.startsWith('ext:')) {
          const rest = inner.slice(4).trim();
          const [target, ...argParts] = rest.split(/\s+/);
          const [extId = '', macroName = ''] = (target ?? '').split('/');
          const ext = extensions.find((e) => e.id === extId || e.id === `ext-${extId}` || e.name.toLowerCase() === extId.toLowerCase());
          if (!ext) {
            return reply<'macros.expand'>({
              ok: false,
              expanded: raw,
              state: 'unknown',
              extensionId: extId,
              extensionTitle: extId,
              builtIn: false,
              message: `No extension '${extId}' installed`,
            });
          }
          if (!ext.enabled) {
            return reply<'macros.expand'>({
              ok: false,
              expanded: raw,
              state: 'off',
              extensionId: ext.id,
              extensionTitle: ext.name,
              builtIn: ext.builtIn,
              message: `Extension '${ext.name}' is off`,
            });
          }
          const args = argParts.join(' ');
          return reply<'macros.expand'>({
            ok: true,
            expanded: args ? `${extId}/${macroName}: ${args}` : `${extId}/${macroName} (${todayIso})`,
            state: 'ok',
            extensionId: ext.id,
            extensionTitle: ext.name,
            builtIn: ext.builtIn,
          });
        }
        const [head = '', ...restParts] = inner.split(/\s+/);
        const argsStr = restParts.join(' ');
        const found = mockUserMacros.find(
          (m) => m.trigger === head.toLowerCase() || m.name.toLowerCase() === head.toLowerCase(),
        );
        if (!found) {
          return reply<'macros.expand'>({
            ok: false,
            expanded: raw,
            state: 'unknown',
            builtIn: false,
            message: `Unknown macro '${head}'`,
          });
        }
        const expanded = found.body
          .replaceAll('{{date}}', todayIso)
          .replaceAll('{{time}}', timeHm)
          .replaceAll('{{title}}', p.pageTitle ?? '')
          .replaceAll('{{args}}', argsStr)
          .replaceAll('{{arg1}}', restParts[0] ?? '')
          .replaceAll('{{selection}}', p.selection ?? '');
        return reply<'macros.expand'>({
          ok: true,
          expanded,
          state: 'ok',
          builtIn: found.builtIn,
        });
      }

      case 'extensions.approvalReview': {
        const p = params as RpcParams<'extensions.approvalReview'>;
        const ext = extensions.find((e) => e.id === p.id);
        const src = mockExtSources.get(p.id) ?? `-- ${ext?.name ?? p.id}\npermissions: [read]\nreturn {}\n`;
        const hash = mockHash(src);
        const prev = mockExtApprovals.get(p.id);
        const diffLines = src.split('\n').map((text, idx) => ({
          kind: prev ? ('context' as const) : ('add' as const),
          ...(prev ? { oldLine: idx + 1 } : {}),
          newLine: idx + 1,
          text,
        }));
        return reply<'extensions.approvalReview'>({
          id: p.id,
          path: p.path ?? `.brulion/extensions/${p.id}.luau`,
          title: ext?.name ?? p.id,
          hash,
          before: Boolean(prev),
          builtin: ext?.builtIn && mockExtSources.has(p.id) ? ext.name : '',
          added: prev ? 0 : diffLines.length,
          removed: 0,
          permissions: ['read'],
          newPermissions: prev ? [] : ['read'],
          diffLines,
          approved: prev?.hash === hash || Boolean(ext?.builtIn && !mockExtSources.has(p.id)),
        });
      }

      case 'extensions.approveVersion': {
        const p = params as RpcParams<'extensions.approveVersion'>;
        const ext = extensions.find((e) => e.id === p.id);
        const src = mockExtSources.get(p.id) ?? `-- ${ext?.name ?? p.id}\npermissions: [read]\nreturn {}\n`;
        const liveHash = mockHash(src);
        if (p.expectedHash && p.expectedHash !== liveHash) {
          return reply<'extensions.approveVersion'>({
            outcome: 'changed',
            hash: liveHash,
            state: 'approval',
            message: 'Code changed while reading.',
          });
        }
        mockExtApprovals.set(p.id, { hash: liveHash, source: src });
        extensions = extensions.map((e) =>
          e.id === p.id ? { ...e, trusted: true, enabled: p.enable ? true : e.enabled } : e,
        );
        emit({ type: 'extensions.changed', revision: Date.now() });
        return reply<'extensions.approveVersion'>({
          outcome: 'ok',
          hash: liveHash,
          state: p.enable ? 'on' : 'approved',
          message: `Approved ${ext?.name ?? p.id}`,
        });
      }

      case 'extensions.getSettings': {
        const p = params as RpcParams<'extensions.getSettings'>;
        return reply<'extensions.getSettings'>(mockSettingRowsFor(p.extensionId));
      }

      case 'extensions.setSetting': {
        const p = params as RpcParams<'extensions.setSetting'>;
        const cid = mockSettingsCid(p.extensionId);
        mockCheckSetting(cid, p.key, p.value);
        const prev = { ...mockExtSettings.get(cid) };
        if (p.value === null) delete prev[p.key];
        else prev[p.key] = p.value;
        mockExtSettings.set(cid, prev);
        return reply<'extensions.setSetting'>(mockSettingRowsFor(cid));
      }

      case 'extensions.resetSettings': {
        const p = params as RpcParams<'extensions.resetSettings'>;
        const cid = mockSettingsCid(p.extensionId);
        mockDeclaredSettings(cid);
        mockExtSettings.delete(cid);
        return reply<'extensions.resetSettings'>(mockSettingRowsFor(cid));
      }

      case 'extensions.contributions': {
        const p = params as RpcParams<'extensions.contributions'>;
        const canonicalMockExt = (raw: string) => {
          switch (raw.trim()) {
            case 'ext-gym':
            case 'gym':
              return 'silownia';
            case 'ext-habits':
            case 'habits':
              return 'nawyki';
            case 'ext-flashcards':
            case 'flashcards':
              return 'fiszki';
            case 'ext-assistant':
            case 'assistant':
              return 'asystent';
            default:
              return raw.trim();
          }
        };
        const isMockEnabled = (extId: string) => {
          const target = canonicalMockExt(extId);
          const found = extensions.find((ext) => canonicalMockExt(ext.id) === target);
          return found ? found.enabled : true;
        };
        const all = [
          { extension: 'silownia', extensionTitle: 'Gym', id: 'quick-log-set', slot: 'sidebar' as const, label: 'Log workout set', icon: 'dumbbell', title: 'Gym', actionKind: 'app', target: 'quick-log-set' },
          { extension: 'nawyki', extensionTitle: 'Habits', id: 'quick-checkin', slot: 'pageMenu' as const, label: 'Check in habit', icon: 'flame', title: 'Habits', actionKind: 'command', target: 'tick' },
        ].filter((item) => isMockEnabled(item.extension));
        const items = p.slot ? all.filter((i) => i.slot === p.slot) : all;
        return reply<'extensions.contributions'>({ revision: mockQuestionSerial, items });
      }

      case 'extensions.activateContribution': {
        const p = params as RpcParams<'extensions.activateContribution'>;
        const targetCanonical =
          p.extension === 'ext-gym' || p.extension === 'gym'
            ? 'silownia'
            : p.extension === 'ext-habits' || p.extension === 'habits'
              ? 'nawyki'
              : p.extension === 'ext-flashcards' || p.extension === 'flashcards'
                ? 'fiszki'
                : p.extension === 'ext-assistant' || p.extension === 'assistant'
                  ? 'asystent'
                  : p.extension;
        const foundExt = extensions.find((ext) => {
          const cid =
            ext.id === 'ext-gym'
              ? 'silownia'
              : ext.id === 'ext-habits'
                ? 'nawyki'
                : ext.id === 'ext-flashcards'
                  ? 'fiszki'
                  : ext.id === 'ext-assistant'
                    ? 'asystent'
                    : ext.id;
          return cid === targetCanonical;
        });
        if (foundExt && !foundExt.enabled) {
          return reply<'extensions.activateContribution'>({
            ok: false,
            message: `Extension ${foundExt.name} is disabled.`,
          });
        }
        const item = `${targetCanonical}/${p.id}`;
        if (item !== 'silownia/quick-log-set' && item !== 'nawyki/quick-checkin') {
          throw new Error(`There is no command “${item}”.`);
        }
        const gym = targetCanonical === 'silownia';
        const names = gym
          ? mockGymWorkouts.toReversed().flatMap((w) => w.exercises.map((e) => e.name))
          : habits.map((h) => h.name);
        mockQuestionSerial += 1;
        mockQuestion = { serial: mockQuestionSerial, asks: gym ? 'exercise' : 'habit' };
        return reply<'extensions.activateContribution'>({
          ok: true,
          message: '',
          question: {
            serial: mockQuestionSerial,
            extensionId: targetCanonical,
            extensionTitle: gym ? 'Gym' : 'Habits',
            kind: 'choose',
            title: gym ? 'Choose an exercise' : 'Choose a habit',
            details: '',
            placeholder: '',
            options: [...new Set(names)],
            fields: [],
          },
        });
      }

      case 'extensions.answerQuestion': {
        const p = params as RpcParams<'extensions.answerQuestion'>;
        const asked = mockQuestion;
        if (!asked || asked.serial !== p.serial) {
          throw new Error('This question is no longer waiting for an answer. Nothing was saved.');
        }
        mockQuestion = null;
        if (p.cancelled) return reply<'extensions.answerQuestion'>({ ok: true, message: '' });
        if (asked.asks === 'habit') {
          const habit = habits.find((h) => h.name === p.choice);
          if (!habit) throw new Error('No habit was chosen. Nothing was saved.');
          if (!habit.completedToday) await call('habits.toggle', { habitId: habit.id });
          return reply<'extensions.answerQuestion'>({ ok: true, message: `Done: ${habit.name}` });
        }
        if (asked.asks === 'exercise') {
          const exercise = p.choice ?? '';
          const last = mockGymWorkouts
            .flatMap((w) => w.exercises)
            .findLast((e) => e.name === exercise);
          if (!last) throw new Error('No exercise was chosen. Nothing was saved.');
          mockQuestionSerial += 1;
          mockQuestion = { serial: mockQuestionSerial, asks: 'set', exercise };
          const number = { kind: 'number' as const, placeholder: '', textValue: '', max: 1000 };
          return reply<'extensions.answerQuestion'>({
            ok: true,
            message: '',
            nextQuestion: {
              serial: mockQuestionSerial,
              extensionId: 'silownia',
              extensionTitle: 'Gym',
              kind: 'form',
              title: `New set: ${exercise}`,
              details: '',
              placeholder: '',
              options: [],
              fields: [
                { ...number, key: 'weight', label: 'Weight', unit: mockGymUnit(), numberValue: last.lastWeight ?? 0, step: 2.5, min: 0 },
                { ...number, key: 'reps', label: 'Reps', unit: '', numberValue: last.lastReps ?? 8, step: 1, min: 1 },
              ],
            },
          });
        }
        const weight = Number(p.formValues?.weight);
        const reps = Number(p.formValues?.reps);
        if (!(weight >= 0 && reps >= 1)) throw new Error('Nothing was saved.');
        await call('gym.logSet', { exercise: asked.exercise, weight, reps });
        return reply<'extensions.answerQuestion'>({
          ok: true,
          message: `Set logged: ${asked.exercise} ${weight} ${mockGymUnit()} × ${reps}`,
        });
      }

      case 'extensions.sandboxRenderView': {
        const p = params as RpcParams<'extensions.sandboxRenderView'>;
        const targetCanonical =
          p.extensionId === 'ext-gym' || p.extensionId === 'gym'
            ? 'silownia'
            : p.extensionId === 'ext-habits' || p.extensionId === 'habits'
              ? 'nawyki'
              : p.extensionId === 'ext-flashcards' || p.extensionId === 'flashcards'
                ? 'fiszki'
                : p.extensionId === 'ext-assistant' || p.extensionId === 'assistant'
                  ? 'asystent'
                  : p.extensionId;
        const foundExt = extensions.find((ext) => {
          const cid =
            ext.id === 'ext-gym'
              ? 'silownia'
              : ext.id === 'ext-habits'
                ? 'nawyki'
                : ext.id === 'ext-flashcards'
                  ? 'fiszki'
                  : ext.id === 'ext-assistant'
                    ? 'asystent'
                    : ext.id;
          return cid === targetCanonical;
        });
        if (foundExt && !foundExt.enabled) {
          const msg = `Extension ${foundExt.name} is disabled.`;
          return reply<'extensions.sandboxRenderView'>({
            ok: false,
            extensionId: p.extensionId,
            viewId: p.viewId ?? 'main',
            title: foundExt.name,
            runtime: 'wasm-sandbox',
            root: {
              type: 'stack',
              children: [{ type: 'alert', title: foundExt.name, text: msg, tone: 'warning' }],
            },
            logs: [`sandbox render blocked: ${p.extensionId} is disabled`],
            durationMs: 0,
            error: msg,
          });
        }
        return reply<'extensions.sandboxRenderView'>({
          ok: true,
          extensionId: p.extensionId,
          viewId: p.viewId ?? 'main',
          title: p.extensionId,
          runtime: 'wasm-sandbox',
          root: {
            kind: 'stack',
            gap: 12,
            children: [
              { kind: 'heading', level: 2, text: `Sandbox: ${p.extensionId}` },
              { kind: 'stats', items: [{ label: 'Pages', value: String(pages.size), tone: 'accent' }] },
              { kind: 'button', label: 'Refresh', action: 'refresh', primary: true },
            ],
          },
          logs: [`sandbox render ${p.extensionId}`],
          durationMs: 1,
        });
      }

      case 'extensions.sandboxEvalConsole': {
        const p = params as RpcParams<'extensions.sandboxEvalConsole'>;
        if (p.extensionId) {
          const targetCanonical =
            p.extensionId === 'ext-gym' || p.extensionId === 'gym'
              ? 'silownia'
              : p.extensionId === 'ext-habits' || p.extensionId === 'habits'
                ? 'nawyki'
                : p.extensionId === 'ext-flashcards' || p.extensionId === 'flashcards'
                  ? 'fiszki'
                  : p.extensionId === 'ext-assistant' || p.extensionId === 'assistant'
                    ? 'asystent'
                    : p.extensionId;
          const foundExt = extensions.find((ext) => {
            const cid =
              ext.id === 'ext-gym'
                ? 'silownia'
                : ext.id === 'ext-habits'
                  ? 'nawyki'
                  : ext.id === 'ext-flashcards'
                    ? 'fiszki'
                    : ext.id === 'ext-assistant'
                      ? 'asystent'
                      : ext.id;
            return cid === targetCanonical;
          });
          if (foundExt && !foundExt.enabled) {
            return reply<'extensions.sandboxEvalConsole'>({
              ok: false,
              output: '',
              logs: [],
              durationMs: 0,
              mutatedPaths: [],
              error: `Extension ${foundExt.name} is disabled.`,
            });
          }
        }
        const code = (p.code ?? '').trim();
        const out = code.includes('#brulion.pages()')
          ? String(pages.size)
          : code.includes('brulion.today()')
            ? new Date().toISOString().slice(0, 10)
            : code;
        return reply<'extensions.sandboxEvalConsole'>({
          ok: true,
          output: out,
          logs: code.includes('print(') ? [out] : [],
          durationMs: 1,
          mutatedPaths: [],
        });
      }

      case 'reminders.snooze': {
        return reply<'reminders.snooze'>({ snoozed: true });
      }

      case 'reminders.dismissMissed': {
        const p = (params ?? {}) as RpcParams<'reminders.dismissMissed'>;
        const targets = [
          ...(p.id?.trim() ? [p.id.trim()] : []),
          ...(p.ids ?? []).map((s) => s.trim()).filter(Boolean),
        ];
        if (targets.length === 0) {
          const added = dismissedMissedIds.has('missed-1') ? 0 : 1;
          dismissedMissedIds.add('missed-1');
          return reply<'reminders.dismissMissed'>({ dismissed: added });
        }
        let added = 0;
        for (const id of targets) {
          if (!dismissedMissedIds.has(id)) {
            dismissedMissedIds.add(id);
            added += 1;
          }
        }
        return reply<'reminders.dismissMissed'>({ dismissed: added });
      }

      default: {
        const exhaustive: never = method;
        throw new Error(`Unsupported RPC method: ${String(exhaustive)}`);
      }
    }
  };

  return {
    kind: 'mock',
    call,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    dispose() {
      listeners.clear();
    },
  };
}
