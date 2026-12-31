import {
  AlarmClock,
  AlertCircle,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  BellRing,
  Calendar,
  Check,
  Hourglass,
  Lock,
  MessageSquare,
  MoreHorizontal,
  PlaneTakeoff,
  Repeat,
  X,
} from 'lucide-react';
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ClipboardEvent,
  type CompositionEvent,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import { flushSync } from 'react-dom';
import { BrulionIcon, Chip, useLongPress } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type {
  EditorBlock,
  EditorBlockRefDto,
  EditorHeadingRefDto,
  EditorInputRuleResult,
  ExtensionInputRuleDto,
  ExtensionSummary,
  ExtensionTagStyleDto,
  FlashcardsSettingsDto,
  MarginTick,
  PageRichBlocksResult,
  RichInlineCalc,
  SpellMarkDto,
  TagEntry,
  TreePageRef,
  UserMacroEntry,
  VimFeedParams,
  VimFeedResult,
} from '@/rpc';
import { EMPTY_SPELL_MARKS } from './spellCache';
import { diagLogEvent, offlineArchiveUrl } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  FLUSH_ACTIVE_EDIT_EVENT,
  UNSAVED_TEXT_EVENT,
  type FlushActiveEditDetail,
  type UnsavedTextDetail,
} from './draftFlush';
import { focusIfAllowed } from './focusGuard';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import type { DateChipKind } from './DateChipMenu';
import {
  buildAutocompleteOptions,
  computeAutocompleteSelection,
  detectAutocompleteTrigger,
  EditorAutocomplete,
  type AutocompleteOption,
  type SlashSubPicker,
} from './EditorAutocomplete';
import {
  sourceOffsetAtPoint,
  sourceOffsetForCaretPoint,
  type RenderedSource,
} from './clickCaretOffset';
import { resolvePageByWikilink } from './fuzzy';
import { InlineMarkdown, type SpellWordTrigger } from './InlineMarkdown';
import {
  isPlainPasteKey,
  MAX_PASTE_HTML_BYTES,
  needsBlockPaste,
  readPlainBlockPaste,
  plainBlockMarkdown,
  isTooLargePlainBlockPaste,
  PlainPasteArm,
  plainEdges,
  readHtmlPaste,
  requestHtmlPaste,
  type HtmlPasteAnswer,
} from './htmlPaste';
import { DraftEditLog, replaceSpan, type EditMark, type TextEdit } from './inputRuleRebase';
import { extractImageFilesFromDataTransfer } from './insertVaultImage';
import { isFlashcardDeckTags, textHasFlashcardTag } from './plainText';
import { detectInlineRichBlock, InlineRichBlock } from './InlineRichBlock';
import { extractArchivableStandaloneUrl } from './offlineArchiveTrigger';
import { slugifyHeading, type ParsedFootnoteItem } from './OfmBlocks';
import {
  applySelectionFormat,
  SelectionToolbar,
  type SelectionFormatAction,
} from './SelectionToolbar';
import { useSlotItems } from './ShellContributionItems';
import { SlashMenu } from './SlashMenu';
import { findMatchesInText, type FindMatchOptions } from './sourceHighlight';
import type { BlockStepKeys, Spot } from './outlineSteps';
import { extractSplitChangeOps, placeInReading, splitKeyOf } from './splitKeystrokeBuffer';
import type { TaskMenuAnchor, TaskStateValue } from './TaskStatusMenu';
import {
  mapKeyboardEventToVimKey,
  offsetToVimPosition,
  vimPositionToOffset,
} from './vimHelpers';

const AUTO_CLOSE_PAIRS: Record<string, string> = {
  '(': ')',
  '[': ']',
  '"': '"',
  '`': '`',
};
const AUTO_CLOSE_CLOSERS = new Set(Object.values(AUTO_CLOSE_PAIRS));

function isInsideInlineCodeOrMath(text: string, pos: number): boolean {
  const before = text.slice(0, pos);
  const backticks = (before.match(/`/g) ?? []).length;
  if (backticks % 2 === 1) return true;
  const dollars = (before.match(/\$/g) ?? []).length;
  if (dollars % 2 === 1) return true;
  return false;
}

const BUILTIN_INPUT_RULE_TRIGGERS = new Set(['>', '-', '=', '.']);
const WORD_CHAR_RE = /^[_ \p{L}\p{N}\p{M}]$/u;

/** Matches `brulion_app_editor::inputrules::is_word_char` (letter, digit, mark, or `_`). */
export function isInputRuleWordChar(ch: string): boolean {
  return ch.length > 0 && ch !== ' ' && WORD_CHAR_RE.test(ch);
}

/**
 * Returns true when typing `ch` at `cursor` may fire either a built-in smart typographic rule or
 * one of the active extension `brulion.app.inputRule` rules. Only queries the backend when a rule
 * actually matches before the caret (avoids unnecessary IPC on every keystroke).
 */
export function shouldCheckInputRule(
  ch: string,
  val: string,
  cursor: number,
  extRules?: readonly ExtensionInputRuleDto[],
): boolean {
  if (BUILTIN_INPUT_RULE_TRIGGERS.has(ch)) return true;
  if (!extRules || extRules.length === 0 || cursor <= 0) return false;
  const before = val.slice(0, cursor);
  const isBoundary = !isInputRuleWordChar(ch);
  const beforeWord = isBoundary ? val.slice(0, cursor - ch.length) : '';
  for (const rule of extRules) {
    if (!rule.match) continue;
    if (rule.word) {
      if (isBoundary && beforeWord.endsWith(rule.match)) return true;
    } else if (before.endsWith(rule.match)) {
      return true;
    }
  }
  return false;
}

const HEX_TINT_3 = /^#([0-9a-fA-F]{3})$/;
const HEX_TINT_6 = /^#([0-9a-fA-F]{2})([0-9a-fA-F]{2})([0-9a-fA-F]{2})$/;

const NAMED_TAG_TINTS: Record<string, { bg: string; bar: string }> = {
  accent: { bg: 'var(--brulion-accent-bg)', bar: 'var(--brulion-accent)' },
  success: { bg: 'var(--brulion-success-bg)', bar: 'var(--brulion-success)' },
  danger: { bg: 'var(--brulion-danger-bg)', bar: 'var(--brulion-danger)' },
  warning: { bg: 'var(--brulion-warning-bg)', bar: 'var(--brulion-warning-text)' },
  info: { bg: 'var(--brulion-info-bg)', bar: 'var(--brulion-info)' },
  neutral: { bg: 'var(--brulion-bg-hover)', bar: 'var(--brulion-border-strong)' },
};

function normalizeTagStyleKey(raw: string): string {
  let name = raw.trim();
  if (name.startsWith('#')) name = name.slice(1);
  if (name.startsWith('[[') && name.endsWith(']]') && name.length >= 4) {
    name = name.slice(2, -2);
  }
  name = name.trim().normalize('NFC');
  while (name.endsWith('/')) name = name.slice(0, -1);
  return name.toLowerCase();
}

function maskInlineCodeSpans(text: string): string {
  let out = '';
  let i = 0;
  while (i < text.length) {
    if (text[i] === '\\' && text[i + 1] === '`') {
      out += '  ';
      i += 2;
      continue;
    }
    if (text[i] === '`') {
      let run = 0;
      while (i + run < text.length && text[i + run] === '`') run += 1;
      const needle = '`'.repeat(run);
      const close = text.indexOf(needle, i + run);
      if (close !== -1) {
        out += ' '.repeat(close + run - i);
        i = close + run;
        continue;
      }
      out += ' '.repeat(run);
      i += run;
      continue;
    }
    out += text[i];
    i += 1;
  }
  return out;
}

function extractInlineTags(text: string): string[] {
  const masked = maskInlineCodeSpans(text);
  const tags: string[] = [];
  let i = 0;
  while (i < masked.length) {
    const hash = masked.indexOf('#', i);
    if (hash === -1) break;
    const prev = hash > 0 ? masked[hash - 1]! : '';
    // A `#` preceded by a word character (or `/` as in URL anchors) is not a tag.
    if (prev && (isInputRuleWordChar(prev) || prev === '/')) {
      i = hash + 1;
      continue;
    }
    if (masked.startsWith('#[[', hash)) {
      const close = masked.indexOf(']]', hash + 3);
      if (close !== -1) {
        const name = masked.slice(hash + 3, close).trim();
        if (name) tags.push(name);
        i = close + 2;
        continue;
      }
    }
    let end = hash + 1;
    while (end < masked.length) {
      const ch = masked[end]!;
      if (isInputRuleWordChar(ch) || ch === '-' || ch === '/') {
        end += 1;
      } else {
        break;
      }
    }
    let raw = masked.slice(hash + 1, end);
    while (raw.endsWith('/')) raw = raw.slice(0, -1);
    if (raw) tags.push(raw);
    i = Math.max(end, hash + 1);
  }
  return tags;
}

/**
 * Resolves the `brulion.app.tagStyle` entry for a block (matching `brulion_markdown::tag_style_of`):
 * skips code/frontmatter/html/rule blocks and inline code spans, matches tags case-insensitively
 * with parent fallback (`#projekt/dom` → `projekt`), and lets later declarations win ties.
 */
export function resolveBlockTagStyle(
  text: string,
  tagStyles?: readonly ExtensionTagStyleDto[],
  kind?: string,
): ExtensionTagStyleDto | null {
  if (!tagStyles || tagStyles.length === 0 || !text) return null;
  if (kind === 'code' || kind === 'frontmatter' || kind === 'html' || kind === 'rule') return null;
  const trimmed = text.trimStart();
  if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) return null;

  const map = new Map<string, ExtensionTagStyleDto>();
  for (const style of tagStyles) {
    if (!style.fill && !style.bar) continue;
    const key = normalizeTagStyleKey(style.tag);
    if (key) map.set(key, style);
  }
  if (map.size === 0) return null;

  for (const rawTag of extractInlineTags(text)) {
    let key = normalizeTagStyleKey(rawTag);
    while (key) {
      const hit = map.get(key);
      if (hit) return hit;
      const slash = key.lastIndexOf('/');
      if (slash === -1) break;
      key = key.slice(0, slash);
    }
  }
  return null;
}

/** Converts a validated `ExtensionTagStyleDto` into safe inline CSS using theme tokens or hex. */
export function tagStyleCss(
  style: ExtensionTagStyleDto | null,
  options?: { preservePaddingLeft?: boolean },
): CSSProperties | undefined {
  if (!style || (!style.fill && !style.bar)) return undefined;
  const tint = style.tint.trim();
  let bg: string | null = null;
  let bar: string | null = null;

  const named = NAMED_TAG_TINTS[tint];
  if (named) {
    bg = named.bg;
    bar = named.bar;
  } else {
    const m6 = HEX_TINT_6.exec(tint);
    if (m6) {
      bar = tint.toLowerCase();
      bg = `color-mix(in srgb, ${bar} 14%, transparent)`;
    } else {
      const m3 = HEX_TINT_3.exec(tint);
      if (m3) {
        const chars = m3[1]!;
        bar = `#${chars[0]}${chars[0]}${chars[1]}${chars[1]}${chars[2]}${chars[2]}`.toLowerCase();
        bg = `color-mix(in srgb, ${bar} 14%, transparent)`;
      }
    }
  }
  if (!bg || !bar) return undefined;

  const css: CSSProperties = {};
  if (style.fill) {
    css.backgroundColor = bg;
    css.borderRadius = 'var(--brulion-radius-xs, 4px)';
  }
  if (style.bar) {
    css.borderLeft = `3px solid ${bar}`;
    if (!options?.preservePaddingLeft) {
      css.paddingLeft = '8px';
    }
  }
  return css;
}

/** A text handed to the shell while the editor stays open with it. */
interface KeptDraft {
  text: string;
  isSaved: boolean;
  isRefused?: boolean;
  /** Handed over with a step (`takeStep`), which saves it unless the editor is left before that. */
  isOfStep?: boolean;
  /** The one handed over before it, which it was made from. */
  before: KeptDraft | null;
}

export interface WikiLinkAtCaret {
  /** Target passed to `onOpenLink` (`Page`, `Page#Heading`, `Page^block`; alias stripped). */
  target: string;
  /** Start offset of `[[` in `text`. */
  start: number;
  /** End offset right after `]]` in `text`. */
  end: number;
}

/**
 * Finds a `[[Target]]`, `[[Target|Alias]]`, or `[[Target#Heading]]` wiki-link at `offset`
 * (strictly inside or on its `[[` / `]]` boundaries), ignoring inline code spans, embeds
 * (`![[...]]`), and tag-links (`#[[...]]`).
 */
export function findWikiLinkAtCaret(text: string, offset: number): WikiLinkAtCaret | null {
  if (!text) return null;
  const safeOffset = Math.max(0, Math.min(text.length, offset));
  let i = 0;
  while (i < text.length) {
    const ch = text[i]!;
    if (ch === '\\' && i + 1 < text.length) {
      i += 2;
      continue;
    }
    if (ch === '`') {
      const closeTick = text.indexOf('`', i + 1);
      if (closeTick > i && !text.slice(i + 1, closeTick).includes('\n')) {
        i = closeTick + 1;
        continue;
      }
      i += 1;
      continue;
    }
    if (text.startsWith('![[', i) || text.startsWith('#[[', i)) {
      const close = text.indexOf(']]', i + 3);
      if (close > i + 3 && !text.slice(i + 3, close).includes('\n')) {
        i = close + 2;
        continue;
      }
      i += 3;
      continue;
    }
    if (text.startsWith('[[', i)) {
      const close = text.indexOf(']]', i + 2);
      if (close < 0) break;
      const raw = text.slice(i + 2, close);
      const newlineIdx = raw.indexOf('\n');
      if (newlineIdx >= 0) {
        i = i + 2 + newlineIdx + 1;
        continue;
      }
      const nestedOpen = raw.indexOf('[[');
      if (nestedOpen >= 0) {
        i = i + 2 + nestedOpen;
        continue;
      }
      const end = close + 2;
      if (!raw.includes(']')) {
        const pipe = raw.indexOf('|');
        const target = (pipe >= 0 ? raw.slice(0, pipe) : raw).replace(/\\$/, '').trim();
        if (target.length > 0 && safeOffset >= i && safeOffset <= end) {
          return { target, start: i, end };
        }
      }
      i = end;
      continue;
    }
    i += 1;
  }
  return null;
}

function renderMirrorSpans(
  text: string,
  spellMarks: SpellMarkDto[],
  findQuery: string,
  findOptions: FindMatchOptions | undefined,
  activeFindLocalIndex: number,
  activeSpellWord: string | null,
): ReactNode {
  type Span =
    | { from: number; to: number; kind: 'find'; active: boolean }
    | { from: number; to: number; kind: 'spell'; word: string };

  const spans: Span[] = [];
  if (findQuery) {
    const matches = findMatchesInText(text, findQuery, findOptions);
    matches.forEach((m, idx) => {
      spans.push({
        from: m.from,
        to: m.to,
        kind: 'find',
        active: idx === activeFindLocalIndex,
      });
    });
  }
  for (const mark of spellMarks) {
    if (mark.from >= 0 && mark.to <= text.length && mark.to > mark.from) {
      if (!spans.some((s) => !(mark.to <= s.from || mark.from >= s.to))) {
        spans.push({ from: mark.from, to: mark.to, kind: 'spell', word: mark.word });
      }
    }
  }
  if (spans.length === 0) return text;
  spans.sort((a, b) => a.from - b.from);

  const out: ReactNode[] = [];
  let cursor = 0;
  spans.forEach((sp, idx) => {
    if (sp.from > cursor) out.push(text.slice(cursor, sp.from));
    const slice = text.slice(sp.from, sp.to);
    if (sp.kind === 'find') {
      out.push(
        <mark
          key={`mf-${idx}`}
          className={sp.active ? 'find-mark find-mark--active' : 'find-mark'}
          data-testid={sp.active ? 'find-mark-active' : 'find-mark'}
        >
          {slice}
        </mark>,
      );
    } else {
      const isAct =
        activeSpellWord != null && activeSpellWord.toLowerCase() === sp.word.toLowerCase();
      out.push(
        <span
          key={`ms-${idx}`}
          className={isAct ? 'spell-mark spell-mark--active' : 'spell-mark'}
          data-spell-word={sp.word}
        >
          {slice}
        </span>,
      );
    }
    cursor = sp.to;
  });
  if (cursor < text.length) out.push(text.slice(cursor));
  return out;
}

/** A row's measured box for a menu that must open beside it, never over it. */
function toAnchorRect(rect: DOMRect): TaskMenuAnchor['rect'] {
  return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
}

function normalizeTaskState(block: EditorBlock): TaskStateValue {
  const raw = (block.taskStatus ?? '').toLowerCase();
  if (
    raw === 'todo' ||
    raw === 'doing' ||
    raw === 'now' ||
    raw === 'done' ||
    raw === 'waiting' ||
    raw === 'later' ||
    raw === 'cancelled'
  ) {
    return raw;
  }
  return block.done ? 'done' : 'todo';
}

/**
 * What the outliner answers to a step that was given the block's draft: the text it put into the
 * note, once that is known (`null`: none). `null` at once: the key waits for the step before it, and nothing was taken.
 */
type StepAnswer = void | null | Promise<string | null | void>;

