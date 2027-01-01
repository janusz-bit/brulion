import {
  AlertCircle,
  AppWindow,
  ArrowLeftRight,
  BarChart3,
  BookmarkPlus,
  Check,
  Columns2,
  Copy,
  Download,
  ExternalLink,
  Eye,
  FolderOpen,
  GitMerge,
  History,
  Image,
  ImagePlus,
  KeyRound,
  Lock,
  Maximize2,
  MessageSquare,
  Mic,
  PenTool,
  Plus,
  Presentation,
  Printer,
  QrCode,
  Redo2,
  Rows2,
  ScanLine,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  SpellCheck,
  Star,
  Table2,
  Terminal,
  Trash2,
  Undo2,
  Unlock,
  X,
} from 'lucide-react';
import {
  cloneElement,
  isValidElement,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type CSSProperties,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
  type ReactNode,
} from 'react';
import { flushSync } from 'react-dom';
import { Badge, BrulionIcon, Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import {
  desktopOpenPageWindow,
  isDesktopTauri,
  normalizeRpcError,
  RpcCallError,
  rpcConflictOf,
  vaultOpenExternalFile,
  vaultRevealPath,
  type CommentListResult,
  type EditorBlock,
  type EncryptionStatusResult,
  type MarginTick,
  type PageDetail,
  type PageProperty,
  type PageRichBlocksResult,
  type PageStatsDto,
  type RichInlineCalc,
} from '@/rpc';
import { diagLogEvent } from '@/rpc/nativeBridge';
import { resolveNoteAssetUrl } from '@/shell/assetUrls';
import {
  isFlashcardDeckPage,
  ReadOnlyTaskChips,
  resolveBlockTagStyle,
  shouldCheckInputRule,
  tagStyleCss,
  taskDisplayText,
} from '@/shell/BlockItem';
import { DraftEditLog, replaceSpan } from '@/shell/inputRuleRebase';
import {
  BlockOutliner,
  wasRenamed,
  type BlockOutlinerImageHandle,
} from '@/shell/BlockOutliner';
import { FolderBreadcrumbs } from '@/shell/FolderBreadcrumbs';
import {
  FLUSH_ACTIVE_EDIT_EVENT,
  UNSAVED_TEXT_EVENT,
  type FlushActiveEditDetail,
  type UnsavedTextDetail,
} from '@/shell/draftFlush';
import { FindBar } from '@/shell/FindBar';
import {
  dropSources,
  leaveSources,
  openSourceSaves,
  type SourceSaves,
} from '@/shell/sourceSaves';
import { tellSourceMerged, tellSourceNotSaved } from '@/shell/sourceToasts';
import { useComposition } from '@/shell/useComposition';
import { focusIfAllowed } from '@/shell/focusGuard';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import {
  VAULT_IMAGE_ACCEPT,
  extractDataTransferFiles,
  extractImageFilesFromDataTransfer,
  formatVaultImageErrorMessage,
  hasFileTransfer,
  insertEmbedIntoText,
  saveVaultImages,
} from '@/shell/insertVaultImage';
import { textHasFlashcardTag } from '@/shell/plainText';
import { ExtensionKeyedSlot, ExtensionWrapSlot } from '@/shell/ExtensionSlotHost';
import {
  collectInlineRichKeys,
  detectInlineRichBlock,
  type DetectedInlineRichBlock,
} from '@/shell/InlineRichBlock';
import { isReservedBlockLang } from '@/shell/slotResolver';
import { XPostEmbedCard } from '@/shell/XPostEmbedCard';
import { YouTubeEmbedCard } from '@/shell/YouTubeEmbedCard';
import { MediaEmbedCard } from '@/shell/MediaEmbedCard';
import { SocialEmbedCard } from '@/shell/SocialEmbedCard';
import { isXEmbedBlockquoteOpen, isXWidgetsScriptLine } from '@/shell/xEmbedFallback';
import {
  isBlueskyEmbedBlockquoteOpen,
  isBlueskyEmbedScriptLine,
  isRedditEmbedBlockquoteOpen,
  isRedditEmbedScriptLine,
} from '@/shell/socialEmbedFallback';
import { renderTaskStateGlyph, type TaskStateValue } from '@/shell/TaskStatusMenu';
import { MathRenderer } from '@/shell/MathRenderer';
import {
  FrontmatterEditor,
  PropertiesFrontmatterToggle,
  TypedPropertyRow,
} from '@/shell/TypedPropertyRow';
import {
  buildFindRegex,
  buildHighlightedSegments,
  findMatchesInText,
} from '@/shell/sourceHighlight';
import { VimStatusBar } from '@/shell/VimStatusBar';
import {
  CalloutCard,
  CodeBlockView,
  extractNoteFootnotes,
  extractReferenceLinks,
  ImageLightbox,
  parseCalloutHeader,
  resolveCalloutTone,
  slugifyHeading,
  type LightboxImageItem,
} from '@/shell/OfmBlocks';
import { AudioRecorderModal } from '@/shell/AudioRecorderModal';
import { NoteComposerModal } from '@/shell/NoteComposerModal';
import {
  NoteEncryptionModal,
  type NoteEncryptionModalMode,
} from '@/shell/NoteEncryptionModal';
import { PageHistoryModal } from '@/shell/PageHistoryModal';
import { PageQrModal } from '@/shell/PageQrModal';
import { ExtensionSlot, ShellContributionItems } from '@/shell/ShellContributionItems';
import { ContentExportDialog } from './ContentExportDialog';
import { PropertiesModal, useSaveMadeFrom } from '@/shell/PropertiesModal';
import {
  CalcBlockCard,
  ChartBlockCard,
  DataviewBlockCard,
  DiagramBlockCard,
  hasRichBlocks,
  RichPageBlocks,
  TransclusionCard,
} from '@/shell/RichPageBlocks';
import { SlidesModal } from '@/shell/SlidesModal';
import { useEncryptedTextOnScreen } from '@/shell/encryptedTextOnScreen';
import { useSayNotSaved, useTypedField, type Typed } from '@/shell/typedField';
import { withoutTitleHeading } from '@/shell/titleHeading';
import { countFullDocumentWords } from '@/shell/StatusBar';
import { TableEditorModal } from '@/shell/TableEditorModal';
import { getTableDraft } from '@/shell/sessionDrafts';
import { useViewport } from '@/shell/useViewport';
import {
  applySelectionFormat,
  SelectionToolbar,
  type SelectionFormatAction,
} from '@/shell/SelectionToolbar';
import {
  mapKeyboardEventToVimKey,
  offsetToVimPosition,
  vimPositionToOffset,
} from '@/shell/vimHelpers';
import { useAppStore } from '@/store/appStore';

export interface PageViewProps {
  compact?: boolean;
  focusMode?: boolean;
  pageOverride?: PageDetail;
  isSplitPane?: boolean;
  isStandaloneWindow?: boolean;
  onCloseSplitPane?: () => void;
  onPromoteSplitPane?: () => void;
  onSwapSplitPane?: () => void | Promise<void>;
}

const DESKTOP_PROPS_OPEN_KEY = 'brulion.desktopPropsOpen';

function readDesktopPropsOpen(): boolean {
  try {
    if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
      return window.localStorage.getItem(DESKTOP_PROPS_OPEN_KEY) === 'true';
    }
  } catch {
    // Ignore restricted or private-mode storage.
  }
  return false;
}

function writeDesktopPropsOpen(open: boolean): void {
  try {
    if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
      window.localStorage.setItem(DESKTOP_PROPS_OPEN_KEY, open ? 'true' : 'false');
    }
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

const ICON_PRESETS = ['📝', '🚀', '🌙', '📚', '💡', '🎯', '🎨', '🔬', '🌿', '⚡'];

const COVER_PRESETS: Array<{ id: string; value: string; gradient: string }> = [
  {
    id: 'aurora',
    value: 'preset:aurora',
    gradient:
      'linear-gradient(120deg, var(--brulion-bg-sunken) 0%, var(--brulion-info-bg) 48%, var(--brulion-success-bg) 100%)',
  },
  {
    id: 'sunset',
    value: 'preset:sunset',
    gradient:
      'linear-gradient(120deg, var(--brulion-danger-bg) 0%, var(--brulion-accent-bg) 50%, var(--brulion-warning-bg) 100%)',
  },
  {
    id: 'ocean',
    value: 'preset:ocean',
    gradient:
      'linear-gradient(120deg, var(--brulion-bg-pane) 0%, var(--brulion-info-bg) 55%, var(--brulion-agent-bg) 100%)',
  },
  {
    id: 'forest',
    value: 'preset:forest',
    gradient:
      'linear-gradient(120deg, var(--brulion-bg-sunken) 0%, var(--brulion-success-bg) 55%, var(--brulion-diff-add-strong) 100%)',
  },
  {
    id: 'amber',
    value: 'preset:amber',
    gradient:
      'linear-gradient(120deg, var(--brulion-bg-sunken) 0%, var(--brulion-warning-bg) 55%, var(--brulion-mark-strong) 100%)',
  },
  {
    id: 'slate',
    value: 'preset:slate',
    gradient:
      'linear-gradient(120deg, var(--brulion-bg-pane) 0%, var(--brulion-bg-elevated) 52%, var(--brulion-bg-elevated2) 100%)',
  },
];

function findPropertyCaseInsensitive(
  properties: PageProperty[],
  names: string[],
): PageProperty | undefined {
  return properties.find((p) => names.includes(p.key.trim().toLowerCase()));
}

function resolveCoverBackground(coverValue: string | undefined): string | null {
  if (!coverValue) return null;
  const trimmed = coverValue.trim();
  if (!trimmed) return null;
  const normalized = trimmed.toLowerCase().replace(/^preset:/, '');
  const preset = COVER_PRESETS.find((p) => p.id === normalized);
  if (preset) {
    return preset.gradient;
  }
  // Safe CSS color values (#hex)
  if (/^#[0-9a-f]{3,8}$/i.test(trimmed)) {
    return trimmed;
  }
  return COVER_PRESETS[0]!.gradient;
}

type PageEditorView = 'outline' | 'source' | 'reading';
export { withoutTitleHeading };

/** The mode switch: the two note modes (stored in the note) and the two views. */
type PageModeChoice = 'document' | 'outline' | 'source' | 'reading';

const SOURCE_AUTOSAVE_DEBOUNCE_MS = 450;
/** How often one Source save merges and writes again while the note keeps changing under it. */
const SOURCE_SAVE_MERGE_ATTEMPTS = 3;
/** The most line pairs the Source merge compares; a larger change is taken as one region. */
const SOURCE_MERGE_DIFF_CELLS = 2_000_000;

/** A text's lines without their line endings, and each line's own ending ('' on a last line). */
interface SourceLines {
  lines: string[];
  eols: string[];
}

function splitSourceLines(text: string): SourceLines {
  const lines: string[] = [];
  const eols: string[] = [];
  let start = 0;
  while (start < text.length) {
    const nl = text.indexOf('\n', start);
    if (nl < 0) {
      lines.push(text.slice(start));
      eols.push('');
      break;
    }
    const crlf = nl > start && text[nl - 1] === '\r';
    lines.push(text.slice(start, crlf ? nl - 1 : nl));
    eols.push(crlf ? '\r\n' : '\n');
    start = nl + 1;
  }
  return { lines, eols };
}

/** The line ending most of the lines have; '' when there is no line break. */
function dominantSourceEol(eols: string[]): string {
  let crlf = 0;
  let lf = 0;
  for (const eol of eols) {
    if (eol === '\r\n') crlf += 1;
    else if (eol === '\n') lf += 1;
  }
  if (crlf === 0 && lf === 0) return '';
  return crlf > lf ? '\r\n' : '\n';
}

function sameSourceLines(
  a: string[],
  aFrom: number,
  aTo: number,
  b: string[],
  bFrom: number,
  bTo: number,
): boolean {
  if (aTo - aFrom !== bTo - bFrom) return false;
  for (let i = 0; i < aTo - aFrom; i += 1) {
    if (a[aFrom + i] !== b[bFrom + i]) return false;
  }
  return true;
}

/** For every line of `a`: the line of `b` it is in a longest common subsequence of both, or -1. */
function matchSourceLines(a: string[], b: string[]): Int32Array {
  const match = new Int32Array(a.length).fill(-1);
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) {
    match[head] = head;
    head += 1;
  }
  let tailA = a.length;
  let tailB = b.length;
  while (tailA > head && tailB > head && a[tailA - 1] === b[tailB - 1]) {
    tailA -= 1;
    tailB -= 1;
    match[tailA] = tailB;
  }
  const n = tailA - head;
  const m = tailB - head;
  if (n === 0 || m === 0 || n * m > SOURCE_MERGE_DIFF_CELLS) return match;
  const width = m + 1;
  const table = new Uint32Array((n + 1) * width);
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      table[i * width + j] =
        a[head + i] === b[head + j]
          ? table[(i + 1) * width + j + 1]! + 1
          : Math.max(table[(i + 1) * width + j]!, table[i * width + j + 1]!);
    }
  }
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[head + i] === b[head + j]) {
      match[head + i] = head + j;
      i += 1;
      j += 1;
    } else if (table[(i + 1) * width + j]! >= table[i * width + j + 1]!) {
      i += 1;
    } else {
      j += 1;
    }
  }
  return match;
}

/**
 * `side[from..to)` is the base lines `base[baseFrom..baseTo)` (not empty) with lines only added
 * right before and / or right after them: how many were added before. -1 when it is not, or when
 * the base lines are there more than once with lines on both sides (which ones is a guess then).
 */
function sourceLinesAddedAround(
  base: string[],
  baseFrom: number,
  baseTo: number,
  side: string[],
  from: number,
  to: number,
): number {
  const baseLen = baseTo - baseFrom;
  const extra = to - from - baseLen;
  if (baseLen === 0 || extra <= 0) return -1;
  const baseAt = (at: number) =>
    sameSourceLines(side, from + at, from + at + baseLen, base, baseFrom, baseTo);
  if (baseAt(0)) return 0;
  if (baseAt(extra)) return extra;
  let found = -1;
  for (let at = 1; at < extra; at += 1) {
    if (!baseAt(at)) continue;
    if (found >= 0) return -1;
    found = at;
  }
  return found;
}

/** What `mergeSourceDraft` makes of a Source draft and a change made outside it. */
export interface SourceDraftMerge {
  /** The note with both changes in it. */
  text: string;
  /**
   * Both changed the same lines, so neither could be put over the other: the lines as they were
   * changed outside are there, and right below them the draft's (as block editing keeps a block
   * that changed in the file while it was typed in, `draftKeptBesideToast`).
   */
  keptBoth: boolean;
  /** Where a caret at `offset` of the draft is in `text`. */
  mapOffset: (offset: number) => number;
}

/**
 * A Source draft made from `base`, and the note as another program (sync, an agent, a hook) left
 * it meanwhile (`outside`), as one text that loses neither: a line-based three-way merge. Lines
 * only one of them changed are taken from that one. Where both changed the same lines, both
 * versions stay (`keptBoth`); there are no conflict markers, which would sync on as note text.
 * Lines are compared without their line endings; the result keeps the draft's.
 */
export function mergeSourceDraft(base: string, draft: string, outside: string): SourceDraftMerge {
  const o = splitSourceLines(base);
  const l = splitSourceLines(draft);
  const r = splitSourceLines(outside);
  const toDraft = matchSourceLines(o.lines, l.lines);
  const toOutside = matchSourceLines(o.lines, r.lines);
  const draftEol = dominantSourceEol(l.eols);

  const pieces: string[] = [];
  const pieceEols: string[] = [];
  // For every draft line: the piece it is, or (not kept: outside lines took its place) the piece
  // where those start.
  const draftPiece = new Int32Array(l.lines.length);
  const draftKept = new Uint8Array(l.lines.length);
  let keptBoth = false;

  const pushDraft = (from: number, to: number) => {
    for (let k = from; k < to; k += 1) {
      draftPiece[k] = pieces.length;
      draftKept[k] = 1;
      pieces.push(l.lines[k]!);
      pieceEols.push(l.eols[k]!);
    }
  };
  const pushOutside = (from: number, to: number) => {
    for (let k = from; k < to; k += 1) {
      pieces.push(r.lines[k]!);
      pieceEols.push(r.eols[k] === '' ? '' : draftEol || r.eols[k]!);
    }
  };
  const replaceDraft = (from: number, to: number) => {
    for (let k = from; k < to; k += 1) draftPiece[k] = pieces.length;
  };

  let bo = 0;
  let bl = 0;
  let br = 0;
  for (let i = 0; i <= o.lines.length; i += 1) {
    const atEnd = i === o.lines.length;
    // A base line both still have is where the three texts meet again.
    if (!atEnd && (toDraft[i]! < 0 || toOutside[i]! < 0)) continue;
    const endL = atEnd ? l.lines.length : toDraft[i]!;
    const endR = atEnd ? r.lines.length : toOutside[i]!;

    if (
      sameSourceLines(r.lines, br, endR, o.lines, bo, i) ||
      sameSourceLines(l.lines, bl, endL, r.lines, br, endR)
    ) {
      // Only the draft changed these lines, or both made the same change.
      pushDraft(bl, endL);
    } else if (sameSourceLines(l.lines, bl, endL, o.lines, bo, i)) {
      // Only the other program changed them.
      replaceDraft(bl, endL);
      pushOutside(br, endR);
    } else if (bo === i) {
      // Both added lines at the same place: the outside ones, then the draft's.
      pushOutside(br, endR);
      pushDraft(bl, endL);
    } else {
      const baseLen = i - bo;
      const outsideBefore = sourceLinesAddedAround(o.lines, bo, i, r.lines, br, endR);
      const draftBefore =
        outsideBefore < 0 ? sourceLinesAddedAround(o.lines, bo, i, l.lines, bl, endL) : -1;
      if (outsideBefore >= 0) {
        // The other program only added lines around the ones the draft changed.
        pushOutside(br, br + outsideBefore);
        pushDraft(bl, endL);
        pushOutside(br + outsideBefore + baseLen, endR);
      } else if (draftBefore >= 0) {
        // The draft only added lines around the ones the other program changed.
        pushDraft(bl, bl + draftBefore);
        replaceDraft(bl + draftBefore, bl + draftBefore + baseLen);
        pushOutside(br, endR);
        pushDraft(bl + draftBefore + baseLen, endL);
      } else {
        // Both changed the same lines: both versions stay.
        keptBoth = true;
        pushOutside(br, endR);
        pushDraft(bl, endL);
      }
    }

    if (!atEnd) {
      draftPiece[endL] = pieces.length;
      draftKept[endL] = 1;
      pieces.push(l.lines[endL]!);
      // The line's ending is the draft's when the draft changed it, else the other program's.
      const outsideEol = r.eols[endR] === '' ? '' : draftEol || r.eols[endR]!;
      pieceEols.push(l.eols[endL] !== o.eols[i] ? l.eols[endL]! : outsideEol);
      bo = i + 1;
      bl = endL + 1;
      br = endR + 1;
    }
  }

  // Every line but the last ends with a line break, whichever text it came from.
  const fillEol = draftEol || dominantSourceEol(r.eols) || dominantSourceEol(o.eols) || '\n';
  const pieceStart = new Int32Array(pieces.length + 1);
  let text = '';
  for (let k = 0; k < pieces.length; k += 1) {
    pieceStart[k] = text.length;
    text += pieces[k]! + (k < pieces.length - 1 && pieceEols[k] === '' ? fillEol : pieceEols[k]!);
  }
  pieceStart[pieces.length] = text.length;

  const mapOffset = (offset: number): number => {
    let lineStart = 0;
    for (let k = 0; k < l.lines.length; k += 1) {
      const length = l.lines[k]!.length;
      const full = length + l.eols[k]!.length;
      if (offset < lineStart + full || (k === l.lines.length - 1 && l.eols[k] === '')) {
        const start = pieceStart[draftPiece[k]!]!;
        if (!draftKept[k]) return start;
        return start + Math.min(Math.max(offset - lineStart, 0), length);
      }
      lineStart += full;
    }
    // After the draft's last line break: the end of the note.
    return text.length;
  };

  return { text, keptBoth, mapOffset };
}

/**
 * An outside change that came during a composition. The field keeps its text until that ends: the
 * draft is still made from the text before the change, and both are merged for each save.
 */
export interface HeldOutsideChange {
  /** The note as it was changed outside. */
  outside: string;
  /** What its file reads now: `outside`, or the draft merged into it once that was written. */
  written: string;
}

/**
 * The note reads `now`, changed outside once more. As far as the draft was merged into `held` and
 * written, `now` has it too, and it is no outside change: it is taken out, so that the draft as it
 * is by now goes in once.
 */
export function holdOutsideChange(held: HeldOutsideChange | null, now: string): HeldOutsideChange {
  const isWritten = held !== null && held.written !== held.outside;
  const outside = isWritten ? mergeSourceDraft(held.written, held.outside, now).text : now;
  return { outside, written: now };
}

/** The Source editor's state for one page: its draft and the note's text the draft is made from. */
interface SourceSession {
  /** Changes when the page gets another name: the session goes on with it. */
  pageId: string | null;
  /** The notebook `savedContent` was read from: a save goes into no other one. */
  vaultPath: string | undefined;
  draft: string;
  /**
   * The note's text as it was last read or written here, which `draft` is made from. A save
   * sends it as `baseContent`, so a change made outside meanwhile is a conflict (merged then),
   * never something the draft is written over. It is not replaced by a newer text of the note
   * while the draft is dirty.
   */
  savedContent: string;
  lastSubmittedContent: string | null;
  inFlightCount: number;
  /** The last save asked for: it rejects when that one is refused. */
  lastSave: Promise<void> | null;
  dirty: boolean;
  /** How many outside changes were merged into `draft`: a save queued before one writes `draft`. */
  mergeCount: number;
  /** An outside change that is not in `draft` yet, because it came during a composition. */
  held: HeldOutsideChange | null;
  /**
   * What the note read when it changed under the unsaved draft since the last save. It goes with
   * that draft: `null` once the draft is saved, is taken back or lets a newer text in.
   */
  passedOver: string | null;
  /** What to do when a save is refused; `null` for a session with no editor on the screen. */
  saves: SourceSaves | null;
  /** Set once the page is left: nobody holds a text that is refused then, so it is handed over. */
  handOver: ((err: unknown) => void) | null;
}

type SourceNote = Pick<PageDetail, 'id' | 'content' | 'vaultPath'>;

function newSourceSession(page: SourceNote | null | undefined): SourceSession {
  const content = page?.content ?? '';
  return {
    pageId: page?.id ?? null,
    vaultPath: page?.vaultPath,
    draft: content,
    savedContent: content,
    lastSubmittedContent: null,
    inFlightCount: 0,
    lastSave: null,
    dirty: false,
    mergeCount: 0,
    held: null,
    passedOver: null,
    saves: null,
    handOver: null,
  };
}

function applyInlineCalcResults(text: string, inlineCalcs: RichInlineCalc[]): string {
  let rendered = text;
  for (const calc of inlineCalcs) {
    if (calc.result && rendered.includes(calc.token)) {
      rendered = rendered.replace(calc.token, calc.result);
    }
  }
  return rendered;
}

const READING_FENCE_OPEN_RE = /^(`{3,}|~{3,})[^\n`]*$/;
const READING_TABLE_ROW_RE = /^\|.*\|$/;
const READING_TABLE_SEP_RE = /^\|?[\s:|-]+\|[\s:|-]*$/;

function isReadingCalloutStart(trimmed: string): boolean {
  if (!trimmed.startsWith('>')) return false;
  const firstLine = trimmed.split('\n')[0] ?? '';
  return parseCalloutHeader(firstLine.replace(/^>\s*/, '')) !== null;
}

/**
 * Normalises a page's blocks for Reading mode: a fenced block, a `$$` display-math block, a GFM
 * pipe table or a callout that the outline stores as several consecutive one-line blocks becomes
 * one multi-line block (the shape `detectInlineRichBlock` understands), so both storage shapes
 * render the same way. Blocks that are already multi-line pass through untouched.
 */
export function groupReadingBlocks(blocks: EditorBlock[]): EditorBlock[] {
  const out: EditorBlock[] = [];
  let i = 0;
  while (i < blocks.length) {
    const block = blocks[i]!;
    const text = block.text.replace(/\r\n?/g, '\n');
    const trimmed = text.trim();
    const singleLine = !trimmed.includes('\n');

    const fence = singleLine && !block.isTask ? READING_FENCE_OPEN_RE.exec(trimmed) : null;
    if (fence) {
      const mark = fence[1]!;
      const lines: string[] = [trimmed];
      i += 1;
      while (i < blocks.length) {
        const lineText = blocks[i]!.text.replace(/\r\n?/g, '\n');
        const lineTrimmed = lineText.trim();
        i += 1;
        if (
          lineTrimmed.length >= mark.length &&
          lineTrimmed.split('').every((ch) => ch === mark[0])
        ) {
          break;
        }
        lines.push(lineText);
      }
      // An unterminated fence runs to the end of the page; close it so it still renders as code.
      lines.push(mark);
      out.push({ ...block, text: lines.join('\n') });
      continue;
    }

    if (singleLine && trimmed === '$$') {
      const lines: string[] = [];
      i += 1;
      while (i < blocks.length) {
        const lineText = blocks[i]!.text;
        i += 1;
        if (lineText.trim() === '$$') break;
        lines.push(lineText);
      }
      out.push({ ...block, text: `$$\n${lines.join('\n')}\n$$` });
      continue;
    }

    if (singleLine && !block.isTask && READING_TABLE_ROW_RE.test(trimmed)) {
      const rows: string[] = [trimmed];
      let j = i + 1;
      while (j < blocks.length) {
        const rowTrimmed = blocks[j]!.text.trim();
        if (rowTrimmed.includes('\n') || !READING_TABLE_ROW_RE.test(rowTrimmed)) break;
        rows.push(rowTrimmed);
        j += 1;
      }
      if (rows.length >= 2 && READING_TABLE_SEP_RE.test(rows[1]!)) {
        out.push({ ...block, text: rows.join('\n') });
        i = j;
        continue;
      }
    }

    if (!block.isTask && isReadingCalloutStart(trimmed)) {
      const lines: string[] = [trimmed];
      i += 1;
      while (i < blocks.length) {
        const nextTrimmed = blocks[i]!.text.replace(/\r\n?/g, '\n').trim();
        if (!nextTrimmed.startsWith('>') || isReadingCalloutStart(nextTrimmed)) break;
        lines.push(nextTrimmed);
        i += 1;
      }
      out.push({ ...block, text: lines.join('\n') });
      continue;
    }

    const isCompanionScript = !block.isTask
      ? isXEmbedBlockquoteOpen(trimmed)
        ? isXWidgetsScriptLine
        : isBlueskyEmbedBlockquoteOpen(trimmed)
          ? isBlueskyEmbedScriptLine
          : isRedditEmbedBlockquoteOpen(trimmed)
            ? isRedditEmbedScriptLine
            : null
      : null;

    if (isCompanionScript) {
      const parts: string[] = [trimmed];
      let hasClose = trimmed.toLowerCase().includes('</blockquote>');
      let j = i + 1;
      while (!hasClose && j < blocks.length && j - i < 40) {
        const nextTrimmed = blocks[j]!.text.replace(/\r\n?/g, '\n').trim();
        parts.push(nextTrimmed);
        j += 1;
        if (nextTrimmed.toLowerCase().includes('</blockquote>')) {
          hasClose = true;
          break;
        }
      }
      if (hasClose) {
        if (j < blocks.length && isCompanionScript(blocks[j]!.text)) {
          parts.push(blocks[j]!.text.replace(/\r\n?/g, '\n').trim());
          j += 1;
        }
        out.push({ ...block, text: parts.join('\n\n') });
        i = j;
        continue;
      }
    }

    out.push(block);
    i += 1;
  }
  return out;
}

/**
 * Rich blocks Reading mode renders in place, by block id. Occurrence counting matches
 * `collectInlineRichKeys`, so a block resolves to the same evaluated result as in the outline.
 */
function detectReadingRichBlocks(
  blocks: EditorBlock[],
  richBlocks: PageRichBlocksResult | null,
): Map<string, DetectedInlineRichBlock> {
  const found = new Map<string, DetectedInlineRichBlock>();
  const counts: Record<string, number> = {};
  for (const block of blocks) {
    if (block.isTask) continue;
    const probe = detectInlineRichBlock(block.text, null);
    if (!probe) continue;
    const occurrence = counts[probe.kind] ?? 0;
    counts[probe.kind] = occurrence + 1;
    const detected = detectInlineRichBlock(block.text, richBlocks, occurrence);
    if (!detected) continue;
    // An unresolved embed keeps its inline rendering (images, audio, missing notes).
    if (detected.kind === 'transclusion' && !detected.transclusion) continue;
    found.set(block.id, detected);
  }
  return found;
}

type ReadingTaskState = TaskStateValue | 'deferred';

const READING_TASK_MARKERS: Record<string, ReadingTaskState> = {
  ' ': 'todo',
  x: 'done',
  X: 'done',
  '/': 'doing',
  '-': 'cancelled',
  '>': 'deferred',
};

/** Task state of a block shown in Reading mode: the backend's status, else the `[ ]` marker. */
export function readingTaskState(block: EditorBlock): ReadingTaskState {
  const raw = (block.taskStatus ?? '').toLowerCase();
  if (
    raw === 'todo' ||
    raw === 'doing' ||
    raw === 'now' ||
    raw === 'done' ||
    raw === 'waiting' ||
    raw === 'later' ||
    raw === 'cancelled' ||
    raw === 'deferred'
  ) {
    return raw;
  }
  const marker = /^(?:[-*+]\s+)?\[(.)\]/.exec(block.text.trim());
  const fromMarker = marker ? READING_TASK_MARKERS[marker[1]!] : undefined;
  if (fromMarker) return fromMarker;
  return block.done ? 'done' : 'todo';
}

const READING_TASK_LABEL_KEYS = {
  todo: 'taskStateTodo',
  doing: 'taskStateDoing',
  now: 'taskStateNow',
  done: 'taskStateDone',
  waiting: 'taskStateWaiting',
  later: 'taskStateLater',
  cancelled: 'taskStateCancelled',
  deferred: 'taskStateLater',
} as const;

let pendingTitleFocusPageId: string | null = null;

/**
 * Asks the page view to focus and select the title of `pageId` (a page just created with Ctrl+N)
 * as soon as that page is shown, so typing renames it right away.
 */
export function requestPageTitleFocus(pageId: string): void {
  pendingTitleFocusPageId = pageId;
  window.dispatchEvent(new CustomEvent('brulion:focus-page-title', { detail: { pageId } }));
}