export interface BlockItemProps {
  block: EditorBlock;
  displayIndent?: number;
  /** Document mode: no bullet or fold control; list items draw their Markdown list marker. */
  documentMode?: boolean;
  isFocused?: boolean;
  pendingCaretOffset?: number | null;
  onConsumePendingCaret?: () => void;
  editable?: boolean;
  activePageId?: string;
  /** Precomputed in `BlockOutliner` so rows avoid per-block Zustand subscriptions. */
  pageIsFlashcardDeck?: boolean;
  /** Precomputed in `BlockOutliner` so rows avoid per-block `userMacros` subscriptions. */
  userMacros?: UserMacroEntry[];
  /** Active vault path forwarded from `BlockOutliner` to avoid per-block store subscriptions. */
  vaultPath?: string;
  pages?: TreePageRef[];
  tags?: TagEntry[];
  extensions?: ExtensionSummary[];
  todayDate?: string;
  onFocusBlock?: (blockId: string) => void;
  onBlurBlock?: (blockId: string) => void;
  /**
   * Saves the block's text. `keepOpen`: its editor stays open and is typed into again
   * (`saveOpenFields`), so its draft is not set to the text the note makes of it.
   */
  onCommitText?: (blockId: string, text: string, keepOpen?: boolean) => void | Promise<void>;
  /**
   * The text the block's draft was made from — the block's text when the typing began, or when
   * the block last took a change with nothing typed over it — and `null` once the block is gone.
   * Whoever saves the draft tells with it a block that changed under the typing from one that
   * only took what was typed (`updateBlock`'s `baseText`).
   */
  onDraftBase?: (blockId: string, base: string | null) => void;
  /**
   * The block's editor is going away with text typed into it that was never handed over (no
   * blur: the view was closed by a shortcut, the block left the page): `text`, made from `base`.
   */
  onDraftOrphaned?: (blockId: string, text: string, base: string) => void;
  /** Whether a save of the block's text is on its way: what the block reads until then is older. */
  isSaving?: (blockId: string) => boolean;
  // The steps a key asks for, each with the draft: see `StepAnswer`.
  onSplitBlock?: (blockId: string, offset: number, currentText: string) => StepAnswer;
  onMergePrevious?: (blockId: string, currentText: string) => StepAnswer;
  onIndentBlock?: (blockId: string, currentText: string) => StepAnswer;
  onOutdentBlock?: (blockId: string, currentText: string) => StepAnswer;
  onMoveBlock?: (
    blockId: string,
    direction: 'up' | 'down',
    currentText: string,
  ) => StepAnswer;
  onNavigateVertical?: (
    blockId: string,
    direction: 'up' | 'down',
    currentText: string,
  ) => StepAnswer;
  onToggleTask?: (blockId: string, currentText?: string) => StepAnswer;
  onToggleFold?: (blockId: string, currentText?: string) => StepAnswer;
  onUndo?: (blockId: string, currentText: string) => StepAnswer;
  onRedo?: (blockId: string, currentText: string) => StepAnswer;
  onZoomBlock?: (blockId: string) => void;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onClickTick?: (tick: MarginTick) => void;
  onRunExtensionCommand?: (extensionId: string, commandId: string) => void | Promise<void>;
  vimModeEnabled?: boolean;
  vimMode?: string;
  onVimFeed?: (params: Omit<VimFeedParams, 'pageId'>) => Promise<VimFeedResult | null>;
  onCrossBlockVimKey?: (
    blockId: string,
    event: KeyboardEvent<HTMLTextAreaElement>,
    draft: string,
    caretOffset: number,
  ) => boolean;
  onOpenDrawingBoard?: () => void;
  onRequestInsertImage?: (blockId: string, caretOffset: number, currentDraft: string) => void;
  onPasteImageFiles?: (
    blockId: string,
    files: File[],
    caretStart: number,
    caretEnd: number,
    currentDraft: string,
  ) => void;
  /**
   * Converted Markdown of a rich-text paste that needs the editor's block rules (several blocks,
   * a list item's marker; `editor.command` `pasteMarkdown`): `text` is the draft without the
   * pasted plain text, `from`..`to` where the Markdown goes. Resolves to the block's text as saved
   * (the draft becomes it), or null when nothing was saved.
   */
  onPasteMarkdown?: (
    blockId: string,
    text: string,
    from: number,
    to: number,
    markdown: string,
    /** The clipboard's own text, not converted HTML (`pasteMarkdown`'s `plain`). */
    plain?: boolean,
  ) => Promise<string | null>;
  onEncryptSelection?: (text: string) => void;
  /** "Comment on selection": the selected text and the block (its editor id) it was selected in. */
  onCommentSelection?: (text: string, blockId: string) => void;
  /**
   * The comment threads about this block — those whose file names its `^id` — : how many are
   * open and how many there are. With one or more the row shows the comment badge.
   */
  commentCount?: BlockCommentCount;
  /** The comment badge was pressed: the block's threads are to be shown. */
  onOpenBlockComments?: (blockId: string) => void;
  onAskAiSelection?: (text: string) => void;
  // Milestone 6A additive props
  isSelected?: boolean;
  isSelectedFirst?: boolean;
  isSelectedLast?: boolean;
  isSelectionAnchor?: boolean;
  isDragging?: boolean;
  isLifted?: boolean;
  isDropParent?: boolean;
  isJustMoved?: boolean;
  isVimVisual?: boolean;
  isVimCursor?: boolean;
  isMenuOpen?: boolean;
  mobileSelectionMode?: boolean;
  spellEnabled?: boolean;
  spellMarks?: SpellMarkDto[];
  activeSpellWord?: string | null;
  findQuery?: string;
  findOptions?: FindMatchOptions;
  activeFindLocalIndex?: number;
  onBulletPointerDown?: (blockId: string, event: ReactPointerEvent<HTMLButtonElement>) => void;
  onToggleSelectBlock?: (blockId: string, shiftKey: boolean) => void;
  /** Logical index within `visibleEntries`, used for virtualized measurement and drag-and-drop. */
  visIndex?: number;
  onStartBlockBandSelection?: (blockId: string, direction: 'up' | 'down') => void;
  onSelectAllBlocks?: () => void;
  onOpenBlockMenu?: (blockId: string, anchor: { x: number; y: number }) => void;
  onOpenSpellPopover?: (
    blockId: string,
    mark: SpellMarkDto,
    anchor: { x: number; y: number },
  ) => void;
  onOpenTaskStatusMenu?: (blockId: string, anchor: TaskMenuAnchor) => void;
  onOpenTaskDepsDialog?: (blockId: string) => void;
  onOpenDateChipMenu?: (
    blockId: string,
    kind: DateChipKind,
    anchor: { x: number; y: number },
  ) => void;
  onOpenAiWriting?: (blockId: string, text: string, scope: 'block' | 'selection') => void;
  onEnsureBlockRefId?: (targetPageId: string, targetBlockId: string) => Promise<string | null>;
  onRowPointerDown?: (blockId: string, event: ReactPointerEvent<HTMLDivElement>) => void;
  onRowPointerEnter?: (blockId: string, event: ReactPointerEvent<HTMLDivElement>) => void;
  onCaretPositionChange?: (blockId: string, column: number) => void;
  // Milestone 6B additive props (inline rich blocks + OFM media/footnotes in Outline mode)
  richBlocks?: PageRichBlocksResult | null;
  richOccurrenceIndex?: number;
  onRichBlocksReload?: () => void | Promise<void>;
  onOpenPage?: (pageId: string) => void;
  onOpenImage?: (src: string, alt: string, vaultPath?: string) => void;
  /** With another one the editor shows what the block reads, whatever it holds. */
  draftSyncVersion?: number;
  /** The version is for an editor that holds this text: one typed into since keeps what it has. */
  draftSyncOver?: string;
  canNavigateUp?: boolean;
  onEscapeBlock?: (blockId: string) => void;
  onLiveDraftChange?: (blockId: string, text: string | null) => void;
  resolveAssetUrl?: (target: string) => string | null;
  /** Bumped for media-bearing blocks when vault attachment state changes so memoized embeds refresh. */
  assetRevision?: number;
  footnotes?: Map<string, ParsedFootnoteItem>;
  refLinks?: Map<string, string>;
  onClickFootnote?: (id: string) => void;
  /** Evaluated inline calculations of the page; defaults to `richBlocks.inlineCalcs`. */
  inlineCalcs?: RichInlineCalc[];
  /** Where a key goes while the outliner waits for the shell (`outlineSteps.ts`). */
  stepKeys?: BlockStepKeys | null;
  /** The text and the caret this block is given with the focus, which the note does not have yet. */
  pendingDraft?: Spot | null;
  onConsumePendingDraft?: () => void;
}

/** A block's comment threads: the open ones and all of them. */
export interface BlockCommentCount {
  open: number;
  total: number;
}

/** Which task metadata a block shows as chips, so the same tokens can leave its display text. */
export interface RenderedTaskMetadata {
  reminder?: boolean;
  due?: boolean;
  scheduled?: boolean;
  start?: boolean;
  priority?: boolean;
  /**
   * The `🔁` rule as the note may write it — the canonical rule, its words in the UI's language:
   * the token is dropped where the text writes one of them right after the mark.
   */
  recurrence?: readonly string[];
  done?: boolean;
  cancelled?: boolean;
}

const ALL_RENDERED_TASK_METADATA: RenderedTaskMetadata = {
  reminder: true,
  due: true,
  scheduled: true,
  start: true,
  priority: true,
};

const REMINDER_TOKEN_RE =
  /⏰\uFE0F?!?[ \t]*(?:\d{4}-\d{2}-\d{2}(?:[ \tT]+\d{1,2}:\d{2})?|\d{1,2}:\d{2})/gu;