export function PageView({
  compact = false,
  focusMode = false,
  pageOverride,
  isSplitPane = false,
  isStandaloneWindow = false,
  onCloseSplitPane,
  onPromoteSplitPane,
  onSwapSplitPane,
}: PageViewProps) {
  const { t, tp } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const client = useAppStore((s) => s.client);
  const activePageFromStore = useAppStore((s) => s.activePage);
  const page = pageOverride ?? activePageFromStore;
  const storeRichBlocks = useAppStore((s) => s.activePageRichBlocks);
  const storePageStats = useAppStore((s) => s.activePageStats);
  const storePageEncryption = useAppStore((s) => s.activePageEncryption);
  const storePageComments = useAppStore((s) => s.activePageComments);
  const [splitRichBlocks, setSplitRichBlocks] = useState<PageRichBlocksResult | null>(null);
  const [splitPageStats, setSplitPageStats] = useState<PageStatsDto | null>(null);
  const [splitPageEncryption, setSplitPageEncryption] = useState<EncryptionStatusResult | null>(
    null,
  );
  const [splitPageComments, setSplitPageComments] = useState<CommentListResult | null>(null);
  const encryptionLockRevision = useAppStore((s) => s.encryptionLockRevision);

  // Encrypted notes were locked: what this pane keeps for itself of their text goes at once.
  useEffect(() => {
    setSplitRichBlocks(null);
    setSplitPageStats(null);
    setSplitPageEncryption(null);
    setSplitPageComments(null);
  }, [encryptionLockRevision]);

  const reloadSplitPaneMeta = useCallback(async () => {
    if (!isSplitPane || !client || !page?.id) return;
    const targetId = page.id;
    const [richRes, statsRes, encRes, commentsRes] = await Promise.all([
      client.call('page.richBlocks', { pageId: targetId }).catch(() => null),
      client.call('stats.summary', { pageId: targetId }).catch(() => null),
      client.call('encryption.status', { pageId: targetId }).catch(() => null),
      client.call('comments.list', { pageId: targetId }).catch(() => null),
    ]);
    setSplitRichBlocks(richRes);
    setSplitPageStats(statsRes?.page ?? null);
    setSplitPageEncryption(encRes);
    setSplitPageComments(commentsRes);
  }, [isSplitPane, client, page?.id]);

  useEffect(() => {
    if (!isSplitPane || !client || !page?.id) return;
    let cancelled = false;
    const targetId = page.id;
    void Promise.all([
      client.call('page.richBlocks', { pageId: targetId }).catch(() => null),
      client.call('stats.summary', { pageId: targetId }).catch(() => null),
      client.call('encryption.status', { pageId: targetId }).catch(() => null),
      client.call('comments.list', { pageId: targetId }).catch(() => null),
    ]).then(([richRes, statsRes, encRes, commentsRes]) => {
      if (cancelled) return;
      setSplitRichBlocks(richRes);
      setSplitPageStats(statsRes?.page ?? null);
      setSplitPageEncryption(encRes);
      setSplitPageComments(commentsRes);
    });
    return () => {
      cancelled = true;
    };
  }, [isSplitPane, client, page?.id, page?.content, encryptionLockRevision]);

  const richBlocks = isSplitPane ? splitRichBlocks : storeRichBlocks;
  const activePageStats = isSplitPane ? splitPageStats : storePageStats;
  const activePageEncryption = isSplitPane ? splitPageEncryption : storePageEncryption;
  const activePageComments = isSplitPane ? splitPageComments : storePageComments;
  const isPageLocked = Boolean(page?.encrypted && !page.unlocked);
  const showsSecret = Boolean(
    page &&
      ((page.encrypted && page.unlocked) ||
        (activePageEncryption?.pageId === page.id &&
          activePageEncryption.inlineSpans.some((span) => span.decryptedText !== undefined))),
  );
  useEncryptedTextOnScreen(page && showsSecret ? [page.id] : []);
  const splitPageId = useAppStore((s) => s.splitPageId);
  const splitDirection = useAppStore((s) => s.splitDirection);
  const toggleSplitDirection = useAppStore((s) => s.toggleSplitDirection);
  const swapSplitPane = useAppStore((s) => s.swapSplitPane);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const vimModeEnabled = useAppStore((s) => s.vimModeEnabled);
  const vimMode = useAppStore((s) => s.vimMode);
  const vimStatusText = useAppStore((s) => s.vimStatusText);
  const tree = useAppStore((s) => s.tree);
  const tags = useAppStore((s) => s.tags);
  const flashcardsSettings = useAppStore((s) => s.flashcardsSettings);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const attachments = useAppStore((s) => s.attachments);
  const attachmentsHydrated = useAppStore((s) => s.attachmentsHydrated);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const navigationOrigin = useAppStore((s) => s.navigationOrigin);
  const arrivedFromPage = useAppStore((s) => s.arrivedFromPage);
  const activePageBacklinks = useAppStore((s) => s.activePageBacklinks);
  const pendingInlineEncrypt = useAppStore((s) => s.pendingInlineEncrypt);
  const clearPendingInlineEncrypt = useAppStore((s) => s.clearPendingInlineEncrypt);
  const setPendingCommentQuote = useAppStore((s) => s.setPendingCommentQuote);
  const setPendingCommentBlock = useAppStore((s) => s.setPendingCommentBlock);
  const setPendingAgentPrompt = useAppStore((s) => s.setPendingAgentPrompt);
  const renamePage = useAppStore((s) => s.renamePage);
  const togglePageFavorite = useAppStore((s) => s.togglePageFavorite);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const deletePageProperty = useAppStore((s) => s.deletePageProperty);
  const saveMadeFrom = useSaveMadeFrom();
  const saveMadeFromRef = useRef(saveMadeFrom);
  saveMadeFromRef.current = saveMadeFrom;
  const savePageContent = useAppStore((s) => s.savePageContent);
  const deletePage = useAppStore((s) => s.deletePage);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const followLink = useAppStore((s) => s.followLink);
  const navigate = useAppStore((s) => s.navigate);
  const loadStatsSummary = useAppStore((s) => s.loadStatsSummary);
  const saveTemplateFromPage = useAppStore((s) => s.saveTemplateFromPage);
  const openMaintenanceTab = useAppStore((s) => s.openMaintenanceTab);
  const loadPageEncryptionStatus = useAppStore((s) => s.loadPageEncryptionStatus);
  const unlockEncryptedNote = useAppStore((s) => s.unlockEncryptedNote);
  const lockEncryptedNote = useAppStore((s) => s.lockEncryptedNote);
  const decryptInlinePassage = useAppStore((s) => s.decryptInlinePassage);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);
  const closeSplitPane = useAppStore((s) => s.closeSplitPane);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const chatSidePaneOpen = useAppStore((s) => s.chatSidePaneOpen);
  const toggleChatSidePane = useAppStore((s) => s.toggleChatSidePane);
  const startDictation = useAppStore((s) => s.startDictation);
  const openScanView = useAppStore((s) => s.openScanView);
  const setInspectorTab = useAppStore((s) => s.setInspectorTab);
  const setMobileInspectorOpen = useAppStore((s) => s.setMobileInspectorOpen);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const feedVimKey = useAppStore((s) => s.feedVimKey);
  const resetVimMode = useAppStore((s) => s.resetVimMode);
  const spellEnabled = useAppStore((s) => s.spellEnabled);
  const spellLanguages = useAppStore((s) => s.spellLanguages);
  const setSpellConfig = useAppStore((s) => s.setSpellConfig);
  const loadSpellConfig = useAppStore((s) => s.loadSpellConfig);
  const pushToast = useAppStore((s) => s.pushToast);

  // The number of the note shown. It is the same note when the page gets another name or folder, and
  // so another id: what is typed into its title and its Source stays, and is typed on after that.
  const [noteShown, setNoteShown] = useState({ pageId: page?.id, nr: 0 });
  if (noteShown.pageId !== page?.id) {
    const isSame = noteShown.pageId && page && wasRenamed(noteShown.pageId, page.id);
    setNoteShown({ pageId: page?.id, nr: noteShown.nr + (isSame ? 0 : 1) });
  }
  const noteNr = noteShown.nr;

  const articleRef = useRef<HTMLElement>(null);
  const splitDragCleanupRef = useRef<(() => void) | null>(null);
  const sourceTextareaRef = useRef<HTMLTextAreaElement>(null);
  const [sourceEditLog] = useState(() => new DraftEditLog());
  const sourceJustPastedRef = useRef(false);
  const sourceInputRuleUndoRef = useRef<
    Array<{ textBefore: string; textAfter: string; caretBefore: number }>
  >([]);
  const tagStyles = useAppStore((s) =>
    s.restrictedMode ? undefined : s.extensionOverlay?.tagStyles,
  );
  const sourceHighlightRef = useRef<HTMLPreElement>(null);
  const sourceScrollRafRef = useRef<number | null>(null);
  const readingBodyRef = useRef<HTMLDivElement>(null);
  const spellNoDictRef = useRef<HTMLDivElement>(null);
  const iconCoverPickerRef = useRef<HTMLDivElement>(null);
  const splitPickerRef = useRef<HTMLDivElement>(null);
  const mountedRef = useRef(true);
  const savePageContentRef = useRef(savePageContent);
  savePageContentRef.current = savePageContent;
  const sourceDebounceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const saveQueueRef = useRef<Promise<void>>(Promise.resolve());
  // One session per page shown: a save still on its way when the page changes keeps its own.
  const sourceSessionRef = useRef<SourceSession>(newSourceSession(page));
  const tRef = useRef(t);
  tRef.current = t;
  const sayNotSaved = useSayNotSaved();
  const sayNotSavedRef = useRef(sayNotSaved);
  sayNotSavedRef.current = sayNotSaved;
  // Written after the clean-up of a page left, which still needs those of that page.
  const sourceNoteRef = useRef({ id: '', title: '', secret: false });
  const shownPageRef = useRef<SourceNote | null>(null);
  const isPageLockedRef = useRef(isPageLocked);

  // A title on its way to the shell, shown until the page carries it.
  const [titleSent, setTitleSent] = useState<{ pageId: string; title: string } | null>(null);
  const [sourceDraft, setSourceDraft] = useState(page?.content ?? '');
  const [sourceSelection, setSourceSelection] = useState<{ start: number; end: number } | null>(
    null,
  );
  const [readingSelection, setReadingSelection] = useState('');
  // The block (editor id) Reading mode's selection starts in, when it is one block's text.
  const readingSelectionBlockRef = useRef<string | null>(null);
  const [focusFirstBlockTick, setFocusFirstBlockTick] = useState(0);
  // Both note modes edit through the block editor (document mode draws it as a document);
  // Source and Reading are views the user switches to.
  // Settings → Editor → Source mode: a note opens as its Markdown instead of as blocks. Switching
  // to another view in the note (the mode switch, Ctrl+E) is still the user's choice for it.
  const editorSourceMode = useAppStore((s) => Boolean(s.settings?.editorSourceMode));
  const editorSourceModeRef = useRef(editorSourceMode);
  editorSourceModeRef.current = editorSourceMode;
  const [editorView, setEditorView] = useState<PageEditorView>(
    editorSourceMode ? 'source' : 'outline',
  );
  const applyEditorSourceModeRef = useRef<((on: boolean) => void) | null>(null);
  const [savedFlag, setSavedFlag] = useState(false);
  const [titleFocusTick, setTitleFocusTick] = useState(0);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const modeShortcutRef = useRef<((mode: 'source' | 'reading') => void) | null>(null);
  const documentImageInputRef = useRef<HTMLInputElement | null>(null);
  const outlinerImageHandleRef = useRef<BlockOutlinerImageHandle | null>(null);
  const pendingOutlinerReleaseRef = useRef<(() => void) | null>(null);
  const pendingSourceSelectionRef = useRef<{
    start: number;
    end: number;
    draft: string;
    vaultPath: string | null;
  } | null>(null);
  const [sourceFileDragOver, setSourceFileDragOver] = useState(false);

  const handleOutlinerImageHandleChange = useCallback((handle: BlockOutlinerImageHandle | null) => {
    outlinerImageHandleRef.current = handle;
  }, []);

  useEffect(() => {
    const input = documentImageInputRef.current;
    if (!input) return;
    const onCancel = () => {
      pendingSourceSelectionRef.current = null;
      const release = pendingOutlinerReleaseRef.current;
      pendingOutlinerReleaseRef.current = null;
      release?.();
    };
    input.addEventListener('cancel', onCancel);
    return () => {
      input.removeEventListener('cancel', onCancel);
      const release = pendingOutlinerReleaseRef.current;
      pendingOutlinerReleaseRef.current = null;
      release?.();
    };
  }, [page?.id]);

  const cancelSourceDebounce = useCallback(() => {
    if (sourceDebounceTimerRef.current !== null) {
      clearTimeout(sourceDebounceTimerRef.current);
      sourceDebounceTimerRef.current = null;
    }
  }, []);

  /**
   * The note was changed outside (sync, an agent, a hook) since the session's draft was made from
   * it, and reads as `written` now: the draft becomes both changes in one text, made from
   * `written`. Neither is put over the other (`mergeSourceDraft`).
   */
  const mergeOutsideIntoSourceDraft = useCallback(
    (session: SourceSession, { outside, written }: HeldOutsideChange): SourceDraftMerge => {
      const before = session.draft;
      const merged = mergeSourceDraft(session.savedContent, before, outside);
      session.held = null;
      session.savedContent = written;
      session.draft = merged.text;
      session.lastSubmittedContent = merged.text;
      session.mergeCount += 1;
      session.dirty = true;
      if (sourceSessionRef.current === session && mountedRef.current && merged.text !== before) {
        const el = sourceTextareaRef.current;
        // The caret stays in the text it was in, wherever the outside lines went. Only in a
        // textarea that is being typed in: setting a selection gives one the focus in WebKit.
        const caret =
          el && document.activeElement === el && el.value === before
            ? {
                start: merged.mapOffset(el.selectionStart ?? before.length),
                end: merged.mapOffset(el.selectionEnd ?? before.length),
              }
            : null;
        // At once, not at the next render: a key pressed before it would be read from the
        // textarea's old text and put the draft back to one without the outside change.
        flushSync(() => {
          setSourceDraft(merged.text);
          setSourceSelection((selection) =>
            selection
              ? {
                  start: merged.mapOffset(selection.start),
                  end: merged.mapOffset(selection.end),
                }
              : null,
          );
          setSavedFlag(false);
        });
        const shown = sourceTextareaRef.current;
        if (caret && shown && shown.value === merged.text) {
          shown.setSelectionRange(caret.start, caret.end);
        }
      }
      return merged;
    },
    [],
  );

  /** The composition ended: the outside change that came during it goes into the text. */
  const showHeldChange = useCallback(
    (session: SourceSession) => {
      const { held, draft } = session;
      if (!held) return;
      const isTold = held.written !== held.outside || draft === session.savedContent;
      const merged = mergeOutsideIntoSourceDraft(session, held);
      if (!isTold) tellSourceMerged(draft, merged);
      session.dirty = session.draft !== session.savedContent;
      if (session.dirty) return;
      // Nothing is left to save, and so to meet a change that came after the last save.
      const { passedOver } = session;
      session.passedOver = null;
      if (passedOver !== null && passedOver !== session.savedContent) {
        mergeOutsideIntoSourceDraft(session, { outside: passedOver, written: passedOver });
        session.dirty = false;
      }
      session.lastSubmittedContent = null;
      session.saves?.saved();
    },
    [mergeOutsideIntoSourceDraft],
  );
  const sourceComposition = useComposition(() => {
    // (A save on its way knows what the note reads now, and shows it once it is answered.)
    if (sourceSessionRef.current.inFlightCount === 0) showHeldChange(sourceSessionRef.current);
  });
  const { isComposing: isComposingSource } = sourceComposition;

  /**
   * The typing was taken back, so no save will meet the change that came under it: it is shown now,
   * or after the composition.
   */
  const showPassedOver = useCallback(
    (session: SourceSession) => {
      const { passedOver } = session;
      // (With a change held already, the end of the composition shows both.)
      if (passedOver === null || session.held) return;
      session.passedOver = null;
      if (passedOver === session.savedContent) return;
      session.held = { outside: passedOver, written: passedOver };
      if (!isComposingSource()) showHeldChange(session);
    },
    [isComposingSource, showHeldChange],
  );

  const persistSourceContent = useCallback(
    (
      pageId: string,
      content: string,
      options?: { title?: string; markSaved?: boolean },
    ): Promise<void> => {
      // The session the save belongs to; it stays the save's when another page is shown before
      // the save runs (leaving a page flushes its draft).
      const session = sourceSessionRef.current.pageId === pageId ? sourceSessionRef.current : null;
      const mergesWhenQueued = session?.mergeCount ?? 0;
      if (session) {
        session.inFlightCount += 1;
        session.lastSubmittedContent = content;
      }

      const run = async () => {
        try {
          if (!session) {
            // No Source session holds this page (the editor never saves another page than its
            // own): there is no text to say the content was made from.
            await savePageContentRef.current(pageId, content, options?.title);
            return;
          }
          // An outside change merged into the draft after this save was queued: `content` was
          // made from the note before it, and the draft is the text made from the note as it is.
          let toWrite = content;
          if (session.mergeCount !== mergesWhenQueued) {
            toWrite = session.draft;
            session.lastSubmittedContent = toWrite;
          }
          let base = session.savedContent;
          if (session.held) {
            session.lastSubmittedContent = session.draft;
            toWrite = mergeSourceDraft(base, session.draft, session.held.outside).text;
            base = session.held.written;
            if (toWrite === base) return;
          }
          for (let attempt = 0; ; attempt += 1) {
            try {
              // `baseContent`: the shell writes only while the note still reads as the text
              // the draft was made from, and answers with the note's text when it does not.
              // (Under the name the page has by now.)
              await savePageContentRef.current(session.pageId ?? pageId, toWrite, options?.title, {
                baseContent: base,
                vaultPath: session.vaultPath,
              });
              if (session.held) session.held.written = toWrite;
              else session.savedContent = toWrite;
              session.passedOver = null;
              break;
            } catch (err) {
              const conflict = rpcConflictOf(err);
              if (!conflict || attempt >= SOURCE_SAVE_MERGE_ATTEMPTS) throw err;
              const before = session.draft;
              const change = holdOutsideChange(session.held, conflict.currentContent);
              let merged: SourceDraftMerge;
              if (sourceSessionRef.current === session && isComposingSource()) {
                // Both changes go into the file now, and into the field after the composition.
                session.held = change;
                session.lastSubmittedContent = before;
                merged = mergeSourceDraft(session.savedContent, before, change.outside);
              } else {
                merged = mergeOutsideIntoSourceDraft(session, change);
              }
              toWrite = merged.text;
              base = change.written;
              tellSourceMerged(before, merged);
            }
          }
        } finally {
          if (session) {
            session.inFlightCount = Math.max(0, session.inFlightCount - 1);
            if (sourceSessionRef.current === session && !isComposingSource()) {
              showHeldChange(session);
            }
            if (session.draft === session.savedContent && session.inFlightCount === 0) {
              session.dirty = false;
              session.lastSubmittedContent = null;
              if (sourceSessionRef.current === session) showPassedOver(session);
              if (
                options?.markSaved !== false &&
                sourceSessionRef.current === session &&
                mountedRef.current
              ) {
                setSavedFlag(true);
              }
            } else {
              session.dirty =
                session.draft !== session.savedContent ||
                (session.inFlightCount > 0 && session.draft !== session.lastSubmittedContent);
            }
          }
        }
      };

      const next = saveQueueRef.current.then(run, run);
      if (session) session.lastSave = next;
      saveQueueRef.current = next.then(
        () => session?.saves?.saved(),
        (err: unknown) => {
          if (!session) return;
          // A text let go of meanwhile, or taken back by the typing: nothing is unsaved.
          if (session.draft === session.savedContent) session.saves?.saved();
          else if (!session.handOver) session.saves?.refused(err);
          else if (session.inFlightCount === 0) session.handOver(err);
        },
      );
      return next;
    },
    [isComposingSource, mergeOutsideIntoSourceDraft, showHeldChange, showPassedOver],
  );

  /** Saves what is typed, and rejects when that cannot be saved (also by the save on its way). */
  const flushSourceSave = useCallback(
    async (options?: { title?: string; markSaved?: boolean }) => {
      cancelSourceDebounce();
      const session = sourceSessionRef.current;
      const targetPageId = session.pageId;
      if (!targetPageId) return;

      const alreadyQueued =
        session.inFlightCount > 0 && session.lastSubmittedContent === session.draft;

      try {
        if (session.dirty && !alreadyQueued) {
          await persistSourceContent(targetPageId, session.draft, options);
        } else if (session.inFlightCount > 0) {
          await session.lastSave;
        }
      } catch (err) {
        if (session.draft !== session.savedContent) throw err;
      }
    },
    [cancelSourceDebounce, persistSourceContent],
  );

  // Somebody needs what is typed in its file now (`flushActiveEdits`: a replace in the whole
  // notebook or its undo, the app quitting or locking, the note locking, the app left), before the
  // autosave would write it. The one who asks may never look at the answer, so a failure is told
  // here; the text stays a draft.
  useEffect(() => {
    let told: unknown = null;
    const flush = (event: Event) => {
      const session = sourceSessionRef.current;
      if (!session.pageId || (!session.dirty && session.inFlightCount === 0)) return;
      (event as CustomEvent<FlushActiveEditDetail>).detail?.promises?.push(
        flushSourceSave({ markSaved: false }).catch((err: unknown) => {
          // (Two who ask can wait for one save.)
          if (err === told) return;
          told = err;
          void diagLogEvent(
            'app',
            'warning',
            `the page's Markdown source could not be saved: ${normalizeRpcError(err).message}`,
          );
        }),
      );
    };
    const nameUnsavedText = (event: Event) => {
      const session = sourceSessionRef.current;
      if (!session.pageId || (!session.dirty && session.inFlightCount === 0)) return;
      (event as CustomEvent<UnsavedTextDetail>).detail.texts.push(session.draft);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, flush);
    window.addEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, flush);
      window.removeEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    };
  }, [flushSourceSave]);

  // An encrypted note locked while its notebook is not open: what is typed goes with its key, as
  // that of a block does, and that is said.
  const notebookIsAway = useAppStore((s) => s.notebookIsAway);
  useEffect(() => {
    const session = sourceSessionRef.current;
    if (!isPageLocked || !notebookIsAway || !session.pageId || !session.dirty) return;
    const lost = { field: tRef.current('modeSource'), text: '', pageId: session.pageId };
    sayNotSavedRef.current(new RpcCallError('', 'other_vault'), { ...lost, secret: true });
    dropSources(session.pageId);
  }, [isPageLocked, notebookIsAway]);

  // Inline property editor state
  const [addingProp, setAddingProp] = useState(false);
  const [editingPropKey, setEditingPropKey] = useState<string | null>(null);
  const [propKeyDraft, setPropKeyDraft] = useState('');
  const [propValueDraft, setPropValueDraft] = useState('');
  const [propTypeDraft, setPropTypeDraft] = useState<string>('text');
  // By a property's new name, the row it was renamed in: the row stays, as its name may be typed on
  // (the app went to the background). The old and the new name are both there for a moment.
  const renamedInRow = useRef(new Map<string, string>());
  const propertyRows = new Map<string, string>();
  const takenRows = new Set(page?.properties.map((prop) => prop.key));
  for (const { key } of page?.properties ?? []) {
    const row = renamedInRow.current.get(key);
    propertyRows.set(key, row && !takenRows.has(row) ? row : key);
    if (row) takenRows.add(row);
  }

  // Wave 10 Obsidian parity modals & in-file Find & Replace
  const [propertiesModalOpen, setPropertiesModalOpen] = useState(false);
  const [composerModalOpen, setComposerModalOpen] = useState(false);
  const [slidesModalOpen, setSlidesModalOpen] = useState(false);
  const [audioRecorderOpen, setAudioRecorderOpen] = useState(false);
  const [tableEditorOpen, setTableEditorOpen] = useState(false);
  const [inDocBacklinksOpen, setInDocBacklinksOpen] = useState(false);
  const [findBarOpen, setFindBarOpen] = useState(false);
  const [findFocusSignal, setFindFocusSignal] = useState(0);
  const [findQuery, setFindQuery] = useState('');
  const [replaceQuery, setReplaceQuery] = useState('');
  const [findCaseSensitive, setFindCaseSensitive] = useState(false);
  const [findRegex, setFindRegex] = useState(false);
  const [findWholeWord, setFindWholeWord] = useState(false);
  const [findMatchIdx, setFindMatchIdx] = useState(0);
  const [spellMisspellingCount, setSpellMisspellingCount] = useState(0);
  const [spellNoDictOpen, setSpellNoDictOpen] = useState(false);
  const [vimCursor, setVimCursor] = useState({ line: 0, column: 0 });
  const [vimPromptKind, setVimPromptKind] = useState<'ex' | 'search' | null>(null);
  const [vimMessage, setVimMessage] = useState('');
  const [vimMessageError, setVimMessageError] = useState(false);
  const [vimSearchPattern, setVimSearchPattern] = useState('');
  const [vimSearchMatchIdx, setVimSearchMatchIdx] = useState(0);

  // Wave 7A modals & Save-as-Template inline bar
  const [historyOpen, setHistoryOpen] = useState(false);
  const [qrOpen, setQrOpen] = useState(false);
  const [exportOpen, setExportOpen] = useState(false);
  const [savingTemplate, setSavingTemplate] = useState(false);
  const [templateNameDraft, setTemplateNameDraft] = useState('');

  // Wave 9 popovers: Split View note picker & Icon/Cover picker
  const [splitPickerOpen, setSplitPickerOpen] = useState(false);
  // The split view is a wide window's (`AppShell` draws it there only).
  const splitViewShown = useViewport().mode === 'desktop' && !focusMode;
  const [iconCoverPickerOpen, setIconCoverPickerOpen] = useState(false);
  const [coverPickerTab, setCoverPickerTab] = useState<'gradients' | 'vault'>('gradients');
  const [coverVaultSearch, setCoverVaultSearch] = useState('');
  const [propsDisplayMode, setPropsDisplayMode] = useState<'properties' | 'frontmatter'>('properties');
  const [customIconDraft, setCustomIconDraft] = useState('');

  // Obsidian Image Lightbox state
  const [lightboxState, setLightboxState] = useState<{
    images: LightboxImageItem[];
    index: number;
  } | null>(null);

  // Phone/Android compact header state (v0.38.3 ContentPageHeader): collapsible properties & overflow actions menu
  const [mobilePropsExpanded, setMobilePropsExpanded] = useState(false);
  const [mobileActionsOpen, setMobileActionsOpen] = useState(false);
  const mobileActionsRef = useRef<HTMLDivElement>(null);
  // Desktop: the secondary page actions live behind one grouped "more" menu, and the properties
  // panel stays folded until asked for (remembering the user's open/closed choice in localStorage).
  const [desktopMoreOpen, setDesktopMoreOpen] = useState(false);
  const desktopMoreRef = useRef<HTMLDivElement>(null);
  const [desktopPropsOpen, setDesktopPropsOpen] = useState<boolean>(readDesktopPropsOpen);
  const [splitRatioPct, setSplitRatioPct] = useState<number>(50);
  const [isResizingSplit, setIsResizingSplit] = useState(false);

  useAndroidBackHandler(mobileActionsOpen, BACK_PRIORITY.POPOVER, () => {
    setMobileActionsOpen(false);
  });
  useAndroidBackHandler(iconCoverPickerOpen, BACK_PRIORITY.POPOVER, () => {
    setIconCoverPickerOpen(false);
  });
  useAndroidBackHandler(splitPickerOpen, BACK_PRIORITY.POPOVER, () => {
    setSplitPickerOpen(false);
  });
  useAndroidBackHandler(spellNoDictOpen, BACK_PRIORITY.POPOVER, () => {
    setSpellNoDictOpen(false);
  });

  // Wave 8 encryption UI state
  const [encModalMode, setEncModalMode] = useState<NoteEncryptionModalMode | null>(null);
  const [encModalInitialText, setEncModalInitialText] = useState('');
  const [unlockPassword, setUnlockPassword] = useState('');
  const [unlockError, setUnlockError] = useState<string | null>(null);
  const [unlockingNote, setUnlockingNote] = useState(false);
  const [inlinePasswords, setInlinePasswords] = useState<Record<number, string>>({});
  const [inlineErrors, setInlineErrors] = useState<Record<number, string>>({});
  const [inlineBusyIndex, setInlineBusyIndex] = useState<number | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    setDesktopMoreOpen(false);
  }, [page?.id]);

  useEffect(() => {
    if (!isSplitPane) return;
    const container = articleRef.current?.closest('.shell-sheet-wrap--split') as HTMLElement | null;
    if (!container) return;
    container.style.setProperty('--split-primary-pct', `${splitRatioPct}%`);
    return () => {
      container.style.removeProperty('--split-primary-pct');
    };
  }, [isSplitPane, splitRatioPct]);

  useEffect(() => {
    return () => {
      splitDragCleanupRef.current?.();
      splitDragCleanupRef.current = null;
    };
  }, []);

  const handleSplitResizePointerDown = useCallback(
    (e: ReactPointerEvent<HTMLDivElement>) => {
      if (compact || (typeof window !== 'undefined' && window.innerWidth < 768)) return;
      e.preventDefault();
      splitDragCleanupRef.current?.();
      const container = articleRef.current?.closest('.shell-sheet-wrap--split') as HTMLElement | null;
      const rect = container ? container.getBoundingClientRect() : null;
      const isVerticalStack = splitDirection === 'horizontal';

      const onMove = (ev: PointerEvent) => {
        const coord = isVerticalStack ? ev.clientY : ev.clientX;
        if (!Number.isFinite(coord)) return;
        const width = rect && rect.width > 0 ? rect.width : window.innerWidth || 1000;
        const height = rect && rect.height > 0 ? rect.height : window.innerHeight || 800;
        const left = rect ? rect.left : 0;
        const top = rect ? rect.top : 0;
        const rawPct = isVerticalStack
          ? ((coord - top) / Math.max(1, height)) * 100
          : ((coord - left) / Math.max(1, width)) * 100;
        const clamped = Math.round(Math.min(75, Math.max(25, rawPct)));
        setSplitRatioPct(clamped);
      };

      const cleanupDrag = () => {
        setIsResizingSplit(false);
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', cleanupDrag);
        window.removeEventListener('pointercancel', cleanupDrag);
        splitDragCleanupRef.current = null;
      };

      splitDragCleanupRef.current = cleanupDrag;
      setIsResizingSplit(true);
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', cleanupDrag);
      window.addEventListener('pointercancel', cleanupDrag);
    },
    [compact, splitDirection],
  );

  const pageStatsTooltip = useMemo(() => {
    if (!page || !activePageStats || activePageStats.pageId !== page.id) return undefined;
    const contentForCount = editorView === 'source' ? sourceDraft : (page.content ?? '');
    const total = Math.max(activePageStats.words, countFullDocumentWords(contentForCount));
    return t('statsBreakdownTooltip', {
      prose: tp('countWords', activePageStats.words),
      total: tp('countWords', total),
      noSpaces: tp('countChars', activePageStats.charactersNoSpaces),
    });
  }, [page, activePageStats, editorView, sourceDraft, t, tp]);

  useLayoutEffect(() => {
    sourceNoteRef.current = {
      id: page?.id ?? '',
      title: page?.title || t('untitledPage'),
      secret: Boolean(page?.encrypted),
    };
    shownPageRef.current = page ?? null;
    isPageLockedRef.current = isPageLocked;
  });

  // Both in the layout phase: the text field shows another page's (or an outside change's) text
  // before any key can be typed into it. The flush of the page left comes first, as a clean-up.
  useLayoutEffect(() => {
    // (Of this page's notebook: another one may be open when the save is answered.)
    const say = sayNotSavedRef.current;
    return () => {
      cancelSourceDebounce();
      const session = sourceSessionRef.current;
      const { pageId } = session;
      if (!pageId) return;
      const { title, secret } = sourceNoteRef.current;
      session.handOver = (err) =>
        say(err, {
          field: tRef.current('modeSource'),
          text: session.draft,
          pageId,
          secret: secret || normalizeRpcError(err).code === 'note_locked',
          note: title,
        });
      const alreadyQueued =
        session.inFlightCount > 0 && session.lastSubmittedContent === session.draft;
      if (session.dirty && !alreadyQueued) {
        // `savedContent` stays the text the draft was made from: the flush sends it as its base.
        const draftToFlush = session.draft;
        session.dirty = false;
        session.lastSubmittedContent = draftToFlush;
        void Promise.allSettled([
          persistSourceContent(pageId, draftToFlush, { markSaved: false }),
        ]);
      }
    };
  }, [noteNr, cancelSourceDebounce, persistSourceContent]);

  useLayoutEffect(() => {
    sourceSessionRef.current = newSourceSession(shownPageRef.current);
    setSourceDraft(sourceSessionRef.current.draft);
    setSavedFlag(false);
  }, [noteNr]);

  const sourcePageId = page?.id ?? null;
  const sourceVaultPath = page?.vaultPath;
  useLayoutEffect(() => {
    const nextContent = page?.content ?? '';
    const session = sourceSessionRef.current;
    session.pageId = sourcePageId;
    const isSameVault = session.vaultPath === sourceVaultPath;

    if (session.dirty || session.inFlightCount > 0) {
      // The note's text changed under a draft not saved yet: this session's own save coming
      // back, or a change made outside (sync, an agent, a hook). The draft is still made from
      // `savedContent`, so that stays: the save sends it as its base, and the shell answers a
      // change made outside with a conflict, which is merged into the draft then
      // (`persistSourceContent`). Taking `nextContent` for the base here is what once let the
      // draft be written over the outside change.
      // (Nor is it a change of this note when it comes from another notebook, opened in another
      // window: the text waits for its own.)
      if (!isSameVault) return;
      session.passedOver = nextContent;
      if (session.draft === nextContent && session.inFlightCount === 0) {
        session.savedContent = nextContent;
        session.passedOver = null;
        session.held = null;
        session.dirty = false;
        session.lastSubmittedContent = null;
        session.saves?.saved();
      }
      return;
    }

    session.passedOver = null;
    if (session.draft !== nextContent && isComposingSource()) {
      if (isSameVault) session.held = holdOutsideChange(session.held, nextContent);
      return;
    }
    session.held = null;
    session.savedContent = nextContent;
    session.vaultPath = sourceVaultPath;
    if (session.draft !== nextContent) {
      session.draft = nextContent;
      setSourceDraft(nextContent);
      setSavedFlag(false);
    }
  }, [sourcePageId, page?.content, sourceVaultPath, isComposingSource]);

  // What to say, try and ask while a save of this page's Source is refused.
  const sourcePlace = isSplitPane ? 'split' : 'page';
  useLayoutEffect(() => {
    const session = sourceSessionRef.current;
    if (!session.pageId) return;
    const editor = {
      place: sourcePlace,
      note: () => sourceNoteRef.current,
      text: () => session.draft,
      isLocked: () => isPageLockedRef.current || useAppStore.getState().lockStatus.locked,
      save: () => Promise.allSettled([flushSourceSave()]),
      drop: () => {
        // The note as it is in its file, if that was read since the typing began.
        const text = shownPageRef.current?.content ?? '';
        session.vaultPath = shownPageRef.current?.vaultPath;
        session.draft = text;
        session.savedContent = text;
        session.dirty = false;
        session.lastSubmittedContent = null;
        session.held = null;
        session.passedOver = null;
        setSourceDraft(text);
      },
    } as const;
    const saves = openSourceSaves({ ...editor, tell: tellSourceNotSaved(editor) });
    session.saves = saves;
    return () => saves.close();
  }, [noteNr, sourcePlace, flushSourceSave]);

  // The rename on its way: the page `from` has the id and title `to` answers after it.
  const renamingRef = useRef<{ from: string; to: Promise<TitleBase> } | null>(null);
  type TitleBase = { pageId: string; title: string };
  /** Renames the page a title was typed for, also after another page is shown. Answers its id. */
  const writeTitle = async (title: string, base: TitleBase): Promise<string> => {
    const sent = { pageId: base.pageId, title };
    setTitleSent(sent);
    const { vaultPath: ownVaultPath } = useAppStore.getState();
    const before = renamingRef.current?.from === base.pageId ? renamingRef.current : null;
    const renamed = (async (): Promise<TitleBase> => {
      const pageId = before ? (await before.to).pageId : base.pageId;
      const session = sourceSessionRef.current;
      if (session.pageId === pageId && editorView === 'source') {
        // A text that is refused stays with the page it is in: no rename, and why.
        await flushSourceSave({ markSaved: false });
      } else {
        // The text of a page just left is on its way under the name the page still has.
        await saveQueueRef.current;
      }
      // (Another notebook may be open by now, with a page of the same name.)
      if (useAppStore.getState().vaultPath !== ownVaultPath) {
        throw new RpcCallError(t('notebookNotOpen'), 'other_vault');
      }
      await renamePage(pageId, title);
      const last = useAppStore.getState().lastPageRename;
      const nextPageId = last?.from === pageId ? last.to : pageId;
      if (sourceSessionRef.current.pageId === pageId) {
        sourceSessionRef.current.pageId = nextPageId;
      }
      return { pageId: nextPageId, title };
    })();
    const mine = { from: base.pageId, to: renamed.catch(() => before?.to ?? base) };
    renamingRef.current = mine;
    try {
      return (await renamed).pageId;
    } finally {
      if (renamingRef.current === mine) renamingRef.current = null;
      setTitleSent((cur) => (cur === sent ? null : cur));
    }
  };
  /** The page's new title, or `null`: it has it already, or none (a page cannot be nameless). */
  const newTitle = ({ text, base }: Typed<TitleBase>) => {
    const title = text.trim();
    return title && title !== base.title ? title : null;
  };
  const renameTo = async (typed: Typed<TitleBase>) => {
    const title = newTitle(typed);
    if (!title) return;
    const { base, secret } = typed;
    try {
      await writeTitle(title, base);
    } catch (err) {
      // (A note's window may be about to go with its notebook, and the field with it.)
      if (isStandaloneWindow || normalizeRpcError(err).code === 'other_vault') {
        sayNotSaved(err, { field: t('pageTitleAria'), text: title, pageId: base.pageId, secret });
        return;
      }
      // The page keeps its name: the field shows it again, and why.
      pushToast({
        id: `page-rename-failed-${Date.now()}`,
        message: t('pageRenameFailed', {
          error: err instanceof Error ? err.message : String(err),
        }),
        tone: 'danger',
      });
    }
  };
  const titleName = `title:${noteNr}`;
  // Below the clean-up that saves the Source draft of a page left: that save goes first.
  const {
    typed: typedTitle,
    type: typeTitle,
    leave: leaveTitle,
    take: takeTitle,
  } = useTypedField<TitleBase>({
    pageId: page?.id,
    shown: page ? titleName : null,
    handOver: renameTo,
    keep: (typed) => {
      const title = newTitle(typed);
      if (!title) return null;
      const { base } = typed;
      return {
        base: { ...base, title },
        saving: writeTitle(title, base).then((pageId) => ({ pageId, title })),
      };
    },
    isInNote: (typed) => !newTitle(typed),
  });

  useEffect(() => {
    // (A locked note takes no save. Once it is unlocked, what was left unsaved is on its way.)
    if (!page?.id || editorView !== 'source' || isPageLocked) {
      cancelSourceDebounce();
      return;
    }
    const session = sourceSessionRef.current;
    if (session.pageId !== page.id || !session.dirty) {
      cancelSourceDebounce();
      return;
    }
    cancelSourceDebounce();
    const targetPageId = page.id;
    const targetContent = sourceDraft;
    sourceDebounceTimerRef.current = setTimeout(() => {
      sourceDebounceTimerRef.current = null;
      const current = sourceSessionRef.current;
      if (current.saves?.isByClock) return;
      if (current.pageId === targetPageId && current.dirty && current.draft === targetContent) {
        void Promise.allSettled([
          persistSourceContent(targetPageId, targetContent, { markSaved: true }),
        ]);
      }
    }, SOURCE_AUTOSAVE_DEBOUNCE_MS);
    return () => {
      cancelSourceDebounce();
    };
  }, [
    editorView,
    page?.id,
    isPageLocked,
    sourceDraft,
    cancelSourceDebounce,
    persistSourceContent,
  ]);

  useEffect(() => {
    setEditorView(editorSourceModeRef.current ? 'source' : 'outline');
    setAddingProp(false);
    setEditingPropKey(null);
    setPropKeyDraft('');
    setPropValueDraft('');
    setHistoryOpen(false);
    setQrOpen(false);
    setExportOpen(false);
    setSavingTemplate(false);
    setTemplateNameDraft('');
    setSplitPickerOpen(false);
    setIconCoverPickerOpen(false);
    setSpellNoDictOpen(false);
    setCustomIconDraft('');
    setMobilePropsExpanded(false);
    setMobileActionsOpen(false);
    setEncModalMode(null);
    setEncModalInitialText('');
    setSourceSelection(null);
    setSourceFileDragOver(false);
    setReadingSelection('');
    setUnlockPassword('');
    setUnlockError(null);
    setInlinePasswords({});
    setInlineErrors({});
    // (It may name a word looked for in the note that was here.)
    setVimMessage('');
    setVimMessageError(false);
  }, [noteNr]);

  useEffect(() => {
    if (page?.id && !isSplitPane) {
      void loadStatsSummary(page.id);
      void loadPageEncryptionStatus(page.id);
    }
  }, [page?.id, isSplitPane, loadStatsSummary, loadPageEncryptionStatus]);

  // The open note was locked: no dialog made from its text stays over it. (That of its properties
  // is drawn from the note itself, so it is empty now and has them again after the unlock.)
  useEffect(() => {
    if (!isPageLocked) return;
    setEncModalMode(null);
    setEncModalInitialText('');
    setHistoryOpen(false);
    setQrOpen(false);
    setExportOpen(false);
    setSlidesModalOpen(false);
    setComposerModalOpen(false);
    setLightboxState(null);
    setReadingSelection('');
    setVimPromptKind(null);
    setVimSearchPattern('');
  }, [isPageLocked]);

  // The table editor belongs to its page: it goes with it, or over its lock, and what is typed in
  // it is there again with the page.
  const pageId = page?.id;
  useEffect(() => {
    if (isSplitPane) return;
    setTableEditorOpen(!isPageLocked && getTableDraft(vaultPath, pageId) !== null);
  }, [isSplitPane, isPageLocked, vaultPath, pageId]);

  useEffect(() => {
    if (!pendingInlineEncrypt || !page?.id || isSplitPane) return;
    if (pendingInlineEncrypt.pageId !== page.id) return;
    setEncModalInitialText(pendingInlineEncrypt.text);
    setEncModalMode('encrypt-inline');
    clearPendingInlineEncrypt();
  }, [pendingInlineEncrypt, page?.id, isSplitPane, clearPendingInlineEncrypt]);

  useEffect(() => {
    setSourceSelection(null);
    setSourceFileDragOver(false);
    setReadingSelection('');
    setSavedFlag(false);
  }, [editorView]);

  const seenEditorSourceModeRef = useRef(editorSourceMode);
  useEffect(() => {
    if (seenEditorSourceModeRef.current === editorSourceMode) return;
    seenEditorSourceModeRef.current = editorSourceMode;
    applyEditorSourceModeRef.current?.(editorSourceMode);
  }, [editorSourceMode]);

  // Keep `.source-highlight` text wrap width aligned with the textarea when a classic/custom
  // vertical scrollbar appears or disappears (without forcing a permanent scrollbar on short notes).
  // Note: `offsetWidth`/`clientWidth` are integer-rounded, so fractional zoom (e.g. 125%) can still
  // differ by a subpixel on lines sitting right on the wrap edge.
  const syncSourceScrollbarRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (editorView !== 'source') {
      syncSourceScrollbarRef.current = null;
      return;
    }
    const ta = sourceTextareaRef.current;
    const hi = sourceHighlightRef.current;
    if (!ta || !hi) {
      syncSourceScrollbarRef.current = null;
      return;
    }
    const cs = window.getComputedStyle(ta);
    const borders =
      (Number.parseFloat(cs.borderLeftWidth) || 0) +
      (Number.parseFloat(cs.borderRightWidth) || 0);
    const syncScrollbarGutter = () => {
      const scrollbarWidth = Math.max(0, Math.round(ta.offsetWidth - ta.clientWidth - borders));
      hi.style.setProperty('--source-scrollbar-w', `${scrollbarWidth}px`);
    };
    syncSourceScrollbarRef.current = syncScrollbarGutter;
    syncScrollbarGutter();
    if (typeof ResizeObserver === 'undefined') {
      return () => {
        syncSourceScrollbarRef.current = null;
      };
    }
    const observer = new ResizeObserver(syncScrollbarGutter);
    observer.observe(ta);
    return () => {
      observer.disconnect();
      if (sourceScrollRafRef.current !== null) {
        window.cancelAnimationFrame(sourceScrollRafRef.current);
        sourceScrollRafRef.current = null;
      }
      syncSourceScrollbarRef.current = null;
    };
  }, [editorView, page?.id]);
  useLayoutEffect(() => {
    if (editorView !== 'source') return;
    syncSourceScrollbarRef.current?.();
  }, [editorView, sourceDraft, page?.id]);

  useEffect(() => {
    if (!mobileActionsOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (mobileActionsRef.current && !mobileActionsRef.current.contains(event.target as Node)) {
        setMobileActionsOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setMobileActionsOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [mobileActionsOpen]);

  useEffect(() => {
    if (!desktopMoreOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (desktopMoreRef.current && !desktopMoreRef.current.contains(event.target as Node)) {
        setDesktopMoreOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setDesktopMoreOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [desktopMoreOpen]);

  useEffect(() => {
    if (!spellNoDictOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (spellNoDictRef.current && !spellNoDictRef.current.contains(event.target as Node)) {
        setSpellNoDictOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setSpellNoDictOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [spellNoDictOpen]);

  useEffect(() => {
    if (!iconCoverPickerOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (target?.closest?.('[data-testid="page-icon-cover-btn"]')) return;
      if (iconCoverPickerRef.current && !iconCoverPickerRef.current.contains(event.target as Node)) {
        setIconCoverPickerOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setIconCoverPickerOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [iconCoverPickerOpen]);

  useEffect(() => {
    if (!splitPickerOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (target?.closest?.('[data-testid="page-split-btn"]')) return;
      if (splitPickerRef.current && !splitPickerRef.current.contains(event.target as Node)) {
        setSplitPickerOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setSplitPickerOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [splitPickerOpen]);

  useEffect(() => {
    if (!readingSelection) return;
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setReadingSelection('');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [readingSelection]);

  // Ctrl+F / Ctrl+H / F3 / Ctrl+G in-file Find & Replace shortcuts + Spellcheck config load
  const inFileMatchCountRef = useRef(0);

  useEffect(() => {
    if (!page?.id) return;
    void loadSpellConfig();
  }, [loadSpellConfig, page?.id]);

  useEffect(() => {
    if (!iconCoverPickerOpen) return;
    void loadAttachments('image');
  }, [iconCoverPickerOpen, loadAttachments]);

  useEffect(() => {
    if (isSplitPane) return;
    const onKey = (ev: globalThis.KeyboardEvent) => {
      const mod = ev.ctrlKey || ev.metaKey;
      const lower = ev.key.toLowerCase();
      if (mod && !ev.shiftKey && !ev.altKey && (lower === 'f' || lower === 'h')) {
        ev.preventDefault();
        setFindBarOpen(true);
        setFindFocusSignal((n) => n + 1);
        return;
      }
      if ((ev.key === 'F3' || (mod && lower === 'g')) && inFileMatchCountRef.current > 0) {
        ev.preventDefault();
        const delta = ev.shiftKey ? -1 : 1;
        const count = inFileMatchCountRef.current;
        if (findBarOpen) {
          setFindMatchIdx((i) => (i + delta + count) % count);
        } else {
          setVimSearchMatchIdx((i) => (i + delta + count) % count);
        }
        return;
      }
      if (ev.key === 'Escape' && findBarOpen) {
        setFindBarOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [isSplitPane, findBarOpen]);

  const pageIdRef = useRef<string | null>(null);
  pageIdRef.current = page?.id ?? null;

  useEffect(() => {
    if (isSplitPane || !page) return;
    const onDictationInsert = (ev: Event) => {
      const detail = (
        ev as CustomEvent<{ text?: string; target?: string; handled?: boolean }>
      ).detail;
      if (!detail?.text || detail.target !== 'editor' || detail.handled || ev.defaultPrevented) {
        return;
      }
      if (isPageLocked) {
        // Its text is not here to add a line to; the bar keeps what was dictated for the unlock.
        pushToast({
          id: 'dictation-page-locked',
          message: tRef.current('dictationPageLocked'),
          tone: 'warning',
        });
        return;
      }
      detail.handled = true;
      ev.preventDefault();
      const { text } = detail;
      const say = sayNotSavedRef.current;
      const nextContent = page.content.endsWith('\n')
        ? `${page.content}${text}\n`
        : `${page.content}\n${text}\n`;
      void saveMadeFromRef.current(page, nextContent, page.content).catch((err) => {
        say(err, {
          field: tRef.current('dictationBarAria'),
          text,
          pageId: page.id,
        });
      });
    };
    window.addEventListener('brulion:dictation-insert', onDictationInsert);
    return () => window.removeEventListener('brulion:dictation-insert', onDictationInsert);
  }, [isSplitPane, page, isPageLocked, pushToast]);

  // Keyboard shortcuts routed from the shell: Ctrl+E / Ctrl+Shift+E switch the page's mode and
  // Ctrl+N / F2 / Rename page hand the focus to the active page's title.
  useEffect(() => {
    if (isSplitPane) return;
    const onToggleSource = () => modeShortcutRef.current?.('source');
    const onToggleReading = () => modeShortcutRef.current?.('reading');
    const onFocusTitle = (event: Event) => {
      const detailPageId = (event as CustomEvent<{ pageId?: string }>).detail?.pageId;
      if (detailPageId) {
        pendingTitleFocusPageId = detailPageId;
      } else if (pageIdRef.current) {
        pendingTitleFocusPageId = pageIdRef.current;
      }
      setTitleFocusTick((n) => n + 1);
    };
    // The command palette's page commands (`brulion:page-action`, detail.action).
    const onPageAction = (event: Event) => {
      const action = (event as CustomEvent<{ action?: string }>).detail?.action;
      if (action === 'history') setHistoryOpen(true);
      else if (action === 'export') setExportOpen(true);
      else if (action === 'qr') setQrOpen(true);
      else if (action === 'add-property') {
        setAddingProp(true);
        setMobilePropsExpanded(true);
        setDesktopPropsOpen(true);
      } else if (action === 'find') setFindBarOpen(true);
    };
    window.addEventListener('brulion:toggle-source-mode', onToggleSource);
    window.addEventListener('brulion:toggle-reading-mode', onToggleReading);
    window.addEventListener('brulion:focus-page-title', onFocusTitle);
    window.addEventListener('brulion:page-action', onPageAction);
    return () => {
      window.removeEventListener('brulion:toggle-source-mode', onToggleSource);
      window.removeEventListener('brulion:toggle-reading-mode', onToggleReading);
      window.removeEventListener('brulion:focus-page-title', onFocusTitle);
      window.removeEventListener('brulion:page-action', onPageAction);
    };
  }, [isSplitPane]);

  const pageIdForTitleFocus = page?.id;
  useEffect(() => {
    if (isSplitPane || !pageIdForTitleFocus || pendingTitleFocusPageId !== pageIdForTitleFocus) {
      return;
    }
    if (editorView === 'reading') {
      // Reading mode has no title field; the effect runs again once the outline is shown.
      setEditorView('outline');
      return;
    }
    const input = titleInputRef.current;
    if (!input) return;
    pendingTitleFocusPageId = null;
    input.focus();
    input.select();
  }, [isSplitPane, pageIdForTitleFocus, editorView, titleFocusTick]);

  const blocksWithoutTitle = useMemo(
    () => (page ? withoutTitleHeading(page.blocks, page.title) : []),
    [page?.blocks, page?.title],
  );

  if (!page) {
    return null;
  }

  /**
   * `madeFrom`: the text the new one was made from, the one shown when this function was made. An
   * answer that comes later (Vim, an upload) may find that the note was changed outside meanwhile
   * and the session moved on: the save then still sends the text it was made from as its base.
   */
  const baseSourceDraftOn = (madeFrom: string) => {
    const session = sourceSessionRef.current;
    if (session.pageId === page.id && !session.dirty && session.inFlightCount === 0) {
      session.savedContent = madeFrom;
    }
  };

  const updateSourceDraft = (nextValue: string) => {
    const session = sourceSessionRef.current;
    baseSourceDraftOn(sourceDraft);
    session.draft = nextValue;
    session.dirty =
      nextValue !== session.savedContent ||
      (session.inFlightCount > 0 && nextValue !== session.lastSubmittedContent);
    setSourceDraft(nextValue);
    if (session.dirty) {
      setSavedFlag(false);
    } else if (session.inFlightCount === 0 && !session.held) {
      // Back to what the note read: nothing is unsaved.
      session.saves?.saved();
      showPassedOver(session);
    }
  };

  const applyAndSaveSource = async (nextValue: string, madeFrom: string = sourceDraft) => {
    cancelSourceDebounce();
    const session = sourceSessionRef.current;
    baseSourceDraftOn(madeFrom);
    session.draft = nextValue;
    session.dirty = true;
    setSourceDraft(nextValue);
    // (The text is in the editor: a refusal is told, and tried again, by the session's `saves`.)
    await Promise.allSettled([persistSourceContent(page.id, nextValue, { markSaved: false })]);
  };

  const insertImagesIntoSource = async (
    files: readonly File[],
    range?: { start: number; end: number; draft: string; vaultPath: string | null },
  ): Promise<void> => {
    if (files.length === 0) return;
    const expectedVaultPath = range?.vaultPath ?? useAppStore.getState().vaultPath;
    const { client: activeClient, vaultPath: currentVaultPath } = useAppStore.getState();
    if (!activeClient || currentVaultPath !== expectedVaultPath) return;

    const { saved, errors } = await saveVaultImages({
      client: activeClient,
      files,
      onSaved: async () => {
        const store = useAppStore.getState();
        if (store.activeDestination !== 'attachments') {
          await store.loadAttachments('all', '').catch(() => {});
        } else {
          await store.loadAttachments().catch(() => {});
        }
        if (isSplitPane) {
          await reloadSplitPaneMeta();
        }
      },
    });

    for (let i = 0; i < errors.length; i += 1) {
      const err = errors[i]!;
      pushToast({
        id: `page-img-err-${Date.now()}-${i}`,
        message: formatVaultImageErrorMessage(err, t),
        tone: 'danger',
      });
    }

    if (saved.length === 0 || !mountedRef.current) return;
    const session = sourceSessionRef.current;
    if (session.pageId !== page.id) return;

    const currentDraft = session.draft;
    const el = sourceTextareaRef.current;
    const start =
      range && currentDraft === range.draft
        ? range.start
        : (el?.selectionStart ?? currentDraft.length);
    const end =
      range && currentDraft === range.draft
        ? range.end
        : (el?.selectionEnd ?? start);
    const embedGroup = saved.map((item) => item.embedMarkdown).join('\n');
    const { text: nextText, caret: nextCaret } = insertEmbedIntoText(
      currentDraft,
      start,
      end,
      embedGroup,
    );

    await applyAndSaveSource(nextText, currentDraft);

    requestAnimationFrame(() => {
      const textarea = sourceTextareaRef.current;
      if (textarea && textarea.value === nextText) {
        textarea.focus();
        textarea.setSelectionRange(nextCaret, nextCaret);
      }
    });
  };

  const handleTriggerPageImagePicker = () => {
    if (editorView === 'reading' || (Boolean(page.encrypted) && !page.unlocked)) return;
    const input = documentImageInputRef.current;
    if (!input) return;
    pendingOutlinerReleaseRef.current?.();
    pendingOutlinerReleaseRef.current = null;
    pendingSourceSelectionRef.current = null;

    if (editorView === 'source') {
      const el = sourceTextareaRef.current;
      const draft = sourceSessionRef.current.draft;
      const start = el?.selectionStart ?? draft.length;
      const end = el?.selectionEnd ?? start;
      pendingSourceSelectionRef.current = {
        start,
        end,
        draft,
        vaultPath: useAppStore.getState().vaultPath,
      };
    } else {
      pendingOutlinerReleaseRef.current =
        outlinerImageHandleRef.current?.captureTargetForExternalPicker() ?? null;
    }

    input.value = '';
    input.click();
  };

  const handleDocumentImageInputChange = (event: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(event.target.files ?? []);
    event.target.value = '';
    const release = pendingOutlinerReleaseRef.current;
    pendingOutlinerReleaseRef.current = null;
    const sourceRange = pendingSourceSelectionRef.current;
    pendingSourceSelectionRef.current = null;
    if (files.length === 0) {
      release?.();
      return;
    }
    if (editorView === 'source') {
      release?.();
      void insertImagesIntoSource(files, sourceRange ?? undefined);
      return;
    }
    const handle = outlinerImageHandleRef.current;
    if (!handle) {
      release?.();
      return;
    }
    void handle
      .insertImageFiles(files)
      .catch((err: unknown) => {
        pushToast({
          id: `page-img-insert-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      })
      .finally(() => {
        release?.();
      });
  };

  const handleSourcePaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    sourceJustPastedRef.current = true;
    window.setTimeout(() => {
      sourceJustPastedRef.current = false;
    }, 0);
    const imageFiles = extractImageFilesFromDataTransfer(event.clipboardData);
    if (imageFiles.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    const draft = sourceSessionRef.current.draft;
    const start = event.currentTarget.selectionStart ?? draft.length;
    const end = event.currentTarget.selectionEnd ?? start;
    void insertImagesIntoSource(imageFiles, {
      start,
      end,
      draft,
      vaultPath: useAppStore.getState().vaultPath,
    });
  };

  const handleSourceDragOver = (event: DragEvent<HTMLElement>) => {
    if (!hasFileTransfer(event.dataTransfer)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
    if (!sourceFileDragOver) setSourceFileDragOver(true);
  };

  const handleSourceDragLeave = (event: DragEvent<HTMLElement>) => {
    if (!sourceFileDragOver) return;
    const nextTarget = event.relatedTarget as Node | null;
    if (nextTarget && event.currentTarget.contains(nextTarget)) return;
    setSourceFileDragOver(false);
  };

  const handleSourceDrop = (event: DragEvent<HTMLElement>) => {
    setSourceFileDragOver(false);
    if (!hasFileTransfer(event.dataTransfer)) return;
    const droppedFiles = extractDataTransferFiles(event.dataTransfer);
    if (droppedFiles.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    const el = sourceTextareaRef.current;
    const draft = sourceSessionRef.current.draft;
    const start = el?.selectionStart ?? draft.length;
    const end = el?.selectionEnd ?? start;
    void insertImagesIntoSource(droppedFiles, {
      start,
      end,
      draft,
      vaultPath: useAppStore.getState().vaultPath,
    });
  };

  const shownTitle = titleSent?.pageId === page.id ? titleSent.title : page.title;
  const commitTitle = () => void leaveTitle();

  const closeDesktopMore = () => setDesktopMoreOpen(false);
  const desktopPropsVisible = desktopPropsOpen || addingProp;
  const moreInsertLabel = t('dictationInsert');
  const moreAiLabel = `${t('settingsSectionAi')} · ${t('extSlotMenuGroup')}`;
  const morePageLabel = t('tasksGroupPage');
  const moreItem = (
    testId: string,
    icon: ReactNode,
    label: string,
    run: () => void,
    opts?: { danger?: boolean; checked?: boolean },
  ) => (
    <button
      type="button"
      role={opts?.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
      aria-checked={opts?.checked}
      className={`eo-menu__item${opts?.danger ? ' eo-menu__item--danger' : ''}`}
      data-testid={testId}
      onClick={() => {
        closeDesktopMore();
        run();
      }}
    >
      <span className="eo-menu__icon">{icon}</span>
      <span className="eo-menu__text">{label}</span>
      {opts?.checked ? (
        <span className="eo-menu__check">
          <Check size={14} />
        </span>
      ) : null}
    </button>
  );

  const noteModeView: PageModeChoice =
    editorView === 'outline' ? (page.mode === 'document' ? 'document' : 'outline') : editorView;

  const handleModeChoice = async (next: PageModeChoice) => {
    if (next === 'document' || next === 'outline') {
      if (!(await handleModeChange('outline')) || page.mode === next) return;
      try {
        await runEditorCommand(page.id, { type: 'setMode', mode: next });
      } catch (err) {
        // (The mode is written in the note, whose file may be the one that cannot be.)
        pushToast({
          id: `page-mode-failed-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      }
      return;
    }
    await handleModeChange(next);
  };

  /** Answers `false` when the view stays, with a text the user does not want to leave. */
  const handleModeChange = async (next: PageEditorView): Promise<boolean> => {
    if (next === editorView) return true;
    const targetPageId = page.id;
    const session = sourceSessionRef.current;
    if (editorView === 'source' && (session.dirty || session.inFlightCount > 0)) {
      await Promise.allSettled([flushSourceSave({ markSaved: false })]);
      // Edits that cannot be saved are on the screen only, and the other views show the note
      // without them: Source stays, unless the user lets go of them.
      const leave = leaveSources(({ place }) => place === sourcePlace, { isTried: true });
      if (leave !== true && !(await leave)) return false;
      const after = sourceSessionRef.current;
      if (!mountedRef.current || after.pageId !== targetPageId || after.dirty) return false;
    }
    setEditorView(next);
    return true;
  };

  // The setting turned on or off while the note is open: the note follows it (leaving Source
  // flushes its edits above); the Reading view is the user's own choice and stays.
  applyEditorSourceModeRef.current = (on) => {
    if (on && editorView === 'outline') void handleModeChange('source');
    else if (!on && editorView === 'source') void handleModeChange('outline');
  };

  // Ctrl+E / Ctrl+Shift+E: the named mode ↔ outline (leaving Source flushes its edits above).
  modeShortcutRef.current = (mode) => {
    void handleModeChange(editorView === mode ? 'outline' : mode);
  };

  const handleHistoryCommand = async (type: 'undo' | 'redo') => {
    try {
      await runEditorCommand(page.id, { type });
    } catch (err) {
      const reason = normalizeRpcError(err).message;
      void diagLogEvent('app', 'warning', `page ${type} failed: ${reason}`);
      pushToast({
        id: `page-${type}-failed-${Date.now()}`,
        message: reason,
        tone: 'danger',
      });
    }
  };

  /** Answers whether the text is saved. */
  const handleSaveSource = async (): Promise<boolean> => {
    cancelSourceDebounce();
    const session = sourceSessionRef.current.pageId === page.id ? sourceSessionRef.current : null;
    let targetPageId = page.id;
    let currentTitle = page.title;
    while (
      renamingRef.current &&
      (renamingRef.current.from === targetPageId || renamingRef.current.from === page.id)
    ) {
      const pending = renamingRef.current;
      const settled = await pending.to;
      targetPageId = settled.pageId;
      currentTitle = settled.title;
      if (renamingRef.current === pending) break;
    }
    if (session && sourceSessionRef.current !== session) return false;
    if (session) session.pageId = targetPageId;
    const content = session ? session.draft : sourceDraft;
    // A title typed and not left yet goes with the text.
    const takenTitle = takeTitle();
    const trimmedTitle = takenTitle?.text.trim();
    const titleArg = trimmedTitle && trimmedTitle !== currentTitle ? trimmedTitle : undefined;
    const sent = titleArg ? { pageId: targetPageId, title: titleArg } : null;
    if (sent) setTitleSent(sent);
    try {
      await persistSourceContent(targetPageId, content, {
        title: titleArg,
        markSaved: true,
      });
      return true;
    } catch (err) {
      if (takenTitle) typeTitle(takenTitle.text, { pageId: targetPageId, title: currentTitle });
      sourceSessionRef.current.saves?.tellAgain();
      if (titleArg) {
        // (The next try sends the text alone, and may do.)
        pushToast({
          id: `page-rename-failed-${Date.now()}`,
          message: t('pageRenameFailed', { error: normalizeRpcError(err).message }),
          tone: 'danger',
        });
      }
      return false;
    } finally {
      if (sent) setTitleSent((cur) => (cur === sent ? null : cur));
    }
  };

  // (Once it is deleted, what is typed into it and not saved goes with it.)
  const handleDeletePage = () => void deletePage(page.id);

  const handleSaveProperty = async (event: FormEvent) => {
    event.preventDefault();
    const key = (editingPropKey ?? propKeyDraft).trim();
    const value = propValueDraft.trim();
    if (!key) return;
    try {
      await setPageProperty(
        page.id,
        key,
        value,
        propTypeDraft && propTypeDraft !== 'text' ? propTypeDraft : undefined,
      );
      setAddingProp(false);
      setEditingPropKey(null);
      setPropKeyDraft('');
      setPropValueDraft('');
      setPropTypeDraft('text');
    } catch (err) {
      pushToast({
        id: `page-prop-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const activeSearchQuery = findBarOpen ? findQuery : vimSearchPattern;
  const activeSearchOptions = {
    caseSensitive: findBarOpen ? findCaseSensitive : false,
    regex: findBarOpen ? findRegex : false,
    wholeWord: findBarOpen ? findWholeWord : false,
  };

  const outlineMatchMeta: Array<{
    blockIndex: number;
    fromInBlock: number;
    toInBlock: number;
  }> = [];

  const inFileMatches = (() => {
    if (!activeSearchQuery) return [];
    if (editorView === 'outline') {
      const list: Array<{ start: number; end: number }> = [];
      let base = 0;
      blocksWithoutTitle.forEach((blk, blockIndex) => {
        const ms = findMatchesInText(blk.text, activeSearchQuery, activeSearchOptions);
        for (const m of ms) {
          list.push({ start: base + m.from, end: base + m.to });
          outlineMatchMeta.push({ blockIndex, fromInBlock: m.from, toInBlock: m.to });
        }
        base += blk.text.length + 1;
      });
      return list;
    }
    return findMatchesInText(sourceDraft, activeSearchQuery, activeSearchOptions).map((m) => ({
      start: m.from,
      end: m.to,
    }));
  })();

  const activeMatchIndex =
    inFileMatches.length > 0
      ? ((findBarOpen ? findMatchIdx : vimSearchMatchIdx) % inFileMatches.length +
          inFileMatches.length) %
        inFileMatches.length
      : -1;
  inFileMatchCountRef.current = inFileMatches.length;

  const handleReplaceOneInFile = async () => {
    const sourceMatches = findMatchesInText(sourceDraft, findQuery, activeSearchOptions);
    if (sourceMatches.length === 0) return;
    let targetFrom: number | null = null;
    let targetTo: number | null = null;

    if (editorView === 'outline' && activeMatchIndex >= 0 && outlineMatchMeta[activeMatchIndex]) {
      const meta = outlineMatchMeta[activeMatchIndex]!;
      let cursor = 0;
      const fmMatch = /^---\r?\n[\s\S]*?\r?\n---\r?\n?/.exec(sourceDraft);
      if (fmMatch) cursor = fmMatch[0].length;
      if (blocksWithoutTitle.length < page.blocks.length && page.blocks[0]) {
        const titleIdx = sourceDraft.indexOf(page.blocks[0].text, cursor);
        if (titleIdx >= 0) cursor = titleIdx + page.blocks[0].text.length;
      }
      let foundBlockOffset = -1;
      for (let i = 0; i <= meta.blockIndex; i += 1) {
        const blkText = blocksWithoutTitle[i]?.text ?? '';
        if (!blkText) continue;
        const pos = sourceDraft.indexOf(blkText, cursor);
        if (pos < 0) {
          foundBlockOffset = -1;
          break;
        }
        foundBlockOffset = pos;
        cursor = pos + blkText.length;
      }
      if (foundBlockOffset >= 0) {
        targetFrom = foundBlockOffset + meta.fromInBlock;
        targetTo = foundBlockOffset + meta.toInBlock;
      }
    }

    if (targetFrom === null || targetTo === null) {
      const normalizedIdx =
        activeMatchIndex >= 0
          ? activeMatchIndex % sourceMatches.length
          : ((findMatchIdx % sourceMatches.length) + sourceMatches.length) % sourceMatches.length;
      const match = sourceMatches[normalizedIdx];
      if (!match) return;
      targetFrom = match.from;
      targetTo = match.to;
    }

    const next = sourceDraft.slice(0, targetFrom) + replaceQuery + sourceDraft.slice(targetTo);
    await applyAndSaveSource(next);
  };

  const handleReplaceAllInFile = async () => {
    const re = buildFindRegex(findQuery, activeSearchOptions);
    if (!re) return;
    const next = activeSearchOptions.regex
      ? sourceDraft.replace(re, replaceQuery)
      : sourceDraft.replace(re, () => replaceQuery);
    await applyAndSaveSource(next);
  };

  const handleVimSubmitEx = async (rawCmd: string) => {
    setVimPromptKind(null);
    const cmd = rawCmd.trim();
    if (!cmd) return;
    if (cmd === 'w' || cmd === 'write' || cmd === 'wq') {
      if (await handleSaveSource()) {
        setVimMessage(t('vimMsgWritten'));
        setVimMessageError(false);
      }
      await resetVimMode('normal');
      return;
    }
    if (cmd === 'noh' || cmd === 'nohlsearch') {
      setVimSearchPattern('');
      setVimMessage('');
      setVimMessageError(false);
      return;
    }
    const subMatch = /^(?:%)?s\/([^/]+)\/([^/]*)(?:\/([gi]*))?$/.exec(cmd);
    if (subMatch) {
      const pattern = subMatch[1] ?? '';
      const replacement = subMatch[2] ?? '';
      const flags = subMatch[3] ?? '';
      const isGlobal = flags.includes('g') || cmd.startsWith('%');
      const isInsensitive = flags.includes('i');
      try {
        const rx = new RegExp(pattern, `${isGlobal ? 'g' : ''}${isInsensitive ? 'i' : ''}`);
        let count = 0;
        const next = sourceDraft.replace(rx, () => {
          count += 1;
          return replacement;
        });
        if (count > 0) {
          await applyAndSaveSource(next);
          setVimMessage(t('vimMsgSubstituted', { count }));
          setVimMessageError(false);
        } else {
          setVimMessage(t('vimMsgPatternNotFound', { pattern }));
          setVimMessageError(true);
        }
      } catch {
        setVimMessage(t('vimMsgPatternNotFound', { pattern }));
        setVimMessageError(true);
      }
      return;
    }
    setVimMessage(t('vimMsgUnknownCommand', { command: cmd }));
    setVimMessageError(true);
  };

  const handleVimSubmitSearch = (pattern: string) => {
    setVimPromptKind(null);
    setVimSearchPattern(pattern);
    setVimSearchMatchIdx(0);
    if (!pattern) {
      setVimMessage('');
      setVimMessageError(false);
      return;
    }
    const hits = findMatchesInText(sourceDraft, pattern, {});
    if (hits.length === 0) {
      setVimMessage(t('vimMsgPatternNotFound', { pattern }));
      setVimMessageError(true);
    } else {
      setVimMessage('');
      setVimMessageError(false);
    }
  };

  const handleInsertMarkdownSnippet = async (snippet: string) => {
    const next = sourceDraft.trimEnd() ? `${sourceDraft.trimEnd()}\n\n${snippet}\n` : `${snippet}\n`;
    await applyAndSaveSource(next);
  };

  const openPageWithOrigin = (targetPageId: string) => {
    void openPage(targetPageId, {
      title: page.title,
      target: { destination: 'page', pageId: page.id },
      fromLink: true,
    });
  };

  const openLinkedTitle = (title: string) => {
    void followLink(title, {
      fromPageId: page.id,
      origin: { title: page.title, target: { destination: 'page', pageId: page.id }, fromLink: true },
    });
  };

  const handleTickClick = (tick: MarginTick) => {
    if (tick.kind === 'overdue') void navigate({ destination: 'tasks' });
    else if (tick.kind === 'reminder') void navigate({ destination: 'calendar' });
    else if (tick.kind === 'agent') void navigate({ destination: 'agents', threadId: tick.targetId });
  };

  // Only a flashcard deck note draws `question::answer` lines and clozes as cards (docs/SYNTAX.md §15).
  const pageIsFlashcardDeck = isFlashcardDeckPage(page, flashcardsSettings);
  const cssClassesProp = findPropertyCaseInsensitive(page.properties, ['cssclasses', 'cssclass']);
  const noteCssClasses = (cssClassesProp?.value ?? '')
    .split(/[\s,]+/)
    .map((cls) => cls.trim())
    .filter((cls) => /^[A-Za-z_-][A-Za-z0-9_-]{0,63}$/.test(cls));

  const canvasClass = [
    'note-canvas',
    compact ? 'note-canvas--mobile' : '',
    focusMode ? 'note-canvas--focus' : '',
    isSplitPane ? 'note-canvas--split' : '',
    editorView === 'reading' ? 'note-canvas--reading' : '',
    ...noteCssClasses,
  ]
    .filter(Boolean)
    .join(' ');

  const iconProp = findPropertyCaseInsensitive(page.properties, ['icon', 'ikona']);
  const coverProp = findPropertyCaseInsensitive(page.properties, ['cover', 'okladka', 'okładka']);
  const coverRaw = coverProp?.value?.trim() ?? '';
  const coverImageTarget = (() => {
    const wiki = /^\[\[([^\]|]+)(?:\|[^\]]*)?\]\]$/.exec(coverRaw);
    if (wiki?.[1]) return wiki[1].trim();
    if (/\.(?:png|jpe?g|gif|webp|svg|avif)$/i.test(coverRaw)) return coverRaw;
    return null;
  })();
  const vaultImages = attachments.filter((att) => att.kind === 'image');
  const filteredVaultImages = vaultImages.filter((att) =>
    coverVaultSearch.trim()
      ? att.name.toLowerCase().includes(coverVaultSearch.trim().toLowerCase()) ||
        att.path.toLowerCase().includes(coverVaultSearch.trim().toLowerCase())
      : true,
  );
  const resolveVaultAssetUrl = (target: string): string | null =>
    resolveNoteAssetUrl(target, vaultPath, attachments, { attachmentsHydrated });
  const coverImageSrc = coverImageTarget ? resolveVaultAssetUrl(coverImageTarget) : null;
  const coverBackground = coverImageSrc ? null : resolveCoverBackground(coverProp?.value);
  const openCommentsCount =
    !isSplitPane && activePageComments?.pageId === page.id ? activePageComments.openCount : 0;
  const backlinksCount = !isSplitPane ? activePageBacklinks.linked.length : 0;
  const allVaultPages = tree?.folders.flatMap((f) => f.pages) ?? [];

  const handleOpenComments = () => {
    setInspectorTab('comments');
    if (compact) {
      setMobileInspectorOpen(true);
    } else if (!inspectorOpen) {
      toggleInspector();
    }
  };

  const handleOpenBacklinks = () => {
    setInspectorTab('links');
    if (compact) {
      setMobileInspectorOpen(true);
    } else if (!inspectorOpen) {
      toggleInspector();
    }
  };

  const handleSelectionEncrypt = (selectedText: string) => {
    setEncModalInitialText(selectedText);
    setEncModalMode('encrypt-inline');
    setReadingSelection('');
  };

  const handleSelectionComment = (selectedText: string) => {
    setPendingCommentQuote(selectedText);
    setReadingSelection('');
    handleOpenComments();
  };

  // "Comment on selection" in Reading mode: the comment is about the block the selection is in,
  // as in the outline; the block's `^id` is written when the comment is sent (`CommentsPanel`).
  const handleReadingSelectionComment = (selectedText: string) => {
    const editorBlockId = readingSelectionBlockRef.current;
    const block = editorBlockId ? page.blocks.find((b) => b.id === editorBlockId) : undefined;
    setPendingCommentBlock(
      block ? { pageId: page.id, editorBlockId: block.id, blockId: block.blockId ?? null } : null,
    );
    handleSelectionComment(selectedText);
  };

  const handleSelectionAskAi = (selectedText: string) => {
    setPendingAgentPrompt(selectedText);
    setReadingSelection('');
    void navigate({ destination: 'agents' });
  };

  const syncSourceSelection = (el: HTMLTextAreaElement) => {
    const start = el.selectionStart ?? el.value.length;
    const end = el.selectionEnd ?? start;
    setSourceSelection(start < end ? { start, end } : null);
  };

  const selectedSourceText =
    sourceSelection && sourceSelection.end > sourceSelection.start
      ? sourceDraft.slice(sourceSelection.start, sourceSelection.end)
      : '';

  const handleSourceFormat = (action: SelectionFormatAction) => {
    const el = sourceTextareaRef.current;
    const start = sourceSelection?.start ?? el?.selectionStart ?? 0;
    const end = sourceSelection?.end ?? el?.selectionEnd ?? start;
    if (end <= start) return;
    const { nextText, nextStart, nextEnd } = applySelectionFormat(sourceDraft, start, end, action);
    updateSourceDraft(nextText);
    setSourceSelection({ start: nextStart, end: nextEnd });
    requestAnimationFrame(() => {
      const inputEl = sourceTextareaRef.current;
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(nextStart, nextEnd);
      }
    });
  };

  const syncReadingSelection = () => {
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || !readingBodyRef.current) {
      setReadingSelection('');
      return;
    }
    const anchorInReading =
      sel.anchorNode !== null && readingBodyRef.current.contains(sel.anchorNode);
    const focusInReading =
      sel.focusNode !== null && readingBodyRef.current.contains(sel.focusNode);
    if (!anchorInReading && !focusInReading) {
      setReadingSelection('');
      return;
    }
    const start = sel.rangeCount > 0 ? sel.getRangeAt(0).startContainer : sel.anchorNode;
    const startEl = start instanceof Element ? start : (start?.parentElement ?? null);
    const blockEl = startEl?.closest<HTMLElement>('[data-reading-block]') ?? null;
    readingSelectionBlockRef.current =
      blockEl && readingBodyRef.current.contains(blockEl)
        ? (blockEl.dataset.readingBlock ?? null)
        : null;
    setReadingSelection(sel.toString().trim());
  };

  const handleSourceKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.shiftKey &&
      !event.altKey &&
      event.key.toLowerCase() === 'z'
    ) {
      const top = sourceInputRuleUndoRef.current[sourceInputRuleUndoRef.current.length - 1];
      if (top && sourceSessionRef.current.draft === top.textAfter) {
        event.preventDefault();
        event.stopPropagation();
        sourceInputRuleUndoRef.current.pop();
        flushSync(() => {
          updateSourceDraft(top.textBefore);
        });
        const ta = sourceTextareaRef.current;
        if (ta) {
          ta.setSelectionRange(top.caretBefore, top.caretBefore);
          syncSourceSelection(ta);
        }
        return;
      }
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.shiftKey &&
      !event.altKey &&
      event.key.toLowerCase() === 's'
    ) {
      event.preventDefault();
      void handleSaveSource();
      return;
    }
    if (!vimModeEnabled || event.nativeEvent.isComposing || event.keyCode === 229) return;
    const lowerMode = vimMode.toLowerCase();
    if (!lowerMode.includes('insert') && !event.ctrlKey && !event.metaKey && !event.altKey) {
      if (event.key === ':') {
        event.preventDefault();
        event.stopPropagation();
        setVimPromptKind('ex');
        return;
      }
      if (event.key === '/') {
        event.preventDefault();
        event.stopPropagation();
        setVimPromptKind('search');
        return;
      }
      if ((event.key === 'n' || event.key === 'N') && vimSearchPattern && inFileMatches.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        const delta = event.key === 'N' ? -1 : 1;
        setVimSearchMatchIdx((i) => (i + delta + inFileMatches.length) % inFileMatches.length);
        return;
      }
    }
    const vimKey = mapKeyboardEventToVimKey(event, vimMode);
    if (vimKey === null) return;
    event.preventDefault();
    event.stopPropagation();
    if (vimMessage) {
      setVimMessage('');
      setVimMessageError(false);
    }
    const offset = event.currentTarget.selectionStart ?? sourceDraft.length;
    const pos = offsetToVimPosition(sourceDraft, offset);
    void feedVimKey({
      text: sourceDraft,
      line: pos.line,
      column: pos.column,
      mode: vimMode,
      key: vimKey,
      ctrl: event.ctrlKey,
      alt: event.altKey,
      shift: event.shiftKey,
      pageId: page.id,
    }).then((res) => {
      if (!res) return;
      const nextText = res.text;
      const nextOffset = vimPositionToOffset(nextText, {
        line: res.line,
        column: res.column,
      });
      setVimCursor({ line: res.line, column: res.column });
      if (nextText !== sourceDraft) updateSourceDraft(nextText);
      requestAnimationFrame(() => {
        const el = sourceTextareaRef.current;
        if (el && focusIfAllowed(el)) {
          if (
            typeof res.selectionStart === 'number' &&
            typeof res.selectionEnd === 'number' &&
            res.selectionEnd > res.selectionStart
          ) {
            el.setSelectionRange(res.selectionStart, res.selectionEnd);
          } else {
            el.setSelectionRange(nextOffset, nextOffset);
          }
        }
      });
    });
  };

  const isReading = editorView === 'reading';
  const isEncryptedNote = Boolean(page.encrypted);
  const isLockedEncryptedNote = isEncryptedNote && !page.unlocked;
  // A journal day without a note yet: its first change writes the file. Until then there is
  // nothing to rename, to delete or to keep among the favourites.
  const isUnwritten = page.unwritten === true;
  const isUnlockedEncryptedNote = isEncryptedNote && Boolean(page.unlocked);
  const activeRich = richBlocks?.pageId === page.id ? richBlocks : null;
  const pageStats = activePageStats?.pageId === page.id ? activePageStats : null;
  const inlineSpans =
    !isLockedEncryptedNote && activePageEncryption?.pageId === page.id
      ? activePageEncryption.inlineSpans
      : [];
  const readingBlocks = isReading ? groupReadingBlocks(blocksWithoutTitle) : [];
  const readingRich = detectReadingRichBlocks(readingBlocks, activeRich);
  // Editable Bases stay in the evaluated section below the text; everything else shows in place.
  const readingRichKeys = new Set<string>();
  for (const detected of readingRich.values()) {
    if (detected.richKey && detected.kind !== 'base') readingRichKeys.add(detected.richKey);
  }
  const inlineCalcs = activeRich?.inlineCalcs ?? [];
  // Reading mode's element of one block names it (`data-reading-block`), so a selection in it
  // and a comment's "go to the block" find it. Lines shown together (a fence, a table, a callout)
  // and rich blocks are no one block's text: they name none.
  const readingBlockById = new Map(readingBlocks.map((b) => [b.id, b]));
  const sourceBlockText = new Map(blocksWithoutTitle.map((b) => [b.id, b.text]));
  const markReadingBlock = (node: ReactNode): ReactNode => {
    if (!isValidElement(node) || typeof node.type !== 'string' || node.key === null) return node;
    const block = readingBlockById.get(String(node.key));
    if (!block || readingRich.has(block.id) || sourceBlockText.get(block.id) !== block.text) {
      return node;
    }
    const existingProps = node.props as { style?: CSSProperties };
    const matchedTagStyle = resolveBlockTagStyle(block.text, tagStyles, block.kind);
    const hasExistingPaddingLeft = existingProps.style?.paddingLeft !== undefined;
    const tintCss = tagStyleCss(matchedTagStyle, { preservePaddingLeft: hasExistingPaddingLeft });
    return cloneElement(node as ReactElement<Record<string, unknown>>, {
      'data-reading-block': block.id,
      ...(matchedTagStyle ? { 'data-tag-style': matchedTagStyle.tint } : {}),
      ...(tintCss ? { style: { ...existingProps.style, ...tintCss } } : {}),
    });
  };
  const noteFootnotes = extractNoteFootnotes(page.content);
  const noteRefLinks = extractReferenceLinks(page.content);

  const openImageInLightbox = (src: string, alt: string, imgVaultPath?: string) => {
    setLightboxState({
      images: [{ src, alt, ...(imgVaultPath ? { vaultPath: imgVaultPath } : {}) }],
      index: 0,
    });
  };

  const scrollToFootnote = (id: string) => {
    const escapedId =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(id)
        : id.replace(/["\\]/g, '\\$&');
    const el =
      document.getElementById(`ofm-fn-${id}`) ??
      document.getElementById(`fn-${id}`) ??
      document.getElementById(`ofm-fnref-${id}`) ??
      document.querySelector<HTMLElement>(`[data-footnote-id="${escapedId}"]`);
    el?.scrollIntoView?.({ behavior: 'smooth', block: 'center' });
  };

  const scrollBackToFootnoteRef = (id: string) => {
    const escapedId =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(id)
        : id.replace(/["\\]/g, '\\$&');
    const el =
      document.querySelector<HTMLElement>(`[data-footnote-ref="${escapedId}"]`) ??
      document.getElementById(`ofm-fnref-${id}`) ??
      document.querySelector<HTMLElement>(`[data-footnote-id="${escapedId}"]`);
    el?.scrollIntoView?.({ behavior: 'smooth', block: 'center' });
  };

  const renderReadingInline = (text: string) => (
    <InlineMarkdown
      text={text}
      flashcardDeck={pageIsFlashcardDeck || textHasFlashcardTag(text)}
      onOpenLink={openLinkedTitle}
      onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
      onOpenImage={openImageInLightbox}
      resolveAssetUrl={resolveVaultAssetUrl}
      onClickFootnote={scrollToFootnote}
      footnotes={noteFootnotes.defMap}
      refLinks={noteRefLinks}
      findQuery={activeSearchQuery}
      findOptions={activeSearchOptions}
    />
  );

  const renderReadingRichBlock = (
    block: EditorBlock,
    detected: DetectedInlineRichBlock,
  ): ReactNode => {
    const wrap = (node: ReactNode) => (
      <div
        key={block.id}
        className="reading-rich"
        data-testid={`reading-rich-${detected.kind}`}
        style={block.indent > 0 ? { marginLeft: block.indent * 20 } : undefined}
      >
        {node}
      </div>
    );
    const sourceFallback = () => (
      <CodeBlockView language={detected.lang || 'text'} code={detected.body} />
    );
    switch (detected.kind) {
      case 'code': {
        const lang = (detected.lang || 'text').toLowerCase();
        const builtin = sourceFallback();
        if (isReservedBlockLang(lang)) return wrap(builtin);
        return wrap(
          <ExtensionKeyedSlot
            slot="note.blockRenderer"
            entryKey={lang}
            params={{
              lang,
              code: detected.body,
              body: detected.body,
              page: page.id,
              pageId: page.id,
              blockId: block.id,
            }}
            fallback={builtin}
          />,
        );
      }
      case 'math':
        return wrap(<MathRenderer tex={detected.body} display />);
      case 'callout': {
        const bodyLines = detected.body ? detected.body.split('\n') : [];
        return wrap(
          <CalloutCard
            tone={resolveCalloutTone(detected.calloutType ?? 'note')}
            fold={
              detected.calloutFold === 'closed' ? '-' : detected.calloutFold === 'open' ? '+' : null
            }
            title={renderReadingInline(detected.calloutTitle ?? '')}
          >
            {bodyLines.some((line) => line.trim())
              ? bodyLines.map((line, lIdx) =>
                  line.trim() ? (
                    <p key={lIdx} className="ofm-callout__p">
                      {renderReadingInline(applyInlineCalcResults(line, inlineCalcs))}
                    </p>
                  ) : null,
                )
              : null}
          </CalloutCard>,
        );
      }
      case 'calc':
        return wrap(
          detected.calcBlock ? <CalcBlockCard block={detected.calcBlock} /> : sourceFallback(),
        );
      case 'table': {
        const table = detected.tableBlock;
        if (!table) return wrap(sourceFallback());
        const alignOf = (ci: number) => {
          const align = table.alignments?.[ci];
          return align === 'center' || align === 'right' ? align : undefined;
        };
        return wrap(
          <div className="rich-table-wrap">
            <table className="rich-table reading-table">
              <thead>
                <tr>
                  {table.headers.map((header, ci) => (
                    <th key={ci} scope="col" style={{ textAlign: alignOf(ci) }}>
                      {renderReadingInline(header)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {table.rows.map((row, ri) => (
                  <tr key={ri}>
                    {table.headers.map((_, ci) => {
                      const cell = table.evaluatedCells[ri]?.[ci];
                      const value = cell?.value ?? row[ci] ?? '';
                      return (
                        <td
                          key={ci}
                          className={
                            cell?.error
                              ? 'rich-table__cell--error'
                              : cell?.isFormula
                                ? 'rich-table__cell--formula'
                                : undefined
                          }
                          title={cell?.error || (cell?.isFormula ? row[ci] : undefined)}
                          style={{ textAlign: alignOf(ci) }}
                        >
                          {cell?.error || cell?.isFormula ? value : renderReadingInline(value)}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>,
        );
      }
      case 'query':
        return wrap(
          detected.dataviewBlock ? (
            <DataviewBlockCard block={detected.dataviewBlock} onOpenPage={openPageWithOrigin} />
          ) : (
            <div className="rbv-empty">
              {t(detected.richBlocksLoaded ? 'richDataviewEmpty' : 'richInlineLoading')}
            </div>
          ),
        );
      case 'diagram':
        return wrap(
          detected.diagramBlock ? (
            <DiagramBlockCard block={detected.diagramBlock} />
          ) : (
            sourceFallback()
          ),
        );
      case 'chart':
        return wrap(
          detected.chartBlock ? <ChartBlockCard block={detected.chartBlock} /> : sourceFallback(),
        );
      case 'transclusion':
        return detected.transclusion
          ? wrap(
              <TransclusionCard
                item={detected.transclusion.item}
                index={detected.transclusion.index}
                onOpenPage={openPageWithOrigin}
                onOpenLink={openLinkedTitle}
                onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
              />,
            )
          : null;
      case 'xEmbed':
        return detected.xEmbedBlock ? wrap(<XPostEmbedCard embed={detected.xEmbedBlock} />) : null;
      case 'youtubeEmbed':
        return detected.youtubeEmbedBlock
          ? wrap(<YouTubeEmbedCard embed={detected.youtubeEmbedBlock} />)
          : null;
      case 'mediaEmbed':
        return detected.mediaEmbedBlock
          ? wrap(<MediaEmbedCard embed={detected.mediaEmbedBlock} />)
          : null;
      case 'socialEmbed':
        return detected.socialEmbedBlock
          ? wrap(<SocialEmbedCard embed={detected.socialEmbedBlock} />)
          : null;
      case 'base':
        // Rendered (editable) by the evaluated section below the text.
        return null;
    }
  };

  const handleUnlockEncryptedNote = async (event: FormEvent) => {
    event.preventDefault();
    if (unlockingNote || !unlockPassword) return;
    setUnlockingNote(true);
    setUnlockError(null);
    try {
      const res = await unlockEncryptedNote(page.id, unlockPassword);
      if (!res.ok) {
        setUnlockError(res.error ?? t('encLockedTitle'));
      } else {
        setUnlockPassword('');
      }
    } finally {
      setUnlockingNote(false);
    }
  };

  const handleDecryptInline = async (spanIndex: number, permanent: boolean) => {
    if (inlineBusyIndex !== null) return;
    setInlineBusyIndex(spanIndex);
    setInlineErrors((prev) => {
      const next = { ...prev };
      delete next[spanIndex];
      return next;
    });
    try {
      const pw = inlinePasswords[spanIndex];
      const res = await decryptInlinePassage({
        pageId: page.id,
        spanIndex,
        ...(pw ? { password: pw } : {}),
        permanent,
      });
      if (!res.ok) {
        setInlineErrors((prev) => ({
          ...prev,
          [spanIndex]: res.error ?? t('encInlinePasswordRequired'),
        }));
      } else {
        setInlinePasswords((prev) => {
          const next = { ...prev };
          delete next[spanIndex];
          return next;
        });
        // (The store shows it in the main page; this pane keeps its passages itself.)
        await reloadSplitPaneMeta();
      }
    } finally {
      setInlineBusyIndex(null);
    }
  };

  const handleSaveAsTemplate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = templateNameDraft.trim();
    if (!trimmed) return;
    try {
      const ok = await saveTemplateFromPage(page.id, trimmed);
      if (ok) {
        setSavingTemplate(false);
        setTemplateNameDraft('');
      }
    } catch (err) {
      pushToast({
        id: `page-tpl-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const splitLayoutOrientation = splitDirection === 'horizontal' ? 'vertical' : 'horizontal';

  return (
    <article
      ref={articleRef}
      className={canvasClass}
      data-testid={isSplitPane ? 'split-view-pane' : 'page-view'}
      data-focus-scope="page"
      data-split-orientation={isSplitPane ? splitLayoutOrientation : undefined}
    >
      <input
        ref={documentImageInputRef}
        type="file"
        accept={VAULT_IMAGE_ACCEPT}
        multiple
        hidden
        tabIndex={-1}
        aria-hidden="true"
        data-testid="document-image-file-input"
        onChange={handleDocumentImageInputChange}
      />
      {isSplitPane && !compact ? (
        <div
          role="separator"
          tabIndex={0}
          data-testid="split-resize-handle"
          data-split-ratio={splitRatioPct}
          data-resizing={isResizingSplit ? 'true' : 'false'}
          aria-label={t('splitOrientationToggle')}
          aria-orientation={splitDirection === 'horizontal' ? 'horizontal' : 'vertical'}
          aria-valuemin={25}
          aria-valuemax={75}
          aria-valuenow={splitRatioPct}
          className={`split-resize-handle ${splitDirection === 'horizontal' ? 'split-resize-handle--vertical' : 'split-resize-handle--horizontal'}${isResizingSplit ? ' split-resize-handle--active' : ''}`}
          onPointerDown={handleSplitResizePointerDown}
          onDoubleClick={() => setSplitRatioPct(50)}
          onKeyDown={(e) => {
            if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
              e.preventDefault();
              setSplitRatioPct((prev) => Math.max(25, prev - 5));
            } else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
              e.preventDefault();
              setSplitRatioPct((prev) => Math.min(75, prev + 5));
            } else if (e.key === 'Home') {
              e.preventDefault();
              setSplitRatioPct(25);
            } else if (e.key === 'End') {
              e.preventDefault();
              setSplitRatioPct(75);
            } else if (e.key === 'Enter' || e.key === '0') {
              e.preventDefault();
              setSplitRatioPct(50);
            }
          }}
        />
      ) : null}
      {isSplitPane ? (
        <div className="split-pane-bar">
          <span className="split-pane-bar__label voice-meta">{t('splitPaneBadge')}</span>
          <div className="split-pane-bar__actions">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon={splitDirection === 'vertical' ? <Rows2 size={14} /> : <Columns2 size={14} />}
              aria-label={t('splitOrientationToggle')}
              title={t('splitOrientationToggle')}
              data-testid="split-orientation-btn"
              data-split-orientation={splitLayoutOrientation}
              onClick={toggleSplitDirection}
            />
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon={<ArrowLeftRight size={14} />}
              aria-label={t('splitSwapPanes')}
              title={t('splitSwapPanes')}
              data-testid="split-swap-btn"
              onClick={() => {
                const fn = onSwapSplitPane ?? swapSplitPane;
                void fn?.();
              }}
            />
            {onPromoteSplitPane ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<Maximize2 size={13} />}
                data-testid="split-pane-promote-btn"
                onClick={onPromoteSplitPane}
              >
                {t('splitPaneOpenMain')}
              </Button>
            ) : null}
            {onCloseSplitPane ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<X size={14} />}
                aria-label={t('splitPaneClose')}
                data-testid="split-pane-close-btn"
                onClick={onCloseSplitPane}
              >
                {t('splitPaneClose')}
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}

      {coverImageSrc ? (
        <div
          className="page-cover-banner"
          data-testid="page-cover-banner"
          data-cover-value={coverProp?.value ?? ''}
        >
          <img src={coverImageSrc} alt={page.title} className="page-cover-banner__img" />
        </div>
      ) : coverBackground ? (
        <div
          className="page-cover-banner"
          data-testid="page-cover-banner"
          data-cover-value={coverProp?.value ?? ''}
          style={{ background: coverBackground }}
        />
      ) : null}

      <div className="page-header">
        <ExtensionWrapSlot
          slot="page.header"
          params={{
            page: page.id,
            pageId: page.id,
            title: page.title,
            compact,
          }}
        >
        {!isSplitPane && (arrivedFromPage || navigationOrigin) ? (
          <div className="page-origin-row">
            <button
              type="button"
              className="page-origin-chip"
              data-testid="page-arrived-from-chip"
              onClick={() => {
                if (navigationOrigin) {
                  void navigate(navigationOrigin.target);
                } else if (arrivedFromPage) {
                  void openPage(arrivedFromPage.id);
                }
              }}
            >
              <BrulionIcon name="arrow-left" size={13} />
              <span>
                {arrivedFromPage
                  ? t('pageArrivedFrom', { title: arrivedFromPage.title })
                  : t('fromOrigin', { title: navigationOrigin!.title })}
              </span>
            </button>
          </div>
        ) : null}

        {!compact && !focusMode && !isStandaloneWindow ? (
          <FolderBreadcrumbs
            page={page}
            folders={tree?.folders ?? []}
            onOpenPage={(targetPageId) => void openPage(targetPageId)}
            onCreatePageInFolder={(folderId) =>
              void createPage(undefined, folderId).catch((err: unknown) =>
                pushToast({
                  id: `breadcrumb-new-err-${Date.now()}`,
                  message: String(err),
                  tone: 'danger',
                }),
              )
            }
          />
        ) : null}

        {compact ? (
          <div className="page-mobile-top-row" data-testid="page-mobile-top-row">
            <div className="page-mobile-top-row__tags">
              {page.tags.map((tag) => (
                <Chip
                  key={tag}
                  kind="tag"
                  onClick={() => void navigate({ destination: 'tags', tag })}
                >
                  #{tag}
                </Chip>
              ))}
              {!isReading ? (
                <button
                  type="button"
                  className="page-mobile-add-btn"
                  aria-label={t('propertyAdd')}
                  title={t('propertyAdd')}
                  onClick={() => {
                    setMobilePropsExpanded(true);
                    setEditingPropKey(null);
                    setPropKeyDraft('');
                    setPropValueDraft('');
                    setAddingProp(true);
                  }}
                >
                  <BrulionIcon name="plus" size={16} />
                </button>
              ) : null}
            </div>

            <div className="page-mobile-top-row__actions" ref={mobileActionsRef}>
              {!isUnwritten ? (
                <button
                  type="button"
                  className={`page-mobile-icon-btn ${page.favorite ? 'page-mobile-icon-btn--starred' : ''}`.trim()}
                  aria-pressed={page.favorite}
                  aria-label={page.favorite ? t('unfavoritePage') : t('favoritePage')}
                  title={page.favorite ? t('unfavoritePage') : t('favoritePage')}
                  onClick={() => void togglePageFavorite(page.id)}
                >
                  <Star size={18} fill={page.favorite ? 'currentColor' : 'none'} />
                </button>
              ) : null}

              <button
                type="button"
                className="page-mobile-icon-btn"
                data-testid="page-mobile-actions-btn"
                aria-label={t('mobilePageActionsAria')}
                aria-expanded={mobileActionsOpen}
                onClick={() => setMobileActionsOpen((prev) => !prev)}
              >
                <BrulionIcon name="ellipsis" size={18} />
              </button>

              {mobileActionsOpen ? (
                <div
                  className="page-mobile-sheet-scrim"
                  role="presentation"
                  onMouseDown={(event) => {
                    if (event.target === event.currentTarget) {
                      setMobileActionsOpen(false);
                    }
                  }}
                >
                  <div
                    className="page-mobile-menu"
                    role="menu"
                    aria-label={t('mobilePageActionsAria')}
                    data-testid="page-mobile-menu"
                  >
                    <div className="mobile-sheet-handle" aria-hidden="true" />
                    <div className="page-mobile-menu__sheet-head">
                      <span className="page-mobile-menu__sheet-title">
                        {t('mobilePageActionsAria')}
                      </span>
                      <button
                        type="button"
                        className="mobile-sheet-close-btn"
                        data-testid="page-mobile-menu-close"
                        aria-label={t('close')}
                        onClick={() => setMobileActionsOpen(false)}
                      >
                        <X size={18} />
                      </button>
                    </div>
                    <div className="page-mobile-menu__scroll">
                      {!isLockedEncryptedNote ? (
                    <>
                      <div className="page-mobile-menu__card">
                        <div className="page-mobile-menu__mode">
                          <SegmentedControl
                            ariaLabel={t('pageEditorModeAria')}
                            value={noteModeView}
                            onChange={(nextMode) => {
                              void handleModeChoice(nextMode);
                              setMobileActionsOpen(false);
                            }}
                            options={[
                              { value: 'document', label: t('modeDocument') },
                              { value: 'outline', label: t('modeOutline') },
                              { value: 'source', label: t('modeSource') },
                              { value: 'reading', label: t('modeReading') },
                            ]}
                          />
                        </div>

                        <button
                          type="button"
                          role="menuitemcheckbox"
                          aria-checked={spellEnabled}
                          className="page-mobile-menu__item"
                          data-testid="page-spellcheck-toggle"
                          onClick={() => {
                            void setSpellConfig({ enabled: !spellEnabled });
                            setMobileActionsOpen(false);
                          }}
                        >
                          <SpellCheck size={17} />
                          <span className="page-mobile-menu__label">{t('spellToggle')}</span>
                          <span className="eo-menu__hint">{spellLanguages.join(', ')}</span>
                        </button>

                        {editorView === 'outline' ? (
                          <div className="page-mobile-menu__undo-row">
                            <button
                              type="button"
                              role="menuitem"
                              className="page-mobile-menu__item"
                              onClick={() => {
                                void handleHistoryCommand('undo');
                                setMobileActionsOpen(false);
                              }}
                            >
                              <Undo2 size={17} />
                              <span className="page-mobile-menu__label">{t('editorUndo')}</span>
                            </button>
                            <button
                              type="button"
                              role="menuitem"
                              className="page-mobile-menu__item"
                              onClick={() => {
                                void handleHistoryCommand('redo');
                                setMobileActionsOpen(false);
                              }}
                            >
                              <Redo2 size={17} />
                              <span className="page-mobile-menu__label">{t('editorRedo')}</span>
                            </button>
                          </div>
                        ) : null}
                      </div>

                      <div className="page-mobile-menu__card">
                        {!isSplitPane ? (
                          <button
                            type="button"
                            role="menuitem"
                            className="page-mobile-menu__item"
                            data-testid="page-backlinks-chip"
                            onClick={() => {
                              setMobileActionsOpen(false);
                              handleOpenBacklinks();
                            }}
                          >
                            <BrulionIcon name="link" size={18} />
                            <span className="page-mobile-menu__label">
                              {tp('pageBacklinksCount', backlinksCount)}
                            </span>
                            <BrulionIcon
                              name="chevron-right"
                              size={15}
                              className="page-mobile-menu__chevron"
                            />
                          </button>
                        ) : null}

                        {!isSplitPane ? (
                          <button
                            type="button"
                            role="menuitem"
                            className="page-mobile-menu__item"
                            data-testid="page-comments-btn"
                            onClick={() => {
                              setMobileActionsOpen(false);
                              handleOpenComments();
                            }}
                          >
                            <MessageSquare size={17} />
                            <span className="page-mobile-menu__label">
                              {openCommentsCount > 0
                                ? `${t('commentsTitle')} (${openCommentsCount})`
                                : t('commentsTitle')}
                            </span>
                            <BrulionIcon
                              name="chevron-right"
                              size={15}
                              className="page-mobile-menu__chevron"
                            />
                          </button>
                        ) : null}

                        {!isSplitPane ? (
                          <button
                            type="button"
                            role="menuitemcheckbox"
                            aria-checked={chatSidePaneOpen}
                            className="page-mobile-menu__item"
                            data-testid="page-chat-toggle"
                            onClick={() => {
                              setMobileActionsOpen(false);
                              toggleChatSidePane();
                            }}
                          >
                            <Sparkles size={17} />
                            <span className="page-mobile-menu__label">{t('aiChatPaneTitle')}</span>
                            <BrulionIcon
                              name="chevron-right"
                              size={15}
                              className="page-mobile-menu__chevron"
                            />
                          </button>
                        ) : null}

                        <button
                          type="button"
                          role="menuitem"
                          className="page-mobile-menu__item"
                          data-testid="page-icon-cover-btn"
                          onClick={() => {
                            setMobileActionsOpen(false);
                            setSplitPickerOpen(false);
                            setIconCoverPickerOpen((prev) => !prev);
                          }}
                        >
                          <Image size={17} />
                          <span className="page-mobile-menu__label">{t('pageIconCoverButton')}</span>
                          <BrulionIcon
                            name="chevron-right"
                            size={15}
                            className="page-mobile-menu__chevron"
                          />
                        </button>

                        <button
                          type="button"
                          role="menuitem"
                          className="page-mobile-menu__item"
                          data-testid="page-drawing-btn"
                          onClick={() => {
                            setMobileActionsOpen(false);
                            openDrawingBoard({ insertIntoPageId: page.id });
                          }}
                        >
                          <PenTool size={17} />
                          <span className="page-mobile-menu__label">{t('drawingOpenButton')}</span>
                          <BrulionIcon
                            name="chevron-right"
                            size={15}
                            className="page-mobile-menu__chevron"
                          />
                        </button>
                      </div>

                      {!isSplitPane || pageStats ? (
                        <div className="page-mobile-menu__card">
                          {!isSplitPane ? (
                            <>
                              <button
                                type="button"
                                role="menuitem"
                                className="page-mobile-menu__item"
                                data-testid="page-history-btn"
                                onClick={() => {
                                  setMobileActionsOpen(false);
                                  setHistoryOpen(true);
                                }}
                              >
                                <History size={17} />
                                <span className="page-mobile-menu__label">
                                  {t('lifecycleHistoryButton')}
                                </span>
                                <BrulionIcon
                                  name="chevron-right"
                                  size={15}
                                  className="page-mobile-menu__chevron"
                                />
                              </button>

                              <button
                                type="button"
                                role="menuitem"
                                className="page-mobile-menu__item"
                                data-testid="page-qr-btn"
                                onClick={() => {
                                  setMobileActionsOpen(false);
                                  setQrOpen(true);
                                }}
                              >
                                <QrCode size={17} />
                                <span className="page-mobile-menu__label">
                                  {t('lifecycleQrButton')}
                                </span>
                                <BrulionIcon
                                  name="chevron-right"
                                  size={15}
                                  className="page-mobile-menu__chevron"
                                />
                              </button>

                              <button
                                type="button"
                                role="menuitem"
                                className="page-mobile-menu__item"
                                data-testid="page-menu-export-btn"
                                onClick={() => {
                                  setMobileActionsOpen(false);
                                  setExportOpen(true);
                                }}
                              >
                                <Download size={17} />
                                <span className="page-mobile-menu__label">
                                  {t('contentExportMenuItem')}
                                </span>
                                <BrulionIcon
                                  name="chevron-right"
                                  size={15}
                                  className="page-mobile-menu__chevron"
                                />
                              </button>

                              {!isEncryptedNote ? (
                                <button
                                  type="button"
                                  role="menuitem"
                                  className="page-mobile-menu__item"
                                  data-testid="page-save-template-btn"
                                  onClick={() => {
                                    setMobileActionsOpen(false);
                                    setTemplateNameDraft(page.title);
                                    setSavingTemplate((prev) => !prev);
                                  }}
                                >
                                  <BookmarkPlus size={17} />
                                  <span className="page-mobile-menu__label">
                                    {t('lifecycleTemplatesSaveButton')}
                                  </span>
                                  <BrulionIcon
                                    name="chevron-right"
                                    size={15}
                                    className="page-mobile-menu__chevron"
                                  />
                                </button>
                              ) : null}

                              {!isEncryptedNote ? (
                                <button
                                  type="button"
                                  role="menuitem"
                                  className="page-mobile-menu__item"
                                  data-testid="page-encrypt-btn"
                                  onClick={() => {
                                    setMobileActionsOpen(false);
                                    setEncModalMode('encrypt-note');
                                  }}
                                >
                                  <Lock size={17} />
                                  <span className="page-mobile-menu__label">
                                    {t('encEncryptButton')}
                                  </span>
                                  <BrulionIcon
                                    name="chevron-right"
                                    size={15}
                                    className="page-mobile-menu__chevron"
                                  />
                                </button>
                              ) : null}
                              <ShellContributionItems
                                slot="pageMenu"
                                pagePath={page.id}
                                onAfterRun={() => setMobileActionsOpen(false)}
                              />
                            </>
                          ) : null}

                          {pageStats ? (
                            <button
                              type="button"
                              role="menuitem"
                              className="page-mobile-menu__item page-mobile-menu__item--meta"
                              data-testid="page-stats-pill"
                              title={pageStatsTooltip}
                              onClick={() => {
                                setMobileActionsOpen(false);
                                void openMaintenanceTab('stats');
                              }}
                            >
                              <BarChart3 size={17} />
                              <span className="page-mobile-menu__label voice-meta">
                                {t('lifecycleStatsPagePill', {
                                  words: tp('countWords', pageStats.words),
                                  chars: tp('countChars', pageStats.characters),
                                  minutes: pageStats.readingMinutes,
                                })}
                              </span>
                              <BrulionIcon
                                name="chevron-right"
                                size={15}
                                className="page-mobile-menu__chevron"
                              />
                            </button>
                          ) : null}
                        </div>
                      ) : null}
                    </>
                  ) : null}

                  {!isReading && !isUnwritten ? (
                    <div className="page-mobile-menu__card">
                      <button
                        type="button"
                        role="menuitem"
                        className="page-mobile-menu__item page-mobile-menu__item--danger"
                        onClick={() => {
                          setMobileActionsOpen(false);
                          handleDeletePage();
                        }}
                      >
                        <Trash2 size={17} />
                        <span className="page-mobile-menu__label">{t('deletePage')}</span>
                      </button>
                    </div>
                  ) : null}
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          </div>
        ) : null}

        <div className="page-title-row">
          {iconProp?.value ? (
            <span className="page-icon-badge" data-testid="page-icon-badge" aria-hidden="true">
              {iconProp.value}
            </span>
          ) : null}
          {isReading ? (
            <h1 className="page-reading-title">{page.title || t('untitledPage')}</h1>
          ) : (
            <input
              ref={titleInputRef}
              type="text"
              className="page-title-input"
              aria-label={t('pageTitleAria')}
              value={typedTitle?.field === titleName ? typedTitle.text : shownTitle}
              readOnly={isUnwritten}
              onChange={(e) =>
                typeTitle(e.target.value, { pageId: page.id, title: shownTitle })
              }
              onBlur={commitTitle}
              onKeyDown={(e) => {
                // The Enter of a composition ends the composition, not the typing.
                if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                if (e.key === 'Enter') {
                  e.preventDefault();
                  commitTitle();
                  if (editorView === 'outline') {
                    setFocusFirstBlockTick((n) => n + 1);
                  } else {
                    e.currentTarget.blur();
                  }
                }
              }}
            />
          )}
          {!compact ? (
            <div className="page-title-row__actions">
              {!isUnwritten ? (
                <Button
                  variant="icon"
                  aria-pressed={page.favorite}
                  aria-label={page.favorite ? t('unfavoritePage') : t('favoritePage')}
                  title={page.favorite ? t('unfavoritePage') : t('favoritePage')}
                  onClick={() => void togglePageFavorite(page.id)}
                  icon={<Star size={18} fill={page.favorite ? 'currentColor' : 'none'} />}
                />
              ) : null}
              {!(isLockedEncryptedNote && isReading) ? (
                <div className="page-more" ref={desktopMoreRef}>
                  <Button
                    variant="icon"
                    aria-label={t('moreActions')}
                    title={t('moreActions')}
                    aria-haspopup="menu"
                    aria-expanded={desktopMoreOpen}
                    data-testid="page-desktop-more-btn"
                    onClick={() => setDesktopMoreOpen((prev) => !prev)}
                    icon={<BrulionIcon name="ellipsis" size={18} />}
                  />
                  {desktopMoreOpen ? (
                    <div
                      className="page-more-menu"
                      role="menu"
                      aria-label={t('moreActions')}
                      data-testid="page-desktop-more-menu"
                    >
                      {!isLockedEncryptedNote ? (
                        <>
                          <div className="eo-menu__group" role="group" aria-label={moreInsertLabel}>
                            <div className="eo-menu__label">{moreInsertLabel}</div>
                            {!isReading
                              ? moreItem(
                                  'page-insert-image-btn',
                                  <ImagePlus size={15} />,
                                  t('editorInsertImageBtn'),
                                  handleTriggerPageImagePicker,
                                )
                              : null}
                            {moreItem('page-drawing-btn', <PenTool size={15} />, t('drawingOpenButton'), () =>
                              openDrawingBoard({ insertIntoPageId: page.id }),
                            )}
                            {!isSplitPane ? (
                              <>
                                {/* No microphone permission on Android (docs/PRIVACY.md). */}
                                {platform !== 'android' ? (
                                  <>
                                    {moreItem('page-audio-btn', <Mic size={15} />, t('audioRecorderBtn'), () =>
                                      setAudioRecorderOpen(true),
                                    )}
                                    {moreItem('page-dictate-btn', <Mic size={15} />, t('dictationStart'), () =>
                                      startDictation('editor'),
                                    )}
                                  </>
                                ) : null}
                                {moreItem('page-scan-btn', <ScanLine size={15} />, t('scanOpenBtn'), () =>
                                  openScanView({ insertIntoPageId: page.id }),
                                )}
                                {moreItem('page-table-editor-btn', <Table2 size={15} />, t('tableEditorTitle'), () =>
                                  setTableEditorOpen(true),
                                )}
                              </>
                            ) : null}
                          </div>

                          {!isSplitPane ? (
                            <>
                              <div className="eo-menu__sep" aria-hidden="true" />
                              <div className="eo-menu__group" role="group" aria-label={moreAiLabel}>
                                <div className="eo-menu__label">{moreAiLabel}</div>
                                {moreItem(
                                  'page-chat-toggle',
                                  <Sparkles size={15} />,
                                  t('aiChatPaneTitle'),
                                  toggleChatSidePane,
                                  { checked: chatSidePaneOpen },
                                )}
                                {/* Extract and merge refuse a .mdenc note (its file is ciphertext). */}
                                {!isEncryptedNote
                                  ? moreItem('page-composer-btn', <GitMerge size={15} />, t('composerBtn'), () =>
                                      setComposerModalOpen(true),
                                    )
                                  : null}
                                <ShellContributionItems
                                  slot="pageMenu"
                                  pagePath={page.id}
                                  onAfterRun={closeDesktopMore}
                                />
                              </div>
                            </>
                          ) : null}

                          <div className="eo-menu__sep" aria-hidden="true" />
                          <div className="eo-menu__group" role="group" aria-label={morePageLabel}>
                            <div className="eo-menu__label">{morePageLabel}</div>
                            {moreItem('page-icon-cover-btn', <Image size={15} />, t('pageIconCoverButton'), () => {
                              setSplitPickerOpen(false);
                              setIconCoverPickerOpen((prev) => !prev);
                            })}
                            {!isSplitPane ? (
                              <>
                                {moreItem(
                                  'page-comments-btn',
                                  <MessageSquare size={15} />,
                                  openCommentsCount > 0
                                    ? `${t('commentsTitle')} (${openCommentsCount})`
                                    : t('commentsTitle'),
                                  handleOpenComments,
                                )}
                                {moreItem('page-slides-btn', <Presentation size={15} />, t('slidesBtn'), () =>
                                  setSlidesModalOpen(true),
                                )}
                                {moreItem('page-history-btn', <History size={15} />, t('lifecycleHistoryButton'), () =>
                                  setHistoryOpen(true),
                                )}
                                {moreItem('page-menu-print-btn', <Printer size={15} />, t('printPdfBtn'), () =>
                                  window.print(),
                                )}
                                {moreItem('page-qr-btn', <QrCode size={15} />, t('lifecycleQrButton'), () =>
                                  setQrOpen(true),
                                )}
                                {moreItem('page-menu-export-btn', <Download size={15} />, t('contentExportMenuItem'), () =>
                                  setExportOpen(true),
                                )}
                                {!isEncryptedNote
                                  ? moreItem(
                                      'page-save-template-btn',
                                      <BookmarkPlus size={15} />,
                                      t('lifecycleTemplatesSaveButton'),
                                      () => {
                                        setTemplateNameDraft(page.title);
                                        setSavingTemplate((prev) => !prev);
                                      },
                                    )
                                  : null}
                                {!isEncryptedNote
                                  ? moreItem('page-encrypt-btn', <Lock size={15} />, t('encEncryptButton'), () =>
                                      setEncModalMode('encrypt-note'),
                                    )
                                  : null}
                                {moreItem(
                                  'page-copy-path-btn',
                                  <Copy size={15} />,
                                  t('acpSecretCopyPathBtn'),
                                  () => {
                                    void (async () => {
                                      try {
                                        if (
                                          typeof navigator === 'undefined' ||
                                          !navigator.clipboard?.writeText
                                        ) {
                                          throw new Error('Clipboard is not available');
                                        }
                                        await navigator.clipboard.writeText(page.id);
                                        pushToast({
                                          id: `page-copy-path-${Date.now()}`,
                                          message: t('osPathCopied'),
                                          tone: 'success',
                                        });
                                      } catch (err) {
                                        pushToast({
                                          id: `page-copy-path-err-${Date.now()}`,
                                          message: err instanceof Error ? err.message : String(err),
                                          tone: 'danger',
                                        });
                                      }
                                    })();
                                  },
                                )}
                                {isDesktopTauri(platform)
                                  ? moreItem(
                                      'page-reveal-in-folder-btn',
                                      <FolderOpen size={15} />,
                                      t('mediaImageReveal'),
                                      () => {
                                        void vaultRevealPath(page.id).catch((err: unknown) => {
                                          pushToast({
                                            id: `page-reveal-err-${Date.now()}`,
                                            message: `${t('mediaImageRevealFailed')}: ${err instanceof Error ? err.message : String(err)}`,
                                            tone: 'danger',
                                          });
                                        });
                                      },
                                    )
                                  : null}
                                {isDesktopTauri(platform)
                                  ? moreItem(
                                      'page-open-external-btn',
                                      <ExternalLink size={15} />,
                                      t('osOpenInDefaultApp'),
                                      () => {
                                        void vaultOpenExternalFile(page.id).catch((err: unknown) => {
                                          pushToast({
                                            id: `page-open-ext-err-${Date.now()}`,
                                            message: `${t('osOpenFileFailed')}: ${err instanceof Error ? err.message : String(err)}`,
                                            tone: 'danger',
                                          });
                                        });
                                      },
                                    )
                                  : null}
                                {isDesktopTauri(platform) && !isStandaloneWindow
                                  ? moreItem(
                                      'page-open-window-btn',
                                      <AppWindow size={15} />,
                                      t('pageOpenInWindow'),
                                      () => void desktopOpenPageWindow(page.id, page.title),
                                    )
                                  : null}
                              </>
                            ) : null}
                          </div>
                        </>
                      ) : null}

                      {!isReading && !isUnwritten ? (
                        <>
                          {!isLockedEncryptedNote ? (
                            <div className="eo-menu__sep" aria-hidden="true" />
                          ) : null}
                          <div className="eo-menu__group">
                            {moreItem(
                              'page-delete-btn',
                              <Trash2 size={15} />,
                              t('deletePage'),
                              handleDeletePage,
                              { danger: true },
                            )}
                          </div>
                        </>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>
          ) : null}
        </div>

        {compact && (page.properties.length > 0 || addingProp) ? (
          <div className="page-mobile-props-bar">
            <button
              type="button"
              className="page-mobile-props-toggle"
              data-testid="page-mobile-props-toggle"
              aria-expanded={mobilePropsExpanded}
              onClick={() => setMobilePropsExpanded((prev) => !prev)}
            >
              <BrulionIcon
                name={mobilePropsExpanded ? 'chevron-down' : 'chevron-right'}
                size={14}
              />
              <span className="page-mobile-props-toggle__label">{t('propertiesHeading')}</span>
              <span className="page-mobile-props-toggle__count voice-meta">
                {page.properties.length}
              </span>
              {!mobilePropsExpanded && page.properties[0] ? (
                <span className="page-mobile-props-toggle__preview">
                  {page.properties[0].key}: {page.properties[0].value}
                </span>
              ) : null}
            </button>
          </div>
        ) : null}

        {!compact ? (
          <div className="page-toolbar page-toolbar--compact" data-testid="page-desktop-toolbar">
            <div className="page-toolbar__main">
              {!isLockedEncryptedNote ? (
                <>
                  <SegmentedControl
                    ariaLabel={t('pageEditorModeAria')}
                    value={noteModeView}
                    onChange={(nextMode) => void handleModeChoice(nextMode)}
                    options={[
                      { value: 'document', label: t('modeDocument') },
                      { value: 'outline', label: t('modeOutline') },
                      { value: 'source', label: t('modeSource') },
                      { value: 'reading', label: t('modeReading') },
                    ]}
                  />
                  {editorView === 'outline' ? (
                    <div className="page-toolbar__history">
                      <Button
                        variant="icon"
                        aria-label={t('editorUndo')}
                        title={`${t('editorUndo')} (Ctrl+Z)`}
                        onClick={() => void handleHistoryCommand('undo')}
                        icon={<Undo2 size={15} />}
                      />
                      <Button
                        variant="icon"
                        aria-label={t('editorRedo')}
                        title={`${t('editorRedo')} (Ctrl+Shift+Z)`}
                        onClick={() => void handleHistoryCommand('redo')}
                        icon={<Redo2 size={15} />}
                      />
                    </div>
                  ) : null}
                  {!isReading ? (
                    <>
                      <span className="page-toolbar__divider" aria-hidden="true" />
                      <Button
                        variant="icon"
                        aria-label={t('editorInsertImageBtn')}
                        title={t('editorInsertImageBtn')}
                        data-testid="editor-insert-image-btn"
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={handleTriggerPageImagePicker}
                        icon={<ImagePlus size={15} />}
                      />
                    </>
                  ) : null}
                  {!isReading && !isSplitPane ? (
                    <>
                      <Button
                        variant="icon"
                        aria-label={t('findInFileTitle')}
                        title={t('findInFileTitle')}
                        aria-pressed={findBarOpen}
                        data-testid="page-find-btn"
                        onClick={() => {
                          setFindBarOpen((v) => !v);
                          setFindFocusSignal((n) => n + 1);
                        }}
                        icon={<Search size={15} />}
                      />
                      <div className="page-toolbar__spell" ref={spellNoDictRef}>
                        <button
                          type="button"
                          className={`page-spell-btn${spellLanguages.length === 0 ? ' page-spell-btn--unavailable' : ''}`}
                          aria-pressed={spellEnabled && spellLanguages.length > 0}
                          aria-label={t('spellToggle')}
                          title={
                            spellLanguages.length === 0
                              ? t('spellStatusNoDictionary')
                              : spellEnabled
                                ? t('spellStatusOn', { count: spellMisspellingCount })
                                : t('spellStatusOff')
                          }
                          data-testid="page-spellcheck-btn"
                          onClick={() => {
                            if (spellLanguages.length === 0) {
                              setSpellNoDictOpen((v) => !v);
                              return;
                            }
                            void setSpellConfig({ enabled: !spellEnabled });
                          }}
                        >
                          <SpellCheck size={16} aria-hidden="true" />
                          {spellEnabled && spellMisspellingCount > 0 ? (
                            <span
                              className="page-spell-btn__count"
                              data-testid="page-spellcheck-count"
                            >
                              {spellMisspellingCount}
                            </span>
                          ) : null}
                        </button>
                        {spellNoDictOpen ? (
                          <div
                            className="eo-popover"
                            role="status"
                            data-testid="page-spellcheck-nodict"
                          >
                            <div className="spell-popover__empty">
                              {t('spellStatusNoDictionary')}
                            </div>
                          </div>
                        ) : null}
                      </div>
                      {!isStandaloneWindow && splitViewShown ? (
                        <Button
                          variant="icon"
                          aria-label={t('splitViewButton')}
                          title={t('splitViewButton')}
                          aria-pressed={splitPickerOpen}
                          data-testid="page-split-btn"
                          onClick={() => {
                            setIconCoverPickerOpen(false);
                            setSplitPickerOpen((prev) => !prev);
                          }}
                          icon={<Columns2 size={15} />}
                        />
                      ) : null}
                    </>
                  ) : null}
                  {isReading && !isSplitPane ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      icon={<Printer size={14} />}
                      data-testid="page-print-btn"
                      onClick={() => window.print()}
                    >
                      {t('printPdfBtn')}
                    </Button>
                  ) : null}
                </>
              ) : null}
            </div>
            {vimModeEnabled && editorView !== 'source' ? (
              <div className="page-toolbar__aside">
                <span className="page-vim-pill voice-meta" data-testid="page-vim-pill">
                  <Terminal size={12} aria-hidden="true" />
                  <span>VIM · {vimStatusText}</span>
                </span>
              </div>
            ) : null}
          </div>
        ) : null}

        {!compact ? (
          <div className="page-meta-bar" data-testid="page-meta-bar">
            {!isReading || page.properties.length > 0 ? (
              <button
                type="button"
                className="page-props-toggle"
                data-testid="page-properties-toggle"
                aria-expanded={desktopPropsVisible}
                onClick={() => {
                  const next = !desktopPropsVisible;
                  setDesktopPropsOpen(next);
                  writeDesktopPropsOpen(next);
                  setAddingProp(false);
                }}
              >
                <span>{t('propertiesHeading')}</span>
                <span className="page-props-toggle__count">({page.properties.length})</span>
                <BrulionIcon
                  name={desktopPropsVisible ? 'chevron-down' : 'chevron-right'}
                  size={13}
                />
              </button>
            ) : null}
            {page.tags.map((tag) => (
              <Chip key={tag} kind="tag" onClick={() => void navigate({ destination: 'tags', tag })}>
                #{tag}
              </Chip>
            ))}
            {!isSplitPane ? (
              <button
                type="button"
                className="page-backlinks-chip"
                data-testid="page-backlinks-chip"
                onClick={handleOpenBacklinks}
              >
                <BrulionIcon name="link" size={13} />
                <span>{tp('pageBacklinksCount', backlinksCount)}</span>
              </button>
            ) : null}
          </div>
        ) : null}

        {(compact ? mobilePropsExpanded : desktopPropsVisible) &&
        !isLockedEncryptedNote &&
        (!isReading || page.properties.length > 0) ? (
        <div className="page-meta-row">
          <div className="page-props" data-testid="page-properties">
            {!isReading ? (
              <PropertiesFrontmatterToggle
                mode={propsDisplayMode}
                onChange={setPropsDisplayMode}
              />
            ) : null}

            {!isReading && propsDisplayMode === 'frontmatter' ? (
              <div style={{ width: '100%' }}>
                <FrontmatterEditor
                  key={page.id}
                  pageId={page.id}
                  content={page.content}
                  onApplyContent={async (nextContent, baseContent) => {
                    // The Source draft goes first; that of a page just left is on its way.
                    if (sourceSessionRef.current.pageId === page.id) {
                      await flushSourceSave({ markSaved: false });
                    } else {
                      await saveQueueRef.current;
                    }
                    await saveMadeFrom(page, nextContent, baseContent);
                  }}
                />
              </div>
            ) : (
              <>
                {!isReading && page.properties.length > 0 ? (
                  <div className="tp-list" style={{ width: '100%' }}>
                    {page.properties.map((prop) => (
                      <TypedPropertyRow
                        key={`${page.id}:${propertyRows.get(prop.key)}`}
                        property={prop}
                        pageId={page.id}
                        vaultTags={tags}
                        vaultPages={allVaultPages}
                        onSave={(k, val, kind, baseValue) =>
                          // (With 'text' too: the note may read the value typed so far as a date.)
                          setPageProperty(page.id, k, val, kind, { baseValue })
                        }
                        onRenameKey={async (oldKey, newKey, val, kind, oldValue) => {
                          renamedInRow.current.set(newKey, propertyRows.get(oldKey) ?? oldKey);
                          await setPageProperty(
                            page.id,
                            newKey,
                            val,
                            kind === 'text' ? undefined : kind,
                            { onlyNew: true },
                          );
                          try {
                            await deletePageProperty(page.id, oldKey, oldValue);
                          } catch {
                            // The new name is written; the old one was changed meanwhile, or could
                            // not be taken out. (The message holds no typed text.)
                            pushToast({
                              id: `property-both-names-${page.id}-${oldKey}`,
                              message: t('propertyBothNamesToast', { key: oldKey }),
                              tone: 'warning',
                              durationMs: 0,
                            });
                          }
                        }}
                        onDelete={(k) => deletePageProperty(page.id, k)}
                        onOpenLink={openLinkedTitle}
                      />
                    ))}
                  </div>
                ) : (
                  page.properties.map((prop) => (
                    <span key={prop.key} className="prop-pill prop-pill--readonly">
                      <span className="prop-pill__key">{prop.key}:</span>{' '}
                      <span>{prop.value}</span>
                    </span>
                  ))
                )}
              </>
            )}

            {!isReading ? (
              addingProp ? (
                <form
                  className="prop-inline-form"
                  data-testid="property-add-form"
                  onSubmit={(e) => void handleSaveProperty(e)}
                >
                  <input
                    type="text"
                    className="prop-inline-input"
                    placeholder={t('propertyKeyPlaceholder')}
                    aria-label={t('propertyKeyPlaceholder')}
                    value={propKeyDraft}
                    // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                    autoFocus
                    onChange={(e) => setPropKeyDraft(e.target.value)}
                  />
                  <select
                    className="bases-select"
                    aria-label={t('propertiesTypeLabel')}
                    value={propTypeDraft}
                    onChange={(e) => setPropTypeDraft(e.target.value)}
                  >
                    <option value="text">{t('propTypeText')}</option>
                    <option value="number">{t('propTypeNumber')}</option>
                    <option value="checkbox">{t('propTypeCheckbox')}</option>
                    <option value="date">{t('propTypeDate')}</option>
                    <option value="datetime">{t('propTypeDatetime')}</option>
                    <option value="list">{t('propTypeList')}</option>
                    <option value="tags">{t('propTypeTags')}</option>
                    <option value="aliases">{t('propTypeAliases')}</option>
                  </select>
                  {propTypeDraft === 'checkbox' ? (
                    <label className="prop-inline-check">
                      <input
                        type="checkbox"
                        aria-label={t('propertyValuePlaceholder')}
                        checked={propValueDraft.toLowerCase() === 'true'}
                        onChange={(e) => setPropValueDraft(e.target.checked ? 'true' : 'false')}
                      />
                    </label>
                  ) : (
                    <input
                      type={
                        propTypeDraft === 'number'
                          ? 'number'
                          : propTypeDraft === 'date'
                            ? 'date'
                            : propTypeDraft === 'datetime'
                              ? 'datetime-local'
                              : 'text'
                      }
                      className="prop-inline-input"
                      placeholder={t('propertyValuePlaceholder')}
                      aria-label={t('propertyValuePlaceholder')}
                      value={propValueDraft}
                      onChange={(e) => setPropValueDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Escape') {
                          setAddingProp(false);
                        }
                      }}
                    />
                  )}
                  <Button type="submit" variant="secondary" size="sm">
                    {t('propertySave')}
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    aria-label={t('close')}
                    onClick={() => setAddingProp(false)}
                    icon={<X size={13} />}
                  />
                </form>
              ) : (
                <>
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={<Plus size={13} />}
                    onClick={() => {
                      setEditingPropKey(null);
                      setPropKeyDraft('');
                      setPropValueDraft('');
                      setPropTypeDraft('text');
                      setAddingProp(true);
                    }}
                  >
                    {t('propertyAdd')}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={<SlidersHorizontal size={12} />}
                    onClick={() => setPropertiesModalOpen(true)}
                  >
                    {t('propertiesViewTitle')}
                  </Button>
                </>
              )
            ) : null}
          </div>
        </div>
        ) : null}

        {iconCoverPickerOpen && !isLockedEncryptedNote ? (
          <div
            ref={iconCoverPickerRef}
            className="page-visual-picker"
            data-testid="page-icon-cover-popover"
          >
            <div className="page-visual-picker__section">
              <div className="page-visual-picker__head">
                <span className="page-visual-picker__label">{t('pageIconLabel')}</span>
                {iconProp ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="page-icon-clear-btn"
                    onClick={() => void deletePageProperty(page.id, iconProp.key)}
                  >
                    {t('pageVisualRemove')}
                  </Button>
                ) : null}
              </div>
              <div className="page-visual-picker__icons">
                {ICON_PRESETS.map((glyph, idx) => (
                  <button
                    key={glyph}
                    type="button"
                    className={`page-visual-icon-btn ${iconProp?.value === glyph ? 'page-visual-icon-btn--active' : ''}`.trim()}
                    data-testid={`page-icon-preset-${idx}`}
                    onClick={() => void setPageProperty(page.id, iconProp?.key ?? 'icon', glyph)}
                  >
                    {glyph}
                  </button>
                ))}
                <form
                  className="page-visual-custom-icon"
                  onSubmit={(e) => {
                    e.preventDefault();
                    const trimmed = customIconDraft.trim();
                    if (!trimmed) return;
                    void setPageProperty(page.id, iconProp?.key ?? 'icon', trimmed);
                    setCustomIconDraft('');
                  }}
                >
                  <input
                    type="text"
                    className="prop-inline-input"
                    placeholder={t('pageIconCustomPlaceholder')}
                    aria-label={t('pageIconCustomPlaceholder')}
                    value={customIconDraft}
                    onChange={(e) => setCustomIconDraft(e.target.value)}
                  />
                  <Button type="submit" variant="secondary" size="sm">
                    {t('propertySave')}
                  </Button>
                </form>
              </div>
            </div>

            <div className="page-visual-picker__section">
              <div className="page-visual-picker__head">
                <span className="page-visual-picker__label">{t('pageCoverLabel')}</span>
                {coverProp ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="page-cover-clear-btn"
                    onClick={() => void deletePageProperty(page.id, coverProp.key)}
                  >
                    {t('pageVisualRemove')}
                  </Button>
                ) : null}
              </div>

              <div
                className="b-segmented"
                role="tablist"
                aria-label={t('pageCoverTabsAria')}
                style={{ marginBottom: 8 }}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={coverPickerTab === 'gradients'}
                  className={`b-segmented__item${coverPickerTab === 'gradients' ? ' b-segmented__item--active' : ''}`}
                  data-testid="page-cover-tab-gradients"
                  onClick={() => setCoverPickerTab('gradients')}
                >
                  {t('pageCoverTabGradients')}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={coverPickerTab === 'vault'}
                  className={`b-segmented__item${coverPickerTab === 'vault' ? ' b-segmented__item--active' : ''}`}
                  data-testid="page-cover-tab-vault"
                  onClick={() => setCoverPickerTab('vault')}
                >
                  {t('pageCoverTabVault')}
                </button>
              </div>

              {coverPickerTab === 'gradients' ? (
                <div className="page-visual-picker__covers" role="tabpanel">
                  {COVER_PRESETS.map((preset) => (
                    <button
                      key={preset.id}
                      type="button"
                      className={`page-visual-cover-btn ${coverProp?.value === preset.value ? 'page-visual-cover-btn--active' : ''}`.trim()}
                      style={{ background: preset.gradient }}
                      aria-label={preset.id}
                      data-testid={`page-cover-preset-${preset.id}`}
                      onClick={() =>
                        void setPageProperty(page.id, coverProp?.key ?? 'cover', preset.value)
                      }
                    />
                  ))}
                </div>
              ) : (
                <div
                  className="pcv-panel"
                  role="tabpanel"
                  data-testid="page-cover-vault-panel"
                >
                  <input
                    type="search"
                    className="b-field b-field--capsule pcv-search"
                    data-testid="page-cover-vault-search"
                    placeholder={t('pageCoverVaultSearch')}
                    aria-label={t('pageCoverVaultSearch')}
                    value={coverVaultSearch}
                    onChange={(e) => setCoverVaultSearch(e.target.value)}
                  />
                  {filteredVaultImages.length === 0 ? (
                    <div className="rbv-empty" data-testid="page-cover-vault-empty">
                      <span>
                        {coverVaultSearch.trim()
                          ? t('pageCoverVaultNoMatch', { query: coverVaultSearch.trim() })
                          : t('pageCoverVaultEmpty')}
                      </span>{' '}
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        data-testid="page-cover-vault-add"
                        onClick={() => void navigate({ destination: 'attachments' })}
                      >
                        {t('pageCoverVaultAdd')}
                      </Button>
                    </div>
                  ) : (
                    <div
                      className="pcv-grid"
                      role="listbox"
                      aria-label={t('pageCoverVaultGridAria')}
                      data-testid="page-cover-vault-grid"
                    >
                      {filteredVaultImages.map((img, idx) => {
                        const targetValue = `[[${img.path}]]`;
                        const selected =
                          coverProp?.value === targetValue || coverImageTarget === img.path;
                        const thumbUrl = resolveVaultAssetUrl(img.path) ?? '';
                        return (
                          <button
                            key={img.path}
                            type="button"
                            role="option"
                            aria-selected={selected}
                            aria-label={img.name}
                            className="pcv-thumb"
                            data-testid={`page-cover-vault-image-${idx}`}
                            onClick={() =>
                              void setPageProperty(page.id, coverProp?.key ?? 'cover', targetValue)
                            }
                          >
                            <img src={thumbUrl} alt={img.name} loading="lazy" />
                            {selected ? (
                              <span className="pcv-thumb__check" aria-hidden="true">
                                <Check size={10} />
                              </span>
                            ) : null}
                          </button>
                        );
                      })}
                    </div>
                  )}
                  {coverImageTarget ? (
                    <div className="pcv-foot">
                      <span className="voice-meta">
                        {t('pageCoverVaultSelected', { name: coverImageTarget })}
                      </span>
                    </div>
                  ) : null}
                </div>
              )}
            </div>
          </div>
        ) : null}

        {splitPickerOpen && !isSplitPane && splitViewShown ? (
          <div
            ref={splitPickerRef}
            className="split-view-picker"
            data-testid="split-view-picker"
          >
            <div className="split-view-picker__head">
              <span>{t('splitViewPickerTitle')}</span>
              {splitPageId ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="split-picker-close-active"
                  onClick={() => {
                    closeSplitPane();
                    setSplitPickerOpen(false);
                  }}
                >
                  {t('splitPaneClose')}
                </Button>
              ) : null}
            </div>
            <div className="split-view-picker__list">
              {allVaultPages
                .filter((p) => p.id !== page.id)
                .map((candidate) => (
                  <button
                    key={candidate.id}
                    type="button"
                    className={`split-view-picker__item ${splitPageId === candidate.id ? 'split-view-picker__item--active' : ''}`.trim()}
                    data-testid={`split-pick-page-${candidate.id}`}
                    onClick={() => {
                      void openInSplitPane(candidate.id);
                      setSplitPickerOpen(false);
                    }}
                  >
                    <span>{candidate.title}</span>
                    <span className="voice-meta">{candidate.folderName}</span>
                  </button>
                ))}
            </div>
          </div>
        ) : null}

        {compact && vimModeEnabled && editorView !== 'source' ? (
          <div className="page-stats-bar">
            <span className="page-vim-pill voice-meta" data-testid="page-vim-pill">
              <Terminal size={12} aria-hidden="true" />
              <span>VIM · {vimStatusText}</span>
            </span>
          </div>
        ) : null}

        {savingTemplate ? (
          <form
            className="save-template-bar"
            data-testid="save-template-form"
            onSubmit={(e) => void handleSaveAsTemplate(e)}
          >
            <input
              type="text"
              className="b-field"
              data-testid="save-template-input"
              aria-label={t('lifecycleTemplatesSaveTitle')}
              placeholder={t('lifecycleTemplatesSavePlaceholder')}
              value={templateNameDraft}
              onChange={(e) => setTemplateNameDraft(e.target.value)}
            />
            <Button
              type="submit"
              variant="primary"
              size="sm"
              disabled={!templateNameDraft.trim()}
              data-testid="save-template-confirm-btn"
            >
              {t('lifecycleTemplatesSaveConfirm')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setSavingTemplate(false)}
            >
              {t('close')}
            </Button>
          </form>
        ) : null}
        {isUnlockedEncryptedNote ? (
          <div className="enc-banner" data-testid="encrypted-note-unlocked-banner">
            <div className="enc-banner__copy">
              <Chip kind="accent" icon={<ShieldCheck size={13} />}>
                {t('encBadgeEncrypted')}
              </Chip>
              <span className="voice-meta">{t('encUnlockedBanner')}</span>
            </div>
            <div className="enc-banner__actions">
              <Button
                variant="secondary"
                size="sm"
                icon={<Lock size={13} />}
                data-testid="page-lock-note-btn"
                onClick={() => {
                  void lockEncryptedNote(page.id).catch((err) => {
                    pushToast({
                      id: `page-lock-err-${Date.now()}`,
                      message: err instanceof Error ? err.message : String(err),
                      tone: 'danger',
                    });
                  });
                }}
              >
                {t('encLockNoteButton')}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                icon={<KeyRound size={13} />}
                data-testid="page-encrypt-inline-btn"
                onClick={() => setEncModalMode('encrypt-inline')}
              >
                {t('encModalEncryptInlineTab')}
              </Button>
              <Button
                variant="danger"
                size="sm"
                icon={<Unlock size={13} />}
                data-testid="page-decrypt-note-btn"
                onClick={() => setEncModalMode('decrypt-note')}
              >
                {t('encDecryptPermanentlyButton')}
              </Button>
            </div>
          </div>
        ) : null}
        <ExtensionSlot slot="page.header" pagePath={page.id} />
        </ExtensionWrapSlot>
      </div>

      {findBarOpen && !isLockedEncryptedNote ? (
        <FindBar
          query={findQuery}
          replaceText={replaceQuery}
          caseSensitive={findCaseSensitive}
          useRegex={findRegex}
          wholeWord={findWholeWord}
          matchCount={inFileMatches.length}
          activeMatchIndex={Math.max(0, activeMatchIndex)}
          focusSignal={findFocusSignal}
          onChangeQuery={(value) => {
            setFindQuery(value);
            setFindMatchIdx(0);
          }}
          onChangeReplace={setReplaceQuery}
          onToggleCase={() => setFindCaseSensitive((v) => !v)}
          onToggleRegex={() => setFindRegex((v) => !v)}
          onToggleWholeWord={() => setFindWholeWord((v) => !v)}
          onPrev={() =>
            setFindMatchIdx((i) =>
              inFileMatches.length > 0
                ? (i - 1 + inFileMatches.length) % inFileMatches.length
                : 0,
            )
          }
          onNext={() =>
            setFindMatchIdx((i) =>
              inFileMatches.length > 0 ? (i + 1) % inFileMatches.length : 0,
            )
          }
          onReplaceOne={() => void handleReplaceOneInFile()}
          onReplaceAll={() => void handleReplaceAllInFile()}
          onClose={() => setFindBarOpen(false)}
        />
      ) : null}

      {isLockedEncryptedNote ? (
        <section className="enc-lock-card" data-testid="encrypted-note-lock-card">
          <div className="enc-lock-card__head">
            <span className="enc-lock-card__emblem" aria-hidden="true">
              <Lock size={22} />
            </span>
            <Chip kind="accent" icon={<ShieldCheck size={13} />}>
              {t('encBadgeEncrypted')}
            </Chip>
          </div>
          <h2 className="enc-lock-card__title">{t('encLockedTitle')}</h2>
          <p className="enc-lock-card__subtitle voice-meta">{t('encLockedSubtitle')}</p>
          {page.encryptionHint ? (
            <p className="enc-lock-card__hint voice-meta" data-testid="encrypted-note-hint">
              {t('lockHintPrefix', { hint: page.encryptionHint })}
            </p>
          ) : null}
          <form className="enc-lock-card__form" onSubmit={(e) => void handleUnlockEncryptedNote(e)}>
            <input
              type="password"
              className="b-field"
              aria-label={t('encPasswordLabel')}
              placeholder={t('encPasswordPlaceholder')}
              data-testid="encrypted-note-unlock-input"
              autoComplete="current-password"
              value={unlockPassword}
              onChange={(e) => {
                setUnlockPassword(e.target.value);
                if (unlockError) setUnlockError(null);
              }}
            />
            {unlockError ? (
              <div
                className="lock-form__error"
                role="alert"
                data-testid="encrypted-note-unlock-error"
              >
                <AlertCircle size={14} aria-hidden="true" />
                <span>{unlockError}</span>
              </div>
            ) : null}
            <Button
              type="submit"
              variant="primary"
              loading={unlockingNote}
              disabled={!unlockPassword}
              icon={<Unlock size={15} />}
              data-testid="encrypted-note-unlock-btn"
            >
              {t('encUnlockNoteButton')}
            </Button>
          </form>
        </section>
      ) : editorView === 'outline' ? (
        <>
          <BlockOutliner
            pageId={page.id}
            pageTitle={page.title}
            blocks={blocksWithoutTitle}
            documentMode={page.mode === 'document'}
            secret={isEncryptedNote}
            enableCanvasSpacer
            focusFirstTrigger={focusFirstBlockTick}
            onOpenLink={openLinkedTitle}
            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
            onClickTick={handleTickClick}
            onEncryptSelection={!isSplitPane ? handleSelectionEncrypt : undefined}
            onCommentSelection={!isSplitPane ? handleSelectionComment : undefined}
            onAskAiSelection={handleSelectionAskAi}
            findQuery={activeSearchQuery}
            findOptions={activeSearchOptions}
            activeFindGlobalIndex={activeMatchIndex}
            onOpenQrForText={() => setQrOpen(true)}
            onSpellCountChange={setSpellMisspellingCount}
            onVimCursorChange={(pos) =>
              setVimCursor((prev) =>
                prev.line === pos.line && prev.column === pos.column ? prev : pos,
              )
            }
            onRequestVimPrompt={(kind) => setVimPromptKind(kind)}
            richBlocks={activeRich}
            onRichBlocksReload={isSplitPane ? reloadSplitPaneMeta : undefined}
            inlineCalcs={activeRich?.inlineCalcs}
            onOpenPage={openPageWithOrigin}
            onOpenImage={openImageInLightbox}
            resolveAssetUrl={resolveVaultAssetUrl}
            footnotes={noteFootnotes.defMap}
            refLinks={noteRefLinks}
            onClickFootnote={scrollToFootnote}
            onImageHandleChange={handleOutlinerImageHandleChange}
          />

          {(() => {
            const inlineRichKeys = collectInlineRichKeys(page.blocks, activeRich);
            return hasRichBlocks(activeRich, false, inlineRichKeys) ? (
              <div className="page-rich-region">
                <RichPageBlocks
                  richBlocks={activeRich}
                  pageId={page.id}
                  onOpenPage={openPageWithOrigin}
                  compact={compact || focusMode}
                  excludeKeys={inlineRichKeys}
                  onRichBlocksReload={isSplitPane ? reloadSplitPaneMeta : undefined}
                />
              </div>
            ) : null;
          })()}
        </>
      ) : editorView === 'source' ? (
        <>
          <div className="page-source-region" style={{ position: 'relative' }}>
            {selectedSourceText.trim().length > 0 ? (
              <SelectionToolbar
                selectedText={selectedSourceText}
                onFormat={handleSourceFormat}
                onEncryptInline={!isSplitPane ? handleSelectionEncrypt : undefined}
                onComment={!isSplitPane ? handleSelectionComment : undefined}
                onAskAi={handleSelectionAskAi}
              />
            ) : null}
            <div
              className={`source-editor-wrap${sourceFileDragOver ? ' source-editor-wrap--file-drag-over' : ''}`}
              data-file-drag-over={sourceFileDragOver ? 'true' : undefined}
              onDragOver={handleSourceDragOver}
              onDragLeave={handleSourceDragLeave}
              onDrop={handleSourceDrop}
            >
              <pre
                ref={sourceHighlightRef}
                className="source-highlight"
                aria-hidden="true"
                data-testid="source-highlight"
              >
                {buildHighlightedSegments(
                  sourceDraft,
                  activeSearchQuery
                    ? findMatchesInText(sourceDraft, activeSearchQuery, activeSearchOptions)
                    : [],
                  activeMatchIndex,
                ).map((seg, idx) =>
                  seg.findKind !== 'none' ? (
                    <mark
                      key={`sh-${idx}`}
                      className={`${seg.className} ${seg.findKind === 'active' ? 'find-mark find-mark--active' : 'find-mark'}`}
                      data-testid={seg.findKind === 'active' ? 'find-mark-active' : 'find-mark'}
                    >
                      {seg.text}
                    </mark>
                  ) : (
                    <span key={`sh-${idx}`} className={seg.className}>
                      {seg.text}
                    </span>
                  ),
                )}
              </pre>
              <textarea
                ref={sourceTextareaRef}
                className="page-source-editor source-editor--highlighted"
                data-testid="source-editor"
                aria-label={t('pageSourceAria')}
                value={sourceDraft}
                onCompositionStart={sourceComposition.onCompositionStart}
                onCompositionEnd={sourceComposition.onCompositionEnd}
                onKeyDown={handleSourceKeyDown}
                onPaste={handleSourcePaste}
                onScroll={() => {
                  if (sourceScrollRafRef.current !== null) return;
                  sourceScrollRafRef.current = window.requestAnimationFrame(() => {
                    sourceScrollRafRef.current = null;
                    const ta = sourceTextareaRef.current;
                    const hi = sourceHighlightRef.current;
                    if (ta && hi) {
                      hi.scrollTop = ta.scrollTop;
                      hi.scrollLeft = ta.scrollLeft;
                    }
                  });
                }}
                onSelect={(e) => {
                  syncSourceSelection(e.currentTarget);
                  const pos = offsetToVimPosition(
                    e.currentTarget.value,
                    e.currentTarget.selectionStart ?? 0,
                  );
                  setVimCursor(pos);
                }}
                onMouseUp={(e) => syncSourceSelection(e.currentTarget)}
                onKeyUp={(e) => syncSourceSelection(e.currentTarget)}
                onChange={(e) => {
                  const prev = sourceSessionRef.current.draft;
                  const val = e.target.value;
                  const el = e.target;
                  const wasPaste = sourceJustPastedRef.current;
                  sourceJustPastedRef.current = false;
                  const undoTop =
                    sourceInputRuleUndoRef.current[sourceInputRuleUndoRef.current.length - 1];
                  if (undoTop && val !== undoTop.textAfter) {
                    sourceInputRuleUndoRef.current = [];
                  }
                  const cursor = el.selectionStart ?? val.length;
                  sourceEditLog.note(prev, val, (el.selectionEnd ?? cursor) === cursor ? cursor : null);
                  updateSourceDraft(val);
                  syncSourceSelection(el);

                  if (!wasPaste && !isComposingSource && cursor > 0 && val.length === prev.length + 1) {
                    const ch = val[cursor - 1]!;
                    const store = useAppStore.getState();
                    const extRules = store.restrictedMode
                      ? undefined
                      : store.extensionOverlay?.inputRules;
                    if (shouldCheckInputRule(ch, val, cursor, extRules)) {
                      const mark = sourceEditLog.open();
                      void store.evaluateInputRule(val, cursor, true).then((hit) => {
                        const ta = sourceTextareaRef.current;
                        const current = ta ? ta.value : null;
                        if (!hit?.matched) {
                          sourceEditLog.close(mark);
                          return;
                        }
                        const span =
                          current !== null
                            ? sourceEditLog.locate(mark, { from: hit.from, to: hit.to }, current)
                            : null;
                        sourceEditLog.close(mark);
                        if (!ta || current === null || !span) return;
                        const selStart = ta.selectionStart ?? current.length;
                        const next = replaceSpan(current, span, hit.replace, {
                          start: selStart,
                          end: ta.selectionEnd ?? selStart,
                        });
                        if (next.text === current) return;
                        const direction = ta.selectionDirection;
                        flushSync(() => {
                          updateSourceDraft(next.text);
                        });
                        const input = sourceTextareaRef.current;
                        if (!input || input.value !== next.text) return;
                        sourceInputRuleUndoRef.current.push({
                          textBefore: current,
                          textAfter: next.text,
                          caretBefore: selStart,
                        });
                        if (sourceInputRuleUndoRef.current.length > 16) {
                          sourceInputRuleUndoRef.current.shift();
                        }
                        sourceEditLog.note(current, next.text, null, {
                          start: span.from,
                          removed: span.to - span.from,
                          inserted: hit.replace.length,
                        });
                        input.setSelectionRange(next.start, next.end, direction ?? undefined);
                        syncSourceSelection(input);
                      });
                    }
                  }
                }}
              />
            </div>
            <div className="page-source-actions">
              <Button variant="primary" onClick={() => void handleSaveSource()}>
                {t('saveSource')}
              </Button>
              {savedFlag ? (
                <span className="page-source-saved">
                  <Check size={14} />
                  {t('savedLabel')}
                </span>
              ) : null}
            </div>
          </div>

          {hasRichBlocks(activeRich) ? (
            <div className="page-rich-region">
              <RichPageBlocks
                richBlocks={activeRich}
                pageId={page.id}
                onOpenPage={openPageWithOrigin}
                compact={compact || focusMode}
                onRichBlocksReload={isSplitPane ? reloadSplitPaneMeta : undefined}
              />
            </div>
          ) : null}
        </>
      ) : (
        <div
          role="presentation"
          ref={readingBodyRef}
          className="page-reading-body"
          data-testid="page-reading-view"
          onMouseUp={syncReadingSelection}
          onKeyUp={syncReadingSelection}
        >
          {readingSelection ? (
            <SelectionToolbar
              variant="reading"
              canFormat={false}
              selectedText={readingSelection}
              onEncryptInline={!isSplitPane ? handleSelectionEncrypt : undefined}
              onComment={!isSplitPane ? handleReadingSelectionComment : undefined}
              onAskAi={handleSelectionAskAi}
            />
          ) : null}
          {readingBlocks.length === 0 && !hasRichBlocks(activeRich, true, readingRichKeys) ? (
            <p className="rich-empty">{t('readingModeEmpty')}</p>
          ) : (
            <>
              <div className="reading-blocks">
                {(() => {
                  const rendered: ReactNode[] = [];
                  let idx = 0;
                  while (idx < readingBlocks.length) {
                    const block = readingBlocks[idx]!;
                    const text = applyInlineCalcResults(block.text, inlineCalcs);
                    const trimmed = text.trim();
                    if (!trimmed) {
                      idx += 1;
                      continue;
                    }

                    // Skip raw footnote definition lines (rendered in the Footnotes section below)
                    if (/^\[\^[^\s\]^:]+\]:/.test(trimmed)) {
                      idx += 1;
                      continue;
                    }
                    // Skip reference-link definitions `[id]: https://...`
                    if (/^\[[^\]^][^\]]*\]:\s*<?\S+/.test(trimmed)) {
                      idx += 1;
                      continue;
                    }

                    // Rich blocks (code, math, callouts, tables, calc, queries, diagrams,
                    // charts, transclusions) render in place, never as raw Markdown.
                    const detected = readingRich.get(block.id);
                    if (detected) {
                      const richNode = renderReadingRichBlock(block, detected);
                      if (richNode) rendered.push(richNode);
                      idx += 1;
                      continue;
                    }

                    // Headings H1–H6 with deterministic anchor IDs
                    const headingMatch = /^(#{1,6})\s+(.+)$/.exec(trimmed);
                    if (headingMatch) {
                      const level = headingMatch[1]!.length;
                      const headingText = headingMatch[2]!;
                      const headingAnchor = `heading-${slugifyHeading(headingText)}`;
                      const inlineNode = (
                        <InlineMarkdown
                          text={headingText}
                          flashcardDeck={pageIsFlashcardDeck || textHasFlashcardTag(headingText)}
                          onOpenLink={openLinkedTitle}
                          onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                          onOpenImage={openImageInLightbox}
                          resolveAssetUrl={resolveVaultAssetUrl}
                          onClickFootnote={scrollToFootnote}
                          footnotes={noteFootnotes.defMap}
                          refLinks={noteRefLinks}
                          findQuery={activeSearchQuery}
                          findOptions={activeSearchOptions}
                        />
                      );
                      const HeadingTag = `h${level}` as 'h1' | 'h2' | 'h3' | 'h4' | 'h5' | 'h6';
                      rendered.push(
                        <HeadingTag
                          key={block.id}
                          id={headingAnchor}
                          className={`reading-heading reading-heading--h${level}`}
                        >
                          {inlineNode}
                        </HeadingTag>,
                      );
                      idx += 1;
                      continue;
                    }

                    // Horizontal rules (`---`, `***`, `___`)
                    if (/^(?:---+|\*\*\*+|___+)$/.test(trimmed)) {
                      rendered.push(<hr key={block.id} className="reading-rule" />);
                      idx += 1;
                      continue;
                    }

                    // Blockquotes & Obsidian Callouts (`> [!type]+/- Title`)
                    if (trimmed.startsWith('>')) {
                      const quoteDepth = trimmed.match(/^>+/)?.[0].length ?? 1;
                      const quoteText = trimmed
                        .split('\n')
                        .map((line) => line.replace(/^\s*>+\s?/, ''))
                        .join('\n');
                      rendered.push(
                        <blockquote
                          key={block.id}
                          className="reading-quote"
                          style={quoteDepth > 1 ? { marginLeft: (quoteDepth - 1) * 16 } : undefined}
                        >
                          <InlineMarkdown
                            text={quoteText}
                            flashcardDeck={pageIsFlashcardDeck || textHasFlashcardTag(quoteText)}
                            onOpenLink={openLinkedTitle}
                            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                            onOpenImage={openImageInLightbox}
                            resolveAssetUrl={resolveVaultAssetUrl}
                            onClickFootnote={scrollToFootnote}
                            footnotes={noteFootnotes.defMap}
                            refLinks={noteRefLinks}
                          findQuery={activeSearchQuery}
                          findOptions={activeSearchOptions}
                          />
                        </blockquote>,
                      );
                      idx += 1;
                      continue;
                    }

                    // Ordered list items (`1. item`, `2) item`)
                    const orderedMatch = /^(\d+[.)])\s+(.+)$/.exec(trimmed);
                    if (orderedMatch && !block.isTask) {
                      rendered.push(
                        <div
                          key={block.id}
                          className="reading-ordered-item"
                          style={block.indent > 0 ? { paddingLeft: block.indent * 20 } : undefined}
                        >
                          <span className="reading-ordered-item__num">{orderedMatch[1]}</span>
                          <span>
                            <InlineMarkdown
                              text={orderedMatch[2]!}
                              flashcardDeck={
                                pageIsFlashcardDeck || textHasFlashcardTag(orderedMatch[2]!)
                              }
                              onOpenLink={openLinkedTitle}
                              onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                              onOpenImage={openImageInLightbox}
                              resolveAssetUrl={resolveVaultAssetUrl}
                              onClickFootnote={scrollToFootnote}
                              footnotes={noteFootnotes.defMap}
                              refLinks={noteRefLinks}
                          findQuery={activeSearchQuery}
                          findOptions={activeSearchOptions}
                            />
                          </span>
                        </div>,
                      );
                      idx += 1;
                      continue;
                    }

                    if (block.isTask) {
                      const taskState = readingTaskState(block);
                      rendered.push(
                        <div
                          key={block.id}
                          className="reading-task"
                          data-testid={`reading-task-${block.id}`}
                          data-task-state={taskState}
                          style={{ paddingLeft: block.indent * 20 }}
                        >
                          <span
                            className="reading-task__icon"
                            role="img"
                            aria-label={t(READING_TASK_LABEL_KEYS[taskState])}
                            title={t(READING_TASK_LABEL_KEYS[taskState])}
                          >
                            {renderTaskStateGlyph(taskState === 'deferred' ? 'later' : taskState)}
                          </span>
                          <span
                            className={
                              taskState === 'done' || taskState === 'cancelled'
                                ? 'reading-task__done'
                                : undefined
                            }
                          >
                            {/* The tokens the chips stand for are not shown twice (as the
                                outliner's), never as the note's raw emoji and dates. */}
                            <InlineMarkdown
                              text={taskDisplayText(block, trimmed)}
                              flashcardDeck={pageIsFlashcardDeck || textHasFlashcardTag(trimmed)}
                              onOpenLink={openLinkedTitle}
                              onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                              onOpenImage={openImageInLightbox}
                              resolveAssetUrl={resolveVaultAssetUrl}
                              onClickFootnote={scrollToFootnote}
                              footnotes={noteFootnotes.defMap}
                              refLinks={noteRefLinks}
                          findQuery={activeSearchQuery}
                          findOptions={activeSearchOptions}
                            />
                          </span>
                          <ReadOnlyTaskChips block={block} />
                        </div>,
                      );
                      idx += 1;
                      continue;
                    }

                    rendered.push(
                      <p
                        key={block.id}
                        className={
                          block.indent > 0
                            ? 'reading-paragraph reading-paragraph--nested'
                            : 'reading-paragraph'
                        }
                        style={block.indent > 0 ? { paddingLeft: block.indent * 20 } : undefined}
                      >
                        <InlineMarkdown
                          text={trimmed}
                          flashcardDeck={pageIsFlashcardDeck || textHasFlashcardTag(trimmed)}
                          onOpenLink={openLinkedTitle}
                          onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                          onOpenImage={openImageInLightbox}
                          resolveAssetUrl={resolveVaultAssetUrl}
                          onClickFootnote={scrollToFootnote}
                          footnotes={noteFootnotes.defMap}
                          refLinks={noteRefLinks}
                          findQuery={activeSearchQuery}
                          findOptions={activeSearchOptions}
                        />
                      </p>,
                    );
                    idx += 1;
                  }
                  return rendered.map(markReadingBlock);
                })()}
              </div>

              {noteFootnotes.definitions.length > 0 ? (
                <section className="reading-footnotes" data-testid="reading-footnotes">
                  <hr className="reading-rule" />
                  <ol className="reading-footnotes__list">
                    {noteFootnotes.definitions.map((fn) => (
                      <li key={fn.id} id={`ofm-fn-${fn.id}`} className="reading-footnotes__item">
                        <span className="b-footnote-def b-footnote-def--reading">
                          <span className="reading-footnotes__body b-footnote-def__body">
                            <InlineMarkdown
                              text={fn.text}
                              flashcardDeck={pageIsFlashcardDeck || textHasFlashcardTag(fn.text)}
                              onOpenLink={openLinkedTitle}
                              onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                              onOpenImage={openImageInLightbox}
                              resolveAssetUrl={resolveVaultAssetUrl}
                              refLinks={noteRefLinks}
                              findQuery={activeSearchQuery}
                              findOptions={activeSearchOptions}
                            />
                          </span>
                          <button
                            type="button"
                            className="b-footnote-def__back"
                            data-testid={`reading-footnote-back-${fn.id}`}
                            aria-label={`↩ ${fn.id}`}
                            title={`↩ ${fn.id}`}
                            onClick={() => scrollBackToFootnoteRef(fn.id)}
                          >
                            ↩
                          </button>
                        </span>
                      </li>
                    ))}
                  </ol>
                </section>
              ) : null}

              {hasRichBlocks(activeRich, true, readingRichKeys) ? (
                <RichPageBlocks
                  richBlocks={activeRich}
                  pageId={page.id}
                  onOpenPage={openPageWithOrigin}
                  showPlainTables
                  compact={compact || focusMode}
                  excludeKeys={readingRichKeys}
                  onRichBlocksReload={isSplitPane ? reloadSplitPaneMeta : undefined}
                />
              ) : null}
            </>
          )}
        </div>
      )}

      {inlineSpans.length > 0 ? (
        <section className="enc-inline-panel" data-testid="inline-encrypted-spans-panel">
          <div className="enc-inline-panel__header">
            <KeyRound size={15} aria-hidden="true" />
            <span>{t('encInlinePanelTitle', { count: inlineSpans.length })}</span>
          </div>
          <div className="enc-inline-panel__list">
            {inlineSpans.map((span) => (
              <div
                key={`${page.id}-span-${span.index}`}
                className="enc-inline-card"
                data-testid={`inline-span-card-${span.index}`}
              >
                <div className="enc-inline-card__head">
                  <span className="enc-inline-card__label">
                    <Lock size={13} aria-hidden="true" />
                    <span>{t('encInlineLockedLabel', { version: span.version })}</span>
                  </span>
                  <div className="enc-inline-card__badges">
                    <Badge kind="accent">{span.version}</Badge>
                    {span.hint ? (
                      <span className="voice-meta">
                        {t('lockHintPrefix', { hint: span.hint })}
                      </span>
                    ) : null}
                  </div>
                </div>

                {span.decryptedText !== undefined ? (
                  <div className="enc-inline-card__revealed">
                    <p
                      className="enc-inline-card__plaintext"
                      data-testid={`inline-span-revealed-${span.index}`}
                    >
                      {span.decryptedText}
                    </p>
                    <Button
                      type="button"
                      variant="danger"
                      size="sm"
                      loading={inlineBusyIndex === span.index}
                      icon={<Unlock size={13} />}
                      data-testid={`inline-span-permanent-${span.index}`}
                      onClick={() => void handleDecryptInline(span.index, true)}
                    >
                      {t('encInlineDecryptInPlaceButton')}
                    </Button>
                  </div>
                ) : (
                  <div className="enc-inline-card__unlock">
                    <input
                      type="password"
                      className="b-field"
                      aria-label={t('encPasswordLabel')}
                      placeholder={t('encPasswordPlaceholder')}
                      data-testid={`inline-span-password-${span.index}`}
                      value={inlinePasswords[span.index] ?? ''}
                      onChange={(e) => {
                        const value = e.target.value;
                        setInlinePasswords((prev) => ({ ...prev, [span.index]: value }));
                      }}
                    />
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      loading={inlineBusyIndex === span.index}
                      icon={<Eye size={13} />}
                      data-testid={`inline-span-reveal-${span.index}`}
                      onClick={() => void handleDecryptInline(span.index, false)}
                    >
                      {t('encInlineRevealButton')}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      loading={inlineBusyIndex === span.index}
                      icon={<Unlock size={13} />}
                      data-testid={`inline-span-permanent-${span.index}`}
                      onClick={() => void handleDecryptInline(span.index, true)}
                    >
                      {t('encInlineDecryptInPlaceButton')}
                    </Button>
                  </div>
                )}

                {inlineErrors[span.index] ? (
                  <div
                    className="lock-form__error"
                    role="alert"
                    data-testid={`inline-span-error-${span.index}`}
                  >
                    <AlertCircle size={14} aria-hidden="true" />
                    <span>{inlineErrors[span.index]}</span>
                  </div>
                ) : null}
              </div>
            ))}
          </div>
        </section>
      ) : null}

      {vimModeEnabled && !isLockedEncryptedNote ? (
        <VimStatusBar
          mode={vimMode}
          promptKind={vimPromptKind}
          message={vimMessage}
          messageError={vimMessageError}
          line={vimCursor.line}
          column={vimCursor.column}
          searchMatchIndex={Math.max(0, activeMatchIndex)}
          searchMatchCount={vimSearchPattern ? inFileMatches.length : 0}
          onPromptChange={(kind, value) => {
            if (kind === 'search') {
              setVimSearchPattern(value);
              setVimSearchMatchIdx(0);
            }
          }}
          onSubmitEx={(cmd) => void handleVimSubmitEx(cmd)}
          onSubmitSearch={handleVimSubmitSearch}
          onCancelPrompt={() => setVimPromptKind(null)}
        />
      ) : null}

      {!isSplitPane && activePageBacklinks.linked.length > 0 ? (
        <section className="in-doc-backlinks" data-testid="in-doc-backlinks">
          <button
            type="button"
            className="in-doc-backlinks__toggle"
            onClick={() => setInDocBacklinksOpen((v) => !v)}
          >
            <span>{t('linkedReferences')} ({activePageBacklinks.linked.length})</span>
            <span>{inDocBacklinksOpen ? '▾' : '▸'}</span>
          </button>
          {inDocBacklinksOpen ? (
            <div className="in-doc-backlinks__list">
              {activePageBacklinks.linked.map((ref) => (
                <button
                  key={`doc-bl-${ref.pageId}-${ref.blockId}`}
                  type="button"
                  className="inspector-link-card"
                  onClick={() => openPageWithOrigin(ref.pageId)}
                >
                  <strong>{ref.pageTitle}</strong>
                  <span className="voice-meta">{ref.snippet}</span>
                </button>
              ))}
            </div>
          ) : null}
        </section>
      ) : null}

      <ExtensionWrapSlot
        slot="page.footer"
        params={{
          page: page.id,
          pageId: page.id,
          title: page.title,
          compact,
          words: pageStats?.words ?? 0,
        }}
      >
        {!compact && pageStats ? (
          <footer className="page-footer-bar" data-testid="page-footer-bar">
            <button
              type="button"
              className="page-stats-pill voice-meta"
              data-testid="page-stats-pill"
              title={pageStatsTooltip}
              onClick={() => void openMaintenanceTab('stats')}
            >
              <BarChart3 size={13} aria-hidden="true" />
              <span>
                {t('lifecycleStatsPagePill', {
                  words: tp('countWords', pageStats.words),
                  chars: tp('countChars', pageStats.characters),
                  minutes: pageStats.readingMinutes,
                })}
              </span>
            </button>
          </footer>
        ) : null}
        <ExtensionSlot slot="page.footer" pagePath={page.id} />
      </ExtensionWrapSlot>

      {!isSplitPane ? (
        <>
          <PropertiesModal
            open={propertiesModalOpen}
            onClose={() => setPropertiesModalOpen(false)}
          />
          <NoteComposerModal
            open={composerModalOpen && !isEncryptedNote}
            sourcePageId={page.id}
            initialSelection={selectedSourceText || readingSelection}
            onClose={() => setComposerModalOpen(false)}
          />
          <SlidesModal
            open={slidesModalOpen}
            title={page.title || t('untitledPage')}
            markdown={sourceDraft}
            onClose={() => setSlidesModalOpen(false)}
          />
          <AudioRecorderModal
            open={audioRecorderOpen}
            pageId={page.id}
            onSaved={(md) => void handleInsertMarkdownSnippet(md)}
            onClose={() => setAudioRecorderOpen(false)}
          />
          <TableEditorModal
            open={tableEditorOpen && !isPageLocked}
            page={page}
            onInsert={(md) => void handleInsertMarkdownSnippet(md)}
            onClose={() => setTableEditorOpen(false)}
          />
          <PageHistoryModal
            open={historyOpen}
            pageId={page.id}
            pageTitle={page.title || t('untitledPage')}
            onClose={() => setHistoryOpen(false)}
          />
          <PageQrModal
            open={qrOpen}
            pageId={page.id}
            pageTitle={page.title || t('untitledPage')}
            onClose={() => setQrOpen(false)}
          />
          <ContentExportDialog
            open={exportOpen}
            pageId={page.id}
            pageTitle={page.title || t('untitledPage')}
            onClose={() => setExportOpen(false)}
          />
          <NoteEncryptionModal
            open={encModalMode !== null}
            mode={encModalMode ?? 'encrypt-note'}
            pageId={page.id}
            pageTitle={page.title || t('untitledPage')}
            isEncryptedNote={isEncryptedNote}
            initialInlineText={encModalInitialText}
            onClose={() => {
              setEncModalMode(null);
              setEncModalInitialText('');
            }}
          />
        </>
      ) : null}

      {lightboxState ? (
        <ImageLightbox
          images={lightboxState.images}
          initialIndex={lightboxState.index}
          onClose={() => setLightboxState(null)}
        />
      ) : null}
    </article>
  );
}