const PRIORITY_TOKEN_RE = /(?:[🔺⏫🔼🔽⏬]\uFE0F?|\[#[A-Ca-c]\])/gu;
const DONE_TOKEN_RE = /✅\uFE0F?[ \t]*\d{4}-\d{2}-\d{2}/gu;
const CANCELLED_TOKEN_RE = /❌\uFE0F?[ \t]*\d{4}-\d{2}-\d{2}/gu;

/**
 * `🔁 <rule>` for the rules given, the longest first ("every week on Monday" before "every
 * week"): the words apart by blanks, in any letter case, and not the start of a longer word.
 * A rule written otherwise — another language, the user's own phrasing — is not matched: only
 * the parser knows where such a rule ends, so it stays as typed.
 */
function recurrenceTokenRe(rules: readonly string[]): RegExp | null {
  const alternatives = rules
    .map((rule) => rule.trim())
    .filter((rule) => rule.length > 0)
    .sort((a, b) => b.length - a.length)
    .map((rule) =>
      rule
        .split(/\s+/)
        .map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
        .join('[ \\t]+'),
    );
  if (alternatives.length === 0) return null;
  return new RegExp(`🔁\\uFE0F?[ \\t]*(?:${alternatives.join('|')})(?![\\p{L}\\p{N}])`, 'giu');
}

/** Whether `text` writes its `🔁` rule as one of `rules`, outside inline code. */
export function hasRecurrenceToken(text: string, rules: readonly string[]): boolean {
  const re = recurrenceTokenRe(rules);
  if (!re) return false;
  return text.split(/(`[^`\n]+`)/).some((part, idx) => {
    if (idx % 2 === 1) return false;
    re.lastIndex = 0;
    return re.test(part);
  });
}

/** The 🔁 rule a block's chip names: the canonical rule and its words in the UI's language. */
export function taskRecurrenceRules(block: EditorBlock): string[] {
  return block.recurrenceLabel ? [block.recurrence ?? '', block.recurrenceLabel] : [];
}

/**
 * A task's text without the tokens its chips stand for — what a view that shows the chips
 * (the outliner, reading mode) shows of the text. The block's own text stays as written.
 */
export function taskDisplayText(block: EditorBlock, text: string = block.text): string {
  const priority = (block.priority ?? '').toLowerCase();
  const rules = taskRecurrenceRules(block);
  return stripRenderedTaskMetadata(text, {
    reminder: Boolean(block.reminder),
    due: Boolean(block.due),
    scheduled: Boolean(block.scheduled),
    start: Boolean(block.start),
    priority: priority === 'a' || priority === 'b' || priority === 'c',
    recurrence: rules.length > 0 && hasRecurrenceToken(text, rules) ? rules : undefined,
    done: Boolean(block.doneLabel),
    cancelled: Boolean(block.cancelledLabel),
  });
}

/**
 * A task's chips for a view that only shows the note (reading mode, a printed page): the same
 * chips as the outliner's, drawn with their icons, not buttons.
 */
export function ReadOnlyTaskChips({ block }: { block: EditorBlock }) {
  const { t } = useI18n();
  const priority = (block.priority ?? '').toLowerCase();
  const rules = taskRecurrenceRules(block);
  const chips: ReactNode[] = [];
  if (priority === 'a' || priority === 'b' || priority === 'c') {
    const label =
      priority === 'a'
        ? t('tasksPriorityHigh')
        : priority === 'b'
          ? t('tasksPriorityMedium')
          : t('tasksPriorityLow');
    chips.push(
      <span key="priority" className="b-chip b-chip--neutral block-chip" title={label}>
        {priority === 'a' ? (
          <ArrowUp size={13} aria-hidden="true" />
        ) : priority === 'b' ? (
          <ArrowRight size={13} aria-hidden="true" />
        ) : (
          <ArrowDown size={13} aria-hidden="true" />
        )}
        <span>{label}</span>
      </span>,
    );
  }
  if (block.reminder) {
    chips.push(
      <span
        key="reminder"
        className="b-chip b-chip--reminder block-chip"
        title={block.reminderAlarm ? t('dateChipKindAlarm') : t('dateChipKindReminder')}
      >
        {block.reminderAlarm ? (
          <BellRing size={13} aria-hidden="true" />
        ) : (
          <AlarmClock size={13} aria-hidden="true" />
        )}
        <span className="voice-meta">{block.reminder}</span>
      </span>,
    );
  }
  if (block.due) {
    chips.push(
      <span
        key="due"
        className={`b-chip ${block.overdue ? 'b-chip--overdue' : 'b-chip--due'} block-chip`}
        title={t('dateChipKindDue')}
      >
        {block.overdue ? (
          <AlertCircle size={13} aria-hidden="true" />
        ) : (
          <Calendar size={13} aria-hidden="true" />
        )}
        <span>{block.due}</span>
      </span>,
    );
  }
  if (block.scheduled) {
    chips.push(
      <span key="scheduled" className="b-chip b-chip--scheduled block-chip" title={t('dateChipKindScheduled')}>
        <Hourglass size={13} aria-hidden="true" />
        <span>{block.scheduled}</span>
      </span>,
    );
  }
  if (block.start) {
    chips.push(
      <span key="start" className="b-chip b-chip--neutral block-chip" title={t('dateChipKindStart')}>
        <PlaneTakeoff size={13} aria-hidden="true" />
        <span>{block.start}</span>
      </span>,
    );
  }
  if (rules.length > 0 && hasRecurrenceToken(block.text, rules)) {
    chips.push(
      <span key="recurrence" className="b-chip b-chip--recurrence block-chip" title={t('tasksDetailRecurrence')}>
        <Repeat size={13} aria-hidden="true" />
        <span>{block.recurrenceLabel}</span>
      </span>,
    );
  }
  if (block.doneLabel) {
    chips.push(
      <span key="done" className="b-chip b-chip--done block-chip" title={`${t('taskStateDone')}: ${block.doneLabel}`}>
        <Check size={13} aria-hidden="true" />
        <span>{block.doneLabel}</span>
      </span>,
    );
  }
  if (block.cancelledLabel) {
    chips.push(
      <span
        key="cancelled"
        className="b-chip b-chip--done block-chip"
        title={`${t('taskStateCancelled')}: ${block.cancelledLabel}`}
      >
        <X size={13} aria-hidden="true" />
        <span>{block.cancelledLabel}</span>
      </span>,
    );
  }
  if (chips.length === 0) return null;
  return (
    <span className="reading-task__chips" data-testid={`reading-task-chips-${block.id}`}>
      {chips}
    </span>
  );
}

function scrollToFootnoteCitation(fnId: string) {
  if (typeof document === 'undefined') return;
  const escaped =
    typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
      ? CSS.escape(fnId)
      : fnId.replace(/["\\]/g, '\\$&');
  const target =
    document.querySelector<HTMLElement>(`[data-footnote-ref="${escaped}"]`) ??
    document.getElementById(`ofm-fnref-${fnId}`) ??
    document.querySelector<HTMLElement>(`[data-footnote-id="${escaped}"]`);
  target?.scrollIntoView?.({ behavior: 'smooth', block: 'center' });
}

function dateTokenRe(emoji: string): RegExp {
  return new RegExp(
    `${emoji}\\uFE0F?[ \\t]*\\d{4}-\\d{2}-\\d{2}(?:[ \\tT]+\\d{1,2}:\\d{2})?`,
    'gu',
  );
}

/**
 * Removes from a block's display text the metadata tokens that `BlockItem` already shows as
 * chips (reminder/alarm, due, scheduled and start dates, the priority emoji, and — when the
 * block carries their labels — the `🔁` rule and the `✅` / `❌` dates), so they are not shown
 * twice. Display only: the block's text and the edit-mode textarea keep the raw Markdown.
 * Tokens without a chip and inline code spans stay as typed.
 */
export function stripRenderedTaskMetadata(
  text: string,
  rendered: RenderedTaskMetadata = ALL_RENDERED_TASK_METADATA,
): string {
  const patterns: RegExp[] = [];
  if (rendered.reminder) patterns.push(REMINDER_TOKEN_RE);
  if (rendered.due) patterns.push(dateTokenRe('📅'));
  if (rendered.scheduled) patterns.push(dateTokenRe('⏳'));
  if (rendered.start) patterns.push(dateTokenRe('🛫'));
  if (rendered.priority) patterns.push(PRIORITY_TOKEN_RE);
  if (rendered.done) patterns.push(DONE_TOKEN_RE);
  if (rendered.cancelled) patterns.push(CANCELLED_TOKEN_RE);
  const recurrenceRe = rendered.recurrence ? recurrenceTokenRe(rendered.recurrence) : null;
  if (recurrenceRe) patterns.push(recurrenceRe);
  if (patterns.length === 0) return text;

  let changed = false;
  const parts = text.split(/(`[^`\n]+`)/);
  const stripped = parts.map((part, idx) => {
    if (idx % 2 === 1) return part;
    let next = part;
    for (const re of patterns) next = next.replace(re, '');
    if (next === part) return part;
    changed = true;
    return next.replace(/[ \t]{2,}/g, ' ');
  });
  if (!changed) return text;
  return stripped
    .join('')
    .replace(/[ \t]+$/gm, '')
    .replace(/^[ \t]+/, '');
}

const ROOT_FOLDER_IDS = new Set(['', 'pages', 'folder-pages', 'root']);
const REVIEW_LOG_PATH_RE = /^(?:fiszki\/powt[oó]rki|flashcards\/reviews)\b/i;

/**
 * Whether `page` is a flashcard deck note (docs/SYNTAX.md §15): tagged with a deck tag, or living
 * in a non-root folder when `foldersAsDecks` is on (excluding review log pages).
 */
export function isFlashcardDeckPage(
  page:
    | { id: string; folderId?: string | null; tags?: readonly string[] | null }
    | null
    | undefined,
  settings?: Pick<FlashcardsSettingsDto, 'foldersAsDecks'> | null,
): boolean {
  if (!page) return false;
  if (isFlashcardDeckTags(page.tags)) return true;
  if (!settings?.foldersAsDecks) return false;
  if (REVIEW_LOG_PATH_RE.test(page.id)) return false;
  const folderId = (page.folderId ?? '').trim();
  return !ROOT_FOLDER_IDS.has(folderId) || page.id.includes('/');
}

const EMPTY_PAGES: TreePageRef[] = Object.freeze([]) as unknown as TreePageRef[];
const EMPTY_TAGS: TagEntry[] = Object.freeze([]) as unknown as TagEntry[];
const EMPTY_EXTENSIONS: ExtensionSummary[] = Object.freeze([]) as unknown as ExtensionSummary[];

interface BlockItemInnerProps extends BlockItemProps {
  pageIsFlashcardDeck: boolean;
}

function BlockItemInner({
  block,
  displayIndent,
  documentMode = false,
  isFocused = false,
  pendingCaretOffset = null,
  onConsumePendingCaret,
  editable = false,
  activePageId,
  pageIsFlashcardDeck,
  userMacros: userMacrosProp,
  vaultPath,
  pages = EMPTY_PAGES,
  tags = EMPTY_TAGS,
  extensions = EMPTY_EXTENSIONS,
  todayDate = '2026-12-07',
  onFocusBlock,
  onBlurBlock,
  onCommitText,
  onDraftBase,
  onDraftOrphaned,
  isSaving,
  onSplitBlock,
  onMergePrevious,
  onIndentBlock,
  onOutdentBlock,
  onMoveBlock,
  onNavigateVertical,
  onToggleTask,
  onToggleFold,
  onUndo,
  onRedo,
  onZoomBlock,
  onOpenLink,
  onClickTag,
  onClickTick,
  onRunExtensionCommand,
  vimModeEnabled = false,
  vimMode = 'normal',
  onVimFeed,
  onCrossBlockVimKey,
  onOpenDrawingBoard,
  onRequestInsertImage,
  onPasteImageFiles,
  onPasteMarkdown,
  onEncryptSelection,
  onCommentSelection,
  commentCount,
  onOpenBlockComments,
  onAskAiSelection,
  isSelected = false,
  isSelectedFirst = false,
  isSelectedLast = false,
  isSelectionAnchor = false,
  isDragging = false,
  isLifted = false,
  isDropParent = false,
  isJustMoved = false,
  isVimVisual = false,
  isVimCursor = false,
  isMenuOpen = false,
  mobileSelectionMode = false,
  spellEnabled = false,
  spellMarks = EMPTY_SPELL_MARKS,
  activeSpellWord = null,
  findQuery = '',
  findOptions,
  activeFindLocalIndex = -1,
  onBulletPointerDown,
  onToggleSelectBlock,
  onStartBlockBandSelection,
  onSelectAllBlocks,
  onOpenBlockMenu,
  onOpenSpellPopover,
  onOpenTaskStatusMenu,
  onOpenTaskDepsDialog,
  onOpenDateChipMenu,
  onOpenAiWriting,
  onEnsureBlockRefId,
  onRowPointerDown,
  onRowPointerEnter,
  onCaretPositionChange,
  richBlocks,
  richOccurrenceIndex = 0,
  onRichBlocksReload,
  onOpenPage,
  onOpenImage,
  draftSyncVersion = 0,
  draftSyncOver,
  canNavigateUp = true,
  onEscapeBlock,
  onLiveDraftChange,
  resolveAssetUrl,
  assetRevision = 0,
  footnotes,
  refLinks,
  onClickFootnote,
  inlineCalcs,
  stepKeys = null,
  pendingDraft = null,
  onConsumePendingDraft,
  visIndex,
}: BlockItemInnerProps) {
  const { t, tp } = useI18n();
  // A finger held on the task's checkbox opens its status menu, as a right-click does.
  const taskLongPress = useLongPress<null>(
    (_payload, at) => onOpenTaskStatusMenu?.(block.id, at),
    { disabled: !onOpenTaskStatusMenu },
  );
  // Ctrl/Cmd+Shift+V: the paste event that follows pastes plain text (`htmlPaste.ts`).
  const [plainPasteArm] = useState(() => new PlainPasteArm());
  // `question::answer` is a card only in a flashcard deck note, or a block carrying a deck tag
  // itself (docs/SYNTAX.md §15); elsewhere `key::value` stays text.
  const flashcardDeck = pageIsFlashcardDeck || textHasFlashcardTag(block.text);

  const [draft, setDraft] = useState(block.text);
  const [caret, setCaret] = useState(block.text.length);
  const [selectionRange, setSelectionRange] = useState<{ start: number; end: number } | null>(null);
  const [selectionSyncSeq, setSelectionSyncSeq] = useState(0);
  const [acIndex, setAcIndex] = useState(0);
  const [dismissedTriggerKey, setDismissedTriggerKey] = useState<string | null>(null);
  const [slashSubPicker, setSlashSubPicker] = useState<SlashSubPicker>(null);
  const [remoteBlockRefs, setRemoteBlockRefs] = useState<EditorBlockRefDto[]>([]);
  const [remoteHeadings, setRemoteHeadings] = useState<EditorHeadingRefDto[]>([]);
  // The last `dates.parse` answer, with the query it answered: a later query never shows an
  // earlier query's date, and an answer arriving after a newer request is dropped.
  const [parsedDate, setParsedDate] = useState<{
    query: string;
    isoDate: string;
    time: string | null;
  } | null>(null);

  useAndroidBackHandler(slashSubPicker !== null, BACK_PRIORITY.POPOVER, () =>
    setSlashSubPicker(null),
  );

  const editorWrapRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const skipBlurCommitRef = useRef(false);
  /**
   * A block paste is on its way to the shell: the field is read-only until the answer. Resolves
   * once the draft holds only what the answer left unsaved.
   */
  const pastingRef = useRef<Promise<void> | null>(null);
  const [pasting, setPasting] = useState(false);
  const pendingProgrammaticSelectionRef = useRef<{
    expectedDraft: string;
    start: number;
    end: number;
    focus?: boolean;
  } | null>(null);
  // Where in the source the click that opens the editor fell (`clickCaretOffset.ts`); the focus
  // effect below puts the caret there. Null for every other way into the block.
  const clickCaretRef = useRef<number | null>(null);
  const clickCaretTimerRef = useRef<number | null>(null);
  const isFocusedRef = useRef(isFocused);
  isFocusedRef.current = isFocused;
  // An input rule's answer comes after more was typed (fast typing, `brulion-cli app type`): the
  // edits made since each question find its span again in the text as it is then
  // (`inputRuleRebase.ts`). An answer that comes after more was typed and during an IME
  // composition waits for the composition's end.
  const [editLog] = useState(() => new DraftEditLog());
  const composingRef = useRef(false);
  const splitCompBaseRef = useRef<string | null>(null);
  const splitCompLatestRef = useRef<string | null>(null);
  const splitCompSettledRef = useRef<string | null>(null);
  const splitCompSettledTimerRef = useRef<number | null>(null);
  const heldInputRulesRef = useRef<Array<{ mark: EditMark; hit: EditorInputRuleResult }>>([]);
  const heldInputRulesTimerRef = useRef<number | null>(null);
  const justPastedRef = useRef(false);
  const inputRuleUndoRef = useRef<Array<{ textBefore: string; textAfter: string; caretBefore: number }>>([]);
  const tagStyles = useAppStore((s) => (s.restrictedMode ? undefined : s.extensionOverlay?.tagStyles));
  const slashItems = useSlotItems('slash');

  // What is typed is never thrown away for a text that arrives from elsewhere.
  //
  // `baseRef` is the text the draft was made from. When the block's text changes and nothing was
  // typed over the base — or the new text is the very text typed (it was saved) — the draft
  // follows the block. Otherwise the block changed under the typing (another program, a sync):
  // the draft stays as typed, and whoever saves it weighs it against the new text (`onDraftBase`,
  // `updateBlock`'s `baseText`) instead of writing over either.
  //
  // The draft follows in the very render that brings the new text, and its base with the commit of
  // that render. Were it one render later, a closed view, a blur, a key or a request to quit in
  // between would hand over the old text with the new one as its base: saved without a conflict,
  // over what the other program wrote.
  const baseRef = useRef(block.text);
  const blockTextRef = useRef(block.text);
  const draftRef = useRef(draft);
  const caretRef = useRef(caret);
  // The text saved last while the editor stays open (`saveOpenFields`), as it was typed. The note
  // may read it another way ("TODO kup mleko" is a task that reads "kup mleko"); the editor goes on
  // from what it shows until it is left. So a draft is weighed against this text, not the block's:
  // "kup mleko", the mark deleted, is a change.
  const keptRef = useRef<KeptDraft | null>(null);
  // How many times the draft went to the steps on their way with the editor left: a save of before
  // that says nothing about it any more.
  const timesLeftRef = useRef(0);
  // With the commit, not while rendering: a render thrown away leaves the draft on screen as it is.
  useLayoutEffect(() => {
    blockTextRef.current = block.text;
    draftRef.current = draft;
    caretRef.current = caret;
  });
  const lastSyncVersionRef = useRef(draftSyncVersion);
  const pendingCaretOffsetRef = useRef(pendingCaretOffset);
  pendingCaretOffsetRef.current = pendingCaretOffset;
  const onConsumePendingCaretRef = useRef(onConsumePendingCaret);
  onConsumePendingCaretRef.current = onConsumePendingCaret;
  const lastCommittedRef = useRef<string | null>(null);
  const stepKeysRef = useRef(stepKeys);
  stepKeysRef.current = stepKeys;
  const onCommitTextRef = useRef(onCommitText);
  onCommitTextRef.current = onCommitText;
  const onDraftBaseRef = useRef(onDraftBase);
  onDraftBaseRef.current = onDraftBase;
  const onDraftOrphanedRef = useRef(onDraftOrphaned);
  onDraftOrphanedRef.current = onDraftOrphaned;
  const onBlurBlockRef = useRef(onBlurBlock);
  onBlurBlockRef.current = onBlurBlock;
  const onLiveDraftChangeRef = useRef(onLiveDraftChange);
  onLiveDraftChangeRef.current = onLiveDraftChange;

  // Do not clobber an active IME composition hosted while an async split is still pending.
  const hostsSplitComposition = () =>
    splitCompBaseRef.current !== null && Boolean(stepKeys?.isHolding(block.id));

  // The text and the version the draft has taken in; what comes during a composition waits for its
  // end.
  const [followed, setFollowed] = useState({
    text: block.text,
    version: draftSyncVersion,
    shown: block.text,
    isTypedOn: false,
  });
  const isTypedOn = draftSyncOver !== undefined && draft !== draftSyncOver;
  const forced = followed.version !== draftSyncVersion && !isTypedOn;
  const isAsked = followed.version !== draftSyncVersion || followed.text !== block.text;
  if (isAsked && !hostsSplitComposition()) {
    setFollowed({ text: block.text, version: draftSyncVersion, shown: draft, isTypedOn });
    const isUntyped = !keptRef.current && draft === baseRef.current;
    const isLeft = draft === lastCommittedRef.current && !isSaving?.(block.id);
    if (forced || isUntyped || isLeft) setDraft(block.text);
  }

  useLayoutEffect(() => {
    if (draftRef.current !== block.text || hostsSplitComposition()) return;
    const wasForced = lastSyncVersionRef.current !== draftSyncVersion;
    const kept = keptRef.current;
    // (Left with the text saved last, the editor shows what the note reads for it.)
    const isOpen = kept !== null && kept.text !== lastCommittedRef.current;
    if (isOpen && kept.text !== block.text && !wasForced) return;
    keptRef.current = null;
    lastCommittedRef.current = null;
    baseRef.current = block.text;
    if (isFocusedRef.current && !wasForced && followed.shown !== block.text) {
      // The caret keeps its place in the text (the browser puts it at the end of a new one).
      const at = placeInReading(followed.shown, caretRef.current, block.text);
      pendingProgrammaticSelectionRef.current = { expectedDraft: block.text, start: at, end: at };
      setSelectionSyncSeq((n) => n + 1);
    }
    // React forgets a state set while rendering when an older update of it was left out of that
    // render, and would bring the old draft back over the new base. One set here is kept in order.
    setDraft(block.text);
    onDraftBaseRef.current?.(block.id, block.text);
  }, [block.id, block.text, draftSyncVersion, stepKeys, followed]);

  // (Before the next key: with `flushSync` a passive effect's caret would come after it.)
  useLayoutEffect(() => {
    if (lastSyncVersionRef.current === draftSyncVersion || hostsSplitComposition()) return;
    lastSyncVersionRef.current = draftSyncVersion;
    if (followed.isTypedOn) return;
    const requestedCaret = pendingCaretOffsetRef.current;
    if (requestedCaret !== null && requestedCaret !== undefined) {
      const clamped = Math.max(0, Math.min(block.text.length, requestedCaret));
      pendingProgrammaticSelectionRef.current = {
        expectedDraft: block.text,
        start: clamped,
        end: clamped,
        focus: isFocusedRef.current,
      };
      setCaret(clamped);
      setSelectionSyncSeq((n) => n + 1);
      onConsumePendingCaretRef.current?.();
    } else {
      pendingProgrammaticSelectionRef.current = null;
      setCaret(block.text.length);
    }
  }, [block.id, block.text, draftSyncVersion, stepKeys, followed]);

  useEffect(() => {
    if (stepKeys?.isHolding(block.id)) return;
    if (isFocused) {
      onLiveDraftChangeRef.current?.(block.id, draft);
    } else {
      onLiveDraftChangeRef.current?.(block.id, null);
    }
  }, [block.id, draft, isFocused, stepKeys]);

  const isKept = (text: string) => keptRef.current?.text === text;
  /** Whether `text` holds something typed that was not handed over. */
  const isTyped = (text: string) => text !== (keptRef.current ?? { text: baseRef.current }).text;
  /**
   * Hands `text` to the shell as the block's own; after a save that failed it is a draft again.
   * Most callers do not wait for the answer: the outliner tells the user, the log keeps the reason.
   */
  const saveDraft = (text: string, keepOpen = false): Promise<void> | undefined => {
    const commit = onCommitTextRef.current;
    // (With a step on its way the draft is that one's.)
    if (!commit || stepKeysRef.current?.ownsText(block.id)) return undefined;
    const kept: KeptDraft = { text, isSaved: false, before: keptRef.current };
    keptRef.current = keepOpen ? kept : null;
    lastCommittedRef.current = keepOpen ? null : text;
    const timesLeft = timesLeftRef.current;
    const saved = new Promise<void>((resolve) =>
      resolve(keepOpen ? commit(block.id, text, true) : commit(block.id, text)),
    );
    saved.then(
      () => {
        settleKept(kept, true);
        if (!keepOpen) return;
        // The editor was left meanwhile, and nothing is typed into it since.
        if (lastCommittedRef.current === text && draftRef.current === text) showNoteText();
      },
      (err: unknown) => {
        if (lastCommittedRef.current === text) lastCommittedRef.current = null;
        // (An editor that was being left holds none meanwhile.)
        if (!keepOpen && timesLeft === timesLeftRef.current) keptRef.current ??= kept;
        settleKept(kept, false);
        const reason = err instanceof Error ? err.message : String(err);
        void diagLogEvent('app', 'warning', `a typed block could not be saved yet: ${reason}`);
      },
    );
    return saved;
  };
  /**
   * `kept` is in the note, or it was refused: the note never had it then, and what is on the screen
   * is weighed against the last text before it that was not refused.
   */
  const settleKept = (kept: KeptDraft, isSaved: boolean) => {
    kept.isSaved = isSaved;
    kept.isRefused = !isSaved;
    if (isSaved) kept.before = null;
    while (keptRef.current?.isRefused) keptRef.current = keptRef.current.before;
  };
  /**
   * The draft goes to the outliner with a step and stays in the field, which is typed into
   * meanwhile: what differs from it then was typed since. A step that did not save it leaves it a
   * draft.
   */
  const takeStep = (step: StepAnswer, text = draft) => {
    if (!step || !isTyped(text)) return;
    const kept: KeptDraft = {
      text,
      isSaved: false,
      isOfStep: true,
      before: keptRef.current,
    };
    keptRef.current = kept;
    void step.then((saved) => {
      // (The field may have been typed into until the step had its turn, and that was saved.)
      if (saved) kept.text = saved;
      settleKept(kept, saved !== null);
    });
  };
  /** The draft is in the note: the block shows it as the note reads it. */
  const showNoteText = () => {
    keptRef.current = null;
    setDraft(blockTextRef.current);
    setFollowed((cur) => ({ ...cur, text: blockTextRef.current }));
  };

  // Flush dirty drafts synchronously when Tauri requests a clean shutdown.
  useEffect(() => {
    if (typeof window === 'undefined') return;
    // The save an earlier request started: a second one waits for it, and sends nothing twice.
    let saving: { text: string; done: Promise<void> } | null = null;
    const saveTyped = (keepOpen?: boolean): Promise<void> | undefined => {
      const typed = splitCompBaseRef.current ?? draftRef.current;
      if (isTyped(typed) && saving?.text !== typed) {
        const done = saveDraft(typed, keepOpen);
        if (!done) return undefined;
        const settled = () => {
          if (saving?.done === done) saving = null;
        };
        done.then(settled, settled);
        saving = { text: typed, done };
      }
      return saving?.done;
    };
    const handleFlushOnQuit = (event: Event) => {
      // (The outliner asks again after the step on its way.)
      if (stepKeysRef.current?.ownsText(block.id)) return;
      const { detail } = event as CustomEvent<FlushActiveEditDetail | null>;
      const keepOpen = detail?.keepOpen;
      // A paste on its way saves the draft with it: only what it leaves is saved after it.
      // (Settled, not failed: `saveDraft` told of a failure.)
      const done = pastingRef.current
        ? pastingRef.current.then(() => Promise.allSettled([saveTyped(keepOpen)]))
        : saveTyped(keepOpen);
      if (done) detail?.promises.push(done);
    };
    const nameUnsavedText = (event: Event) => {
      const typed = splitCompBaseRef.current ?? draftRef.current;
      if (!isTyped(typed) && keptRef.current?.isSaved !== false) return;
      (event as CustomEvent<UnsavedTextDetail>).detail.texts.push(typed);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, handleFlushOnQuit);
    window.addEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, handleFlushOnQuit);
      window.removeEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    };
  }, [block.id]);

  // The editor goes away without a blur — the view is closed by a shortcut or from outside, the
  // block leaves the page — with text typed into it: handed over, not dropped.
  useEffect(() => {
    const blockId = block.id;
    return () => {
      // (Nothing else tells the end of a composition in a field that goes.)
      if (splitCompBaseRef.current !== null) {
        const [base, latest] = [splitCompBaseRef.current, splitCompLatestRef.current];
        stepKeysRef.current?.holdChange(blockId, base, latest ?? base);
        stepKeysRef.current?.setComposing(blockId, false);
      }
      const handOver = () => {
        const typed = splitCompBaseRef.current ?? draftRef.current;
        // (Saved with the editor open and not answered yet: the outliner says so if it is refused.)
        if (isTyped(typed) || keptRef.current?.isSaved === false) {
          onDraftOrphanedRef.current?.(blockId, typed, baseRef.current);
        }
      };
      // (A paste on its way has the draft: what it leaves is handed over after its answer.)
      if (pastingRef.current) void pastingRef.current.then(handOver);
      else handOver();
      onDraftBaseRef.current?.(blockId, null);
      onLiveDraftChangeRef.current?.(blockId, null);
    };
  }, [block.id]);

  const onCaretPositionChangeRef = useRef(onCaretPositionChange);
  onCaretPositionChangeRef.current = onCaretPositionChange;

  useEffect(() => {
    return () => {
      if (clickCaretTimerRef.current !== null) {
        window.clearTimeout(clickCaretTimerRef.current);
        clickCaretTimerRef.current = null;
      }
      if (heldInputRulesTimerRef.current !== null) {
        window.clearTimeout(heldInputRulesTimerRef.current);
        heldInputRulesTimerRef.current = null;
      }
      if (splitCompSettledTimerRef.current !== null) {
        window.clearTimeout(splitCompSettledTimerRef.current);
        splitCompSettledTimerRef.current = null;
      }
    };
  }, []);

  // Takes the text the caret comes with (typed while a step was on its way) before paint, keeping
  // `baseRef` at what it is made from so that a blur or an unmount saves it.
  useLayoutEffect(() => {
    if (!isFocused || !editable || !pendingDraft) return;
    keptRef.current = null;
    const { text, start, end, base } = pendingDraft;
    baseRef.current = base;
    onDraftBaseRef.current?.(block.id, base);
    lastCommittedRef.current = null;
    skipBlurCommitRef.current = false;
    pendingProgrammaticSelectionRef.current = { expectedDraft: text, start, end, focus: true };
    editLog.note(draftRef.current, text);
    draftRef.current = text;
    setDraft(text);
    setCaret(start);
    onCaretPositionChangeRef.current?.(block.id, start);
    setSelectionRange(start < end ? { start, end } : null);
    setSelectionSyncSeq((n) => n + 1);
    onConsumePendingDraft?.();
  }, [isFocused, editable, pendingDraft, onConsumePendingDraft, block.id, editLog]);

  useLayoutEffect(() => {
    if (!isFocused) {
      clickCaretRef.current = null;
      pendingProgrammaticSelectionRef.current = null;
      skipBlurCommitRef.current = false;
      // The editor is gone, and a composition with it: what waited for its end has no place.
      composingRef.current = false;
      splitCompBaseRef.current = null;
      splitCompLatestRef.current = null;
      splitCompSettledRef.current = null;
      for (const held of heldInputRulesRef.current) editLog.close(held.mark);
      heldInputRulesRef.current = [];
      setDismissedTriggerKey(null);
      setSlashSubPicker(null);
      setSelectionRange(null);
      return;
    }
    const el = textareaRef.current;
    if (!el) return;
    // The answer that chose this block may come after the lock, a window or another field took
    // the keyboard: they keep it, and the block is not the one edited any more.
    if (document.activeElement !== el && !focusIfAllowed(el)) {
      onConsumePendingCaret?.();
      onBlurBlockRef.current?.(block.id);
      return;
    }
    // A caret the outliner asks for (keys, a split, a merge) comes before the click's.
    const clickCaret = clickCaretRef.current;
    clickCaretRef.current = null;
    if (clickCaretTimerRef.current !== null) {
      window.clearTimeout(clickCaretTimerRef.current);
      clickCaretTimerRef.current = null;
    }
    if (
      pendingCaretOffset !== null &&
      pendingCaretOffset !== undefined &&
      lastSyncVersionRef.current === draftSyncVersion
    ) {
      pendingProgrammaticSelectionRef.current = null;
      const clamped = Math.max(0, Math.min(el.value.length, pendingCaretOffset));
      el.setSelectionRange(clamped, clamped);
      setCaret(clamped);
      onCaretPositionChangeRef.current?.(block.id, clamped);
      onConsumePendingCaret?.();
    } else if (clickCaret !== null) {
      const clamped = Math.max(0, Math.min(el.value.length, clickCaret));
      el.setSelectionRange(clamped, clamped);
      setCaret(clamped);
      onCaretPositionChangeRef.current?.(block.id, clamped);
    } else if (pendingProgrammaticSelectionRef.current === null) {
      const pos = el.selectionStart ?? el.value.length;
      setCaret(pos);
      onCaretPositionChangeRef.current?.(block.id, pos);
    }
  }, [isFocused, pendingCaretOffset, draftSyncVersion, onConsumePendingCaret, block.id, editLog]);

  const rawTrigger = useMemo(
    () => (isFocused ? detectAutocompleteTrigger(draft, caret) : null),
    [isFocused, draft, caret],
  );

  const triggerKey = rawTrigger
    ? `${rawTrigger.kind}:${rawTrigger.start}:${rawTrigger.pageTitle ?? ''}:${rawTrigger.query}`
    : null;

  const activeTrigger =
    rawTrigger && triggerKey !== dismissedTriggerKey ? rawTrigger : null;

  useAndroidBackHandler(activeTrigger !== null && slashSubPicker === null, BACK_PRIORITY.POPOVER, () =>
    setDismissedTriggerKey(triggerKey),
  );

  useEffect(() => {
    if (!activeTrigger || slashSubPicker !== null) return;
    const onWindowKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      event.preventDefault();
      event.stopPropagation();
      setDismissedTriggerKey(triggerKey);
      textareaRef.current?.focus();
    };
    window.addEventListener('keydown', onWindowKeyDown);
    return () => window.removeEventListener('keydown', onWindowKeyDown);
  }, [activeTrigger, slashSubPicker, triggerKey]);

  // Fetch async autocomplete data for `((`, `[[Page#`, `[[` aliases, `@`, and inline date triggers
  const activeTriggerKind = activeTrigger?.kind ?? null;
  const activeTriggerQuery = activeTrigger?.query ?? '';
  const activeTriggerPageTitle = activeTrigger?.pageTitle ?? '';

  useEffect(() => {
    if (!activeTriggerKind) return;
    let cancelled = false;
    const { listBlockRefs, listPageHeadings, parseNaturalDate } = useAppStore.getState();
    if (activeTriggerKind === 'blockref') {
      void listBlockRefs({ query: activeTriggerQuery, limit: 24 }).then((items) => {
        if (!cancelled) setRemoteBlockRefs(items);
      });
    } else if (activeTriggerKind === 'heading') {
      void listPageHeadings({
        pageTitle: activeTriggerPageTitle,
        query: activeTriggerQuery,
      }).then((items) => {
        if (!cancelled) setRemoteHeadings(items);
      });
    } else if (activeTriggerKind === 'wikilink' && activeTriggerQuery.trim().length > 0) {
      void listPageHeadings({ query: '' }).then((items) => {
        if (!cancelled) setRemoteHeadings(items);
      });
    } else if (
      (activeTriggerKind === 'date' || activeTriggerKind === 'mention') &&
      activeTriggerQuery.trim().length >= 2
    ) {
      const phrase = activeTriggerQuery.trim();
      void parseNaturalDate(phrase).then((res) => {
        if (cancelled) return;
        setParsedDate(
          res?.matched && res.isoDate
            ? { query: phrase, isoDate: res.isoDate, time: res.time ?? null }
            : null,
        );
      });
    } else {
      setParsedDate((prev) => (prev === null ? prev : null));
    }
    return () => {
      cancelled = true;
    };
  }, [activeTriggerKind, activeTriggerQuery, activeTriggerPageTitle]);

  const unknownHeadingPage = useMemo(() => {
    if (activeTrigger?.kind !== 'heading') return false;
    const title = (activeTrigger.pageTitle ?? '').trim().toLowerCase();
    if (!title) return false;
    return !pages.some((p) => p.title.toLowerCase() === title);
  }, [activeTrigger, pages]);

  const currentParsedDate =
    parsedDate && activeTrigger && parsedDate.query === activeTrigger.query.trim()
      ? parsedDate
      : null;
  const parsedDateIso = currentParsedDate?.isoDate ?? null;
  const parsedDateTime = currentParsedDate?.time ?? null;

  const autocompleteOptions = useMemo(() => {
    if (!activeTrigger) return [];
    const effectiveUserMacros = userMacrosProp ?? useAppStore.getState().userMacros;
    return buildAutocompleteOptions({
      trigger: activeTrigger,
      pages,
      tags,
      extensions,
      todayDate,
      t,
      activePageId,
      blockRefs: remoteBlockRefs,
      headings: remoteHeadings,
      parsedDateIso,
      parsedDateTime,
      userMacros: effectiveUserMacros,
      slashItems,
    });
  }, [
    slashItems,
    activeTrigger,
    pages,
    tags,
    extensions,
    todayDate,
    t,
    activePageId,
    remoteBlockRefs,
    remoteHeadings,
    parsedDateIso,
    parsedDateTime,
    userMacrosProp,
  ]);

  useEffect(() => {
    setAcIndex(0);
  }, [triggerKey]);

  /**
   * An edit that the editor makes itself. The field has it at once, not at React's next turn: a step
   * or a save that comes with it, and the next key, take the text from there.
   */
  const commitProgrammaticDraft = (
    nextText: string,
    nextStart: number,
    nextEnd: number = nextStart,
    options?: { focus?: boolean; edit?: TextEdit },
  ) => {
    // While the keys wait it is one of them, and nothing stays selected: a letter composed would take
    // its place, whatever key was pressed after it.
    const isHeld = stepKeys?.isHolding(block.id);
    if (isHeld && !stepKeys?.holdChange(block.id, draftRef.current, nextText)) return;
    const from = isHeld ? nextEnd : nextStart;
    const clampedStart = Math.max(0, Math.min(nextText.length, from));
    const clampedEnd = Math.max(clampedStart, Math.min(nextText.length, nextEnd));
    const el = textareaRef.current;
    if (el) {
      el.value = nextText;
      if (document.activeElement === el) el.setSelectionRange(clampedStart, clampedEnd);
    }
    pendingProgrammaticSelectionRef.current = {
      expectedDraft: nextText,
      start: clampedStart,
      end: clampedEnd,
      focus: options?.focus,
    };
    editLog.note(draftRef.current, nextText, null, options?.edit);
    draftRef.current = nextText;
    setDraft(nextText);
    setCaret(clampedStart);
    onCaretPositionChangeRef.current?.(block.id, clampedStart);
    setSelectionRange(
      clampedStart < clampedEnd ? { start: clampedStart, end: clampedEnd } : null,
    );
    setSelectionSyncSeq((n) => n + 1);
  };

  const applyAutocompleteOption = async (option: AutocompleteOption) => {
    if (!activeTrigger) return;
    const initialDraft = draft;
    const before = initialDraft.slice(0, activeTrigger.start);
    let after = initialDraft.slice(activeTrigger.end);

    if ((option.kind === 'wikilink' || option.kind === 'heading') && after.startsWith(']]')) {
      after = after.slice(2);
    }
    if (option.kind === 'blockref' && after.startsWith('))')) {
      after = after.slice(2);
    }
    if (option.kind === 'macro' && after.startsWith('}}')) {
      after = after.slice(2);
    }

    if (option.action === 'todo') {
      const cleaned = `${before}${after}`.replace(/^\s+/, '');
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret, { focus: true });
      setDismissedTriggerKey(null);
      if (!block.isTask) {
        takeStep(onToggleTask?.(block.id, cleaned), cleaned);
      } else {
        void saveDraft(cleaned);
      }
      return;
    }

    if (option.action === 'ai-writing') {
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      if (cleaned !== block.text) {
        void saveDraft(cleaned);
      }
      onOpenAiWriting?.(block.id, cleaned, 'block');
      return;
    }

    if (option.action === 'extension' && option.extensionId && option.commandId) {
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      if (cleaned !== block.text) {
        void saveDraft(cleaned);
      }
      void onRunExtensionCommand?.(option.extensionId, option.commandId);
      return;
    }

    if (option.action === 'contribution' && option.contribution) {
      // An extension's `/` entry runs on this block (`ctx.block`), the page saved first so that
      // the block is read as shown.
      const item = option.contribution;
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      const saved = cleaned !== block.text ? saveDraft(cleaned) : undefined;
      void Promise.resolve(saved).then(() =>
        useAppStore.getState().activateExtensionContribution(item, {
          ...(activePageId ? { pagePath: activePageId } : {}),
          ...(block.line !== undefined ? { line: block.line } : {}),
        }),
      );
      return;
    }

    if (option.action === 'date-picker') {
      setSlashSubPicker('date');
      return;
    }

    if (option.action === 'x-embed') {
      setSlashSubPicker('x-embed');
      return;
    }

    if (option.action === 'youtube-embed') {
      setSlashSubPicker('youtube-embed');
      return;
    }
    if (option.action === 'media-embed') {
      setSlashSubPicker('media-embed');
      return;
    }
    if (option.action === 'social-embed') {
      setSlashSubPicker('social-embed');
      return;
    }

    if (option.action === 'encrypt-inline') {
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      setSlashSubPicker(null);
      if (cleaned !== block.text) {
        void saveDraft(cleaned);
      }
      onEncryptSelection?.(cleaned);
      return;
    }

    if (option.action === 'template') {
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      setSlashSubPicker(null);
      if (cleaned !== block.text) {
        void saveDraft(cleaned);
      }
      useAppStore.getState().setTemplatePickerOpen(true);
      return;
    }

    if (option.action === 'image') {
      const trimmedBefore = before.replace(/[ \t]+$/, '');
      const cleaned =
        trimmedBefore.length > 0 && after.length > 0 && !/^\s/.test(after)
          ? `${trimmedBefore} ${after}`
          : `${trimmedBefore}${after}`;
      const nextCaret = trimmedBefore.length;
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      setSlashSubPicker(null);
      if (cleaned !== block.text) {
        void saveDraft(cleaned);
      }
      onRequestInsertImage?.(block.id, nextCaret, cleaned);
      return;
    }

    if (option.action === 'drawing') {
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setDismissedTriggerKey(null);
      setSlashSubPicker(null);
      if (cleaned !== block.text) {
        void saveDraft(cleaned);
      }
      onOpenDrawingBoard?.();
      return;
    }

    let insert = option.insertText ?? '';
    let customSelection: { start: number; end: number } | null = null;
    if (option.action === 'flashcard') {
      if (before.trim().length === 0) {
        insert = ' :: ';
        customSelection = { start: before.length, end: before.length };
      } else {
        insert = before.endsWith(' ') ? ':: ' : ' :: ';
      }
    }
    if (
      option.kind === 'blockref' &&
      !option.blockRefExplicitId &&
      option.blockRefPageId &&
      option.blockRefBlockId &&
      onEnsureBlockRefId
    ) {
      const ensured = await onEnsureBlockRefId(option.blockRefPageId, option.blockRefBlockId);
      if (draftRef.current !== initialDraft) return;
      if (ensured) {
        insert = `((${ensured}))`;
      }
    }

    const nextText = `${before}${insert}${after}`;
    const sel = customSelection ?? computeAutocompleteSelection(option, before.length, insert.length);

    commitProgrammaticDraft(nextText, sel.start, sel.end, { focus: true });
    setDismissedTriggerKey(null);
    setSlashSubPicker(null);
    void saveDraft(nextText);
  };

  const insertDateTokenFromSlash = (token: string) => {
    if (!activeTrigger) return;
    const before = draft.slice(0, activeTrigger.start);
    const after = draft.slice(activeTrigger.end);
    const spacer = after.startsWith(' ') || after.length === 0 ? '' : ' ';
    const nextText = `${before}${token}${spacer}${after}`;
    const nextCaret = before.length + token.length + spacer.length;
    commitProgrammaticDraft(nextText, nextCaret, nextCaret, { focus: true });
    setSlashSubPicker(null);
    setDismissedTriggerKey(null);
    void saveDraft(nextText);
  };

  const runAutoOfflineArchive = useCallback(
    async (url: string, expectedText: string) => {
      if (
        !editable ||
        !onPasteMarkdown ||
        !activePageId ||
        useAppStore.getState().settings?.autoSaveLinksOffline !== true
      ) {
        return;
      }
      const res = await offlineArchiveUrl(url, { isAuto: true, pagePath: activePageId });
      if (!res.ok || !res.markdown) {
        if (
          !res.unsupported &&
          res.errorCode !== 'disabled' &&
          res.errorCode !== 'browser_unsupported'
        ) {
          useAppStore.getState().pushToast({
            id: `offline-archive-auto-err-${Date.now()}`,
            message:
              res.errorCode === 'locked' || res.errorCode === 'note_locked'
                ? t('offlineArchiveBlocked')
                : res.error || t('offlineArchiveError'),
            tone: 'warning',
          });
        }
        return;
      }
      if (
        draftRef.current.trim() !== expectedText.trim() ||
        composingRef.current ||
        pastingRef.current
      ) {
        return;
      }
      const saved = await onPasteMarkdown(block.id, '', 0, 0, res.markdown, true);
      if (saved === null) return;
      keptRef.current = null;
      baseRef.current = saved;
      draftRef.current = saved;
      lastCommittedRef.current = saved;
      onDraftBaseRef.current?.(block.id, saved);
      flushSync(() => {
        setDraft(saved);
      });
      await onRichBlocksReload?.();
      const message = res.archivePageTitle
        ? t('offlineArchiveSavedPage', { title: res.archivePageTitle })
        : res.savedImages > 0
          ? tp('offlineArchiveSavedWithImages', res.savedImages)
          : t('offlineArchiveSaved');
      useAppStore.getState().pushToast({
        id: `offline-archive-auto-ok-${Date.now()}`,
        message,
        tone: 'success',
      });
    },
    [activePageId, block.id, editable, onPasteMarkdown, onRichBlocksReload, t, tp],
  );

  const insertEmbedMarkdownFromSlash = (markdown: string) => {
    if (!activeTrigger) return;
    const before = draft.slice(0, activeTrigger.start);
    const after = draft.slice(activeTrigger.end);
    const nextText = `${before}${markdown}${after}`;
    const nextCaret = before.length + markdown.length;
    commitProgrammaticDraft(nextText, nextCaret, nextCaret, { focus: true });
    setSlashSubPicker(null);
    setDismissedTriggerKey(null);
    void saveDraft(nextText);
    if (
      before.trim() === '' &&
      after.trim() === '' &&
      useAppStore.getState().settings?.autoSaveLinksOffline === true
    ) {
      const candidate = extractArchivableStandaloneUrl(markdown);
      if (candidate) {
        void runAutoOfflineArchive(candidate, nextText);
      }
    }
  };

  const syncTextareaSelection = (el: HTMLTextAreaElement) => {
    // Do not let a keyup/select fired before React commits a programmatic edit clobber the caret.
    if (pendingProgrammaticSelectionRef.current !== null) {
      return;
    }
    const start = el.selectionStart ?? el.value.length;
    const end = el.selectionEnd ?? start;
    setCaret(start);
    onCaretPositionChange?.(block.id, start);
    setSelectionRange(start < end ? { start, end } : null);
  };

  const selectedText =
    isFocused && editable && selectionRange && selectionRange.end > selectionRange.start
      ? draft.slice(selectionRange.start, selectionRange.end)
      : '';

  const handleFormatSelection = (action: SelectionFormatAction) => {
    const el = textareaRef.current;
    const start = selectionRange?.start ?? el?.selectionStart ?? 0;
    const end = selectionRange?.end ?? el?.selectionEnd ?? start;
    // (While the keys wait, one of them may cut the text in the middle of what is selected.)
    if (end <= start || stepKeys?.isHolding(block.id)) return;
    const { nextText, nextStart, nextEnd } = applySelectionFormat(draft, start, end, action);
    // (Before the save: the browser's shell can tell the lock, which asks for the draft, within it.)
    commitProgrammaticDraft(nextText, nextStart, nextEnd, { focus: true });
    void saveDraft(nextText);
  };

  const handleDraftChange = (val: string, el: HTMLTextAreaElement) => {
    if (stepKeys?.isHolding(block.id)) {
      if (composingRef.current) {
        splitCompLatestRef.current = val;
        setDraft(val);
        return;
      }
      const shown = draftRef.current;
      const ops = extractSplitChangeOps(shown, val);
      if (
        splitCompSettledRef.current !== null &&
        ops.length === 1 &&
        ops[0]?.type === 'insert' &&
        ops[0].text === splitCompSettledRef.current
      ) {
        splitCompSettledRef.current = null;
        if (splitCompSettledTimerRef.current !== null) {
          window.clearTimeout(splitCompSettledTimerRef.current);
          splitCompSettledTimerRef.current = null;
        }
        return;
      }
      const { start = 0, end = 0 } = selectionRange ?? {};
      const [before, after] = [shown.slice(0, start), shown.slice(end)];
      const isInPlace = end > start && val.startsWith(before) && val.slice(start).endsWith(after);
      const put = isInPlace ? val.slice(start, val.length - after.length) : undefined;
      if (stepKeys.holdChange(block.id, shown, val, put)) {
        draftRef.current = val;
        setDraft(val);
      }
      return;
    }

    skipBlurCommitRef.current = false;
    lastCommittedRef.current = null;
    pendingProgrammaticSelectionRef.current = null;
    const wasPaste = justPastedRef.current;
    justPastedRef.current = false;
    const undoTop = inputRuleUndoRef.current[inputRuleUndoRef.current.length - 1];
    if (undoTop && val !== undoTop.textAfter) {
      inputRuleUndoRef.current = [];
    }
    const cursor = el.selectionStart ?? val.length;
    editLog.note(draft, val, (el.selectionEnd ?? cursor) === cursor ? cursor : null);
    draftRef.current = val;
    setDraft(val);
    syncTextareaSelection(el);

    // Evaluate built-in and extension input rules via brulion-app-editor::inputrules on typing only
    if (!wasPaste && cursor > 0 && val.length === draft.length + 1) {
      const ch = val[cursor - 1]!;
      const store = useAppStore.getState();
      const extRules = store.restrictedMode ? undefined : store.extensionOverlay?.inputRules;
      if (shouldCheckInputRule(ch, val, cursor, extRules)) {
        const mark = editLog.open();
        void store.evaluateInputRule(val, cursor, false).then((hit) => settleInputRule(mark, hit));
      }
    }
  };

  /**
   * Puts an input rule's replacement into the draft: at the span the rule matched, found again
   * after whatever was typed since the rule was asked (more text after it, text before it, other
   * rules' replacements). Nothing is replaced when the matched characters themselves were edited,
   * when the draft was changed by something the edit log does not know, or when the editor is
   * gone. The caret and the selection stay on the characters they were on.
   */
  const applyInputRule = (mark: EditMark, hit: EditorInputRuleResult) => {
    const el = textareaRef.current;
    const current = el ? el.value : null;
    const span =
      current !== null ? editLog.locate(mark, { from: hit.from, to: hit.to }, current) : null;
    editLog.close(mark);
    if (!el || current === null || !span) return;
    const selStart = el.selectionStart ?? current.length;
    const next = replaceSpan(current, span, hit.replace, {
      start: selStart,
      end: el.selectionEnd ?? selStart,
    });
    if (next.text === current) return;
    // (While the keys wait the step has the text, and this change with it.)
    const keys = stepKeysRef.current;
    if (keys?.isHolding(block.id) && !keys.holdChange(block.id, current, next.text)) return;
    const direction = el.selectionDirection;
    // At once, not at React's next turn: a key that comes before the field shows the replacement
    // would be typed into the old text and take the replacement away again.
    flushSync(() => {
      setDraft((cur) => (cur === current ? next.text : cur));
    });
    const input = textareaRef.current;
    if (!input || input.value !== next.text) return;
    draftRef.current = next.text;
    inputRuleUndoRef.current.push({
      textBefore: current,
      textAfter: next.text,
      caretBefore: selStart,
    });
    if (inputRuleUndoRef.current.length > 16) {
      inputRuleUndoRef.current.shift();
    }
    editLog.note(current, next.text, null, {
      start: span.from,
      removed: span.to - span.from,
      inserted: hit.replace.length,
    });
    input.setSelectionRange(next.start, next.end, direction ?? undefined);
    setCaret(next.start);
    onCaretPositionChangeRef.current?.(block.id, next.start);
    setSelectionRange(next.start < next.end ? { start: next.start, end: next.end } : null);
  };

  const settleInputRule = (mark: EditMark, hit: EditorInputRuleResult | null) => {
    if (!hit?.matched) {
      editLog.close(mark);
      return;
    }
    const el = textareaRef.current;
    if (composingRef.current && !(el && editLog.untouched(mark, el.value))) {
      // More was typed and an IME composition is on: the text under it is the IME's, and
      // writing the field now would break it. (An answer that finds the text as it was asked
      // about is applied at once, as it always was.)
      heldInputRulesRef.current.push({ mark, hit });
      return;
    }
    applyInputRule(mark, hit);
  };

  /** Ctrl/Cmd+Shift+V where the engine pasted nothing: the clipboard's text, read through its API. */
  const pastePlainFromClipboard = (el: HTMLTextAreaElement) => {
    const sayUnavailable = () =>
      useAppStore.getState().pushToast({
        id: 'paste-plain-unavailable',
        message: t('pastePlainUnavailable'),
        tone: 'warning',
      });
    const read = typeof navigator !== 'undefined' ? navigator.clipboard?.readText : undefined;
    if (!read) {
      sayUnavailable();
      return;
    }
    void read
      .call(navigator.clipboard)
      .then((raw) => {
        if (textareaRef.current !== el || !raw) return;
        const text = raw.replace(/\r\n?/g, '\n');
        // The same rules as a paste event's: a list is blocks, never "- - a" in one block.
        const blocks = canPlacePlainBlocks() ? plainBlockMarkdown(text) : null;
        if (blocks !== null) {
          placePlainBlocks(el, blocks);
          return;
        }
        if (text.length > MAX_PASTE_HTML_BYTES && needsBlockPaste(text)) {
          useAppStore
            .getState()
            .pushToast({ id: 'paste-html-tooLarge', message: t('pasteHtmlTooLarge'), tone: 'warning' });
        }
        const current = el.value;
        const start = el.selectionStart ?? current.length;
        const end = Math.max(start, el.selectionEnd ?? start);
        const caretAfter = start + text.length;
        const next = `${current.slice(0, start)}${text}${current.slice(end)}`;
        commitProgrammaticDraft(next, caretAfter, caretAfter, {
          focus: true,
          edit: { start, removed: end - start, inserted: text.length },
        });
      })
      .catch(sayUnavailable);
  };

  /**
   * A paste with `text/html` (copied from a browser, an office suite, a mail client): its plain
   * text goes in at once, as a plain paste's would, and the shell's Markdown of the HTML takes its
   * place when it comes (`htmlPaste.ts`) — unless the plain text was edited meanwhile. One line of
   * inline Markdown replaces the span here (as an input rule's answer does, IME compositions
   * respected); Markdown with blocks goes to the outliner's `pasteMarkdown`. Any other answer
   * leaves the plain text, and a failure says so. Not into a code or HTML block (its text is
   * source), while a step is on its way that may take the block away, during an IME composition or in
   * Vim's normal mode: the
   * browser's own paste goes on there.
   */
  const pasteRichText = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    if (
      block.kind === 'code' ||
      block.kind === 'html' ||
      stepKeys?.isMoving(block.id) ||
      composingRef.current ||
      (vimModeEnabled && vimMode === 'normal')
    ) {
      return;
    }
    const paste = readHtmlPaste(event.clipboardData);
    if (!paste) return;
    event.preventDefault();
    event.stopPropagation();
    const el = event.currentTarget;
    const current = el.value;
    const start = el.selectionStart ?? current.length;
    const end = Math.max(start, el.selectionEnd ?? start);
    const next = `${current.slice(0, start)}${paste.text}${current.slice(end)}`;
    const caretAfter = start + paste.text.length;
    skipBlurCommitRef.current = false;
    lastCommittedRef.current = null;
    commitProgrammaticDraft(next, caretAfter, caretAfter, {
      focus: true,
      edit: { start, removed: end - start, inserted: paste.text.length },
    });
    const mark = editLog.open();
    const edges = plainEdges(paste.text);
    void requestHtmlPaste(useAppStore.getState().pasteHtml, paste.html, paste.text).then((answer) =>
      settleHtmlPaste(mark, { from: start + edges.lead, to: caretAfter - edges.trail }, answer),
    );
  };

  const settleHtmlPaste = (
    mark: EditMark,
    span: { from: number; to: number },
    answer: HtmlPasteAnswer,
  ) => {
    if (answer.kind !== 'result') {
      editLog.close(mark);
      useAppStore.getState().pushToast({
        id: `paste-html-${answer.kind}`,
        message: t(answer.kind === 'tooLarge' ? 'pasteHtmlTooLarge' : 'pasteHtmlFailed'),
        tone: 'warning',
      });
      return;
    }
    const { result } = answer;
    if (result.droppedImages > 0) {
      useAppStore.getState().pushToast({
        id: 'paste-html-images-dropped',
        message: t('pasteHtmlImagesDropped', { count: result.droppedImages }),
        tone: 'neutral',
      });
    }
    const markdown = result.markdown;
    if (result.outcome !== 'converted' || markdown === undefined) {
      editLog.close(mark);
      return;
    }
    if (!needsBlockPaste(markdown)) {
      settleInputRule(mark, { matched: true, from: span.from, to: span.to, replace: markdown });
      return;
    }
    const el = textareaRef.current;
    const current = el ? el.value : null;
    const located = current !== null ? editLog.locate(mark, span, current) : null;
    editLog.close(mark);
    if (!el || current === null || !located || composingRef.current) return;
    const rest = `${current.slice(0, located.from)}${current.slice(located.to)}`;
    void pasteBlocks(rest, located.from, markdown);
  };

  /**
   * Pastes `markdown` into the block with the outliner's block rules, at `at` of `rest` (the
   * draft without what the paste replaces). The block is saved with the paste, in one step: a
   * blur meanwhile saves nothing over it. Until the answer is there (some milliseconds) the field
   * is read-only and takes no keys: a key typed then is lost, never put where the answer will
   * write. When it was not saved, `keepPlain` puts its text into the draft.
   */
  const pasteBlocks = async (
    rest: string,
    at: number,
    markdown: string,
    plain = false,
    keepPlain?: () => void,
  ): Promise<void> => {
    if (!onPasteMarkdown || pastingRef.current) {
      keepPlain?.();
      return;
    }
    skipBlurCommitRef.current = true;
    let settle = () => {};
    pastingRef.current = new Promise((resolve) => {
      settle = resolve;
    });
    setPasting(true);
    let isSaved = false;
    try {
      const saved = await onPasteMarkdown(block.id, rest, at, at, markdown, plain);
      if (saved === null) return;
      isSaved = true;
      keptRef.current = null;
      baseRef.current = saved;
      // (Here too for an editor that is gone: nothing draws the new draft any more.)
      draftRef.current = saved;
      lastCommittedRef.current = saved;
      onDraftBaseRef.current?.(block.id, saved);
      flushSync(() => {
        setDraft(saved);
      });
    } finally {
      // Writable again in every case, errors included.
      skipBlurCommitRef.current = false;
      pastingRef.current = null;
      setPasting(false);
      if (!isSaved) keepPlain?.();
      settle();
    }
  };

  /**
   * A paste of plain text only (`readPlainBlockPaste`: a list, several lines, a line that starts
   * a block) goes through the same block rules as converted HTML, so that a Markdown list lands
   * as list items and not as "- - a" inside one. Not into a code, HTML or table block (their
   * text is source), while a step is on its way that may take the block away, during an IME
   * composition or in Vim's normal
   * mode: the browser's own paste goes on there. When the editor cannot place it, the text goes
   * in as the browser would have put it. Returns whether the paste was taken.
   */
  const canPlacePlainBlocks = () =>
    Boolean(onPasteMarkdown) &&
    block.kind !== 'code' &&
    block.kind !== 'html' &&
    block.kind !== 'table' &&
    !stepKeys?.isMoving(block.id) &&
    !composingRef.current &&
    !pastingRef.current &&
    !(vimModeEnabled && vimMode === 'normal');

  /** Puts `markdown` (plain text with block structure) over the selection of `el` by the block rules. */
  const placePlainBlocks = (el: HTMLTextAreaElement, markdown: string) => {
    const current = el.value;
    const start = el.selectionStart ?? current.length;
    const end = Math.max(start, el.selectionEnd ?? start);
    const rest = `${current.slice(0, start)}${current.slice(end)}`;
    void pasteBlocks(rest, start, markdown, true, () => {
      const caretAfter = start + markdown.length;
      commitProgrammaticDraft(`${rest.slice(0, start)}${markdown}${rest.slice(start)}`, caretAfter, caretAfter, {
        focus: true,
        edit: { start, removed: end - start, inserted: markdown.length },
      });
    });
  };

  const pastePlainBlocks = (event: ClipboardEvent<HTMLTextAreaElement>, plain: boolean): boolean => {
    if (!canPlacePlainBlocks()) return false;
    const markdown = readPlainBlockPaste(event.clipboardData, plain);
    if (markdown === null) {
      if (isTooLargePlainBlockPaste(event.clipboardData, plain)) {
        useAppStore
          .getState()
          .pushToast({ id: 'paste-html-tooLarge', message: t('pasteHtmlTooLarge'), tone: 'warning' });
      }
      return false;
    }
    event.preventDefault();
    event.stopPropagation();
    placePlainBlocks(event.currentTarget, markdown);
    return true;
  };

  const handleCompositionStart = () => {
    composingRef.current = true;
    if (stepKeys?.isHolding(block.id)) {
      splitCompBaseRef.current = draftRef.current;
      splitCompLatestRef.current = draftRef.current;
      stepKeys.setComposing(block.id, true);
    }
  };

  const handleCompositionEnd = (event: CompositionEvent<HTMLTextAreaElement>) => {
    composingRef.current = false;
    if (splitCompBaseRef.current !== null) {
      const base = splitCompBaseRef.current;
      const latest = splitCompLatestRef.current ?? base;
      splitCompBaseRef.current = null;
      splitCompLatestRef.current = null;
      if (stepKeys?.isHolding(block.id)) {
        const isShown = stepKeys.holdChange(block.id, base, latest);
        if (base === latest && event.data) {
          stepKeys.holdText(block.id, event.data);
          splitCompSettledRef.current = event.data;
          if (splitCompSettledTimerRef.current !== null) {
            window.clearTimeout(splitCompSettledTimerRef.current);
          }
          splitCompSettledTimerRef.current = window.setTimeout(() => {
            splitCompSettledRef.current = null;
            splitCompSettledTimerRef.current = null;
          }, 0);
        }
        setDraft(isShown ? latest : base);
        stepKeys.setComposing(block.id, false);
        return;
      }
      setDraft(base);
      return;
    }
    if (heldInputRulesRef.current.length === 0 || heldInputRulesTimerRef.current !== null) return;
    // After the composition's own last `input` (it comes before or after this event, by browser).
    heldInputRulesTimerRef.current = window.setTimeout(() => {
      heldInputRulesTimerRef.current = null;
      if (composingRef.current) return;
      const held = heldInputRulesRef.current;
      heldInputRulesRef.current = [];
      for (const { mark, hit } of held) applyInputRule(mark, hit);
    }, 0);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    stepKeys?.noteCopyKey(block.id, event);
    // A block paste is on its way: no key acts on the text the answer is about to replace.
    if (pastingRef.current) {
      event.preventDefault();
      return;
    }
    // Escape dismisses open slash sub-pickers and autocomplete popovers even if an Android IME
    // (Gboard) still reports `isComposing` on the word before the trigger.
    if (event.key === 'Escape' && slashSubPicker !== null) {
      event.preventDefault();
      event.stopPropagation();
      setSlashSubPicker(null);
      return;
    }
    if (event.key === 'Escape' && activeTrigger && slashSubPicker === null) {
      event.preventDefault();
      event.stopPropagation();
      setDismissedTriggerKey(triggerKey);
      return;
    }
    // An IME composition (Polish/German dead keys, CJK, Gboard's suggestions) owns its keys:
    // Enter there confirms the composed text, it does not split the block. (`keyCode` 229 alone
    // is no composition: Android WebView reports it for ordinary typing.)
    if (event.nativeEvent.isComposing) return;
    const mod = event.ctrlKey || event.metaKey;
    const lower = event.key.toLowerCase();

    // One undo (Ctrl+Z / Cmd+Z) brings back the text as typed before an input rule fired.
    if (mod && !event.altKey && !event.shiftKey && lower === 'z') {
      const top = inputRuleUndoRef.current[inputRuleUndoRef.current.length - 1];
      if (top && draftRef.current === top.textAfter) {
        event.preventDefault();
        event.stopPropagation();
        inputRuleUndoRef.current.pop();
        draftRef.current = top.textBefore;
        flushSync(() => {
          setDraft(top.textBefore);
        });
        const input = textareaRef.current;
        if (input) {
          input.setSelectionRange(top.caretBefore, top.caretBefore);
          setCaret(top.caretBefore);
          onCaretPositionChangeRef.current?.(block.id, top.caretBefore);
          setSelectionRange(null);
        }
        return;
      }
    }

    // Ctrl/Cmd+Shift+V: the paste that follows is plain text. The engine pastes while handling
    // this very key; one that does not (no such shortcut) gets the text from the clipboard API.
    if (
      editable &&
      isPlainPasteKey(event) &&
      !(vimModeEnabled && vimMode === 'normal') &&
      !stepKeys?.isHolding(block.id)
    ) {
      plainPasteArm.arm();
      const el = event.currentTarget;
      const before = el.value;
      window.setTimeout(() => {
        if (!plainPasteArm.consume() || textareaRef.current !== el || el.value !== before) return;
        pastePlainFromClipboard(el);
      }, 0);
    }

    // A step is on its way and the keys wait for it (`outlineSteps.ts`). IME and dead keys go on to
    // the browser: what they compose is taken from the field's change. A key that is not the
    // editor's (a shortcut of the app) goes on too.
    const isVimCommand = vimModeEnabled && vimMode !== 'insert';
    if (
      stepKeys?.waitsFor(block.id, event, event.currentTarget) ||
      (isVimCommand && stepKeys?.isMoving(block.id))
    ) {
      const isVimKey = vimModeEnabled && mapKeyboardEventToVimKey(event, vimMode) !== null;
      if (!composingRef.current && stepKeys.holdKey(block.id, splitKeyOf(event), isVimKey)) {
        event.preventDefault();
        event.stopPropagation();
      }
      return;
    }

    // Autocomplete navigation takes priority while popover is open
    if (activeTrigger && slashSubPicker === null) {
      if (event.key === 'ArrowDown' && autocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        setAcIndex((prev) => (prev + 1) % autocompleteOptions.length);
        return;
      }
      if (event.key === 'ArrowUp' && autocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        setAcIndex(
          (prev) => (prev - 1 + autocompleteOptions.length) % autocompleteOptions.length,
        );
        return;
      }
      if (
        !event.altKey &&
        !mod &&
        (event.key === 'Enter' || event.key === 'Tab') &&
        autocompleteOptions.length > 0
      ) {
        event.preventDefault();
        event.stopPropagation();
        const chosen = autocompleteOptions[acIndex] ?? autocompleteOptions[0];
        if (chosen) {
          void applyAutocompleteOption(chosen);
        }
        return;
      }
    }

    // Shift+F10 / ContextMenu key: open SpellPopover if caret on misspelled word, else BlockMenu
    if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      event.preventDefault();
      event.stopPropagation();
      const rect = event.currentTarget.getBoundingClientRect();
      const anchor = { x: rect.left + 24, y: rect.bottom + 4 };
      const pos = event.currentTarget.selectionStart ?? 0;
      const hitMark = spellMarks.find((m) => pos >= m.from && pos <= m.to);
      if (hitMark && onOpenSpellPopover) {
        onOpenSpellPopover(block.id, hitMark, anchor);
      } else {
        onOpenBlockMenu?.(block.id, anchor);
      }
      return;
    }

    // Alt+Enter inside (or on the boundary of) a [[wiki-link]] follows the target page
    if (event.altKey && !mod && !event.shiftKey && event.key === 'Enter') {
      const pos = event.currentTarget.selectionStart ?? caret;
      const wikiLink = findWikiLinkAtCaret(draft, pos);
      if (wikiLink) {
        const openTarget = onOpenLink
          ? () => onOpenLink(wikiLink.target)
          : onOpenPage
            ? (() => {
                const resolved = resolvePageByWikilink(pages, wikiLink.target);
                return resolved ? () => onOpenPage(resolved.id) : null;
              })()
            : null;
        if (openTarget) {
          event.preventDefault();
          event.stopPropagation();
          const isDirty = draft !== block.text || isTyped(draft);
          if (isDirty) {
            skipBlurCommitRef.current = true;
            lastCommittedRef.current = draft;
          }
          const finish = () => {
            openTarget();
            if (textareaRef.current && document.activeElement === textareaRef.current) {
              skipBlurCommitRef.current = false;
            }
          };
          const isTaken = stepKeys?.ownsText(block.id);
          const commit = isDirty && !isTaken ? onCommitText?.(block.id, draft) : undefined;
          if (commit && typeof (commit as PromiseLike<unknown>).then === 'function') {
            void Promise.resolve(commit).finally(finish);
          } else {
            finish();
          }
          return;
        }
      }
    }

    // Alt+Enter on a task block opens TaskStatusMenu
    if (event.altKey && !mod && event.key === 'Enter' && block.isTask && onOpenTaskStatusMenu) {
      event.preventDefault();
      event.stopPropagation();
      const rect = event.currentTarget.getBoundingClientRect();
      onOpenTaskStatusMenu(block.id, { x: rect.left, y: rect.bottom + 4, rect: toAnchorRect(rect) });
      return;
    }

    // Ctrl/Cmd+A twice selects all blocks in the outliner
    if (mod && lower === 'a' && !event.shiftKey && !event.altKey && onSelectAllBlocks) {
      const start = event.currentTarget.selectionStart ?? 0;
      const end = event.currentTarget.selectionEnd ?? 0;
      if (draft.length === 0 || (start === 0 && end === draft.length)) {
        event.preventDefault();
        event.stopPropagation();
        onSelectAllBlocks();
        return;
      }
    }

    // Optional Vim Mode: prefer cross-block Vim handler when available
    if (vimModeEnabled) {
      const offset = event.currentTarget.selectionStart ?? draft.length;
      if (onCrossBlockVimKey && onCrossBlockVimKey(block.id, event, draft, offset)) {
        return;
      }
      if (onVimFeed) {
        const vimKey = mapKeyboardEventToVimKey(event, vimMode);
        if (vimKey !== null) {
          event.preventDefault();
          event.stopPropagation();
          const pos = offsetToVimPosition(draft, offset);
          void onVimFeed({
            text: draft,
            line: pos.line,
            column: pos.column,
            mode: vimMode,
            key: vimKey,
            ctrl: event.ctrlKey,
            alt: event.altKey,
            shift: event.shiftKey,
          }).then((res) => {
            if (!res) return;
            const nextText = res.text;
            const nextOffset = vimPositionToOffset(nextText, {
              line: res.line,
              column: res.column,
            });
            const changed = nextText !== draft;
            setDraft(nextText);
            setCaret(nextOffset);
            if (changed) {
              void saveDraft(nextText);
            }
            requestAnimationFrame(() => {
              const el = textareaRef.current;
              if (el && focusIfAllowed(el)) el.setSelectionRange(nextOffset, nextOffset);
            });
          });
          return;
        }
      }
    }

    // Typing the closing character that already stands at the caret steps over it instead of
    // doubling it (`(x|)` + `)` → `(x)|`).
    if (
      !mod &&
      !event.altKey &&
      (!vimModeEnabled || vimMode === 'insert') &&
      AUTO_CLOSE_CLOSERS.has(event.key)
    ) {
      const start = event.currentTarget.selectionStart ?? draft.length;
      const end = event.currentTarget.selectionEnd ?? start;
      if (start === end && draft[start] === event.key) {
        event.preventDefault();
        const next = start + 1;
        setCaret(next);
        event.currentTarget.setSelectionRange(next, next);
        return;
      }
    }

    // Auto-closing pairs (`()`, `[]`, `""`, `` `` ``) outside inline code/math
    if (
      !mod &&
      !event.altKey &&
      (!vimModeEnabled || vimMode === 'insert') &&
      event.key in AUTO_CLOSE_PAIRS
    ) {
      const start = event.currentTarget.selectionStart ?? draft.length;
      const end = event.currentTarget.selectionEnd ?? start;
      const closeChar = AUTO_CLOSE_PAIRS[event.key]!;
      const nextChar = draft[end] ?? '';
      const prevChar = draft[start - 1] ?? '';
      // `12"` (inches) or `don"t`: a quote right after a letter or digit closes nothing.
      const quoteAfterWord = event.key === '"' && start === end && /[\p{L}\p{N}]/u.test(prevChar);
      // The third one in a row makes a fence line, which has no closing one behind it.
      const isFence = event.key === '`' && start === end && draft.slice(0, start).endsWith('``');
      if (
        !isInsideInlineCodeOrMath(draft, start) &&
        !quoteAfterWord &&
        !isFence &&
        (start < end || !/[A-Za-z0-9]/.test(nextChar))
      ) {
        event.preventDefault();
        skipBlurCommitRef.current = false;
        const inner = draft.slice(start, end);
        const nextText = `${draft.slice(0, start)}${event.key}${inner}${closeChar}${draft.slice(end)}`;
        const nextStart = start + 1;
        const nextEnd = nextStart + inner.length;
        commitProgrammaticDraft(nextText, nextStart, nextEnd);
        return;
      }
    }

    // Undo / Redo (textarea stays mounted; never leave skipBlurCommitRef stuck true)
    if (mod && lower === 'z' && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      takeStep(onUndo?.(block.id, draft));
      return;
    }
    if ((mod && lower === 'z' && event.shiftKey) || (mod && lower === 'y')) {
      event.preventDefault();
      event.stopPropagation();
      takeStep(onRedo?.(block.id, draft));
      return;
    }

    // Toggle task (Ctrl+Enter / Cmd+Enter)
    if (mod && event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      takeStep(onToggleTask?.(block.id, draft));
      return;
    }

    // Toggle fold (Ctrl+. / Cmd+.)
    if (mod && event.key === '.') {
      event.preventDefault();
      event.stopPropagation();
      takeStep(onToggleFold?.(block.id, draft));
      return;
    }

    // Move block up / down (Alt+ArrowUp / Alt+ArrowDown or Alt+Shift+ArrowUp/Down)
    if (event.altKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      event.stopPropagation();
      takeStep(onMoveBlock?.(block.id, event.key === 'ArrowUp' ? 'up' : 'down', draft));
      return;
    }

    // Indent / Outdent (Tab / Shift+Tab)
    if (event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      if (event.shiftKey) {
        takeStep(onOutdentBlock?.(block.id, draft));
      } else {
        takeStep(onIndentBlock?.(block.id, draft));
      }
      return;
    }

    // Split block (Enter without Shift)
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      takeStep(onSplitBlock?.(block.id, event.currentTarget.selectionStart, draft));
      return;
    }

    // Merge with previous block (Backspace at start of block)
    if (event.key === 'Backspace') {
      const start = event.currentTarget.selectionStart ?? 0;
      const end = event.currentTarget.selectionEnd ?? 0;
      if (start === 0 && end === 0) {
        event.preventDefault();
        event.stopPropagation();
        takeStep(onMergePrevious?.(block.id, draft));
        return;
      }
    }

    // Shift+ArrowUp on first line or Shift+ArrowDown on last line enters multi-block selection
    if (event.shiftKey && !event.altKey && !mod && onStartBlockBandSelection) {
      if (event.key === 'ArrowUp') {
        const pos = event.currentTarget.selectionStart ?? 0;
        if (!draft.slice(0, pos).includes('\n')) {
          event.preventDefault();
          event.stopPropagation();
          onStartBlockBandSelection(block.id, 'up');
          return;
        }
      }
      if (event.key === 'ArrowDown') {
        const pos = event.currentTarget.selectionEnd ?? draft.length;
        if (!draft.slice(pos).includes('\n')) {
          event.preventDefault();
          event.stopPropagation();
          onStartBlockBandSelection(block.id, 'down');
          return;
        }
      }
    }

    // Vertical focus navigation between adjacent visible blocks
    if (event.key === 'ArrowUp' && !event.altKey && !mod && !event.shiftKey) {
      const pos = event.currentTarget.selectionStart ?? 0;
      const beforeCursor = draft.slice(0, pos);
      if (!beforeCursor.includes('\n')) {
        event.preventDefault();
        if (!canNavigateUp) {
          return;
        }
        takeStep(onNavigateVertical?.(block.id, 'up', draft));
        return;
      }
    }

    if (event.key === 'ArrowDown' && !event.altKey && !mod && !event.shiftKey) {
      const pos = event.currentTarget.selectionEnd ?? draft.length;
      const afterCursor = draft.slice(pos);
      if (!afterCursor.includes('\n')) {
        event.preventDefault();
        takeStep(onNavigateVertical?.(block.id, 'down', draft));
        return;
      }
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      event.currentTarget.blur();
      onEscapeBlock?.(block.id);
    }
  };

  const handleBlur = (event: FocusEvent<HTMLTextAreaElement>) => {
    const nextFocused = event.relatedTarget as Node | null;
    if (nextFocused && editorWrapRef.current?.contains(nextFocused)) {
      return;
    }
    if (stepKeys?.leave(block.id)) {
      // What was typed is saved with the steps on their way: the block shows it once the note does.
      const left = splitCompBaseRef.current ?? draft;
      if (splitCompBaseRef.current !== null) {
        setDraft(left);
        splitCompBaseRef.current = null;
        splitCompLatestRef.current = null;
      }
      // (Not typed any more: what is typed here next is made from it.)
      keptRef.current = null;
      timesLeftRef.current += 1;
      baseRef.current = left;
      lastCommittedRef.current = null;
      skipBlurCommitRef.current = false;
      onBlurBlock?.(block.id);
      return;
    }
    if (skipBlurCommitRef.current) {
      skipBlurCommitRef.current = false;
    } else if (isKept(draft)) {
      if (keptRef.current?.isSaved) showNoteText();
      // (A step may wait for others still, and leaves the text to this. Sent already, it is that save.)
      else if (keptRef.current?.isOfStep) void saveDraft(draft);
      else lastCommittedRef.current = draft;
    } else if (lastCommittedRef.current === draft) {
      // Already committed this exact text (e.g. via `flushActiveEdits()` before React re-rendered
      // `block.text`); do not send a duplicate `editor.command`.
    } else if (draft !== block.text || isTyped(draft)) {
      void saveDraft(draft);
    }
    onBlurBlock?.(block.id);
  };

  const handleBodyContextMenu = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (!editable || !onOpenBlockMenu) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('.spell-mark')) return;
    // Keep browser context menu if native text is selected
    const nativeSel = window.getSelection?.()?.toString() ?? '';
    if (nativeSel.trim().length > 0) return;
    const textareaEl = textareaRef.current;
    if (textareaEl && textareaEl.selectionEnd > textareaEl.selectionStart) {
      return;
    }
    // Right-clicking inside textarea on a misspelled word opens SpellPopover instead
    if (textareaEl && target === textareaEl && spellMarks.length > 0 && onOpenSpellPopover) {
      const pos = textareaEl.selectionStart ?? 0;
      const hitMark = spellMarks.find((m) => pos >= m.from && pos <= m.to);
      if (hitMark) {
        event.preventDefault();
        event.stopPropagation();
        onOpenSpellPopover(block.id, hitMark, { x: event.clientX, y: event.clientY });
        return;
      }
    }
    event.preventDefault();
    event.stopPropagation();
    onOpenBlockMenu(block.id, { x: event.clientX, y: event.clientY });
  };

  const effectiveIndent = displayIndent ?? block.indent;
  const headingMatch = /^(#{1,3})\s+(.+)$/.exec(block.text);
  const isSeparator = block.text.trim() === '---';
  const calloutMatch = /^>\s*\[!([A-Za-z0-9_-]+)\](?:\s+(.*))?$/.exec(block.text);
  const footnoteDefMatch = !block.isTask
    ? /^\[\^([^\]]+)\]:\s*(.+)$/s.exec(block.text.trim())
    : null;
  const indentStyle = { '--indent': effectiveIndent } as CSSProperties;
  // Document mode: a list item shows its marker ("•" or "1."), anything else none. A block whose
  // kind the backend does not report reads as a paragraph.
  const docListMarker =
    documentMode && block.kind === 'listItem'
      ? /^\d+[.)]$/.test(block.listMarker ?? '')
        ? block.listMarker!
        : '•'
      : null;

  const primaryTick: MarginTick | undefined =
    block.ticks?.[0] ??
    (isFocused
      ? { kind: 'edit', label: t('marginEditing'), description: t('marginEditing') }
      : undefined);

  const isNumericLabel = (label: string) => /^[−\-+]?\d/.test(label);
  const lineCount = Math.max(1, draft.split('\n').length);

  // `rows` only counts hard newlines, so a soft-wrapped line would be clipped by the
  // textarea's `overflow: hidden`. Sync the height to the wrapped content on entering edit
  // mode, on every draft change and whenever the editor's width changes (viewport resize,
  // sidebar toggle, on-screen keyboard).
  const editing = isFocused && editable;
  // Apply programmatic caret/selection updates (autocomplete completion, auto-closing pairs)
  // synchronously right after React writes `draft` to the textarea, before paint or keyup.
  useLayoutEffect(() => {
    if (!editing) return;
    const pending = pendingProgrammaticSelectionRef.current;
    if (!pending) return;
    const el = textareaRef.current;
    if (!el || el.value !== pending.expectedDraft) return;
    pendingProgrammaticSelectionRef.current = null;
    if (pending.focus && document.activeElement !== el && !focusIfAllowed(el)) return;
    el.setSelectionRange(pending.start, pending.end);
    setCaret(pending.start);
    onCaretPositionChangeRef.current?.(block.id, pending.start);
    setSelectionRange(
      pending.start < pending.end ? { start: pending.start, end: pending.end } : null,
    );
  }, [editing, draft, selectionSyncSeq, block.id]);

  const lastFittedHeightRef = useRef<number>(0);
  const lastFittedDraftRef = useRef<string | null>(null);

  const fitTextareaHeight = useCallback(
    (forceReset: boolean, nextDraft: string) => {
      const el = textareaRef.current;
      if (!el) return;
      const prevDraft = lastFittedDraftRef.current;
      const isPureAppend =
        !forceReset &&
        lastFittedHeightRef.current > 0 &&
        prevDraft !== null &&
        nextDraft.startsWith(prevDraft);
      if (isPureAppend) {
        const next = el.scrollHeight;
        if (next > lastFittedHeightRef.current) {
          el.style.height = `${next}px`;
          lastFittedHeightRef.current = next;
        }
      } else {
        el.style.height = 'auto';
        const next = el.scrollHeight;
        // No layout (jsdom, detached or hidden editor): keep the `rows` fallback.
        if (next > 0) {
          el.style.height = `${next}px`;
          lastFittedHeightRef.current = next;
        } else {
          lastFittedHeightRef.current = 0;
        }
      }
      lastFittedDraftRef.current = nextDraft;
    },
    [],
  );

  // Register resize listeners ONCE when entering edit mode (never tear down/recreate per keystroke).
  useLayoutEffect(() => {
    if (!editing) {
      lastFittedHeightRef.current = 0;
      lastFittedDraftRef.current = null;
      return;
    }
    const refitForWidth = () => fitTextareaHeight(true, draftRef.current);
    window.addEventListener('resize', refitForWidth);
    let observer: ResizeObserver | undefined;
    const wrap = editorWrapRef.current;
    if (wrap && typeof ResizeObserver !== 'undefined') {
      let lastWidth = wrap.clientWidth;
      observer = new ResizeObserver(() => {
        // Only a width change re-wraps the text; our own height writes must not loop.
        if (wrap.clientWidth === lastWidth) return;
        lastWidth = wrap.clientWidth;
        refitForWidth();
      });
      observer.observe(wrap);
    }
    return () => {
      window.removeEventListener('resize', refitForWidth);
      observer?.disconnect();
    };
  }, [editing, fitTextareaHeight]);

  // Fit height on entering edit mode and on draft changes without re-registering observers.
  useLayoutEffect(() => {
    if (!editing) return;
    fitTextareaHeight(false, draft);
  }, [editing, draft, fitTextareaHeight]);

  const taskState = normalizeTaskState(block);
  const showStateBadge =
    Boolean(block.isTask) && taskState !== 'todo' && taskState !== 'done';
  const taskStateLabel =
    taskState === 'doing'
      ? t('taskStateDoing')
      : taskState === 'now'
        ? t('taskStateNow')
        : taskState === 'waiting'
          ? t('taskStateWaiting')
          : taskState === 'later'
            ? t('taskStateLater')
            : taskState === 'cancelled'
              ? t('taskStateCancelled')
              : '';
  const priorityLower = (block.priority ?? '').toLowerCase();
  const showPriority = priorityLower === 'a' || priorityLower === 'b' || priorityLower === 'c';
  const priorityLabel =
    priorityLower === 'a'
      ? t('tasksPriorityHigh')
      : priorityLower === 'b'
        ? t('tasksPriorityMedium')
        : t('tasksPriorityLow');
  const blockerCount = block.dependsOn?.length ?? 0;
  const pageInlineCalcs = inlineCalcs ?? richBlocks?.inlineCalcs;
  // The 🔁 rule has a chip where the text writes it as the parser's rule or as its words in the
  // UI's language (the shell names both); the chip opens the menu of the date the rule repeats.
  const recurrenceRules = taskRecurrenceRules(block);
  const showRecurrence =
    recurrenceRules.length > 0 && hasRecurrenceToken(block.text, recurrenceRules);
  const recurrenceChipKind: DateChipKind | null = block.due
    ? 'due'
    : block.scheduled
      ? 'scheduled'
      : block.start
        ? 'start'
        : block.reminder
          ? block.reminderAlarm
            ? 'alarm'
            : 'reminder'
          : null;
  // The chips below stand for these tokens, so the display text drops them (never the source).
  const displayText = taskDisplayText(block);

  const hasMirrorContent =
    isFocused &&
    editable &&
    ((spellEnabled && spellMarks.length > 0) || Boolean(findQuery));

  const renderTaskBox = () => {
    switch (taskState) {
      case 'doing':
        return <span className="task-box task-state--doing" />;
      case 'now':
        return (
          <span className="task-box task-state--now">
            <span className="task-state--now-dot" />
          </span>
        );
      case 'done':
        return (
          <span className="task-box task-box--done">
            <BrulionIcon name="check" size={12} strokeWidth={2.5} />
          </span>
        );
      case 'waiting':
        return (
          <span className="task-box task-state--waiting">
            <Hourglass size={11} />
          </span>
        );
      case 'later':
        return <span className="task-box task-state--later" />;
      case 'cancelled':
        return (
          <span className="task-box task-state--cancelled">
            <X size={11} />
          </span>
        );
      default:
        return <span className="task-box" />;
    }
  };

  const openDateChip = (kind: DateChipKind, event: ReactMouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    const rect = event.currentTarget.getBoundingClientRect();
    onOpenDateChipMenu?.(block.id, kind, { x: rect.left, y: rect.bottom + 6 });
  };

  const detectedRich =
    !isFocused && !headingMatch && !isSeparator && !footnoteDefMatch && !calloutMatch
      ? detectInlineRichBlock(block.text, richBlocks, richOccurrenceIndex)
      : null;

  const activeTagText = isFocused ? draft : block.text;
  const blockTagStyle = useMemo(
    () =>
      isSeparator || detectedRich
        ? null
        : resolveBlockTagStyle(activeTagText, tagStyles, block.kind),
    [activeTagText, block.kind, detectedRich, isSeparator, tagStyles],
  );
  const bodyTagCss = useMemo(() => tagStyleCss(blockTagStyle), [blockTagStyle]);
  const bodyStyle = bodyTagCss ? ({ ...indentStyle, ...bodyTagCss } as CSSProperties) : indentStyle;

  // The Markdown the rendered text (the `data-caret-root` element) is drawn from and where it
  // starts in the block's text: the order of the branches below. A task's text is drawn without
  // the tokens its chips stand for; the mapping lines the two up.
  const renderedSource = (): RenderedSource | null => {
    const text = block.text;
    if (headingMatch) {
      const shown = headingMatch[2] ?? '';
      return { text: shown, base: text.length - shown.length };
    }
    if (isSeparator) return null;
    if (footnoteDefMatch) {
      const shown = footnoteDefMatch[2] ?? '';
      return { text: shown, base: text.trimEnd().length - shown.length };
    }
    if (detectedRich) return null;
    if (calloutMatch) {
      const shown = calloutMatch[2] ?? '';
      return { text: shown, base: text.length - shown.length };
    }
    return { text, base: 0 };
  };

  /**
   * The source offset of a click on the rendered text, or null when the click says nothing about
   * a place in it: it has no point in the block (made by a program: `element.click()`), the block
   * draws no text of its own (a table, a separator), or the document cannot tell the caret under
   * a point. Links, tags and chips keep their clicks to themselves and never get here.
   */
  const clickCaretOffset = (event: ReactMouseEvent<HTMLDivElement>): number | null => {
    const content = event.currentTarget;
    const box = content.getBoundingClientRect();
    if (
      box.width > 0 &&
      box.height > 0 &&
      (event.clientX < box.left ||
        event.clientX > box.right ||
        event.clientY < box.top ||
        event.clientY > box.bottom)
    ) {
      return null;
    }
    const root = content.querySelector('[data-caret-root]');
    const source = root ? renderedSource() : null;
    if (!root || !source) return null;
    return sourceOffsetAtPoint(root, source, event.clientX, event.clientY);
  };

  /**
   * Opens the spelling popover on the mark of the very word clicked: the same word can be written
   * several times. A copy the checker did not mark (all capitals, in a macro) is drawn like the
   * marked one, and gets the block's menu as other text does.
   */
  const spellWordTriggerImplRef = useRef<SpellWordTrigger>(() => {});
  spellWordTriggerImplRef.current = (anchor, element) => {
    const root = element.closest('[data-caret-root]');
    const source = root ? renderedSource() : null;
    const node = element.firstChild;
    // Inside the word: a caret at its edge belongs to the formatting around it (`**word**`).
    const offset =
      root && source && node ? sourceOffsetForCaretPoint(root, source, { node, offset: 1 }) : null;
    const mark =
      offset === null ? undefined : spellMarks.find((m) => offset > m.from && offset <= m.to);
    if (mark) onOpenSpellPopover?.(block.id, mark, anchor);
    else if (editable) onOpenBlockMenu?.(block.id, anchor);
  };
  const handleSpellWordTrigger = useCallback<SpellWordTrigger>(
    (anchor, element) => spellWordTriggerImplRef.current(anchor, element),
    [],
  );

  const resizeImageImplRef = useRef<(rawToken: string, width: number | null) => void>(() => {});
  resizeImageImplRef.current = (rawToken, width) => {
    if (!onCommitText) return;
    let rewritten = rawToken;
    if (rawToken.startsWith('![[') && rawToken.endsWith(']]')) {
      const parts = rawToken.slice(3, -2).split('|');
      while (parts.length > 1 && /^\d+(?:x\d+)?$/i.test(parts[parts.length - 1]!.trim())) {
        parts.pop();
      }
      if (width !== null) parts.push(String(width));
      rewritten = `![[${parts.join('|')}]]`;
    } else {
      const m = /^!\[([^\]\n]*)\]\(([^\s)]+)\)$/.exec(rawToken);
      if (m) {
        const baseAlt = (m[1] ?? '').replace(/\|\d+(?:x\d+)?$/i, '');
        const nextAlt = width !== null ? `${baseAlt}|${width}` : baseAlt;
        rewritten = `![${nextAlt}](${m[2]})`;
      }
    }
    if (rewritten !== rawToken && block.text.includes(rawToken)) {
      void onCommitText(block.id, block.text.replace(rawToken, rewritten));
    }
  };
  const stableResizeImage = useCallback(
    (rawToken: string, width: number | null) => resizeImageImplRef.current(rawToken, width),
    [],
  );
  const handleResizeImage = editable && onCommitText ? stableResizeImage : undefined;

  // The badge counts what still wants an answer; with every thread resolved it says so.
  const commentsOpen = commentCount?.open ?? 0;
  const commentsTotal = commentCount?.total ?? 0;
  const showCommentBadge = commentsTotal > 0;
  const commentBadgeLabel =
    commentsOpen > 0
      ? t('blockCommentsBadgeOpen', { open: commentsOpen, total: commentsTotal })
      : t('blockCommentsBadgeResolved', { total: commentsTotal });

  const isFootnoteDefRow =
    !isFocused && !headingMatch && !isSeparator && Boolean(footnoteDefMatch);

  return (
    <div
      className={[
        'block-row',
        documentMode ? 'block-row--document' : '',
        documentMode ? `block-row--doc-${block.kind ?? 'paragraph'}` : '',
        detectedRich ? 'block-row--has-rich' : '',
        isFootnoteDefRow ? 'block-row--footnote-def' : '',
        isSelected ? 'block-row--selected' : '',
        isSelectedFirst ? 'block-row--selected-first' : '',
        isSelectedLast ? 'block-row--selected-last' : '',
        isSelectionAnchor ? 'block-row--selection-anchor' : '',
        isDragging ? 'block-row--dragging' : '',
        isLifted ? 'block-row--lifted' : '',
        isDropParent ? 'block-row--drop-parent' : '',
        isJustMoved ? 'block-row--just-moved' : '',
        isVimVisual ? 'block-row--vim-visual' : '',
        isVimCursor ? 'block-row--vim-cursor' : '',
        taskState === 'cancelled' ? 'block-row--task-cancelled' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      data-block-id={block.id}
      data-block-line={block.line}
      data-vis-index={visIndex}
      data-indent={block.indent}
      data-focused={isFocused ? 'true' : 'false'}
      data-selected={isSelected ? 'true' : undefined}
      onPointerDown={(e) => onRowPointerDown?.(block.id, e)}
      onPointerEnter={(e) => onRowPointerEnter?.(block.id, e)}
    >
      <div className="margin-gutter">
        {primaryTick ? (
          <button
            type="button"
            className="margin-tick-btn"
            title={primaryTick.description}
            aria-label={primaryTick.description}
            onClick={() => onClickTick?.(primaryTick)}
          >
            <span
              className={`margin-label ${isNumericLabel(primaryTick.label) ? 'voice-meta' : ''}`.trim()}
            >
              {primaryTick.kind === 'edit' ? t('marginEditing') : primaryTick.label}
            </span>
            {primaryTick.kind === 'edit' ? (
              <span className="margin-dot-edit" aria-hidden="true" />
            ) : (
              <span className={`margin-tick margin-tick--${primaryTick.kind}`} aria-hidden="true" />
            )}
          </button>
        ) : null}
      </div>

      <div
        className={[
          'block-body',
          effectiveIndent > 0 ? 'block-body--indented' : '',
          isFocused ? 'block-body--editing' : '',
          detectedRich ? 'block-body--has-rich' : '',
          showCommentBadge ? 'block-body--has-comments' : '',
        ]
          .filter(Boolean)
          .join(' ')}
        style={bodyStyle}
        data-tag-style={blockTagStyle?.tint}
        onContextMenu={handleBodyContextMenu}
      >
        {block.hasChildren && !documentMode ? (
          <button
            type="button"
            className="block-fold-btn"
            aria-expanded={!block.collapsed}
            aria-label={block.collapsed ? t('expandBlock') : t('collapseBlock')}
            title={`${block.collapsed ? t('expandBlock') : t('collapseBlock')} (Ctrl+.)`}
            onClick={() => void onToggleFold?.(block.id, isFocused ? draft : undefined)}
          >
            {block.collapsed ? (
              <BrulionIcon name="chevron-right-bold" size={14} />
            ) : (
              <BrulionIcon name="chevron-down" size={15} />
            )}
          </button>
        ) : null}

        {mobileSelectionMode ? (
          <button
            key="select-check"
            type="button"
            role="checkbox"
            aria-checked={isSelected}
            aria-label={block.text || t('blockSelectionListAria')}
            data-testid={`block-select-${block.id}`}
            className="block-select-check"
            onClick={(e) => {
              e.stopPropagation();
              onToggleSelectBlock?.(block.id, e.shiftKey);
            }}
          >
            {isSelected ? <Check size={12} strokeWidth={2.6} /> : null}
          </button>
        ) : block.isTask ? (
          <button
            type="button"
            className="task-check-btn"
            role="checkbox"
            aria-checked={Boolean(block.done)}
            aria-label={block.text}
            {...taskLongPress.bind(null)}
            onClick={() => takeStep(onToggleTask?.(block.id, isFocused ? draft : undefined))}
            onContextMenu={(e) => {
              if (!onOpenTaskStatusMenu) return;
              e.preventDefault();
              e.stopPropagation();
              if (taskLongPress.justFired()) return;
              onOpenTaskStatusMenu(block.id, { x: e.clientX, y: e.clientY });
            }}
          >
            {renderTaskBox()}
          </button>
        ) : documentMode ? (
          docListMarker ? (
            <span
              key="doc-marker"
              className={`block-doc-marker ${docListMarker === '•' ? '' : 'block-doc-marker--ordered'}`.trim()}
              aria-hidden="true"
            >
              {docListMarker}
            </span>
          ) : null
        ) : !headingMatch || isFocused ? (
          <button
            key="bullet"
            type="button"
            className="block-bullet-btn"
            draggable={editable}
            data-testid={`block-handle-${block.id}`}
            aria-roledescription={t('blockDragHandleRole')}
            aria-label={t('zoomIntoBlock')}
            title={t('blockDragHint')}
            onPointerDown={(e) => {
              if (e.shiftKey && onToggleSelectBlock) {
                e.preventDefault();
                onToggleSelectBlock(block.id, true);
                return;
              }
              onBulletPointerDown?.(block.id, e);
            }}
            onDragStart={(e) => {
              e.preventDefault();
            }}
            onClick={(e) => {
              if (e.shiftKey) return;
              onZoomBlock?.(block.id);
            }}
          >
            <span
              className={`block-bullet block-bullet-dot ${block.hasChildren ? 'block-bullet--station block-bullet-ring' : ''}`.trim()}
              aria-hidden="true"
            />
          </button>
        ) : null}

        <div
          role="presentation"
          className={[
            'block-content',
            block.done ? 'block-content--done' : '',
            editable && !isFocused ? 'block-content--clickable' : '',
          ]
            .filter(Boolean)
            .join(' ')}
          onClick={(e) => {
            if (e.shiftKey && onToggleSelectBlock) {
              e.preventDefault();
              onToggleSelectBlock(block.id, true);
              return;
            }
            if (mobileSelectionMode && onToggleSelectBlock) {
              onToggleSelectBlock(block.id, false);
              return;
            }
            if (editable && !isFocused) {
              clickCaretRef.current = clickCaretOffset(e);
              onFocusBlock?.(block.id);
              // The editor opens within this click; a caret nobody took belongs to no later focus.
              // Only drop it if the block did not become focused (WebKit can run a 0ms timer
              // before React flushes passive `useEffect`).
              if (clickCaretTimerRef.current !== null) {
                window.clearTimeout(clickCaretTimerRef.current);
              }
              clickCaretTimerRef.current = window.setTimeout(() => {
                clickCaretTimerRef.current = null;
                if (!isFocusedRef.current) {
                  clickCaretRef.current = null;
                }
              }, 0);
            }
          }}
        >
          {isFocused && editable ? (
            <div ref={editorWrapRef} className="block-editor-wrap">
              {selectedText.trim().length > 0 && !activeTrigger ? (
                <SelectionToolbar
                  selectedText={selectedText}
                  onFormat={handleFormatSelection}
                  onEncryptInline={onEncryptSelection}
                  onComment={
                    onCommentSelection
                      ? (text) => onCommentSelection(text, block.id)
                      : undefined
                  }
                  onAskAi={onAskAiSelection}
                />
              ) : null}
              {hasMirrorContent ? (
                <div className="spell-layer find-layer" aria-hidden="true">
                  {renderMirrorSpans(
                    draft,
                    spellEnabled ? spellMarks : [],
                    findQuery,
                    findOptions,
                    activeFindLocalIndex,
                    activeSpellWord,
                  )}
                </div>
              ) : null}
              <textarea
                ref={textareaRef}
                rows={lineCount}
                spellCheck={!spellEnabled}
                className={`block-input${vimModeEnabled && vimMode === 'normal' ? ' block-input--vim-normal' : ''}`}
                aria-label={t('editBlockAria')}
                aria-activedescendant={
                  activeTrigger && autocompleteOptions[acIndex]
                    ? `editor-ac-opt-${acIndex}`
                    : undefined
                }
                data-block-input={block.id}
                placeholder={t('emptyBlockPlaceholder')}
                readOnly={pasting}
                aria-busy={pasting || undefined}
                value={draft}
                onChange={(e) => handleDraftChange(e.target.value, e.target)}
                onPaste={(e: ClipboardEvent<HTMLTextAreaElement>) => {
                  if (!editable) return;
                  if (pastingRef.current || stepKeys?.isPasteOutdated(block.id)) {
                    e.preventDefault();
                    return;
                  }
                  justPastedRef.current = true;
                  window.setTimeout(() => {
                    justPastedRef.current = false;
                  }, 0);
                  // Ctrl/Cmd+Shift+V: plain text, as the engine pastes it.
                  const plain = plainPasteArm.consume();
                  const imageFiles = onPasteImageFiles
                    ? extractImageFilesFromDataTransfer(e.clipboardData)
                    : [];
                  if (onPasteImageFiles && imageFiles.length > 0) {
                    e.preventDefault();
                    e.stopPropagation();
                    const start = e.currentTarget.selectionStart ?? draft.length;
                    const end = e.currentTarget.selectionEnd ?? start;
                    onPasteImageFiles(block.id, imageFiles, start, end, draft);
                    return;
                  }
                  if (
                    !plain &&
                    block.kind !== 'code' &&
                    block.kind !== 'html' &&
                    block.kind !== 'table' &&
                    !composingRef.current &&
                    !(vimModeEnabled && vimMode === 'normal') &&
                    useAppStore.getState().settings?.autoSaveLinksOffline === true
                  ) {
                    const start = e.currentTarget.selectionStart ?? draft.length;
                    const end = Math.max(start, e.currentTarget.selectionEnd ?? start);
                    const before = draft.slice(0, start);
                    const after = draft.slice(end);
                    const pastedPlain = e.clipboardData?.getData('text/plain') ?? '';
                    const candidate =
                      before.trim() === '' && after.trim() === ''
                        ? extractArchivableStandaloneUrl(pastedPlain)
                        : null;
                    if (candidate) {
                      e.preventDefault();
                      e.stopPropagation();
                      const inserted = pastedPlain.trim();
                      skipBlurCommitRef.current = false;
                      lastCommittedRef.current = null;
                      commitProgrammaticDraft(inserted, inserted.length, inserted.length, {
                        focus: true,
                        edit: { start, removed: end - start, inserted: inserted.length },
                      });
                      void saveDraft(inserted);
                      void runAutoOfflineArchive(candidate, inserted);
                      return;
                    }
                  }
                  if (pastePlainBlocks(e, plain)) return;
                  if (!plain) pasteRichText(e);
                }}
                onCopy={(e) => stepKeys?.copy(block.id, e)}
                onCut={(e) => stepKeys?.copy(block.id, e)}
                onCompositionStart={handleCompositionStart}
                onCompositionEnd={handleCompositionEnd}
                onSelect={(e) => syncTextareaSelection(e.currentTarget)}
                onMouseUp={(e) => syncTextareaSelection(e.currentTarget)}
                onClick={() => stepKeys?.placeCaret(block.id)}
                onKeyUp={(e) => syncTextareaSelection(e.currentTarget)}
                onKeyDown={handleKeyDown}
                onBlur={handleBlur}
              />
              {activeTrigger ? (
                activeTrigger.kind === 'slash' ? (
                  <SlashMenu
                    trigger={activeTrigger}
                    options={autocompleteOptions}
                    selectedIndex={acIndex}
                    datePickerOpen={slashSubPicker === 'date'}
                    subPicker={slashSubPicker}
                    onHighlight={setAcIndex}
                    onSelect={(opt) => void applyAutocompleteOption(opt)}
                    onOpenDatePicker={() => setSlashSubPicker('date')}
                    onCloseDatePicker={() => {
                      setSlashSubPicker(null);
                      requestAnimationFrame(() => focusIfAllowed(textareaRef.current));
                    }}
                    onCloseSubPicker={() => {
                      setSlashSubPicker(null);
                      requestAnimationFrame(() => focusIfAllowed(textareaRef.current));
                    }}
                    onInsertDateToken={insertDateTokenFromSlash}
                    onInsertEmbedMarkdown={insertEmbedMarkdownFromSlash}
                  />
                ) : (
                  <EditorAutocomplete
                    trigger={activeTrigger}
                    options={autocompleteOptions}
                    selectedIndex={acIndex}
                    unknownHeadingPage={unknownHeadingPage}
                    onHighlight={setAcIndex}
                    onSelect={(opt) => void applyAutocompleteOption(opt)}
                  />
                )
              ) : null}
            </div>
          ) : headingMatch ? (
            <h3
              className={`block-heading block-heading--h${headingMatch[1]!.length}`}
              data-caret-root=""
              id={`heading-${slugifyHeading(headingMatch[2] ?? '')}`}
              data-heading-slug={slugifyHeading(headingMatch[2] ?? '')}
            >
              <InlineMarkdown
                text={headingMatch[2] ?? ''}
                vaultPath={vaultPath}
                flashcardDeck={flashcardDeck}
                inlineCalcs={pageInlineCalcs}
                onOpenLink={onOpenLink}
                onClickTag={onClickTag}
                onOpenImage={onOpenImage}
                resolveAssetUrl={resolveAssetUrl}
                assetRevision={assetRevision}
                footnotes={footnotes}
                refLinks={refLinks}
                onClickFootnote={onClickFootnote}
                spellMarks={spellEnabled ? spellMarks : undefined}
                activeSpellWord={activeSpellWord}
                onSpellWordTrigger={handleSpellWordTrigger}
                findQuery={findQuery}
                findOptions={findOptions}
                activeFindLocalIndex={activeFindLocalIndex}
              />
            </h3>
          ) : isSeparator ? (
            <hr className="block-separator" />
          ) : footnoteDefMatch ? (
            <div
              id={`ofm-fn-${footnoteDefMatch[1]}`}
              className="b-footnote-def"
              data-testid={`footnote-def-${footnoteDefMatch[1]}`}
              data-footnote-def={footnoteDefMatch[1]}
            >
              <span className="b-footnote-def__badge">
                {footnotes?.get(footnoteDefMatch[1]!)?.index ?? footnoteDefMatch[1]}.
              </span>
              <span className="b-footnote-def__body" data-caret-root="">
                <InlineMarkdown
                  text={footnoteDefMatch[2]!}
                  vaultPath={vaultPath}
                  flashcardDeck={flashcardDeck}
                  inlineCalcs={pageInlineCalcs}
                  onOpenLink={onOpenLink}
                  onClickTag={onClickTag}
                  onOpenImage={onOpenImage}
                  resolveAssetUrl={resolveAssetUrl}
                  assetRevision={assetRevision}
                  footnotes={footnotes}
                  refLinks={refLinks}
                  onClickFootnote={onClickFootnote}
                  spellMarks={spellEnabled ? spellMarks : undefined}
                  activeSpellWord={activeSpellWord}
                  onSpellWordTrigger={handleSpellWordTrigger}
                  findQuery={findQuery}
                  findOptions={findOptions}
                  activeFindLocalIndex={activeFindLocalIndex}
                />
              </span>
              <button
                type="button"
                className="b-footnote-def__back"
                data-testid={`footnote-back-${footnoteDefMatch[1]}`}
                aria-label={`↩ ${footnoteDefMatch[1]}`}
                title={`↩ ${footnoteDefMatch[1]}`}
                onClick={(e) => {
                  e.stopPropagation();
                  scrollToFootnoteCitation(footnoteDefMatch[1]!);
                }}
              >
                ↩
              </button>
            </div>
          ) : detectedRich ? (
            <InlineRichBlock
              block={block}
              detected={detectedRich}
              pageId={activePageId}
              onEditSource={() => {
                if (editable) onFocusBlock?.(block.id);
              }}
              onCommitSource={
                editable && onCommitText
                  ? (nextText) => onCommitText(block.id, nextText)
                  : undefined
              }
              onReplaceBlockMarkdown={
                editable && onPasteMarkdown
                  ? async (nextMarkdown) => {
                      const saved = await onPasteMarkdown(block.id, '', 0, 0, nextMarkdown, true);
                      return saved !== null;
                    }
                  : undefined
              }
              onOpenPage={onOpenPage}
              onOpenLink={onOpenLink}
              onClickTag={onClickTag}
              onNavigateVertical={
                onNavigateVertical
                  ? (dir) => void onNavigateVertical(block.id, dir, block.text)
                  : undefined
              }
              onRichBlocksReload={onRichBlocksReload}
            />
          ) : calloutMatch ? (
            <div className="block-callout">
              <span className="block-callout__kind voice-meta">{calloutMatch[1]}</span>
              <span data-caret-root="">
                <InlineMarkdown
                  text={calloutMatch[2] ?? ''}
                  vaultPath={vaultPath}
                  flashcardDeck={flashcardDeck}
                  inlineCalcs={pageInlineCalcs}
                  onOpenLink={onOpenLink}
                  onClickTag={onClickTag}
                  onOpenImage={onOpenImage}
                  resolveAssetUrl={resolveAssetUrl}
                  assetRevision={assetRevision}
                  footnotes={footnotes}
                  refLinks={refLinks}
                  onClickFootnote={onClickFootnote}
                  spellMarks={spellEnabled ? spellMarks : undefined}
                  activeSpellWord={activeSpellWord}
                  onSpellWordTrigger={handleSpellWordTrigger}
                  findQuery={findQuery}
                  findOptions={findOptions}
                  activeFindLocalIndex={activeFindLocalIndex}
                />
              </span>
            </div>
          ) : (
            <>
              {showStateBadge ? (
                <button
                  type="button"
                  className={`task-state-badge${taskState === 'doing' || taskState === 'now' ? ' task-state-badge--active' : ''}`}
                  data-testid={`task-state-badge-${block.id}`}
                  aria-haspopup="menu"
                  onClick={(e) => {
                    e.stopPropagation();
                    const rect = e.currentTarget.getBoundingClientRect();
                    onOpenTaskStatusMenu?.(block.id, {
                      x: rect.left,
                      y: rect.bottom + 4,
                      rect: toAnchorRect(rect),
                    });
                  }}
                >
                  {taskStateLabel}
                </button>
              ) : null}
              {showPriority ? (
                <button
                  type="button"
                  className={`task-priority task-priority--${priorityLower}`}
                  data-testid={`task-priority-${block.id}`}
                  aria-haspopup="menu"
                  aria-label={t('taskPriorityOptionAria', { priority: priorityLabel })}
                  title={t('taskPriorityOptionAria', { priority: priorityLabel })}
                  onClick={(e) => {
                    e.stopPropagation();
                    const rect = e.currentTarget.getBoundingClientRect();
                    onOpenTaskStatusMenu?.(block.id, {
                      x: rect.left,
                      y: rect.bottom + 4,
                      rect: toAnchorRect(rect),
                    });
                  }}
                >
                  {priorityLower === 'a' ? (
                    <ArrowUp size={13} aria-hidden="true" />
                  ) : priorityLower === 'b' ? (
                    <ArrowRight size={13} aria-hidden="true" />
                  ) : (
                    <ArrowDown size={13} aria-hidden="true" />
                  )}
                </button>
              ) : null}
              <span className="block-text" data-caret-root="">
                {displayText.length > 0 ? (
                  <InlineMarkdown
                    text={displayText}
                    vaultPath={vaultPath}
                    flashcardDeck={flashcardDeck}
                    inlineCalcs={pageInlineCalcs}
                    onOpenLink={onOpenLink}
                    onClickTag={onClickTag}
                    onOpenImage={onOpenImage}
                    onResizeImage={handleResizeImage}
                    resolveAssetUrl={resolveAssetUrl}
                    assetRevision={assetRevision}
                    footnotes={footnotes}
                    refLinks={refLinks}
                    onClickFootnote={onClickFootnote}
                    spellMarks={spellEnabled ? spellMarks : undefined}
                    activeSpellWord={activeSpellWord}
                    onSpellWordTrigger={handleSpellWordTrigger}
                    findQuery={findQuery}
                    findOptions={findOptions}
                    activeFindLocalIndex={activeFindLocalIndex}
                  />
                ) : (
                  <span className="block-empty-hint">{t('emptyBlockPlaceholder')}</span>
                )}
              </span>
              {block.blocked ? (
                <button
                  type="button"
                  className="task-blocked-chip"
                  data-testid={`task-blocked-${block.id}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onOpenTaskDepsDialog?.(block.id);
                  }}
                >
                  <Lock size={12} aria-hidden="true" />
                  <span>{t('taskBlockedBy', { count: Math.max(1, blockerCount) })}</span>
                </button>
              ) : null}
              {block.reminder ? (
                <>
                  {' '}
                  <button
                    type="button"
                    className="b-chip b-chip--reminder b-chip--interactive block-chip"
                    aria-haspopup="dialog"
                    aria-label={t('dateChipAria', {
                      kind: block.reminderAlarm ? t('dateChipKindAlarm') : t('dateChipKindReminder'),
                      value: block.reminder,
                    })}
                    data-testid={`date-chip-${block.reminderAlarm ? 'alarm' : 'reminder'}-${block.id}`}
                    onClick={(e) => openDateChip(block.reminderAlarm ? 'alarm' : 'reminder', e)}
                  >
                    {block.reminderAlarm ? (
                      <BellRing size={13} aria-hidden="true" />
                    ) : (
                      <AlarmClock size={13} aria-hidden="true" />
                    )}
                    <span className="voice-meta">{block.reminder}</span>
                  </button>
                </>
              ) : null}
              {block.due ? (
                <>
                  {' '}
                  <button
                    type="button"
                    className={`b-chip ${block.overdue ? 'b-chip--overdue' : 'b-chip--due'} b-chip--interactive block-chip`}
                    aria-haspopup="dialog"
                    aria-label={t('dateChipAria', {
                      kind: t('dateChipKindDue'),
                      value: block.due,
                    })}
                    data-testid={`date-chip-due-${block.id}`}
                    onClick={(e) => openDateChip('due', e)}
                  >
                    {block.overdue ? (
                      <AlertCircle size={13} aria-hidden="true" />
                    ) : (
                      <Calendar size={13} aria-hidden="true" />
                    )}
                    <span>{block.due}</span>
                  </button>
                </>
              ) : null}
              {block.scheduled ? (
                <>
                  {' '}
                  <button
                    type="button"
                    className="b-chip b-chip--scheduled b-chip--interactive block-chip"
                    aria-haspopup="dialog"
                    aria-label={t('dateChipAria', {
                      kind: t('dateChipKindScheduled'),
                      value: block.scheduled,
                    })}
                    data-testid={`date-chip-scheduled-${block.id}`}
                    onClick={(e) => openDateChip('scheduled', e)}
                  >
                    <Hourglass size={13} aria-hidden="true" />
                    <span>{block.scheduled}</span>
                  </button>
                </>
              ) : null}
              {block.start ? (
                <>
                  {' '}
                  <button
                    type="button"
                    className="b-chip b-chip--neutral b-chip--interactive block-chip"
                    aria-haspopup="dialog"
                    aria-label={t('dateChipAria', {
                      kind: t('dateChipKindStart'),
                      value: block.start,
                    })}
                    data-testid={`date-chip-start-${block.id}`}
                    onClick={(e) => openDateChip('start', e)}
                  >
                    <PlaneTakeoff size={13} aria-hidden="true" />
                    <span>{block.start}</span>
                  </button>
                </>
              ) : null}
              {showRecurrence ? (
                <>
                  {' '}
                  {recurrenceChipKind && editable ? (
                    <button
                      type="button"
                      className="b-chip b-chip--recurrence b-chip--interactive block-chip"
                      aria-haspopup="dialog"
                      aria-label={t('dateChipAria', {
                        kind: t('tasksDetailRecurrence'),
                        value: block.recurrenceLabel ?? '',
                      })}
                      data-testid={`recurrence-chip-${block.id}`}
                      onClick={(e) => openDateChip(recurrenceChipKind, e)}
                    >
                      <Repeat size={13} aria-hidden="true" />
                      <span>{block.recurrenceLabel}</span>
                    </button>
                  ) : (
                    <span
                      className="b-chip b-chip--recurrence block-chip"
                      title={t('tasksDetailRecurrence')}
                      data-testid={`recurrence-chip-${block.id}`}
                    >
                      <Repeat size={13} aria-hidden="true" />
                      <span>{block.recurrenceLabel}</span>
                    </span>
                  )}
                </>
              ) : null}
              {block.doneLabel ? (
                <>
                  {' '}
                  <span
                    className="b-chip b-chip--done block-chip"
                    title={`${t('taskStateDone')}: ${block.doneLabel}`}
                    data-testid={`done-chip-${block.id}`}
                  >
                    <Check size={13} aria-hidden="true" />
                    <span>{block.doneLabel}</span>
                  </span>
                </>
              ) : null}
              {block.cancelledLabel ? (
                <>
                  {' '}
                  <span
                    className="b-chip b-chip--done block-chip"
                    title={`${t('taskStateCancelled')}: ${block.cancelledLabel}`}
                    data-testid={`cancelled-chip-${block.id}`}
                  >
                    <X size={13} aria-hidden="true" />
                    <span>{block.cancelledLabel}</span>
                  </span>
                </>
              ) : null}
              {block.collapsed && (block.hiddenCount ?? 0) > 0 ? (
                <>
                  {' '}
                  <Chip
                    kind="neutral"
                    onClick={() => void onToggleFold?.(block.id)}
                    title={t('expandBlock')}
                  >
                    {tp('hiddenBlocks', block.hiddenCount ?? 0)}
                  </Chip>
                </>
              ) : null}
            </>
          )}
        </div>

        {showCommentBadge ? (
          <button
            type="button"
            className={`block-comment-badge${commentsOpen > 0 ? '' : ' block-comment-badge--resolved'}`}
            data-testid={`block-comments-${block.id}`}
            data-open-comments={commentsOpen}
            aria-label={commentBadgeLabel}
            title={commentBadgeLabel}
            onClick={(e) => {
              e.stopPropagation();
              onOpenBlockComments?.(block.id);
            }}
          >
            <MessageSquare size={13} aria-hidden="true" />
            {commentsOpen > 0 ? (
              <span className="voice-meta">{commentsOpen}</span>
            ) : (
              <Check size={12} strokeWidth={2.4} aria-hidden="true" />
            )}
          </button>
        ) : null}

        {editable && onOpenBlockMenu ? (
          <button
            type="button"
            className="block-actions-btn"
            data-testid={`block-actions-${block.id}`}
            aria-haspopup="menu"
            aria-expanded={isMenuOpen}
            aria-label={t('blockActionsAria')}
            onMouseDown={(e) => {
              // Keep the block focused until click runs; on touch viewports `.block-actions-btn`
              // is hidden when `data-focused` flips false, so a mousedown blur would swallow the tap.
              e.preventDefault();
            }}
            onClick={(e) => {
              e.stopPropagation();
              e.currentTarget.focus();
              const rect = e.currentTarget.getBoundingClientRect();
              onOpenBlockMenu(block.id, { x: rect.right - 220, y: rect.bottom + 4 });
            }}
          >
            <MoreHorizontal size={16} aria-hidden="true" />
          </button>
        ) : null}
      </div>
    </div>
  );
}

function BlockItemWithStoreDeck(props: BlockItemProps) {
  const { activePageId } = props;
  const pageIsFlashcardDeck = useAppStore(
    (s) =>
      !!s.activePage &&
      (!activePageId || s.activePage.id === activePageId) &&
      isFlashcardDeckPage(s.activePage, s.flashcardsSettings),
  );
  return <BlockItemInner {...props} pageIsFlashcardDeck={pageIsFlashcardDeck} />;
}

export const BlockItem = memo(function BlockItem(props: BlockItemProps) {
  if (props.pageIsFlashcardDeck === undefined) {
    return <BlockItemWithStoreDeck {...props} />;
  }
  return <BlockItemInner {...props} pageIsFlashcardDeck={props.pageIsFlashcardDeck} />;
});
