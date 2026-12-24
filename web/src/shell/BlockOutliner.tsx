import {
  Copy,
  IndentDecrease,
  IndentIncrease,
  Scissors,
  Trash2,
  X,
} from 'lucide-react';
import {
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
  type FocusEvent,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  normalizeRpcError,
  RpcCallError,
  type EditorBlock,
  type EditorBlockRefDto,
  type EditorCommand,
  type EditorHeadingRefDto,
  type EditorStateResult,
  type MarginTick,
  type PageRichBlocksResult,
  type ReplacedBlock,
  type RichInlineCalc,
  type SpellMarkDto,
  type VimFeedResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { sentIsSaved } from './androidRetire';
import { BlockItem, findWikiLinkAtCaret, type BlockCommentCount } from './BlockItem';
import {
  FLUSH_ACTIVE_EDIT_EVENT,
  NOT_SAVED_TOAST,
  UNSAVED_TEXT_EVENT,
  flushActiveEdits,
  saveOpenFields,
  type FlushActiveEditDetail,
  type UnsavedTextDetail,
} from './draftFlush';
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
} from './htmlPaste';
import { detectInlineRichBlock } from './InlineRichBlock';
import {
  VAULT_IMAGE_ACCEPT,
  extractDataTransferFiles,
  extractImageFilesFromDataTransfer,
  formatVaultImageErrorMessage,
  hasFileTransfer,
  insertEmbedIntoText,
  saveVaultImages,
} from './insertVaultImage';
import {
  MOBILE_BLOCK_TARGET_EVENT,
  insertionSnippet,
  type MobileBlockTarget,
  type MobileBlockTargetRequest,
} from './mobileBlockTarget';
import { cycleBlockList, stripLeadingListMarkers } from './mobileListStyle';
import type { ParsedFootnoteItem } from './OfmBlocks';
import { BlockMenu, type BlockMenuAction } from './BlockMenu';
import { DateChipMenu, type DateChipKind, type DateChipMenuValue } from './DateChipMenu';
import {
  buildAutocompleteOptions,
  computeAutocompleteSelection,
  detectAutocompleteTrigger,
  EditorAutocomplete,
  type AutocompleteOption,
  type SlashSubPicker,
} from './EditorAutocomplete';
import { SlashMenu } from './SlashMenu';
import { resolvePageByWikilink } from './fuzzy';
import { findMatchesInText, type FindMatchOptions } from './sourceHighlight';
import {
  OutlineSteps,
  type AfterStep,
  type NextSpot,
  type Spot,
  type StepContext,
  type StepHost,
  type StepKind,
} from './outlineSteps';
import {
  asNoteReads,
  classifySplitKey,
  extractSplitChangeOps,
  placeInReading,
  splitKeyOf,
  type SplitBufferOp,
} from './splitKeystrokeBuffer';
import { SpellPopover } from './SpellPopover';
import { TaskDependencyDialog } from './TaskDependencyDialog';
import {
  addBlockerCommand,
  buildDependencyCandidates,
  normalizeTaskStatus,
  removeBlockerCommand,
} from './taskDependencies';
import {
  TaskStatusMenu,
  type TaskMenuAnchor,
  type TaskPriorityValue,
} from './TaskStatusMenu';
import { focusIfAllowed } from './focusGuard';
import { useSayNotSaved } from './typedField';
import { useViewport } from './useViewport';
import { mapKeyboardEventToVimKey } from './vimHelpers';
import { diffVimLines } from './vimLineDiff';

export interface VisibleBlockEntry {
  block: EditorBlock;
  displayIndent: number;
}

/**
 * Returns the ancestor chain ending at `zoomBlockId` (inclusive), used for block zoom breadcrumbs.
 */
export function getBlockBreadcrumbChain(
  blocks: EditorBlock[],
  zoomBlockId: string | null,
): EditorBlock[] {
  if (!zoomBlockId) return [];
  const targetIdx = blocks.findIndex((b) => b.id === zoomBlockId);
  if (targetIdx < 0) return [];

  const target = blocks[targetIdx]!;
  const ancestors: EditorBlock[] = [];
  let currentIndent = target.indent;
  for (let i = targetIdx - 1; i >= 0; i -= 1) {
    const candidate = blocks[i]!;
    if (candidate.indent < currentIndent) {
      ancestors.unshift(candidate);
      currentIndent = candidate.indent;
    }
  }
  ancestors.push(target);
  return ancestors;
}

/**
 * Filters blocks to the active zoom subtree (if zoomed) and hides descendants of collapsed blocks.
 */
export function getVisibleBlocks(
  blocks: EditorBlock[],
  zoomBlockId: string | null,
): VisibleBlockEntry[] {
  let slice = blocks;
  let baseIndent = 0;

  if (zoomBlockId) {
    const startIdx = blocks.findIndex((b) => b.id === zoomBlockId);
    if (startIdx >= 0) {
      baseIndent = blocks[startIdx]!.indent;
      let endIdx = startIdx;
      while (endIdx + 1 < blocks.length && blocks[endIdx + 1]!.indent > baseIndent) {
        endIdx += 1;
      }
      slice = blocks.slice(startIdx, endIdx + 1);
    }
  }

  const visible: VisibleBlockEntry[] = [];
  let collapsedAtIndent: number | null = null;

  for (const block of slice) {
    if (collapsedAtIndent !== null) {
      if (block.indent > collapsedAtIndent) {
        continue;
      }
      collapsedAtIndent = null;
    }
    visible.push({
      block,
      displayIndent: Math.max(0, block.indent - baseIndent),
    });
    if (block.collapsed && block.hasChildren) {
      collapsedAtIndent = block.indent;
    }
  }

  return visible;
}

function summarizeBreadcrumb(text: string): string {
  const clean = text.replace(/^#{1,3}\s+/, '').trim();
  if (!clean) return '…';
  return clean.length > 36 ? `${clean.slice(0, 35)}…` : clean;
}

function subtreeEndIndex(blocks: EditorBlock[], startIdx: number): number {
  const baseIndent = blocks[startIdx]?.indent ?? 0;
  let end = startIdx;
  while (end + 1 < blocks.length && blocks[end + 1]!.indent > baseIndent) {
    end += 1;
  }
  return end;
}

function normalizePriority(block: EditorBlock): TaskPriorityValue {
  const raw = (block.priority ?? '').toLowerCase();
  if (raw === 'a' || raw === 'b' || raw === 'c') return raw;
  return 'none';
}

const TOUCH_LONG_PRESS_MS = 500;

function isTouchLikePointer(pointerType: string | undefined): boolean {
  return pointerType === 'touch' || pointerType === 'pen';
}

/** A Vim key as it was pressed. */
interface PressedVimKey {
  /** The key as `vim.feed` takes it. */
  key: string;
  /** What it does in a text field, where it types something (`classifySplitKey`). */
  typed: SplitBufferOp | null;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
}

/** The Vim key of a `keydown` in `mode`; null when it is the field's or the app's. */
function readVimKey(event: globalThis.KeyboardEvent, mode: string): PressedVimKey | null {
  const key = mapKeyboardEventToVimKey(event, mode);
  if (key === null) return null;
  const typed = classifySplitKey(event);
  // AltGr is Control and Alt on Windows: the character it types is no chord.
  const chord = typed?.type !== 'insert';
  if (event.ctrlKey && key === '[' && chord) return { key: 'Escape', typed: null, ctrl: false, alt: false, shift: false };
  return { key, typed, ctrl: event.ctrlKey && chord, alt: event.altKey && chord, shift: event.shiftKey };
}

/**
 * How long the engine and the commands of one Vim key may take. The keys that wait are read in
 * the right order and place however long it takes: this is for a call that hangs, and a shell
 * busy with a large notebook or on a loaded machine can well need more than a second.
 */
const VIM_KEY_TIME_LIMIT_MS = 5_000;
/** How long the caret may take to be in the block after that (some blocks have no field). */
const VIM_CARET_TIME_LIMIT_MS = 1_000;

/** The one Vim engine of the app: every outliner (a journal day, a split pane) asks the same. */
const vimEngine = {
  /** Its answer that is awaited (null: none): until it is there no mode is known. */
  answer: null as Promise<unknown> | null,
  /** The last answer left half a command (`d`, `2`) waiting for its rest. */
  half: false,
  /** The outliner (its run) that asked last. */
  askedBy: null as object | null,
};

interface DragState {
  sourceBlockId: string;
  dragIds: Set<string>;
  firstBlockId: string;
  lastBlockId: string;
  previewText: string;
  extraCount: number;
  pointerX: number;
  pointerY: number;
  targetGap: number;
  targetDepth: number;
  lineTop: number;
  dropParentId: string | null;
  invalid: boolean;
}

/** What the "add a block" row holds, and where it goes. */
interface AppendRowText {
  text: string;
  indent: number;
  isTask: boolean;
  /** The block it goes after; `null`: the end of the page. */
  afterBlockId: string | null;
}

/** A paste into the "add a block" row that is on its way to the note. */
interface AppendRowPaste {
  pageId: string;
  /** The row's text, the paste in it. */
  row: AppendRowText;
  /** Whether the note has it now. */
  placed: Promise<boolean>;
  /** What those who asked for a save meanwhile wait for. */
  saving: Promise<void> | null;
}

/**
 * What became of a block's text: it is the block's (which reads it so), it is in a new block beside
 * one that was changed meanwhile, or it is saved and the note is locked now.
 */
type SavedText =
  | { kind: 'saved'; reads: string; blocks: EditorBlock[] | null }
  | { kind: 'beside'; blockId: string; blocks: EditorBlock[] }
  | { kind: 'locked' };

/**
 * Who saves a block's text: its editor that is being left, one that goes on (in the block the text
 * is in then), or a step, which shows the text itself (`performStep`).
 */
type SaveHow = 'leaving' | 'staying' | 'step';

/** A block's text on its way to the note. */
interface BlockSave {
  text: string;
  /** Its editor stays open and is typed into again (`BlockItem`'s `onCommitText`). */
  keepOpen: boolean;
  /**
   * What the block reads after this, which the next text is made from: the text itself, or what it
   * was made from once it is refused.
   */
  leaves: string | undefined;
  /** The block's editor is gone, and this was all it had: a failure is told. */
  isOrphaned: boolean;
  done: Promise<SavedText>;
}

export interface BlockOutlinerImageHandle {
  /** Opens the outliner's hidden image file picker for the active block or appends a new block. */
  openImagePicker: () => void;
  /** Saves and inserts `files` into the captured (or current) target block / page. */
  insertImageFiles: (files: readonly File[]) => Promise<void>;
  /** Snapshots the active block & caret and holds focus while an external file picker is open. */
  captureTargetForExternalPicker: () => () => void;
}

type PendingImageTarget =
  | {
      kind: 'block';
      blockId: string;
      start: number;
      end: number;
      draft: string;
      wasFocused: boolean;
      vaultPath: string | null;
    }
  | {
      kind: 'append';
      start: number;
      end: number;
      draft: string;
      vaultPath: string | null;
    }
  | {
      kind: 'page-append';
      vaultPath: string | null;
    };

export interface BlockOutlinerProps {
  pageId: string;
  pageTitle: string;
  blocks: EditorBlock[];
  /** Adds a Logseq-style clickable whitespace region beneath blocks that opens a new block inline. */
  enableCanvasSpacer?: boolean;
  /** Incremented by PageView when pressing Enter on the title to focus the first block or append row. */
  focusFirstTrigger?: number;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onClickTick?: (tick: MarginTick) => void;
  onEncryptSelection?: (text: string) => void;
  /**
   * "Comment on selection" in a block: the view opens the Comments panel with `text` quoted.
   * The block it was selected in is already the comment's (`pendingCommentBlock`).
   */
  onCommentSelection?: (text: string) => void;
  onAskAiSelection?: (text: string) => void;
  // Milestone 6A additive callbacks & FindBar / Vim / QR integration
  findQuery?: string;
  findOptions?: FindMatchOptions;
  activeFindGlobalIndex?: number;
  onOpenQrForText?: (text: string) => void;
  onSpellCountChange?: (count: number) => void;
  onVimCursorChange?: (pos: { line: number; column: number }) => void;
  onRequestVimPrompt?: (kind: 'ex' | 'search') => void;
  // Milestone 6B additive props
  richBlocks?: PageRichBlocksResult | null;
  onRichBlocksReload?: () => void | Promise<void>;
  /** Evaluated inline calculations shown in place of `` `= expr` `` in display mode. */
  inlineCalcs?: RichInlineCalc[];
  onOpenPage?: (pageId: string) => void;
  onOpenImage?: (src: string, alt: string, vaultPath?: string) => void;
  resolveAssetUrl?: (target: string) => string | null;
  footnotes?: Map<string, ParsedFootnoteItem>;
  refLinks?: Map<string, string>;
  onClickFootnote?: (id: string) => void;
  /**
   * The note is in document mode (docs/SYNTAX.md "Note mode"): paragraphs and headings without
   * bullets, lists drawn as Markdown lists; clicking a block still edits its Markdown in place.
   */
  documentMode?: boolean;
  /** The page is an encrypted note: a text of it that is not saved is not put into the message. */
  secret?: boolean;
  /** Registers an imperative image-insertion handle for PageView / JournalView toolbar controls. */
  onImageHandleChange?: (handle: BlockOutlinerImageHandle | null) => void;
}

/** `data-block-input` of the add-a-block row's editor. */
const APPEND_BLOCK_INPUT = '__append__';

/** The block a row still open was saved as (`saveOpenFields`), and what of the row is in it. */
interface AppendRowBlock extends AppendRowText {
  blockId: string;
  /** The block's text, as the note reads it. */
  reads: string;
}

/** Whether all of the row is in the block it was saved as. */
function holdsRow(block: AppendRowBlock, { text, indent, isTask }: AppendRowText): boolean {
  return block.text === text.trim() && block.indent === indent && block.isTask === isTask;
}

/** The row's block, for the command that makes another one in its place. */
function replacedBlock(block: AppendRowBlock | null): ReplacedBlock | undefined {
  return block ? { blockId: block.blockId, reads: block.reads } : undefined;
}

/** Whether the page `to` is the page `from` under a new name. */
export function wasRenamed(from: string, to: string): boolean {
  const renamed = useAppStore.getState().lastPageRename;
  return renamed?.from === from && renamed.to === to;
}

export function BlockOutliner({
  pageId,
  pageTitle,
  blocks,
  enableCanvasSpacer = false,
  focusFirstTrigger = 0,
  onOpenLink,
  onClickTag,
  onClickTick,
  onEncryptSelection,
  onCommentSelection,
  onAskAiSelection,
  findQuery = '',
  findOptions,
  activeFindGlobalIndex = -1,
  onOpenQrForText,
  onSpellCountChange,
  onVimCursorChange,
  onRequestVimPrompt,
  richBlocks,
  onRichBlocksReload,
  inlineCalcs,
  onOpenPage,
  onOpenImage,
  resolveAssetUrl,
  footnotes,
  refLinks,
  onClickFootnote,
  documentMode = false,
  secret = false,
  onImageHandleChange,
}: BlockOutlinerProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const tree = useAppStore((s) => s.tree);
  const tags = useAppStore((s) => s.tags);
  const extensions = useAppStore((s) => s.extensions);
  const todaySummary = useAppStore((s) => s.todaySummary);
  const calendarToday = useAppStore((s) => s.calendarToday);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const runInOpenNotebook = useAppStore((s) => s.runEditorCommand);
  const tRef = useRef(t);
  tRef.current = t;
  // What is left over here once another notebook is open goes into no note of the same name there:
  // it is refused, as by the shell, and said.
  //
  // One command of a page at a time: the next is sent when the shell has answered the one before
  // (or its answer goes to another page, `sentIsSaved`). So the note takes them in the order they
  // were given, no late answer shows older blocks over newer ones, and a text is sent with what it
  // is made from by then: a command that depends on the one before is given as a function.
  //
  // Answered with the shell's answer: what is read again beside the note after it (the tree, the
  // tasks) is waited for by nobody.
  const answeredRef = useRef(new Map<string, Promise<void>>());
  const runStoreEditorCommand = useCallback(
    (
      commandPageId: string,
      command: EditorCommand | (() => EditorCommand),
      onSaved?: (res: EditorStateResult) => void,
    ): Promise<EditorStateResult | null> => {
      const send = () =>
        new Promise<EditorStateResult | null>((resolve, reject) => {
          if (useAppStore.getState().vaultPath !== vaultPath) {
            throw new RpcCallError(tRef.current('notebookNotOpen'), 'other_vault');
          }
          const given = typeof command === 'function' ? command() : command;
          const onAnswer = (res: EditorStateResult) => {
            onSaved?.(res);
            resolve(res);
          };
          runInOpenNotebook(commandPageId, given, onAnswer).then(resolve, reject);
        });
      const before = answeredRef.current.get(commandPageId);
      const answer = before ? before.then(send) : send();
      const answered = sentIsSaved(() => answer.then(() => undefined, () => undefined))();
      answeredRef.current.set(commandPageId, answered);
      void answered.then(() => {
        if (answeredRef.current.get(commandPageId) === answered) {
          answeredRef.current.delete(commandPageId);
        }
      });
      return answer;
    },
    [runInOpenNotebook, vaultPath],
  );
  // The commands of this outliner in flight. A block that leaves the page while one runs was
  // taken away by it — a delete, a merge, an undo — and not by another program
  // (`handleDraftOrphaned`).
  const ownCommandsRef = useRef(0);
  const runEditorCommand = useCallback<typeof runStoreEditorCommand>(
    async (commandPageId, command, onSaved) => {
      ownCommandsRef.current += 1;
      try {
        return await runStoreEditorCommand(commandPageId, command, onSaved);
      } finally {
        // Past the render that shows the command's result (and the clean-ups of that render).
        window.setTimeout(() => {
          ownCommandsRef.current -= 1;
        }, 0);
      }
    },
    [runStoreEditorCommand],
  );
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const vimModeEnabled = useAppStore((s) => s.vimModeEnabled);
  const vimMode = useAppStore((s) => s.vimMode);
  const feedVimKey = useAppStore((s) => s.feedVimKey);
  const resetVimMode = useAppStore((s) => s.resetVimMode);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const setInspectorTab = useAppStore((s) => s.setInspectorTab);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const requestInlineEncrypt = useAppStore((s) => s.requestInlineEncrypt);
  const setPendingCommentQuote = useAppStore((s) => s.setPendingCommentQuote);
  const setPendingCommentBlock = useAppStore((s) => s.setPendingCommentBlock);
  const setCommentsBlockFilter = useAppStore((s) => s.setCommentsBlockFilter);
  const setMobileInspectorOpen = useAppStore((s) => s.setMobileInspectorOpen);
  const pageComments = useAppStore((s) => s.activePageComments);
  const setPendingAgentPrompt = useAppStore((s) => s.setPendingAgentPrompt);
  const pushToast = useAppStore((s) => s.pushToast);
  const pasteHtml = useAppStore((s) => s.pasteHtml);
  // Ctrl/Cmd+Shift+V in the add-a-block row (`htmlPaste.ts`).
  const [appendPlainPasteArm] = useState(() => new PlainPasteArm());
  /**
   * Says in a danger toast that a command run without waiting on it failed, as
   * `CommandPalette.safeRun` does: `runEditorCommand` throws when `editor.command` fails, and
   * nothing else would catch it (a drop would just snap back, with an unhandled rejection).
   */
  const reportCommandError = useCallback(
    (err: unknown) => {
      // (A note's window without its notebook says it for all that is typed there.)
      if (useAppStore.getState().notebookIsAway) return;
      pushToast({
        id: `outliner-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    },
    [pushToast],
  );
  /** Runs `work` without waiting on it; its failure is said by `reportCommandError`. */
  const runSafely = useCallback(
    (work: Promise<unknown> | undefined | void) => {
      if (work) void work.catch(reportCommandError);
    },
    [reportCommandError],
  );
  // For callbacks made once (`splitCapture`) that must still reach today's `pushToast`.
  const reportCommandErrorRef = useRef(reportCommandError);
  reportCommandErrorRef.current = reportCommandError;
  /**
   * Applies what the AI writing dialog generated. The dialog is closed by then, so when the
   * command fails the text must not go with it: the danger toast stays until dismissed and its
   * action copies the generated text.
   */
  const applyWritingResult = useCallback(
    (work: Promise<unknown>, generated: string) => {
      void work.catch((err: unknown) => {
        pushToast({
          id: `${NOT_SAVED_TOAST}writing-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
          durationMs: 0,
          actionLabel: t('bulkCopy'),
          onAction: () => {
            const copied = navigator.clipboard?.writeText(generated);
            if (copied) void copied.catch(() => {});
          },
        });
      });
    },
    [pushToast, t],
  );
  const spellEnabled = useAppStore((s) => s.spellEnabled);
  const spellRevision = useAppStore((s) => s.spellRevision);
  const checkSpelling = useAppStore((s) => s.checkSpelling);
  const suggestSpelling = useAppStore((s) => s.suggestSpelling);
  const addSpellWord = useAppStore((s) => s.addSpellWord);
  const ignoreSpellWord = useAppStore((s) => s.ignoreSpellWord);
  const openWritingDialog = useAppStore((s) => s.openWritingDialog);
  const userMacros = useAppStore((s) => s.userMacros);
  const listBlockRefs = useAppStore((s) => s.listBlockRefs);
  const listPageHeadings = useAppStore((s) => s.listPageHeadings);
  const pendingJumpLine = useAppStore((s) => s.pendingJumpLine);
  const clearPendingJumpLine = useAppStore((s) => s.clearPendingJumpLine);

  const [zoomBlockId, setZoomBlockId] = useState<string | null>(null);
  const [focusedBlockId, setFocusedBlockId] = useState<string | null>(null);
  const [pendingCaret, setPendingCaret] = useState<{ blockId: string; offset: number } | null>(
    null,
  );
  // A text for the block that is given the caret, which the note does not have yet.
  const [pendingDraft, setPendingDraft] = useState<Spot | null>(null);
  const [draftSyncVersion, setDraftSyncVersion] = useState(0);
  const [blockSyncVersions, setBlockSyncVersions] = useState<Record<string, number>>({});

  // Ephemeral trailing Logseq-style dynamic block composer
  const [appendActive, setAppendActive] = useState(false);
  const [appendDraft, setAppendDraft] = useState('');
  const [appendIndent, setAppendIndent] = useState(0);
  const [appendIsTask, setAppendIsTask] = useState(false);
  const [appendCaret, setAppendCaret] = useState(0);
  const [appendAcIndex, setAppendAcIndex] = useState(0);
  const [appendDismissedTriggerKey, setAppendDismissedTriggerKey] = useState<string | null>(null);
  const [appendSlashSubPicker, setAppendSlashSubPicker] = useState<SlashSubPicker>(null);
  const [appendSelectionSyncSeq, setAppendSelectionSyncSeq] = useState(0);
  const [appendRemoteBlockRefs, setAppendRemoteBlockRefs] = useState<EditorBlockRefDto[]>([]);
  const [appendRemoteHeadings, setAppendRemoteHeadings] = useState<EditorHeadingRefDto[]>([]);

  // Milestone 6A state: DnD, Multi-selection, Bulk bar, Menus, Spellcheck, Cross-block Vim
  const [dragState, setDragState] = useState<DragState | null>(null);
  const [liftedBlockId, setLiftedBlockId] = useState<string | null>(null);
  const [justMovedIds, setJustMovedIds] = useState<Set<string>>(() => new Set());
  const [selectionRange, setSelectionRange] = useState<{ anchor: number; focus: number } | null>(
    null,
  );
  const [mobileSelectionMode, setMobileSelectionMode] = useState(false);
  const [bulkFocusIdx, setBulkFocusIdx] = useState(0);
  const [liveMessage, setLiveMessage] = useState('');
  const [vimVisualRange, setVimVisualRange] = useState<{ start: number; end: number } | null>(null);

  const [blockMenuState, setBlockMenuState] = useState<{
    blockId: string;
    anchor: { x: number; y: number };
  } | null>(null);
  const [spellPopoverState, setSpellPopoverState] = useState<{
    blockId: string;
    mark: SpellMarkDto;
    anchor: { x: number; y: number };
  } | null>(null);
  const [taskMenuState, setTaskMenuState] = useState<{
    blockId: string;
    anchor: TaskMenuAnchor;
  } | null>(null);
  const [taskDepsBlockId, setTaskDepsBlockId] = useState<string | null>(null);
  const [dateChipMenuState, setDateChipMenuState] = useState<{
    blockId: string;
    kind: DateChipKind;
    anchor: { x: number; y: number };
  } | null>(null);
  const [spellMarksByBlock, setSpellMarksByBlock] = useState<Record<string, SpellMarkDto[]>>({});

  const blockListRef = useRef<HTMLDivElement>(null);
  const appendWrapRef = useRef<HTMLDivElement>(null);
  const appendTextareaRef = useRef<HTMLTextAreaElement>(null);
  const bulkBtnRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const skipAppendBlurCommitRef = useRef(false);
  // The row's paste that is on its way to the note (`pasteMarkdownFromAppendRow`).
  const appendPastingRef = useRef<AppendRowPaste | null>(null);
  /** The row's paste is on its way: the row is read-only until the answer (`pasteMarkdownFromAppendRow`). */
  const [appendPasting, setAppendPasting] = useState(false);
  // A caret/selection the append row's textarea must take once React has written the matching
  // draft (autocomplete completion, date token), applied in a layout effect. While it is pending,
  // `keyup`/`select` events still carry the old DOM caret and must not overwrite `appendCaret`
  // (that re-opened the listbox on the stale query; the same fix as in BlockItem).
  const appendPendingSelectionRef = useRef<{
    expectedDraft: string;
    start: number;
    end: number;
    focus?: boolean;
  } | null>(null);
  const appendDraftRef = useRef('');
  const ephemeralEmptyBlockIdRef = useRef<string | null>(null);
  // The steps on their way (Enter, Tab, a join…), and the keys that wait for them. Its host is set
  // below, with the steps themselves.
  const stepHostRef = useRef<StepHost | null>(null);
  const [steps] = useState(() => new OutlineSteps(() => stepHostRef.current!));
  const isMountedRef = useRef(true);
  const liveDraftsRef = useRef<Map<string, string>>(new Map());
  const handleLiveDraftChange = useCallback((blockId: string, text: string | null) => {
    if (text === null) {
      liveDraftsRef.current.delete(blockId);
    } else {
      liveDraftsRef.current.set(blockId, text);
    }
  }, []);
  const pointerBandAnchorRef = useRef<number | null>(null);
  const pointerBandPointerIdRef = useRef<number | null>(null);
  const longPressTimerRef = useRef<number | null>(null);
  const bulletGestureCleanupRef = useRef<(() => void) | null>(null);
  // The block (or the add-a-block row) whose editor stays open while a picker has the focus.
  const heldBlockRef = useRef<string | null>(null);
  // The add-a-block row saved while it stays open stands for its block, which is not listed beside
  // it: with the row's text as saved, and the save on its way.
  const appendRowBlockRef = useRef<{
    saved: AppendRowBlock | null;
    saving: Promise<AppendRowBlock | null> | null;
  }>({ saved: null, saving: null });
  const [appendRowBlockId, setAppendRowBlockId] = useState<string | null>(null);
  /** The row stands for the block that `saving` answers; until then it is `saved`. */
  const standForBlock = useCallback(
    (saving: Promise<AppendRowBlock | null>, saved: AppendRowBlock | null = null) => {
      const mine = { saved, saving };
      appendRowBlockRef.current = mine;
      void saving.then((block) => {
        if (appendRowBlockRef.current !== mine) return;
        appendRowBlockRef.current = { saved: block, saving: null };
        setAppendRowBlockId(block?.blockId ?? null);
      });
    },
    [],
  );
  const standForNone = useCallback(() => {
    appendRowBlockRef.current = { saved: null, saving: null };
    setAppendRowBlockId(null);
  }, []);
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  const pendingImageTargetRef = useRef<PendingImageTarget | null>(null);
  const appendActiveRef = useRef(appendActive);
  appendActiveRef.current = appendActive;
  const openImagePickerForTargetRef = useRef<(target: PendingImageTarget) => void>(() => {});
  const [fileDragOver, setFileDragOver] = useState(false);
  const outlinerRootRef = useRef<HTMLDivElement | null>(null);
  const suppressNextBulletClickRef = useRef<string | null>(null);
  const prevVimModeRef = useRef(vimMode);

  useAndroidBackHandler(appendSlashSubPicker !== null, BACK_PRIORITY.EDITOR_MENU, () => {
    setAppendSlashSubPicker(null);
  });
  useAndroidBackHandler(mobileSelectionMode, BACK_PRIORITY.EDITOR_MENU, () => {
    setMobileSelectionMode(false);
    setSelectionRange(null);
  });
  useAndroidBackHandler(zoomBlockId !== null, BACK_PRIORITY.BLOCK_ZOOM, () => {
    setZoomBlockId(null);
  });

  useEffect(() => {
    const onSetMobileSelect = (event: Event) => {
      const { on } = (event as CustomEvent<{ on: boolean }>).detail;
      setMobileSelectionMode(on);
      if (!on) setSelectionRange(null);
    };
    window.addEventListener('brulion:set-mobile-select', onSetMobileSelect);
    return () => window.removeEventListener('brulion:set-mobile-select', onSetMobileSelect);
  }, []);
  // The keyboard bar's button reads this state from the outliner's class.
  useEffect(() => {
    window.dispatchEvent(new CustomEvent('brulion:mobile-select-changed'));
  }, [mobileSelectionMode]);

  // Reset zoom, focus, selection, and overlays when switching pages. A page that only got a new
  // name is the same page under a new id (its path): what is typed into it — the title's Enter
  // puts the caret into the first block while the rename is still on its way — stays.
  const shownPageIdRef = useRef(pageId);
  useEffect(() => {
    const previousPageId = shownPageIdRef.current;
    shownPageIdRef.current = pageId;
    if (previousPageId === pageId || wasRenamed(previousPageId, pageId)) return;
    setZoomBlockId(null);
    setFocusedBlockId(null);
    setPendingCaret(null);
    setPendingDraft(null);
    steps.leaveAny();
    standForNone();
    setAppendActive(false);
    setAppendDraft('');
    setAppendIndent(0);
    setAppendIsTask(false);
    setAppendCaret(0);
    setAppendDismissedTriggerKey(null);
    setAppendSlashSubPicker(null);
    setSelectionRange(null);
    setMobileSelectionMode(false);
    setDragState(null);
    setFileDragOver(false);
    setLiftedBlockId(null);
    setVimVisualRange(null);
    setBlockMenuState(null);
    setSpellPopoverState(null);
    setTaskMenuState(null);
    setTaskDepsBlockId(null);
    setDateChipMenuState(null);
    pendingImageTargetRef.current = null;
    heldBlockRef.current = null;
    ephemeralEmptyBlockIdRef.current = null;
    pointerBandAnchorRef.current = null;
    pointerBandPointerIdRef.current = null;
    suppressNextBulletClickRef.current = null;
    bulletGestureCleanupRef.current?.();
  }, [pageId, standForNone, steps]);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      steps.leaveAny();
      bulletGestureCleanupRef.current?.();
    };
  }, [steps]);

  useEffect(() => {
    if (pendingDraft && focusedBlockId !== pendingDraft.blockId) setPendingDraft(null);
  }, [focusedBlockId, pendingDraft]);

  useEffect(() => {
    if (zoomBlockId && !blocks.some((b) => b.id === zoomBlockId)) {
      setZoomBlockId(null);
    }
  }, [blocks, zoomBlockId]);

  // Announce Vim mode transitions once in outliner-live
  useEffect(() => {
    if (!vimModeEnabled) {
      setVimVisualRange(null);
      return;
    }
    if (prevVimModeRef.current !== vimMode) {
      prevVimModeRef.current = vimMode;
      setLiveMessage(t('vimModeAnnounce', { mode: vimMode.toUpperCase() }));
      if (!vimMode.toLowerCase().includes('visual')) {
        setVimVisualRange(null);
      }
    }
  }, [vimMode, vimModeEnabled, t]);

  const allPages = useMemo(() => tree?.folders.flatMap((f) => f.pages) ?? [], [tree]);
  const todayDate = todaySummary?.date ?? calendarToday;

  const breadcrumbs = useMemo(
    () => getBlockBreadcrumbChain(blocks, zoomBlockId),
    [blocks, zoomBlockId],
  );
  const rowBlockId = appendActive ? appendRowBlockId : null;
  const visibleEntries = useMemo(
    () => getVisibleBlocks(blocks, zoomBlockId).filter((e) => e.block.id !== rowBlockId),
    [blocks, zoomBlockId, rowBlockId],
  );

  // Spellcheck visible blocks via real `spell.check` RPC when enabled
  useEffect(() => {
    if (!spellEnabled) {
      setSpellMarksByBlock({});
      onSpellCountChange?.(0);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void (async () => {
        const nextMap: Record<string, SpellMarkDto[]> = {};
        let total = 0;
        for (const { block } of visibleEntries) {
          if (cancelled) return;
          if (!block.text.trim()) continue;
          const res = await checkSpelling(block.text);
          if (cancelled) return;
          if (res && res.marks.length > 0) {
            nextMap[block.id] = res.marks;
            total += res.marks.length;
          }
        }
        if (!cancelled) {
          setSpellMarksByBlock(nextMap);
          onSpellCountChange?.(total);
        }
      })();
    }, 120);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [spellEnabled, spellRevision, visibleEntries, checkSpelling, onSpellCountChange]);

  // Compute per-block local active FindBar match index + auto-unfold collapsed ancestors
  const findLocalActiveByBlockId = useMemo(() => {
    const map = new Map<string, number>();
    if (!findQuery || activeFindGlobalIndex < 0) return map;
    let running = 0;
    for (const block of blocks) {
      const count = findMatchesInText(block.text, findQuery, findOptions).length;
      if (activeFindGlobalIndex >= running && activeFindGlobalIndex < running + count) {
        map.set(block.id, activeFindGlobalIndex - running);
        break;
      }
      running += count;
    }
    return map;
  }, [blocks, findQuery, findOptions, activeFindGlobalIndex]);

  // Unfold collapsed ancestors of active find match & scroll active match into view
  useEffect(() => {
    if (!findQuery || activeFindGlobalIndex < 0) return;
    const targetBlockId = Array.from(findLocalActiveByBlockId.keys())[0];
    if (!targetBlockId) return;
    const targetIdx = blocks.findIndex((b) => b.id === targetBlockId);
    if (targetIdx >= 0) {
      let curIndent = blocks[targetIdx]!.indent;
      for (let i = targetIdx - 1; i >= 0; i -= 1) {
        const anc = blocks[i]!;
        if (anc.indent < curIndent) {
          curIndent = anc.indent;
          if (anc.collapsed) {
            runSafely(runEditorCommand(pageId, { type: 'toggleBlockFold', blockId: anc.id }));
          }
        }
      }
    }
    requestAnimationFrame(() => {
      const activeEl = blockListRef.current?.querySelector<HTMLElement>('.find-mark--active');
      if (activeEl && typeof activeEl.scrollIntoView === 'function') {
        activeEl.scrollIntoView({ block: 'center', behavior: 'auto' });
      }
    });
  }, [
    findQuery,
    activeFindGlobalIndex,
    findLocalActiveByBlockId,
    blocks,
    pageId,
    runEditorCommand,
    runSafely,
  ]);

  // Selection helpers
  const selectedBounds = useMemo(() => {
    if (!selectionRange || visibleEntries.length === 0) return null;
    const lo = Math.max(0, Math.min(selectionRange.anchor, selectionRange.focus));
    const hi = Math.min(
      visibleEntries.length - 1,
      Math.max(selectionRange.anchor, selectionRange.focus),
    );
    return { lo, hi };
  }, [selectionRange, visibleEntries.length]);

  const selectedBlockIds = useMemo(() => {
    const ids = new Set<string>();
    if (!selectedBounds) return ids;
    for (let i = selectedBounds.lo; i <= selectedBounds.hi; i += 1) {
      const entry = visibleEntries[i];
      if (entry) ids.add(entry.block.id);
    }
    return ids;
  }, [selectedBounds, visibleEntries]);

  const selectedCount = selectedBlockIds.size;
  const showBulkBar =
    !vimVisualRange && (selectedCount >= 2 || (mobileSelectionMode && selectedCount >= 1));

  const clearPointerBand = useCallback(() => {
    pointerBandAnchorRef.current = null;
    pointerBandPointerIdRef.current = null;
  }, []);

  const clearSelection = useCallback(() => {
    clearPointerBand();
    setSelectionRange(null);
    setMobileSelectionMode(false);
  }, [clearPointerBand]);

  const handleZoomBlock = useCallback((blockId: string) => {
    if (suppressNextBulletClickRef.current === blockId) {
      suppressNextBulletClickRef.current = null;
      return;
    }
    setZoomBlockId(blockId);
  }, []);

  const zoomRoot = useMemo(
    () => (zoomBlockId ? blocks.find((b) => b.id === zoomBlockId) ?? null : null),
    [blocks, zoomBlockId],
  );
  const baseIndent = zoomRoot ? zoomRoot.indent : 0;
  const minAppendIndent = zoomRoot ? zoomRoot.indent + 1 : 0;
  const lastVisibleEntry = visibleEntries[visibleEntries.length - 1] ?? null;
  const maxAppendIndent = lastVisibleEntry
    ? Math.min(6, Math.max(minAppendIndent, lastVisibleEntry.block.indent + 1))
    : minAppendIndent;

  useEffect(() => {
    if (!appendActive) {
      setAppendDismissedTriggerKey(null);
      setAppendSlashSubPicker(null);
      return;
    }
    // (Of the row as it was closed last: its field went without a blur.)
    skipAppendBlurCommitRef.current = false;
    const el = appendTextareaRef.current;
    if (el && document.activeElement !== el && focusIfAllowed(el)) {
      const len = el.value.length;
      el.setSelectionRange(len, len);
      setAppendCaret(len);
    }
  }, [appendActive]);

  const prevFocusFirstTriggerRef = useRef(focusFirstTrigger);
  useEffect(() => {
    if (focusFirstTrigger === prevFocusFirstTriggerRef.current) return;
    prevFocusFirstTriggerRef.current = focusFirstTrigger;
    if (focusFirstTrigger <= 0) return;
    const first = visibleEntries[0];
    if (first) {
      setAppendActive(false);
      setFocusedBlockId(first.block.id);
      setPendingCaret({ blockId: first.block.id, offset: first.block.text.length });
    } else {
      setFocusedBlockId(null);
      setAppendIndent(minAppendIndent);
      setAppendIsTask(false);
      setAppendActive(true);
    }
  }, [focusFirstTrigger, visibleEntries, minAppendIndent]);

  // What is typed into a block is saved, and never over a text that came from elsewhere.
  //
  // `draftBasesRef`: for each block, the text its draft was made from (`BlockItem`'s
  // `onDraftBase`), or the text saved last from an editor that still shows it as it was typed. It
  // goes with the draft to the shell (`updateBlock`'s `baseText`): a block that reads otherwise by
  // then was changed under the typing, and the shell keeps both — the block as it is, what was
  // typed as a new block right below (`draftKeptAs`).
  // `lastFlushedRef`: the text last handed to the shell for each block, so that an editor going
  // away right after a save does not save the same text again (`handleDraftOrphaned`).
  const draftBasesRef = useRef(new Map<string, string>());
  const lastFlushedRef = useRef(new Map<string, string>());
  // The last save of each block's text while it is on its way, and after it when the note locked:
  // that answer has no text, so the block's editor cannot tell that the draft is in the note.
  const savesRef = useRef(new Map<string, BlockSave>());
  const handleDraftBase = useCallback((blockId: string, base: string | null) => {
    savesRef.current.delete(blockId);
    // (An editor that shows the block's text begins anew: the same text typed again is a change.)
    lastFlushedRef.current.delete(blockId);
    if (base === null) draftBasesRef.current.delete(blockId);
    else draftBasesRef.current.set(blockId, base);
  }, []);

  /**
   * A text typed here was not saved, and no editor holds it any more — the view is closed, or the
   * note was locked: it is said, and handed over ("Copy").
   */
  const sayNotSaved = useSayNotSaved();
  const sayNotSavedRef = useRef(sayNotSaved);
  sayNotSavedRef.current = sayNotSaved;
  const sayTextNotSaved = useCallback(
    (err: unknown, text: string, inRow = false) =>
      sayNotSavedRef.current(err, {
        field: tRef.current(inRow ? 'outlinerAppendBlockAria' : 'lifecycleQrBlockLabel'),
        text,
        pageId,
        secret,
      }),
    [pageId, secret],
  );

  const sayDraftKeptBeside = useCallback(() => {
    pushToast({
      id: 'draft-kept-beside',
      message: t('draftKeptBesideToast'),
      tone: 'warning',
      durationMs: 0,
    });
  }, [pushToast, t]);

  /**
   * The save itself (`saveText`). `before` is what the block reads now, `base` what the text is made
   * from. It waits for the block's save on its way, and is then made from what that one left: a text
   * that was refused is no base, the note never had it.
   */
  const sendBlockText = useCallback(
    async (
      blockId: string,
      before: string | undefined,
      base: string | undefined,
      save: BlockSave,
      previous: BlockSave | undefined,
      how: SaveHow,
    ): Promise<SavedText> => {
      const { text } = save;
      const flushedBefore = lastFlushedRef.current.get(blockId);
      if (ephemeralEmptyBlockIdRef.current === blockId && text.trim().length > 0) {
        ephemeralEmptyBlockIdRef.current = null;
      }
      // The editor shows what the note reads, unless it is typed into again by then.
      const showAsSaved = () => {
        if ((liveDraftsRef.current.get(blockId) ?? text) !== text) return;
        setBlockSyncVersions((prev) => ({ ...prev, [blockId]: (prev[blockId] ?? 0) + 1 }));
      };
      // The block will read `text` once this lands: what is typed next is made from it.
      draftBasesRef.current.set(blockId, text);
      lastFlushedRef.current.set(blockId, text);
      let res: EditorStateResult | null = null;
      try {
        res = await runEditorCommand(pageId, () => {
          const baseText = previous ? previous.leaves : base;
          return {
            type: 'updateBlock',
            blockId,
            text,
            ...(baseText !== undefined ? { baseText } : {}),
          };
        });
      } catch (err) {
        // It did not land: the next try, or the clean-up of a closed view, saves it again.
        save.leaves = previous ? previous.leaves : base;
        for (const [ref, was] of [
          [draftBasesRef, save.leaves],
          [lastFlushedRef, flushedBefore],
        ] as const) {
          if (ref.current.get(blockId) !== text) continue;
          if (was === undefined) ref.current.delete(blockId);
          else ref.current.set(blockId, was);
        }
        if (save.isOrphaned) sayTextNotSaved(err, text);
        throw err;
      } finally {
        if (!res?.locked && savesRef.current.get(blockId) === save) savesRef.current.delete(blockId);
      }
      if (res?.locked) return { kind: 'locked' };
      const keptAs = res?.draftKeptAs;
      if (!res || !keptAs) {
        const reads = res?.blocks.find((b) => b.id === blockId)?.text ?? text;
        // (A block that reads as before does not bring the editor its text by itself.)
        const isShown = reads === text && reads !== before;
        if (!save.keepOpen && !isShown && how !== 'step') showAsSaved();
        return { kind: 'saved', reads, blocks: res?.blocks ?? null };
      }
      sayDraftKeptBeside();
      if (!save.keepOpen && how !== 'step') showAsSaved();
      if (how === 'staying') {
        setFocusedBlockId(keptAs);
        setPendingCaret({ blockId: keptAs, offset: text.length });
      }
      return { kind: 'beside', blockId: keptAs, blocks: res.blocks };
    },
    [pageId, runEditorCommand, sayDraftKeptBeside, sayTextNotSaved],
  );

  /**
   * Saves `text` into the block when it differs from the block's, which reads `before`; `null` when
   * there is nothing to save.
   *
   * A text is sent once: the lock (or a quit) that asks for it while it is on its way gets that
   * save. Sent again after the caller's step (a split), it would come back as a second block.
   */
  const saveText = useCallback(
    (
      blockId: string,
      before: string | undefined,
      text: string,
      how: SaveHow,
      keepOpen = false,
      base = draftBasesRef.current.get(blockId),
    ): Promise<SavedText> | null => {
      const previous = savesRef.current.get(blockId);
      if (previous?.text === text) {
        if (!keepOpen) previous.keepOpen = false;
        return previous.done;
      }
      // (An editor kept open whose task mark was deleted reads as the block does, which has it.)
      if (!previous && before === text && (base ?? text) === text) return null;
      // Remembered before it is sent: the browser's shell can tell the lock, which asks for this
      // text again, within the request.
      let follow: (save: Promise<SavedText>) => void = () => {};
      const done = new Promise<SavedText>((resolve) => {
        follow = resolve;
      });
      const save: BlockSave = { text, keepOpen, leaves: text, isOrphaned: false, done };
      savesRef.current.set(blockId, save);
      follow(sendBlockText(blockId, before, base, save, previous, how));
      return done;
    },
    [sendBlockText],
  );

  /**
   * Saves `currentText` into the block when it differs from the block's text. `false` when the
   * caller's own step on the block is not to be taken:
   *
   * * The block had changed under the typing: the text is in a new block below it (said in a
   *   toast, and — unless the editor is being left — that block is the one edited now).
   * * The note locked: the text is saved, and nothing else is sent into a note that is closing.
   *
   * `keepOpen`: see `BlockItem`'s `onCommitText`.
   */
  const flushTextIfDirty = useCallback(
    async (
      blockId: string,
      currentText?: string,
      leaving = false,
      keepOpen = false,
    ): Promise<boolean> => {
      if (currentText === undefined) return true;
      const existing = blocks.find((b) => b.id === blockId);
      if (!existing) return true;
      const how = leaving ? 'leaving' : 'staying';
      const saving = saveText(blockId, existing.text, currentText, how, keepOpen);
      return saving === null || (await saving).kind === 'saved';
    },
    [blocks, saveText],
  );

  /**
   * The Markdown of a rich-text paste with blocks (`BlockItem`'s `onPasteMarkdown`): the block's
   * draft and the paste are saved by one `pasteMarkdown` (one undo step), and the caret goes where
   * the shell says. The block's text as saved, or null when the command failed (said in a toast;
   * the plain text stays in the editor). A paste saved as the note locked is answered without its
   * text: it is in the note, so the draft without it comes back and nothing is left to save.
   */
  const handlePasteMarkdown = useCallback(
    async (
      blockId: string,
      text: string,
      from: number,
      to: number,
      markdown: string,
      plain?: boolean,
    ): Promise<string | null> => {
      const base = draftBasesRef.current.get(blockId);
      let res: EditorStateResult | null;
      try {
        res = await runEditorCommand(pageId, {
          type: 'pasteMarkdown',
          blockId,
          text,
          from,
          to,
          markdown,
          ...(plain ? { plain: true } : {}),
          ...(base !== undefined ? { baseText: base } : {}),
        });
      } catch (err) {
        reportCommandError(err);
        return null;
      }
      if (!res) return null;
      if (res.draftKeptAs) sayDraftKeptBeside();
      if (res.locked) return text;
      const saved = res.blocks.find((b) => b.id === blockId)?.text ?? null;
      if (saved !== null) {
        draftBasesRef.current.set(blockId, saved);
        lastFlushedRef.current.set(blockId, saved);
      }
      // (Not when the person has gone to another field meanwhile.)
      if (res.focus && document.activeElement?.getAttribute('data-block-input') === blockId) {
        setFocusedBlockId(res.focus.blockId);
        setPendingCaret({ blockId: res.focus.blockId, offset: res.focus.offset });
      }
      return saved;
    },
    [pageId, reportCommandError, runEditorCommand, sayDraftKeptBeside],
  );

  // What the outliner shows now, for the clean-ups of block editors that are going away
  // (`handleDraftOrphaned`): set while rendering, so they see the render that dropped them.
  const shownRef = useRef({ pageId, blocks });
  shownRef.current = { pageId, blocks };

  /**
   * A block's editor went away holding text that was never handed over (`BlockItem`'s
   * `onDraftOrphaned`): there was no blur.
   *
   * * The view was closed, or shows another page now — a shortcut to another view, a tab, a
   *   link from outside, the lock of an encrypted note: the text is saved into its block, as a
   *   blur would have saved it.
   * * The block left this page. Taken away by a command of this outliner, its text went with
   *   it. Taken away by another program, what was typed is kept as a new block where the block
   *   was, and a toast says so.
   */
  const handleDraftOrphaned = useCallback(
    (blockId: string, text: string, itemBase: string) => {
      // (With a step on its way that may take the block away: the text goes where that takes it.)
      if (steps.leave(blockId) || steps.hasLeft(blockId, text)) return;
      const shown = shownRef.current;
      const leftThePage = shown.pageId === pageId && !shown.blocks.some((b) => b.id === blockId);
      if (lastFlushedRef.current.get(blockId) === text) {
        const onItsWay = savesRef.current.get(blockId);
        if (onItsWay && !leftThePage) onItsWay.isOrphaned = true;
        return;
      }
      const index = blocks.findIndex((b) => b.id === blockId);
      const block = blocks[index];
      const base = draftBasesRef.current.get(blockId) ?? itemBase;
      if (!block || (block.text === text && base === text)) return;
      if (!leftThePage) {
        const previous = savesRef.current.get(blockId);
        void runStoreEditorCommand(pageId, () => ({
          type: 'updateBlock',
          blockId,
          text,
          baseText: previous ? previous.leaves : base,
        }))
          .then((res) => {
            if (res?.draftKeptAs) sayDraftKeptBeside();
          })
          .catch((err: unknown) => sayTextNotSaved(err, text));
        return;
      }
      if (ownCommandsRef.current > 0 || text.trim().length === 0) return;
      const stillThere = new Set(shown.blocks.map((b) => b.id));
      let anchor: string | null = null;
      for (let i = index - 1; i >= 0 && anchor === null; i -= 1) {
        const before = blocks[i];
        if (before && stillThere.has(before.id)) anchor = before.id;
      }
      const isTask = block.isTask ?? false;
      void runEditorCommand(
        pageId,
        anchor
          ? { type: 'insertBlockAfter', afterBlockId: anchor, text, indent: block.indent, isTask }
          : { type: 'appendBlock', text, indent: 0, isTask },
      )
        .then((res) => {
          pushToast({
            id: 'draft-kept-after-removal',
            message: t('draftKeptAfterRemovalToast'),
            tone: 'warning',
            durationMs: 0,
          });
          // The typing goes on in the block that holds it now.
          const created = res?.blocks.find((b) => !stillThere.has(b.id));
          if (created && shownRef.current.pageId === pageId) {
            setFocusedBlockId(created.id);
            setPendingCaret({ blockId: created.id, offset: text.length });
          }
        })
        // (The block before it may have gone too while this ran.)
        .catch((err: unknown) => sayTextNotSaved(err, text));
    },
    [
      blocks,
      pageId,
      pushToast,
      runEditorCommand,
      runStoreEditorCommand,
      sayDraftKeptBeside,
      sayTextNotSaved,
      steps,
      t,
    ],
  );

  // The "add a block" row's text as last shown, saved when the view goes away under it or shows
  // another page (there is no blur then, and what was typed there would be dropped).
  const appendPendingRef = useRef<AppendRowText | null>(null);

  const isAppendRowSaved = () =>
    appendRowBlockRef.current.saved !== null || appendRowBlockRef.current.saving !== null;

  /**
   * Puts the row into the note as a new block — or, when it was saved while it stayed open, into
   * the block it is: that one gets the row's text, goes when the row was emptied, and is made anew
   * when the row was moved or made a task. `keepOpen`: the row stays as it is and stands for its
   * block. `null` when the note has all of it; else `block` answers the block that holds the row's
   * text, after a save that failed the one it was before: a row that gets its text back stands for
   * that (`standForBlock`).
   */
  const writeAppendRow = useCallback(
    (
      onPageId: string,
      row: AppendRowText,
      keepOpen = false,
    ): { written: Promise<unknown>; block: Promise<AppendRowBlock | null> } | null => {
      const { saved, saving } = appendRowBlockRef.current;
      const text = row.text.trim();
      // Answered once the note has it: the row's next text waits for this one, and Android may not
      // leave the app the time to read the lists beside the note first.
      const save = (command: EditorCommand) =>
        new Promise<EditorStateResult | null>((resolve, reject) => {
          runEditorCommand(onPageId, command, resolve).then(resolve, reject);
        });
      const change = async (command: EditorCommand) => {
        try {
          return await save(command);
        } catch (err) {
          // Another program took the row's block away: the row is a new one.
          if (normalizeRpcError(err).code === 'not_found') return null;
          throw err;
        }
      };
      const asBlock = (res: EditorStateResult | null, blockId: string | undefined) =>
        blockId === undefined
          ? null
          : {
              ...row,
              text,
              blockId,
              reads: res?.blocks.find((b) => b.id === blockId)?.text ?? text,
            };
      let holder = saved;
      const write = async (): Promise<AppendRowBlock | null> => {
        if (saving) holder = await saving;
        if (holder && holdsRow(holder, row)) return holder;
        if (holder && text && holder.indent === row.indent && holder.isTask === row.isTask) {
          // Made from the text as it was typed into the row, which the note may read another way.
          const { blockId, text: baseText } = holder;
          const res = await change({ type: 'updateBlock', blockId, text, baseText });
          if (res?.draftKeptAs) sayDraftKeptBeside();
          if (res) return asBlock(res, res.draftKeptAs ?? blockId);
          holder = null;
        } else if (holder && !text) {
          const { blockId, reads } = holder;
          const now = shownRef.current.blocks.find((b) => b.id === blockId);
          // (Text another program put into it stays.)
          if (!now || now.text === reads) await change({ type: 'deleteBlock', blockId });
          holder = null;
        }
        if (!text) return null;
        const { indent, isTask, afterBlockId } = row;
        // One command: the note has the row's text throughout, also when the save fails.
        const insteadOf = replacedBlock(holder);
        const res = await save(
          afterBlockId
            ? { type: 'insertBlockAfter', afterBlockId, text, indent, isTask, insteadOf }
            : { type: 'appendBlock', text, indent, isTask, insteadOf },
        );
        return asBlock(res, res?.focus?.blockId);
      };

      const isInNote = saving === null && (saved ? holdsRow(saved, row) : !text);
      const written = isInNote ? null : write();
      const block = written?.catch(() => holder);
      if (!keepOpen) standForNone();
      else if (block) standForBlock(block, saved);
      return written && block ? { written, block } : null;
    },
    [runEditorCommand, sayDraftKeptBeside, standForBlock, standForNone],
  );
  const writeAppendRowRef = useRef(writeAppendRow);
  writeAppendRowRef.current = writeAppendRow;
  useEffect(() => {
    if (!appendActive) standForNone();
  }, [appendActive, standForNone]);

  /** Saves the row that is being left (`writeAppendRow`). */
  const leaveAppendRow = useCallback(
    (text: string, indent: number, isTask: boolean) => {
      appendPendingRef.current = null;
      return writeAppendRow(pageId, {
        text,
        indent: Math.max(minAppendIndent, Math.min(maxAppendIndent, indent)),
        isTask,
        afterBlockId: zoomBlockId && lastVisibleEntry ? lastVisibleEntry.block.id : null,
      });
    },
    [lastVisibleEntry, maxAppendIndent, minAppendIndent, pageId, writeAppendRow, zoomBlockId],
  );
  const commitAppendDraft = useCallback(
    async (text: string, indent: number, isTask: boolean) => {
      await leaveAppendRow(text, indent, isTask)?.written;
      return text.trim().length > 0;
    },
    [leaveAppendRow],
  );

  /** The row was left with `text`, or is empty for more: a save that fails hands the text over. */
  const addRowText = useCallback(
    (saving: Promise<unknown>, text: string) =>
      void saving.catch((err: unknown) => {
        // (An emptied row takes the block it was saved as away: there is no text to hand over.)
        if (text.trim().length > 0) sayTextNotSaved(err, text, true);
        else reportCommandError(err);
      }),
    [reportCommandError, sayTextNotSaved],
  );

  // (The page the outliner is given: a clean-up sees by it whether the page changed or went away.)
  const givenPageIdRef = useRef(pageId);
  givenPageIdRef.current = pageId;
  useEffect(() => {
    appendPendingRef.current =
      appendActive && (appendDraft.trim().length > 0 || isAppendRowSaved())
        ? {
            text: appendDraft,
            indent: Math.max(minAppendIndent, Math.min(maxAppendIndent, appendIndent)),
            isTask: appendIsTask,
            afterBlockId: zoomBlockId && lastVisibleEntry ? lastVisibleEntry.block.id : null,
          }
        : null;
  });
  useEffect(() => {
    const rowIsHere = () => {
      const given = givenPageIdRef.current;
      return (
        isMountedRef.current &&
        appendActiveRef.current &&
        (given === pageId || wasRenamed(pageId, given))
      );
    };
    // The row stays open for more: what is on its way to the note is not in it any more, or
    // leaving the row would add it again.
    const emptyRow = () => {
      appendPendingRef.current = null;
      appendDraftRef.current = '';
      setAppendDraft('');
      setAppendCaret(0);
    };
    const saveRow = (pending: AppendRowText, keepOpen: boolean): Promise<void> | undefined => {
      const saving = writeAppendRowRef.current(pageId, pending, keepOpen);
      return saving?.written.then(
        () => undefined,
        (err: unknown) => {
          // A row left as it is has its text still: whoever leaves it saves it again.
          if (keepOpen) return;
          // Not saved: the row has it again, unless it is gone (closed, or with its page), or
          // something else is typed there by now.
          if (rowIsHere() && appendDraftRef.current === '') {
            standForBlock(saving.block);
            // (At once in the refs too: the next lock or clean-up may come before the row is drawn.)
            appendPendingRef.current = pending;
            appendDraftRef.current = pending.text;
            setAppendDraft(pending.text);
          } else {
            sayTextNotSaved(err, pending.text, true);
          }
        },
      );
    };
    const flushPendingAppend = (event?: Event) => {
      const detail = event && (event as CustomEvent<FlushActiveEditDetail>).detail;
      const keepOpen = detail?.keepOpen ?? false;
      const paste = appendPastingRef.current;
      let saving: Promise<void> | undefined;
      if (paste && (paste.pageId === pageId || wasRenamed(paste.pageId, pageId))) {
        // The paste saves the row's text: who asks waits for it. Only when it fails is the text
        // saved as it is, once for all who asked.
        paste.saving ??= paste.placed.then((placed) => {
          if (placed) return undefined;
          // (It may be another page's row by now.)
          const isKept = keepOpen && rowIsHere();
          if (!isKept && rowIsHere()) emptyRow();
          return saveRow(paste.row, isKept);
        });
        saving = paste.saving;
      } else {
        const pending = appendPendingRef.current;
        if (!pending) return;
        if (!keepOpen) emptyRow();
        saving = saveRow(pending, keepOpen);
      }
      if (saving) detail?.promises.push(saving);
    };
    const nameUnsavedText = (event: Event) => {
      const pending = appendPendingRef.current;
      const { saved, saving } = appendRowBlockRef.current;
      if (!pending || (saving === null && saved && holdsRow(saved, pending))) return;
      (event as CustomEvent<UnsavedTextDetail>).detail.texts.push(pending.text);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, flushPendingAppend);
    window.addEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, flushPendingAppend);
      window.removeEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
      // A page that only got a new name keeps the row, and what is typed into it.
      if (!wasRenamed(pageId, givenPageIdRef.current)) flushPendingAppend();
    };
  }, [pageId, sayTextNotSaved, standForBlock]);

  // Jump-to-line handoff (search matches, Android reminder activation, backlinks)
  useEffect(() => {
    if (!pendingJumpLine || pendingJumpLine.pageId !== pageId || blocks.length === 0) {
      return;
    }
    const targetLine = pendingJumpLine.line;
    let targetIdx = -1;
    let hasLineNumbers = false;
    for (let i = 0; i < blocks.length; i += 1) {
      const blkLine = blocks[i]!.line;
      if (typeof blkLine === 'number' && Number.isFinite(blkLine)) {
        hasLineNumbers = true;
        if (blkLine === targetLine) {
          targetIdx = i;
          break;
        }
        if (blkLine < targetLine) {
          targetIdx = i;
        }
      }
    }
    if (targetIdx < 0) {
      targetIdx = hasLineNumbers
        ? 0
        : Math.max(0, Math.min(blocks.length - 1, targetLine));
    }
    const targetBlock = blocks[targetIdx];
    if (!targetBlock) {
      clearPendingJumpLine();
      return;
    }

    // Collect any collapsed ancestors that hide targetBlock
    const collapsedAncestors: string[] = [];
    let minIndent = targetBlock.indent;
    for (let i = targetIdx - 1; i >= 0 && minIndent > 0; i -= 1) {
      const candidate = blocks[i]!;
      if (candidate.indent < minIndent) {
        minIndent = candidate.indent;
        if (candidate.collapsed) {
          collapsedAncestors.push(candidate.id);
        }
      }
    }

    clearPendingJumpLine();
    if (zoomBlockId && !visibleEntries.some((e) => e.block.id === targetBlock.id)) {
      setZoomBlockId(null);
    }

    void (async () => {
      for (const ancId of collapsedAncestors.reverse()) {
        await runEditorCommand(pageId, { type: 'toggleBlockFold', blockId: ancId });
      }
      const visIdx = visibleEntries.findIndex((e) => e.block.id === targetBlock.id);
      if (visIdx >= 0) {
        setSelectionRange({ anchor: visIdx, focus: visIdx });
      }
      setJustMovedIds(new Set([targetBlock.id]));
      window.setTimeout(() => {
        setJustMovedIds((prev) => {
          if (!prev.has(targetBlock.id)) return prev;
          const next = new Set(prev);
          next.delete(targetBlock.id);
          return next;
        });
      }, 1500);
      requestAnimationFrame(() => {
        const root = blockListRef.current ?? document;
        const rowEl = root.querySelector<HTMLElement>(
          `[data-block-id="${targetBlock.id.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"]`,
        );
        rowEl?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
      });
    })().catch(reportCommandError);
  }, [
    pendingJumpLine,
    pageId,
    blocks,
    visibleEntries,
    zoomBlockId,
    clearPendingJumpLine,
    runEditorCommand,
    reportCommandError,
  ]);

  const activateAppendRow = useCallback(
    (initialIndent?: number) => {
      steps.leaveAny();
      setPendingDraft(null);
      clearSelection();
      if (
        lastVisibleEntry &&
        lastVisibleEntry.block.text.trim() === '' &&
        !lastVisibleEntry.block.isTask &&
        lastVisibleEntry.block.indent <= minAppendIndent
      ) {
        setAppendActive(false);
        setFocusedBlockId(lastVisibleEntry.block.id);
        setPendingCaret({ blockId: lastVisibleEntry.block.id, offset: 0 });
        return;
      }

      setFocusedBlockId(null);
      const targetIndent =
        initialIndent !== undefined
          ? Math.max(minAppendIndent, Math.min(maxAppendIndent, initialIndent))
          : minAppendIndent;
      setAppendIndent(targetIndent);
      setAppendActive(true);
      requestAnimationFrame(() => {
        const el = appendTextareaRef.current;
        // (Its caret stays where it is once the row has the keyboard: it may be typed into.)
        if (el && document.activeElement !== el && focusIfAllowed(el)) {
          const len = el.value.length;
          el.setSelectionRange(len, len);
          setAppendCaret(len);
        }
      });
    },
    [clearSelection, lastVisibleEntry, maxAppendIndent, minAppendIndent, steps],
  );

  const handleFocusRealBlock = useCallback(
    (blockId: string) => {
      steps.leaveOthers(blockId);
      setPendingDraft((prev) => (prev && prev.blockId !== blockId ? null : prev));
      clearSelection();
      if (appendActive) {
        const pendingText = appendDraft;
        const pendingIndent = appendIndent;
        const pendingTask = appendIsTask;
        skipAppendBlurCommitRef.current = true;
        setAppendActive(false);
        setAppendDraft('');
        setAppendIsTask(false);
        addRowText(commitAppendDraft(pendingText, pendingIndent, pendingTask), pendingText);
      }
      setFocusedBlockId(blockId);
    },
    [
      clearSelection,
      appendActive,
      appendDraft,
      appendIndent,
      appendIsTask,
      commitAppendDraft,
      addRowText,
      steps,
    ],
  );

  const handleCommitText = useCallback(
    (blockId: string, text: string, keepOpen?: boolean) => {
      const saved = flushTextIfDirty(blockId, text, true, keepOpen).then(() => undefined);
      // `BlockItem` does not wait on it (a blur): a text that could not be saved is said here.
      runSafely(saved);
      return saved;
    },
    [flushTextIfDirty, runSafely],
  );

  /** The textarea of this outliner that has the keyboard now, or null. */
  const focusedBlockField = useCallback(() => {
    const el = document.activeElement;
    return el instanceof HTMLTextAreaElement &&
      el.hasAttribute('data-block-input') &&
      outlinerRootRef.current?.contains(el)
      ? el
      : null;
  }, []);

  /** Carries out one step (`outlineSteps.ts`): the block's text is saved first, then its command. */
  const performStep = async (kind: StepKind, step: StepContext): Promise<boolean> => {
    const begun = step.now();
    const { blockId, text } = begun;
    if (kind === 'wait') {
      while (answeredRef.current.has(pageId)) await answeredRef.current.get(pageId);
      step.land(step.isAway() ? 'row' : 'stays');
      return true;
    }
    // (The last answer to this run comes before the window shows it.)
    const blocksNow = () => step.answered ?? shownRef.current.blocks;
    const blocksBefore = blocksNow();
    const row = blocksBefore.findIndex((b) => b.id === blockId);
    const block = blocksBefore[row];
    if (!block) return false;
    const page = shownRef.current.pageId;
    const onPage = wasRenamed(pageId, page) ? page : pageId;

    /**
     * Where the caret is when the block stays: it read `reads` once its text was saved, and `after`
     * once the step was taken (a task that is done gets its date).
     */
    const inBlock = (reads: string, after = reads): AfterStep => {
      if (reads === text && after === reads) return 'stays';
      const saved = asNoteReads(text, step.now(), reads);
      return { blockId, ...asNoteReads(reads, saved, after), base: after };
    };
    /** Saves the text the step began with: what the block reads, `null` when the step ends here. */
    const save = async (): Promise<string | null> => {
      const saving = saveText(blockId, block.text, text, 'step', false, begun.base);
      if (!saving) return text;
      const saved = await saving;
      if (saved.kind === 'locked') {
        step.land('gone');
        return null;
      }
      step.answered = saved.blocks ?? step.answered;
      if (saved.kind === 'saved') return saved.reads;
      step.land({ ...step.now(), blockId: saved.blockId, base: text });
      return null;
    };
    const send = (command: EditorCommand, after: (blocks: EditorBlock[]) => AfterStep) => {
      let isAnswered = false;
      const land = (res: EditorStateResult | null) => {
        // (As the answer comes in, and again when the command is done.)
        if (isAnswered) return undefined;
        isAnswered = true;
        if (res?.locked) return step.land('gone');
        step.answered = res?.blocks ?? step.answered;
        return step.land(res ? after(res.blocks) : 'stays');
      };
      return runEditorCommand(onPage, command, land).then(land);
    };
    /** Saves the text and sends a command that leaves the caret in the block. */
    const inPlace = async (command: EditorCommand) => {
      const reads = await save();
      if (reads === null) return true;
      await send(command, (after) => inBlock(reads, after.find((b) => b.id === blockId)?.text));
      return true;
    };
    const spotIn = ({ id }: EditorBlock, at?: number): NextSpot => {
      const base = blocksNow().find((b) => b.id === id)?.text ?? '';
      const start = at ?? base.length;
      return { blockId: id, text: base, start, end: start, base };
    };
    /** The block seen above or below this one. */
    const seenBeside = (blocks: EditorBlock[], by: -1 | 1) => {
      const visible = getVisibleBlocks(blocks, zoomBlockId).filter((e) => e.block.id !== rowBlockId);
      const at = visible.findIndex((e) => e.block.id === blockId);
      return at < 0 ? undefined : visible[at + by]?.block;
    };

    switch (kind) {
      case 'indent':
        return inPlace({ type: 'indentBlock', blockId });
      case 'outdent':
        return inPlace({ type: 'outdentBlock', blockId });
      case 'moveUp':
        return inPlace({ type: 'moveBlock', blockId, direction: 'up' });
      case 'moveDown':
        return inPlace({ type: 'moveBlock', blockId, direction: 'down' });
      case 'toggleTask':
        return inPlace({ type: 'toggleBlockTask', blockId });
      case 'toggleFold':
        return inPlace({ type: 'toggleBlockFold', blockId });

      case 'split': {
        if (text.trim() === '' && block.isTask) return inPlace({ type: 'toggleBlockTask', blockId });
        if (text.trim() === '' && block.indent > minAppendIndent) {
          return inPlace({ type: 'outdentBlock', blockId });
        }
        const reads = await save();
        if (reads === null) return true;
        // (Counted as the shell counts it: in the text the block reads, not in the one typed.)
        const offset = placeInReading(text, begun.start, reads);
        const known = new Set([...blocksBefore, ...blocksNow()].map((b) => b.id));
        await send({ type: 'splitBlock', blockId, offset }, (after) => {
          const created = after.find((b) => !known.has(b.id));
          if (!created) return inBlock(reads);
          if (!step.isAway()) {
            ephemeralEmptyBlockIdRef.current = created.text.trim() === '' ? created.id : null;
          }
          return { blockId: created.id, text: created.text, start: 0, end: 0, base: created.text };
        });
        return true;
      }

      case 'join': {
        if (block.isTask && text === '') return inPlace({ type: 'toggleBlockTask', blockId });
        if (row === 0) {
          if (block.indent === 0 || text !== '') return false;
          return inPlace({ type: 'outdentBlock', blockId });
        }
        if (zoomBlockId === blockId) return false;
        if (ephemeralEmptyBlockIdRef.current === blockId) ephemeralEmptyBlockIdRef.current = null;
        const above = blocksBefore[row - 1]!;
        // The block right above in the file may be hidden under a collapsed sibling: text is never
        // merged into a block nobody sees. An empty block then just goes away; a block with text
        // stays as it is, and the caret moves to the end of the block seen above it.
        const seenAbove = seenBeside(blocksBefore, -1);
        if (seenAbove?.id !== above.id) {
          if (!seenAbove) return false;
          step.holdTyping();
          if (text === '' && !block.hasChildren) {
            await send({ type: 'deleteBlock', blockId }, () => ({ ...spotIn(seenAbove), fieldGoes: true }));
          } else if ((await save()) !== null) {
            step.land(spotIn(seenAbove));
          }
          return true;
        }
        const reads = await save();
        if (reads === null) return true;
        await send({ type: 'mergeWithPrevious', blockId }, (after) => {
          const joined = after.find((b) => b.id === above.id);
          if (!joined || after.some((b) => b.id === blockId)) {
            // Nothing is joined to a table or a block of code: the caret goes to its end, unless
            // more is typed where it is.
            return !joined || step.now().text !== text ? inBlock(reads) : spotIn(joined);
          }
          const { text: base } = joined;
          const at = base.endsWith(reads)
            ? base.length - reads.length
            : Math.min(above.text.length, base.length);
          const tail = asNoteReads(text, step.now(), base.slice(at));
          return {
            blockId: joined.id,
            text: `${base.slice(0, at)}${tail.text}`,
            start: at + tail.start,
            end: at + tail.end,
            base,
            fieldGoes: true,
          };
        });
        return true;
      }

      case 'undo':
      case 'redo': {
        if ((await save()) === null) return true;
        const above = blocksNow().slice(0, row).reverse();
        await send({ type: kind }, (after) => {
          const here = after.find((b) => b.id === blockId);
          if (here?.text === text) return { ...step.now(), base: text };
          if (here) return spotIn(here);
          // The block is gone with what is undone (an Enter): the caret goes to the nearest one above
          // it, to the end of what that one had before.
          const left = new Map(after.map((b) => [b.id, b]));
          const was = above.find((b) => left.has(b.id));
          const near = left.get(was?.id ?? '') ?? after[0];
          if (!near) return 'row';
          const at = was && near.text.startsWith(was.text) ? was.text.length : undefined;
          return { ...spotIn(near, at), fieldGoes: true };
        });
        return true;
      }

      case 'up':
      case 'down': {
        const by = kind === 'up' ? -1 : 1;
        let target = seenBeside(blocksBefore, by);
        if ((await save()) === null) return true;
        if (!target && kind === 'down') {
          // (A block added below may be on its way to the note.)
          await answeredRef.current.get(onPage);
          target = seenBeside(shownRef.current.blocks, by);
        }
        if (target) step.land(spotIn(target));
        else if (kind === 'down') step.land('row');
        return true;
      }
    }
  };

  /** Gives the caret to `after`, with the text it has there. */
  const showSpot = (after: Spot | 'row', from: string) => {
    if (after === 'row') {
      activateAppendRow(minAppendIndent);
      return;
    }
    const isDraft = after.text !== after.base;
    setPendingDraft(isDraft ? after : null);
    setPendingCaret(isDraft ? null : { blockId: after.blockId, offset: after.start });
    // The block the caret comes from shows what the note reads: its text was saved.
    if (!isDraft || after.blockId !== from) {
      setBlockSyncVersions((prev) => ({ ...prev, [from]: (prev[from] ?? 0) + 1 }));
    }
    setFocusedBlockId(after.blockId);
  };

  stepHostRef.current = {
    perform: performStep,
    show: showSpot,
    focusedField: focusedBlockField,
    save: async (step, { blockId, text, base }) => {
      const before = (step.answered ?? shownRef.current.blocks).find((b) => b.id === blockId)?.text;
      await saveText(blockId, before, text, 'leaving', false, base);
    },
    addRow: (text) => addRowText(commitAppendDraft(text, minAppendIndent, false), text),
    report: reportCommandError,
    sayNotSaved: sayTextNotSaved,
  };

  /**
   * Takes a step from a block whose editor holds `text`, the caret at `at`. `null`: it waits for the
   * one on its way. Otherwise whether the text is in the note then; a failure is told.
   */
  const takeStep = useCallback(
    (kind: StepKind, blockId: string, text: string, at = 0): Promise<boolean> | null => {
      const focused = focusedBlockField();
      const field = focused?.getAttribute('data-block-input') === blockId ? focused : null;
      const shown = shownRef.current.blocks.find((b) => b.id === blockId)?.text;
      const spot = {
        blockId,
        text,
        start: field?.selectionStart ?? at,
        end: field?.selectionEnd ?? at,
        base: draftBasesRef.current.get(blockId) ?? shown ?? text,
      };
      return steps.begin(kind, spot, field);
    },
    [focusedBlockField, steps],
  );
  const handleSplitBlock = useCallback(
    (blockId: string, offset: number, text: string) => takeStep('split', blockId, text, offset),
    [takeStep],
  );
  const handleMergePrevious = useCallback(
    (blockId: string, text: string) => takeStep('join', blockId, text),
    [takeStep],
  );
  const handleIndentBlock = useCallback(
    (blockId: string, text: string) => takeStep('indent', blockId, text),
    [takeStep],
  );
  const handleOutdentBlock = useCallback(
    (blockId: string, text: string) => takeStep('outdent', blockId, text),
    [takeStep],
  );
  const handleMoveBlock = useCallback(
    (blockId: string, direction: 'up' | 'down', text: string) =>
      takeStep(direction === 'up' ? 'moveUp' : 'moveDown', blockId, text),
    [takeStep],
  );
  const handleNavigateVertical = useCallback(
    (blockId: string, direction: 'up' | 'down', text: string) => takeStep(direction, blockId, text),
    [takeStep],
  );
  const handleUndo = useCallback(
    (blockId: string, text: string) => takeStep('undo', blockId, text),
    [takeStep],
  );
  const handleRedoBlock = useCallback(
    (blockId: string, text: string) => takeStep('redo', blockId, text),
    [takeStep],
  );
  // (`currentText`: of the block that is edited; without it the box of another one was clicked.)
  const handleToggleTask = useCallback(
    (blockId: string, currentText?: string) => {
      if (currentText !== undefined) return takeStep('toggleTask', blockId, currentText);
      runSafely(runEditorCommand(pageId, { type: 'toggleBlockTask', blockId }));
      return null;
    },
    [pageId, runEditorCommand, runSafely, takeStep],
  );
  const handleToggleFold = useCallback(
    (blockId: string, currentText?: string) => {
      if (currentText !== undefined) return takeStep('toggleFold', blockId, currentText);
      runSafely(runEditorCommand(pageId, { type: 'toggleBlockFold', blockId }));
      return null;
    },
    [pageId, runEditorCommand, runSafely, takeStep],
  );

  // Who needs what is typed in the note now (`draftFlush.ts`) waits for the steps on their way, and
  // asks the editor the last one leaves open again.
  useEffect(() => {
    const onFlush = (event: Event) => {
      const { detail } = event as CustomEvent<FlushActiveEditDetail | null>;
      const askAgain = () =>
        Promise.allSettled(detail?.keepOpen ? saveOpenFields() : flushActiveEdits());
      detail?.promises.push(...steps.settled(askAgain));
    };
    const nameUnsavedText = (event: Event) => {
      (event as CustomEvent<UnsavedTextDetail>).detail.texts.push(...steps.heldTexts());
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    window.addEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
      window.removeEventListener(UNSAVED_TEXT_EVENT, nameUnsavedText);
    };
  }, [steps]);

  const handleRedo = useCallback(async () => {
    await runEditorCommand(pageId, { type: 'redo' });
    setDraftSyncVersion((v) => v + 1);
  }, [pageId, runEditorCommand]);

  const handleOutlinerUndo = useCallback(async () => {
    await runEditorCommand(pageId, { type: 'undo' });
    setDraftSyncVersion((v) => v + 1);
  }, [pageId, runEditorCommand]);

  const handleEscapeBlock = useCallback(
    (blockId: string) => {
      const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
      if (visIdx >= 0) {
        setSelectionRange({ anchor: visIdx, focus: visIdx });
        requestAnimationFrame(() => blockListRef.current?.focus());
      }
    },
    [visibleEntries],
  );

  const handleBlurBlock = useCallback(
    (blockId: string) => {
      if (heldBlockRef.current === blockId) return;
      setPendingDraft((prev) => (prev && prev.blockId === blockId ? null : prev));
      setFocusedBlockId((current) => (current === blockId ? null : current));
      if (ephemeralEmptyBlockIdRef.current === blockId) {
        ephemeralEmptyBlockIdRef.current = null;
        const block = blocks.find((b) => b.id === blockId);
        if (block && block.text.trim() === '' && !block.hasChildren && blocks.length > 1) {
          runSafely(runEditorCommand(pageId, { type: 'deleteBlock', blockId }));
        }
      }
    },
    [blocks, pageId, runEditorCommand, runSafely],
  );

  const handleConsumePendingCaret = useCallback(() => {
    setPendingCaret(null);
  }, []);

  const handleConsumePendingDraft = useCallback(() => {
    setPendingDraft(null);
  }, []);

  // ── Bulk actions for selected range ────────────────────────────────────────
  const getSelectedRangeBlockIds = useCallback((): {
    firstId: string;
    lastId: string;
    slice: EditorBlock[];
  } | null => {
    if (!selectedBounds) return null;
    const slice = visibleEntries.slice(selectedBounds.lo, selectedBounds.hi + 1).map((e) => e.block);
    if (slice.length === 0) return null;
    return {
      firstId: slice[0]!.id,
      lastId: slice[slice.length - 1]!.id,
      slice,
    };
  }, [selectedBounds, visibleEntries]);

  const copySelectedMarkdown = useCallback(async () => {
    const range = getSelectedRangeBlockIds();
    if (!range) return;
    const md = range.slice
      .map((b) => `${'  '.repeat(b.indent)}- ${b.isTask ? (b.done ? '[x] ' : '[ ] ') : ''}${b.text}`)
      .join('\n');
    try {
      await navigator.clipboard?.writeText(md);
    } catch {
      // Clipboard may be unavailable in jsdom
    }
    pushToast({
      id: `bulk-copy-${Date.now()}`,
      message: t('blockMenuCopiedToast'),
      tone: 'neutral',
    });
  }, [getSelectedRangeBlockIds, pushToast, t]);

  const deleteSelectedBlocks = useCallback(
    async (copyFirst = false) => {
      const range = getSelectedRangeBlockIds();
      if (!range) return;
      if (copyFirst) {
        await copySelectedMarkdown();
      }
      const count = range.slice.length;
      await runEditorCommand(pageId, {
        type: 'removeRange',
        firstBlockId: range.firstId,
        lastBlockId: range.lastId,
      });
      clearSelection();
      if (count > 5) {
        pushToast({
          id: `bulk-del-${Date.now()}`,
          message: t('bulkDeletedToast', { count }),
          tone: 'neutral',
          actionLabel: t('bulkUndo'),
          onAction: () => {
            runSafely(handleOutlinerUndo());
          },
        });
      }
    },
    [
      getSelectedRangeBlockIds,
      copySelectedMarkdown,
      runEditorCommand,
      pageId,
      clearSelection,
      pushToast,
      t,
      handleOutlinerUndo,
      runSafely,
    ],
  );

  const indentSelectedBlocks = useCallback(async () => {
    const range = getSelectedRangeBlockIds();
    if (!range) return;
    await runEditorCommand(pageId, {
      type: 'indentRange',
      firstBlockId: range.firstId,
      lastBlockId: range.lastId,
    });
  }, [getSelectedRangeBlockIds, runEditorCommand, pageId]);

  const outdentSelectedBlocks = useCallback(async () => {
    const range = getSelectedRangeBlockIds();
    if (!range) return;
    await runEditorCommand(pageId, {
      type: 'outdentRange',
      firstBlockId: range.firstId,
      lastBlockId: range.lastId,
    });
  }, [getSelectedRangeBlockIds, runEditorCommand, pageId]);

  const handleToggleSelectBlock = useCallback(
    (blockId: string, shiftKey: boolean) => {
      if (suppressNextBulletClickRef.current === blockId) {
        suppressNextBulletClickRef.current = null;
        return;
      }
      const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
      if (visIdx < 0) return;
      setFocusedBlockId(null);
      setSelectionRange((prev) => {
        if (shiftKey && prev) {
          return { anchor: prev.anchor, focus: visIdx };
        }
        if (mobileSelectionMode && prev) {
          const lo = Math.min(prev.anchor, prev.focus);
          const hi = Math.max(prev.anchor, prev.focus);
          if (lo === visIdx && hi === visIdx) {
            return null;
          }
          return { anchor: prev.anchor, focus: visIdx };
        }
        return { anchor: visIdx, focus: visIdx };
      });
      requestAnimationFrame(() => blockListRef.current?.focus());
    },
    [visibleEntries, mobileSelectionMode],
  );

  const handleStartBlockBandSelection = useCallback(
    (blockId: string, direction: 'up' | 'down') => {
      const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
      if (visIdx < 0) return;
      const next =
        direction === 'up'
          ? Math.max(0, visIdx - 1)
          : Math.min(visibleEntries.length - 1, visIdx + 1);
      setFocusedBlockId(null);
      setSelectionRange({ anchor: visIdx, focus: next });
      requestAnimationFrame(() => blockListRef.current?.focus());
    },
    [visibleEntries],
  );

  const handleSelectAllBlocks = useCallback(() => {
    if (visibleEntries.length === 0) return;
    setFocusedBlockId(null);
    setSelectionRange({ anchor: 0, focus: visibleEntries.length - 1 });
    requestAnimationFrame(() => blockListRef.current?.focus());
  }, [visibleEntries.length]);

  // Handle Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y when a block is selected or no input is focused on the page
  useEffect(() => {
    if (typeof window === 'undefined') return;
    const onWindowKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const mod = event.ctrlKey || event.metaKey;
      if (!mod || event.altKey) return;
      const key = event.key.toLowerCase();
      const isUndo = key === 'z' && !event.shiftKey;
      const isRedo = (key === 'z' && event.shiftKey) || (key === 'y' && !event.shiftKey);
      if (!isUndo && !isRedo) return;

      const active = document.activeElement as HTMLElement | null;
      if (
        active &&
        (active.tagName === 'INPUT' ||
          active.tagName === 'TEXTAREA' ||
          active.tagName === 'SELECT' ||
          active.isContentEditable)
      ) {
        return;
      }
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) {
        return;
      }
      event.preventDefault();
      if (isUndo) {
        runSafely(handleOutlinerUndo());
      } else {
        runSafely(handleRedo());
      }
    };
    window.addEventListener('keydown', onWindowKeyDown);
    return () => {
      window.removeEventListener('keydown', onWindowKeyDown);
    };
  }, [handleOutlinerUndo, handleRedo, runSafely]);

  const handleListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!selectionRange || visibleEntries.length === 0) return;
    const mod = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();

    if (mod && !event.altKey && key === 'z' && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      runSafely(handleOutlinerUndo());
      return;
    }

    if (mod && !event.altKey && ((key === 'z' && event.shiftKey) || key === 'y')) {
      event.preventDefault();
      event.stopPropagation();
      runSafely(handleRedo());
      return;
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      const anchorBlock = visibleEntries[selectionRange.anchor]?.block;
      clearSelection();
      if (anchorBlock) {
        setFocusedBlockId(anchorBlock.id);
        setPendingCaret({ blockId: anchorBlock.id, offset: anchorBlock.text.length });
      }
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      const target = visibleEntries[selectionRange.focus]?.block;
      clearSelection();
      if (target) {
        setFocusedBlockId(target.id);
        setPendingCaret({ blockId: target.id, offset: target.text.length });
      }
      return;
    }

    if (event.shiftKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      const delta = event.key === 'ArrowUp' ? -1 : 1;
      setSelectionRange((prev) =>
        prev
          ? {
              anchor: prev.anchor,
              focus: Math.max(0, Math.min(visibleEntries.length - 1, prev.focus + delta)),
            }
          : null,
      );
      return;
    }

    if (!event.shiftKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      const delta = event.key === 'ArrowUp' ? -1 : 1;
      const targetIdx = Math.max(
        0,
        Math.min(visibleEntries.length - 1, selectionRange.focus + delta),
      );
      const target = visibleEntries[targetIdx]?.block;
      clearSelection();
      if (target) {
        setFocusedBlockId(target.id);
        setPendingCaret({ blockId: target.id, offset: target.text.length });
      }
      return;
    }

    if (mod && key === 'a') {
      event.preventDefault();
      setSelectionRange({ anchor: 0, focus: visibleEntries.length - 1 });
      return;
    }

    if (mod && key === 'c') {
      event.preventDefault();
      runSafely(copySelectedMarkdown());
      return;
    }

    if (mod && key === 'x') {
      event.preventDefault();
      runSafely(deleteSelectedBlocks(true));
      return;
    }

    if (event.key === 'Tab') {
      event.preventDefault();
      if (event.shiftKey) {
        runSafely(outdentSelectedBlocks());
      } else {
        runSafely(indentSelectedBlocks());
      }
      return;
    }

    if (event.key === 'Delete' || event.key === 'Backspace') {
      event.preventDefault();
      runSafely(deleteSelectedBlocks(false));
    }
  };

  // Mouse drag across row boundaries converts to block range selection.
  // Touch and pen drags belong to native scrolling; mobile block selection uses
  // explicit selection mode or a deliberate long-press on a block bullet.
  const handleRowPointerDown = useCallback(
    (blockId: string, event: ReactPointerEvent<HTMLDivElement>) => {
      if (isTouchLikePointer(event.pointerType)) {
        clearPointerBand();
        return;
      }
      if (event.button !== 0) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('button, input, textarea, a')) return;
      const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
      if (visIdx >= 0) {
        pointerBandAnchorRef.current = visIdx;
        pointerBandPointerIdRef.current = event.pointerId ?? null;
      }
    },
    [visibleEntries, clearPointerBand],
  );

  const handleRowPointerEnter = useCallback(
    (blockId: string, event: ReactPointerEvent<HTMLDivElement>) => {
      if (pointerBandAnchorRef.current === null || dragState) return;
      if (isTouchLikePointer(event.pointerType)) {
        clearPointerBand();
        return;
      }
      if (
        pointerBandPointerIdRef.current !== null &&
        event.pointerId !== undefined &&
        event.pointerId !== pointerBandPointerIdRef.current
      ) {
        return;
      }
      if (event.pointerType === 'mouse' && (event.buttons & 1) === 0) {
        clearPointerBand();
        return;
      }
      const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
      if (visIdx >= 0 && visIdx !== pointerBandAnchorRef.current) {
        window.getSelection?.()?.removeAllRanges?.();
        setFocusedBlockId(null);
        setSelectionRange({ anchor: pointerBandAnchorRef.current, focus: visIdx });
      }
    },
    [visibleEntries, dragState, clearPointerBand],
  );

  useEffect(() => {
    window.addEventListener('pointerup', clearPointerBand);
    window.addEventListener('pointercancel', clearPointerBand);
    window.addEventListener('blur', clearPointerBand);
    return () => {
      window.removeEventListener('pointerup', clearPointerBand);
      window.removeEventListener('pointercancel', clearPointerBand);
      window.removeEventListener('blur', clearPointerBand);
    };
  }, [clearPointerBand]);

  // ── Drag & Drop with depth-clamped drop line ───────────────────────────────
  const computeDropTarget = useCallback(
    (
      clientX: number,
      clientY: number,
      dragIds: Set<string>,
    ): {
      targetGap: number;
      targetDepth: number;
      lineTop: number;
      dropParentId: string | null;
      invalid: boolean;
    } => {
      const listEl = blockListRef.current;
      if (!listEl || visibleEntries.length === 0) {
        return { targetGap: 0, targetDepth: 0, lineTop: 0, dropParentId: null, invalid: false };
      }
      const listRect = listEl.getBoundingClientRect();
      const rowEls = Array.from(listEl.querySelectorAll<HTMLElement>('.block-row'));

      let visGap = visibleEntries.length;
      let lineTop = listRect.height;

      for (let i = 0; i < rowEls.length; i += 1) {
        const rect = rowEls[i]!.getBoundingClientRect();
        const midY = rect.top + rect.height / 2;
        if (clientY < midY) {
          visGap = i;
          lineTop = rect.top - listRect.top;
          break;
        }
        lineTop = rect.bottom - listRect.top;
      }

      // Map visible gap back to full blocks gap
      const prevVis = visGap > 0 ? visibleEntries[visGap - 1] : null;
      const nextVis = visGap < visibleEntries.length ? visibleEntries[visGap] : null;

      const prevFullIdx = prevVis ? blocks.findIndex((b) => b.id === prevVis.block.id) : -1;
      const nextFullIdx = nextVis ? blocks.findIndex((b) => b.id === nextVis.block.id) : blocks.length;

      // Disallow dropping inside the dragged subtree itself
      const prevInDrag = prevVis ? dragIds.has(prevVis.block.id) : false;
      const nextInDrag = nextVis ? dragIds.has(nextVis.block.id) : false;
      const invalid = prevInDrag && nextInDrag;

      const minDepth = nextVis ? nextVis.block.indent : baseIndent;
      const maxDepth = prevVis ? Math.min(6, prevVis.block.indent + 1) : baseIndent;
      const gutterPx = viewport.mode === 'phone' ? 12 : 72;
      const rawSteps = Math.round((clientX - (listRect.left + gutterPx + 22)) / 24);
      const targetDepth = Math.max(minDepth, Math.min(maxDepth, baseIndent + rawSteps));

      let dropParentId: string | null = null;
      if (targetDepth > baseIndent && prevFullIdx >= 0) {
        for (let i = prevFullIdx; i >= 0; i -= 1) {
          if (blocks[i]!.indent === targetDepth - 1) {
            dropParentId = blocks[i]!.id;
            break;
          }
        }
      }

      return {
        targetGap: nextFullIdx,
        targetDepth,
        lineTop: Math.max(0, lineTop),
        dropParentId,
        invalid,
      };
    },
    [blocks, visibleEntries, baseIndent, viewport.mode],
  );

  const handleBulletPointerDown = useCallback(
    (blockId: string, event: ReactPointerEvent<HTMLButtonElement>) => {
      if (event.button !== 0) return;
      bulletGestureCleanupRef.current?.();
      suppressNextBulletClickRef.current = null;
      const startX = event.clientX;
      const startY = event.clientY;
      const pointerId = event.pointerId;
      const isTouch = isTouchLikePointer(event.pointerType);

      // Build dragged block set (either multi-selection if block is in it, or block + subtree)
      const inSelection = selectedBlockIds.has(blockId) && selectedBounds !== null;
      const dragIds = new Set<string>();
      let firstBlockId = blockId;
      let lastBlockId = blockId;
      let previewText = '';
      let extraCount = 0;

      if (inSelection && selectedBounds) {
        const firstVis = visibleEntries[selectedBounds.lo]!;
        const lastVis = visibleEntries[selectedBounds.hi]!;
        firstBlockId = firstVis.block.id;
        lastBlockId = lastVis.block.id;
        previewText = firstVis.block.text || t('emptyBlockPlaceholder');
        for (let i = selectedBounds.lo; i <= selectedBounds.hi; i += 1) {
          const b = visibleEntries[i]!.block;
          const idx = blocks.findIndex((blk) => blk.id === b.id);
          if (idx >= 0) {
            const subEnd = subtreeEndIndex(blocks, idx);
            for (let j = idx; j <= subEnd; j += 1) {
              dragIds.add(blocks[j]!.id);
            }
          }
        }
        extraCount = Math.max(0, dragIds.size - 1);
      } else {
        const idx = blocks.findIndex((b) => b.id === blockId);
        if (idx < 0) return;
        previewText = blocks[idx]!.text || t('emptyBlockPlaceholder');
        const subEnd = subtreeEndIndex(blocks, idx);
        for (let j = idx; j <= subEnd; j += 1) {
          dragIds.add(blocks[j]!.id);
        }
        extraCount = Math.max(0, subEnd - idx);
      }

      let active = false;
      let lifted = false;

      if (isTouch) {
        longPressTimerRef.current = window.setTimeout(() => {
          longPressTimerRef.current = null;
          lifted = true;
          setLiftedBlockId(blockId);
          if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
            navigator.vibrate(12);
          }
        }, TOUCH_LONG_PRESS_MS);
      }

      const startDrag = (x: number, y: number) => {
        active = true;
        setFocusedBlockId(null);
        const drop = computeDropTarget(x, y, dragIds);
        setDragState({
          sourceBlockId: blockId,
          dragIds,
          firstBlockId,
          lastBlockId,
          previewText,
          extraCount,
          pointerX: x,
          pointerY: y,
          ...drop,
        });
        setLiveMessage(t('blockDragStarted'));
      };

      let latestDrag: DragState | null = null;

      const matchesPointer = (ev: PointerEvent) =>
        pointerId === undefined || ev.pointerId === undefined || ev.pointerId === pointerId;

      const cleanup = () => {
        if (longPressTimerRef.current !== null) {
          window.clearTimeout(longPressTimerRef.current);
          longPressTimerRef.current = null;
        }
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', onUp);
        window.removeEventListener('pointercancel', onCancel);
        window.removeEventListener('blur', onBlur);
        window.removeEventListener('scroll', onScroll, true);
        window.removeEventListener('keydown', onEscape, true);
        if (bulletGestureCleanupRef.current === cleanup) {
          bulletGestureCleanupRef.current = null;
        }
        setLiftedBlockId(null);
      };

      const onScroll = () => {
        if (isTouch && !lifted && !active) {
          cleanup();
        }
      };

      const onMove = (moveEvent: PointerEvent) => {
        if (!matchesPointer(moveEvent)) return;
        const dx = moveEvent.clientX - startX;
        const dy = moveEvent.clientY - startY;
        const dist = Math.hypot(dx, dy);

        if (isTouch && !lifted) {
          if (dist > 8) {
            cleanup();
          }
          return;
        }

        if (!active && dist >= 4) {
          startDrag(moveEvent.clientX, moveEvent.clientY);
        }

        if (active) {
          const drop = computeDropTarget(moveEvent.clientX, moveEvent.clientY, dragIds);
          latestDrag = {
            sourceBlockId: blockId,
            dragIds,
            firstBlockId,
            lastBlockId,
            previewText,
            extraCount,
            pointerX: moveEvent.clientX,
            pointerY: moveEvent.clientY,
            ...drop,
          };
          setDragState(latestDrag);

          // Auto-scroll nearest scroll container within 48 px of top/bottom edge
          const scrollParent = blockListRef.current?.closest<HTMLElement>(
            '.page-view, .note-canvas, main',
          );
          if (scrollParent) {
            const sr = scrollParent.getBoundingClientRect();
            if (moveEvent.clientY - sr.top < 48) {
              scrollParent.scrollTop -= 12;
            } else if (sr.bottom - moveEvent.clientY < 48) {
              scrollParent.scrollTop += 12;
            }
          }
        }
      };

      const onCancel = (cancelEvent: PointerEvent) => {
        if (!matchesPointer(cancelEvent)) return;
        cleanup();
        setDragState(null);
      };

      const onBlur = () => {
        cleanup();
        setDragState(null);
      };

      const onEscape = (keyEvent: globalThis.KeyboardEvent) => {
        if (keyEvent.key === 'Escape') {
          keyEvent.preventDefault();
          cleanup();
          setDragState(null);
          setLiveMessage(t('blockDragCancelled'));
        }
      };

      const onUp = (upEvent: PointerEvent) => {
        if (!matchesPointer(upEvent)) return;
        cleanup();
        if (isTouch && lifted && !active) {
          // Released after long-press without travel -> enter mobile selection mode
          suppressNextBulletClickRef.current = blockId;
          window.setTimeout(() => {
            if (suppressNextBulletClickRef.current === blockId) {
              suppressNextBulletClickRef.current = null;
            }
          }, 0);
          const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
          setMobileSelectionMode(true);
          if (visIdx >= 0) {
            setSelectionRange({ anchor: visIdx, focus: visIdx });
          }
          return;
        }
        if (active && latestDrag) {
          suppressNextBulletClickRef.current = blockId;
          window.setTimeout(() => {
            if (suppressNextBulletClickRef.current === blockId) {
              suppressNextBulletClickRef.current = null;
            }
          }, 0);
          const finalDrag = latestDrag;
          setDragState(null);
          if (!finalDrag.invalid) {
            const cmd =
              finalDrag.firstBlockId !== finalDrag.lastBlockId
                ? ({
                    type: 'moveRange',
                    firstBlockId: finalDrag.firstBlockId,
                    lastBlockId: finalDrag.lastBlockId,
                    targetGap: finalDrag.targetGap,
                    targetDepth: finalDrag.targetDepth,
                  } as const)
                : ({
                    type: 'moveBlockTo',
                    blockId: finalDrag.sourceBlockId,
                    targetGap: finalDrag.targetGap,
                    targetDepth: finalDrag.targetDepth,
                  } as const);
            runSafely(
              runEditorCommand(pageId, cmd).then(() => {
                setJustMovedIds(new Set(finalDrag.dragIds));
                setLiveMessage(t('blockDropAnnounce', { depth: finalDrag.targetDepth }));
                window.setTimeout(() => setJustMovedIds(new Set()), 400);
              }),
            );
          }
        } else {
          setDragState(null);
        }
      };

      bulletGestureCleanupRef.current = cleanup;
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', onUp);
      window.addEventListener('pointercancel', onCancel);
      window.addEventListener('blur', onBlur);
      window.addEventListener('scroll', onScroll, { capture: true, passive: true });
      window.addEventListener('keydown', onEscape, true);
    },
    [
      blocks,
      visibleEntries,
      selectedBlockIds,
      selectedBounds,
      computeDropTarget,
      runEditorCommand,
      runSafely,
      pageId,
      t,
    ],
  );

  // The Comments panel: the side panel on a wide window, the sheet under the pill on a phone.
  const showCommentsPanel = useCallback(() => {
    setInspectorTab('comments');
    if (viewport.usesPill) {
      setMobileInspectorOpen(true);
    } else if (!inspectorOpen) {
      toggleInspector();
    }
  }, [setInspectorTab, viewport.usesPill, setMobileInspectorOpen, inspectorOpen, toggleInspector]);

  const handleCommentSelection = useCallback(
    (selectedText: string, editorBlockId: string) => {
      // The comment is about the block the text was selected in. Its `^id` is written into the
      // note only when the comment is sent (`CommentsPanel`).
      const block = blocks.find((b) => b.id === editorBlockId);
      setPendingCommentBlock(
        block ? { pageId, editorBlockId, blockId: block.blockId ?? null } : null,
      );
      if (onCommentSelection) {
        onCommentSelection(selectedText);
        return;
      }
      setPendingCommentQuote(selectedText);
      showCommentsPanel();
    },
    [
      blocks,
      pageId,
      onCommentSelection,
      setPendingCommentBlock,
      setPendingCommentQuote,
      showCommentsPanel,
    ],
  );

  // ── BlockMenu action execution ─────────────────────────────────────────────
  const ensureExplicitBlockId = useCallback(
    async (targetPageId: string, targetBlockId: string): Promise<string | null> => {
      const existing =
        targetPageId === pageId
          ? blocks.find((b) => b.id === targetBlockId)?.blockId
          : undefined;
      if (existing) return existing;
      const res = await runEditorCommand(targetPageId, {
        type: 'ensureBlockId',
        blockId: targetBlockId,
      });
      return res?.blocks.find((b) => b.id === targetBlockId)?.blockId ?? null;
    },
    [blocks, pageId, runEditorCommand],
  );

  const handleBlockMenuAction = useCallback(
    async (action: BlockMenuAction) => {
      if (!blockMenuState) return;
      const block = blocks.find((b) => b.id === blockMenuState.blockId);
      if (!block) return;

      const copyAndToast = async (text: string) => {
        try {
          await navigator.clipboard?.writeText(text);
        } catch {
          // clipboard unavailable in tests
        }
        pushToast({
          id: `block-copy-${Date.now()}`,
          message: t('blockMenuCopiedToast'),
          tone: 'neutral',
        });
      };

      const isMulti = selectedCount > 1 && selectedBlockIds.has(block.id);

      switch (action) {
        case 'copy-ref': {
          const explicit = (await ensureExplicitBlockId(pageId, block.id)) ?? block.id;
          await copyAndToast(`((${explicit}))`);
          break;
        }
        case 'copy-link': {
          const explicit = (await ensureExplicitBlockId(pageId, block.id)) ?? block.id;
          await copyAndToast(`[[${pageTitle}#^${explicit}]]`);
          break;
        }
        case 'copy-heading-link': {
          const heading = block.text.replace(/^#{1,6}\s+/, '').trim();
          await copyAndToast(`[[${pageTitle}#${heading}]]`);
          break;
        }
        case 'copy-embed': {
          const explicit = (await ensureExplicitBlockId(pageId, block.id)) ?? block.id;
          await copyAndToast(`{{embed ((${explicit}))}}`);
          break;
        }
        case 'copy-text': {
          await copyAndToast(block.text);
          break;
        }
        case 'comment': {
          // A comment about the whole block: no quote. Its `^id` is written when it is sent.
          handleCommentSelection('', block.id);
          break;
        }
        case 'qr': {
          onOpenQrForText?.(block.text);
          break;
        }
        case 'ai-writing': {
          openWritingDialog({
            pageId,
            blockId: block.id,
            sourceText: block.text,
            scope: 'block',
            pageContext: pageTitle,
            onApplyReplace: (next) => {
              applyWritingResult(
                runEditorCommand(pageId, { type: 'updateBlock', blockId: block.id, text: next }),
                next,
              );
            },
            onApplyInsertBelow: (next) => {
              applyWritingResult(
                runEditorCommand(pageId, {
                  type: 'insertBlockAfter',
                  afterBlockId: block.id,
                  text: next,
                  indent: block.indent,
                  isTask: false,
                }),
                next,
              );
            },
          });
          break;
        }
        case 'insert-image': {
          const currentText = liveDraftsRef.current.get(block.id) ?? block.text;
          const wasFocused = focusedBlockId === block.id;
          const activeEl =
            wasFocused &&
            document.activeElement instanceof HTMLTextAreaElement &&
            document.activeElement.getAttribute('data-block-input') === block.id
              ? document.activeElement
              : null;
          const start = activeEl?.selectionStart ?? currentText.length;
          const end = activeEl?.selectionEnd ?? start;
          openImagePickerForTargetRef.current({
            kind: 'block',
            blockId: block.id,
            start,
            end,
            draft: currentText,
            wasFocused,
            vaultPath: useAppStore.getState().vaultPath,
          });
          break;
        }
        case 'insert-drawing': {
          openDrawingBoard({ insertIntoPageId: pageId });
          break;
        }
        case 'move-up': {
          await runEditorCommand(pageId, {
            type: 'moveBlock',
            blockId: block.id,
            direction: 'up',
          });
          break;
        }
        case 'move-down': {
          await runEditorCommand(pageId, {
            type: 'moveBlock',
            blockId: block.id,
            direction: 'down',
          });
          break;
        }
        case 'indent': {
          if (isMulti) {
            await indentSelectedBlocks();
          } else {
            await runEditorCommand(pageId, { type: 'indentBlock', blockId: block.id });
          }
          break;
        }
        case 'outdent': {
          if (isMulti) {
            await outdentSelectedBlocks();
          } else {
            await runEditorCommand(pageId, { type: 'outdentBlock', blockId: block.id });
          }
          break;
        }
        case 'delete': {
          if (isMulti) {
            await deleteSelectedBlocks(false);
          } else {
            await runEditorCommand(pageId, { type: 'deleteBlock', blockId: block.id });
          }
          break;
        }
      }
    },
    [
      blockMenuState,
      blocks,
      focusedBlockId,
      selectedCount,
      selectedBlockIds,
      ensureExplicitBlockId,
      pageId,
      pageTitle,
      pushToast,
      t,
      onOpenQrForText,
      openWritingDialog,
      runEditorCommand,
      openDrawingBoard,
      indentSelectedBlocks,
      outdentSelectedBlocks,
      deleteSelectedBlocks,
      handleCommentSelection,
      applyWritingResult,
    ],
  );

  // ── SpellPopover replacement ───────────────────────────────────────────────
  const handleApplySpellSuggestion = useCallback(
    async (replacement: string) => {
      if (!spellPopoverState) return;
      const block = blocks.find((b) => b.id === spellPopoverState.blockId);
      if (!block) return;
      const liveText = liveDraftsRef.current.get(block.id) ?? block.text;
      const { from, to, word } = spellPopoverState.mark;
      // The text may have changed since the mark was made (a sync, another window): the
      // correction must not be written over other words.
      if (liveText.slice(from, to) !== word) {
        pushToast({
          id: `spell-changed-${Date.now()}`,
          message: t('spellNotReplacedChanged'),
          tone: 'warning',
        });
        return;
      }
      const nextText = `${liveText.slice(0, from)}${replacement}${liveText.slice(to)}`;
      await runEditorCommand(pageId, { type: 'updateBlock', blockId: block.id, text: nextText });
      setDraftSyncVersion((v) => v + 1);
      setLiveMessage(t('spellReplacedAnnounce', { word: replacement }));
      setFocusedBlockId(block.id);
      setPendingCaret({ blockId: block.id, offset: from + replacement.length });
    },
    [spellPopoverState, blocks, runEditorCommand, pageId, pushToast, t],
  );

  // ── Cross-block Vim handler ────────────────────────────────────────────────
  //
  // The engine answers a key after a few frames, and what the answer does to the blocks (a block
  // opened by `o`, one taken out by `dd`) lands a few frames after that. A key pressed meanwhile
  // waits (`queue`, nothing is typed into the old block) and is read when the keys before it are
  // done and the keyboard is where they left it, in the mode the engine answered: in Insert mode
  // a character is typed into the field that has the keyboard then, everything else is the
  // engine's. A key is never read in a mode the engine did not confirm.
  //
  // Anything unusual drops the keys that wait, for good. When the person chose another place — a
  // click, a composition, another field, another page, the lock — the run just ends, and half a
  // command (`d`, `2`) does not wait for its rest there (`leaveVimRun`). When a key was not
  // carried out as pressed — no answer in `VIM_KEY_TIME_LIMIT_MS`, an error, a block with no
  // field — the keys pressed next would be half a command, so the block also gives the keyboard
  // up (`giveUpVimRun`).
  const vimRunRef = useRef({
    /** The run that goes on: one that was ended changes nothing more. */
    id: 0,
    busy: false,
    queue: [] as PressedVimKey[],
    /** The block the last key chose: the next one waits for its field to have the keyboard. */
    dest: null as string | null,
  });
  const pendingCaretRef = useRef(pendingCaret);
  pendingCaretRef.current = pendingCaret;

  /** Gives the keyboard to `blockId`; `waitForVimFocus` tells when it is there. */
  const chooseVimBlock = useCallback((blockId: string, offset: number) => {
    vimRunRef.current.dest = blockId;
    setFocusedBlockId(blockId);
    // (At once, not with the next render: the block may be the one that has the keyboard.)
    pendingCaretRef.current = { blockId, offset };
    setPendingCaret(pendingCaretRef.current);
  }, []);

  /** Ends the run: the keys that wait are dropped, what is still on its way moves nothing more. */
  const endVimRun = useCallback(() => {
    const run = vimRunRef.current;
    run.id += 1;
    run.busy = false;
    run.queue = [];
    run.dest = null;
  }, []);

  /** The engine forgets half a command. */
  const forgetVimCommand = useCallback(() => {
    if (!vimEngine.half) return;
    vimEngine.half = false;
    const insert = useAppStore.getState().vimMode.toLowerCase() === 'insert';
    const answer = resetVimMode(insert ? 'insert' : 'normal').then(() => {
      if (vimEngine.answer === answer) vimEngine.answer = null;
    });
    vimEngine.answer = answer;
  }, [resetVimMode]);

  /** Ends the run because the person went elsewhere. */
  const leaveVimRun = useCallback(() => {
    endVimRun();
    // (With an answer still awaited, when it is there: `runVimKey`.)
    if (!vimEngine.answer) forgetVimCommand();
  }, [endVimRun, forgetVimCommand]);

  /**
   * Ends the run and takes the keyboard from the block: what is typed next goes nowhere, neither
   * into a text nor to a command, until the person clicks a block.
   */
  const giveUpVimRun = useCallback(() => {
    endVimRun();
    const field = document.activeElement;
    if (field instanceof HTMLElement && outlinerRootRef.current?.contains(field)) field.blur();
  }, [endVimRun]);

  /** Puts a key behind the ones that are on their way, if any; false when it is not Vim's. */
  const pressVimKey = useCallback((event: globalThis.KeyboardEvent): boolean => {
    const run = vimRunRef.current;
    // With a key on its way it is not known whether this one is typing or a command.
    const waits = run.busy || vimEngine.answer !== null;
    const key = readVimKey(event, waits ? 'normal' : useAppStore.getState().vimMode.toLowerCase());
    if (!key) return false;
    event.preventDefault();
    event.stopPropagation();
    run.queue.push(key);
    if (!run.busy) {
      run.busy = true;
      void readVimKeysRef.current();
    }
    return true;
  }, []);

  useEffect(() => {
    const onFocusIn = (event: globalThis.FocusEvent) => {
      const el = event.target instanceof Element ? event.target : null;
      const { dest } = vimRunRef.current;
      const chosen =
        dest !== null &&
        el?.getAttribute('data-block-input') === dest &&
        outlinerRootRef.current?.contains(el);
      if (!chosen) leaveVimRun();
    };
    // Between a block taken out and the next one no field has the keyboard for a moment: of
    // `dddd` the third `d` would be lost there, and the fourth would wait for a motion.
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (vimRunRef.current.busy && event.target === document.body) pressVimKey(event);
    };
    const watch = new AbortController();
    const options = { capture: true, signal: watch.signal };
    document.addEventListener('pointerdown', leaveVimRun, options);
    document.addEventListener('compositionstart', leaveVimRun, options);
    document.addEventListener('focusin', onFocusIn, options);
    document.addEventListener('keydown', onKeyDown, options);
    const unsubscribe = useAppStore.subscribe((state) => {
      if (state.lockStatus.locked) leaveVimRun();
    });
    return () => {
      watch.abort();
      unsubscribe();
      // Another page or notebook, or none: what was asked for this one is over, its answer too,
      // which may have begun a command.
      endVimRun();
      if (vimEngine.askedBy !== vimRunRef.current) return;
      if (vimEngine.answer) vimEngine.half = true;
      forgetVimCommand();
    };
  }, [pageId, vaultPath, endVimRun, forgetVimCommand, leaveVimRun, pressVimKey]);

  const runVimKey = useCallback(
    /**
     * Feeds one key to the engine, pressed in `field`, and does what it answers. Resolves to
     * whether the keys that wait may follow; throws when there is no answer or a command fails.
     */
    async (pressed: PressedVimKey, field: HTMLTextAreaElement, runId: number): Promise<boolean> => {
      const { key, ctrl, alt, shift } = pressed;
      const blockId = field.getAttribute('data-block-input');
      const draft = field.value;
      const isCurrent = () => vimRunRef.current.id === runId;
      const visIdx = visibleEntries.findIndex((e) => e.block.id === blockId);
      if (visIdx < 0) return false;

      // `u` and Ctrl+R in Normal mode undo and redo the editor's last command, not the engine's
      // text history: after `dd` the engine would bring the line back as text, and the outliner
      // would make a new block of it (a new id, no task state, no children) instead of undoing.
      const { vimMode: mode, vimCommandBuffer } = useAppStore.getState();
      if (
        mode.toLowerCase() === 'normal' &&
        !vimCommandBuffer &&
        !alt &&
        !shift &&
        ((key === 'u' && !ctrl) || (key === 'r' && ctrl))
      ) {
        const answer = await runEditorCommand(pageId, { type: key === 'u' ? 'undo' : 'redo' });
        if (!answer) throw new Error(t('vimKeyFailed'));
        if (!isCurrent()) return false;
        setDraftSyncVersion((v) => v + 1);
        const left = new Set(answer.blocks.map((b) => b.id));
        const keep = [visibleEntries[visIdx]!, ...visibleEntries].find((e) => left.has(e.block.id));
        if (keep) chooseVimBlock(keep.block.id, Math.min(field.selectionStart, draft.length));
        return true;
      }

      const VIM_NL_SENTINEL = '\uE000';
      const encodeBlockLine = (text: string) => text.replace(/\n/g, VIM_NL_SENTINEL);
      const decodeBlockLine = (line: string) => line.replace(/\uE000/g, '\n');

      const joinedLines = visibleEntries.map((e, i) =>
        i === visIdx ? encodeBlockLine(draft) : encodeBlockLine(e.block.text),
      );

      const apply = async (res: VimFeedResult): Promise<boolean> => {
        const nextLines = res.text.split('\n');
        const { start, inserted, deleted, ...change } = diffVimLines(
          joinedLines,
          nextLines,
          nextLines.length > joinedLines.length ? res.line : visIdx,
        );
        const rewrites = [...change.rewrites];
        // Insert mode edits the textarea natively, so the engine sees what was typed as an
        // unchanged line: it has to reach the store before the drafts are re-synced from there.
        // (A line the key rewrote or took out holds it already.)
        if (
          draft !== visibleEntries[visIdx]!.block.text &&
          deleted === 0 &&
          !rewrites.some(({ row }) => row === visIdx)
        ) {
          rewrites.unshift({ row: visIdx, text: joinedLines[visIdx]! });
        }
        // A block the note reads in another form than it was typed ("TODO …" makes a task, which
        // reads without the marker).
        let reread: { id: string; typed: string; reads: string } | null = null;
        for (const { row, text } of rewrites) {
          const target = visibleEntries[row]!.block;
          // With the text it was made from: a block that reads otherwise by now (a sync brought
          // another text) is not written over, the text goes beside it (`draftKeptAs`). The block
          // shows the synced text then, the caret goes to what was kept, and the key ends there.
          const typed = row === visIdx && draft !== target.text;
          const kept = decodeBlockLine(text);
          const saved = await runEditorCommand(pageId, {
            type: 'updateBlock',
            blockId: target.id,
            text: kept,
            baseText: (typed ? draftBasesRef.current.get(target.id) : undefined) ?? target.text,
          });
          if (!isCurrent()) return false;
          if (!saved?.draftKeptAs) {
            const reads = saved?.blocks.find((b) => b.id === target.id)?.text ?? kept;
            if (reads !== kept) reread = { id: target.id, typed: kept, reads };
            continue;
          }
          sayDraftKeptBeside();
          setBlockSyncVersions((prev) => ({ ...prev, [target.id]: (prev[target.id] ?? 0) + 1 }));
          chooseVimBlock(saved.draftKeptAs, kept.length);
          return false;
        }

        let destId = visibleEntries[Math.min(visibleEntries.length - 1, res.line)]?.block.id;
        if (inserted > 0) {
          // Zoomed into a block, the block is the first row shown, and a line opened on it or
          // above it is its first child: anything else would be added outside what is shown.
          const root = visibleEntries[0]?.block.id === zoomBlockId ? visibleEntries[0]?.block : undefined;
          const parent = start <= 1 ? root : undefined;
          if (parent?.collapsed) {
            await runEditorCommand(pageId, { type: 'toggleBlockFold', blockId: parent.id });
          }
          let afterId = parent?.id ?? visibleEntries[start - 1]?.block.id;
          const row = { indent: parent ? parent.indent + 1 : visibleEntries[visIdx]!.block.indent, isTask: false };
          for (let k = start; k < start + inserted; k += 1) {
            if (!isCurrent()) return false;
            const text = decodeBlockLine(nextLines[k]!);
            // Above the first row (`O` there) in one command, so in one undo step.
            const answer = await runEditorCommand(
              pageId,
              afterId
                ? { type: 'insertBlockAfter', afterBlockId: afterId, text, ...row }
                : { type: 'insertBlockBefore', beforeBlockId: visibleEntries[0]!.block.id, text, ...row },
            );
            afterId = answer?.focus?.blockId;
            if (!afterId) throw new Error(t('vimKeyFailed'));
            if (k === res.line) destId = afterId;
          }
        } else if (deleted > 0) {
          // A block that goes is deleted, never emptied: the empty one would stay. One block goes
          // alone and its children move up a level (as `dd` takes one line; a folded block takes
          // the children it hides); a range goes with the subtrees of its blocks, as everywhere.
          const range = change.rewrites.length === 0 ? vimVisualRange : null;
          const first = visibleEntries[range?.start ?? start]?.block.id;
          const last = visibleEntries[Math.min(visibleEntries.length - 1, range?.end ?? start + deleted - 1)]?.block.id;
          if (!first || !last) return false;
          const answer = await runEditorCommand(
            pageId,
            deleted === 1 && !range
              ? { type: 'deleteBlock', blockId: first }
              : { type: 'removeRange', firstBlockId: first, lastBlockId: last },
          );
          // `res.line` counts the rows that are left.
          const left = new Set(answer?.blocks.map((b) => b.id));
          const rows = visibleEntries.filter((e) => left.has(e.block.id));
          destId = rows[Math.min(rows.length - 1, res.line)]?.block.id;
        }
        // A key that left every line as it was (a motion, `i`, `a`, `Esc`) has nothing to
        // re-sync, and a forced re-sync would overwrite what is typed right after it. A block the
        // note reads otherwise has: its field would go on from a text the note does not hold.
        if (reread !== null || change.rewrites.length + inserted + deleted > 0) {
          setDraftSyncVersion((v) => v + 1);
        }

        const line = Math.max(0, Math.min(nextLines.length - 1, res.line));
        onVimCursorChange?.({ line, column: res.column });

        if (
          res.mode.toLowerCase().includes('visual') &&
          typeof res.selectionStart === 'number' &&
          typeof res.selectionEnd === 'number'
        ) {
          const lineOfOffset = (offset: number) =>
            res.text.slice(0, Math.max(0, offset)).split('\n').length - 1;
          const startLine = lineOfOffset(res.selectionStart);
          const endLine = lineOfOffset(Math.max(res.selectionStart, res.selectionEnd - 1));
          setVimVisualRange({
            start: Math.min(startLine, endLine),
            end: Math.max(startLine, endLine),
          });
        } else {
          setVimVisualRange(null);
        }

        if (!isCurrent()) return false;
        if (destId) {
          const { typed, reads } = reread?.id === destId ? reread : { typed: '', reads: '' };
          chooseVimBlock(destId, typed ? placeInReading(typed, res.column, reads) : res.column);
        }
        return true;
      };

      // The mode the last key left: the engine answered it before this one is read. An answer
      // nobody waits for any more (too late, another page) does not set the mode either.
      const isAwaited = () => vimEngine.answer === answer;
      const answer: Promise<VimFeedResult | null> = feedVimKey(
        {
          text: joinedLines.join('\n'),
          line: visIdx,
          column: field.selectionStart,
          mode,
          key,
          ctrl,
          alt,
          shift,
          pageId,
        },
        () => isAwaited(),
      );
      vimEngine.answer = answer;
      vimEngine.askedBy = vimRunRef.current;
      const res = await answer;
      if (!isAwaited()) return false;
      if (!res) throw new Error(t('vimKeyFailed'));
      vimEngine.answer = null;
      vimEngine.half = res.commandBuffer !== '';
      if (isCurrent()) return apply(res);
      forgetVimCommand();
      return false;
    },
    [
      vimVisualRange,
      visibleEntries,
      feedVimKey,
      runEditorCommand,
      t,
      pageId,
      onVimCursorChange,
      sayDraftKeptBeside,
      chooseVimBlock,
      forgetVimCommand,
      zoomBlockId,
    ],
  );
  const runVimKeyRef = useRef(runVimKey);
  runVimKeyRef.current = runVimKey;

  /**
   * Waits until the keyboard is in the block the last key chose, its caret placed. Some blocks
   * have no text field (a table): the keys that wait are dropped then.
   */
  const waitForVimFocus = async (runId: number): Promise<boolean> => {
    const until = Date.now() + VIM_CARET_TIME_LIMIT_MS;
    while (vimRunRef.current.id === runId && Date.now() < until) {
      const dest = vimRunRef.current.dest;
      const field = focusedBlockField();
      if (!dest) return field !== null;
      if (field?.getAttribute('data-block-input') === dest && pendingCaretRef.current === null) return true;
      await new Promise((resolve) => window.setTimeout(resolve, 16));
    }
    return false;
  };

  /** One key, read in the field that has the keyboard now and in the engine's mode. */
  const readPressedVimKey = async (pressed: PressedVimKey, runId: number): Promise<boolean> => {
    while (vimEngine.answer) {
      // (Pressed after a click, say, with the answer to the key before it on its way.)
      const { answer } = vimEngine;
      await answer;
      if (vimEngine.answer === answer) throw new Error(t('vimKeyFailed'));
    }
    const field = focusedBlockField();
    if (!field) return false;
    const { key, typed } = pressed;
    if (!useAppStore.getState().vimMode.toLowerCase().includes('insert')) {
      // The Ex command line and the search of the status bar.
      if ((key === ':' || key === '/') && !pressed.ctrl && !pressed.alt) {
        onRequestVimPrompt?.(key === ':' ? 'ex' : 'search');
        return false;
      }
    } else if (key !== 'Escape') {
      const start = field.selectionStart;
      let text = '';
      let from = start;
      if (typed?.type === 'insert') text = typed.text;
      else if (typed?.type !== 'backspace' || typed.word) return false;
      else if (start === field.selectionEnd) from -= Array.from(field.value.slice(0, start)).at(-1)?.length ?? 0;
      // Past the setter React puts on the node, so that the field's own `input` handler sees it.
      const setValue = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
      setValue?.call(field, `${field.value.slice(0, from)}${text}${field.value.slice(field.selectionEnd)}`);
      field.setSelectionRange(from + text.length, from + text.length);
      field.dispatchEvent(new InputEvent('input', { bubbles: true }));
      return true;
    }
    return runVimKeyRef.current(pressed, field, runId);
  };

  /** Reads the keys pressed, one at a time, until none waits (see the section's comment). */
  const readVimKeys = async () => {
    const run = vimRunRef.current;
    const runId = run.id;
    for (let key = run.queue.shift(); key; key = run.queue.shift()) {
      run.dest = null;
      let done = false;
      try {
        const tooLate = new Promise<never>((_, reject) => {
          window.setTimeout(() => reject(new Error(t('vimKeyFailed'))), VIM_KEY_TIME_LIMIT_MS);
        });
        done = await Promise.race([readPressedVimKey(key, runId), tooLate]);
      } catch (err) {
        reportCommandError(err);
        // Nothing is known of the engine's mode: the next click starts in Normal mode.
        if (run.id === runId || vimEngine.answer) {
          giveUpVimRun();
          vimEngine.answer = null;
          vimEngine.half = false;
          void resetVimMode('normal');
        }
        return;
      }
      done = done && (await waitForVimFocus(runId));
      if (run.id !== runId) return;
      if (!done && run.queue.length > 0) {
        giveUpVimRun();
        return;
      }
    }
    endVimRun();
  };
  const readVimKeysRef = useRef(readVimKeys);
  readVimKeysRef.current = readVimKeys;

  const handleCrossBlockVimKey = useCallback(
    (blockId: string, event: KeyboardEvent<HTMLTextAreaElement>): boolean => {
      if (!vimModeEnabled || !visibleEntries.some((e) => e.block.id === blockId)) return false;
      return pressVimKey(event.nativeEvent);
    },
    [vimModeEnabled, visibleEntries, pressVimKey],
  );

  // ── Append ghost block autocomplete ────────────────────────────────────────
  const appendRawTrigger = useMemo(
    () => (appendActive ? detectAutocompleteTrigger(appendDraft, appendCaret) : null),
    [appendActive, appendDraft, appendCaret],
  );
  const appendTriggerKey = appendRawTrigger
    ? `${appendRawTrigger.kind}:${appendRawTrigger.start}:${appendRawTrigger.pageTitle ?? ''}:${appendRawTrigger.query}`
    : null;
  const appendActiveTrigger =
    appendRawTrigger && appendTriggerKey !== appendDismissedTriggerKey ? appendRawTrigger : null;

  // Fetch `((block))` and `[[Page#Heading]]` / heading-alias suggestions like BlockItem does.
  const appendTriggerKind = appendActiveTrigger?.kind ?? null;
  const appendTriggerQuery = appendActiveTrigger?.query ?? '';
  const appendTriggerPageTitle = appendActiveTrigger?.pageTitle ?? '';
  useEffect(() => {
    if (!appendTriggerKind) return;
    let cancelled = false;
    if (appendTriggerKind === 'blockref') {
      void listBlockRefs({ query: appendTriggerQuery, limit: 24 }).then((items) => {
        if (!cancelled) setAppendRemoteBlockRefs(items);
      });
    } else if (appendTriggerKind === 'heading') {
      void listPageHeadings({ pageTitle: appendTriggerPageTitle, query: appendTriggerQuery }).then(
        (items) => {
          if (!cancelled) setAppendRemoteHeadings(items);
        },
      );
    } else if (appendTriggerKind === 'wikilink' && appendTriggerQuery.trim().length > 0) {
      void listPageHeadings({ query: '' }).then((items) => {
        if (!cancelled) setAppendRemoteHeadings(items);
      });
    }
    return () => {
      cancelled = true;
    };
  }, [appendTriggerKind, appendTriggerQuery, appendTriggerPageTitle, listBlockRefs, listPageHeadings]);

  const appendAutocompleteOptions = useMemo(() => {
    if (!appendActiveTrigger) return [];
    return buildAutocompleteOptions({
      trigger: appendActiveTrigger,
      pages: allPages,
      tags,
      extensions,
      todayDate,
      t,
      activePageId: pageId,
      blockRefs: appendRemoteBlockRefs,
      headings: appendRemoteHeadings,
      userMacros,
    });
  }, [
    appendActiveTrigger,
    allPages,
    tags,
    extensions,
    todayDate,
    t,
    pageId,
    appendRemoteBlockRefs,
    appendRemoteHeadings,
    userMacros,
  ]);

  useEffect(() => {
    setAppendAcIndex(0);
  }, [appendTriggerKey]);

  appendDraftRef.current = appendDraft;

  /** Sets the append draft and the caret it must end with, synchronously (see the ref above). */
  const commitAppendProgrammaticDraft = (
    nextText: string,
    nextStart: number,
    nextEnd: number = nextStart,
    options?: { focus?: boolean },
  ) => {
    const clampedStart = Math.max(0, Math.min(nextText.length, nextStart));
    const clampedEnd = Math.max(clampedStart, Math.min(nextText.length, nextEnd));
    appendPendingSelectionRef.current = {
      expectedDraft: nextText,
      start: clampedStart,
      end: clampedEnd,
      focus: options?.focus,
    };
    setAppendDraft(nextText);
    setAppendCaret(clampedStart);
    setAppendSelectionSyncSeq((n) => n + 1);
  };

  const syncAppendCaret = (el: HTMLTextAreaElement) => {
    // A keyup/select fired before React commits a programmatic edit carries a stale caret.
    if (appendPendingSelectionRef.current !== null) return;
    setAppendCaret(el.selectionStart ?? el.value.length);
  };

  // Apply programmatic caret updates right after React writes the draft, before paint or keyup.
  useLayoutEffect(() => {
    if (!appendActive) {
      appendPendingSelectionRef.current = null;
      return;
    }
    const pending = appendPendingSelectionRef.current;
    if (!pending) return;
    const el = appendTextareaRef.current;
    if (!el || el.value !== pending.expectedDraft) return;
    appendPendingSelectionRef.current = null;
    if (pending.focus && document.activeElement !== el) {
      el.focus();
    }
    el.setSelectionRange(pending.start, pending.end);
    setAppendCaret(pending.start);
  }, [appendActive, appendDraft, appendSelectionSyncSeq]);

  const applyAppendAutocompleteOption = async (option: AutocompleteOption) => {
    if (!appendActiveTrigger) return;
    const initialDraft = appendDraft;
    const before = initialDraft.slice(0, appendActiveTrigger.start);
    let after = initialDraft.slice(appendActiveTrigger.end);

    // Drop the auto-paired closing delimiter the inserted text already carries.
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
      commitAppendProgrammaticDraft(cleaned, nextCaret, nextCaret, { focus: true });
      setAppendIsTask(true);
      setAppendDismissedTriggerKey(null);
      return;
    }

    if (option.action === 'ai-writing') {
      const cleaned = `${before}${after}`.trimEnd();
      const nextCaret = Math.min(before.length, cleaned.length);
      commitAppendProgrammaticDraft(cleaned, nextCaret);
      setAppendDismissedTriggerKey(null);
      openWritingDialog({
        pageId,
        sourceText: cleaned,
        scope: 'block',
        pageContext: pageTitle,
        onApplyReplace: (next) => setAppendDraft(next),
        onApplyInsertBelow: (next) => {
          applyWritingResult(commitAppendDraft(next, appendIndent, appendIsTask), next);
        },
      });
      return;
    }

    if (option.action === 'extension' && option.extensionId && option.commandId) {
      const cleaned = `${before}${after}`.trimEnd();
      commitAppendProgrammaticDraft(cleaned, Math.min(before.length, cleaned.length));
      setAppendDismissedTriggerKey(null);
      runSafely(runExtensionCommand(option.extensionId, option.commandId));
      return;
    }

    if (option.action === 'date-picker') {
      setAppendSlashSubPicker('date');
      return;
    }

    if (option.action === 'x-embed') {
      setAppendSlashSubPicker('x-embed');
      return;
    }

    if (option.action === 'youtube-embed') {
      setAppendSlashSubPicker('youtube-embed');
      return;
    }

    if (option.action === 'encrypt-inline') {
      const cleaned = `${before}${after}`.trimEnd();
      commitAppendProgrammaticDraft(cleaned, Math.min(before.length, cleaned.length));
      setAppendDismissedTriggerKey(null);
      setAppendSlashSubPicker(null);
      handleEncryptSelection(cleaned);
      return;
    }

    if (option.action === 'template') {
      const cleaned = `${before}${after}`.trimEnd();
      commitAppendProgrammaticDraft(cleaned, Math.min(before.length, cleaned.length));
      setAppendDismissedTriggerKey(null);
      setAppendSlashSubPicker(null);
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
      commitAppendProgrammaticDraft(cleaned, nextCaret, nextCaret);
      setAppendDismissedTriggerKey(null);
      setAppendSlashSubPicker(null);
      openImagePickerForTargetRef.current({
        kind: 'append',
        start: nextCaret,
        end: nextCaret,
        draft: cleaned,
        vaultPath: useAppStore.getState().vaultPath,
      });
      return;
    }

    if (option.action === 'drawing') {
      const cleaned = `${before}${after}`.trimEnd();
      commitAppendProgrammaticDraft(cleaned, Math.min(before.length, cleaned.length));
      setAppendDismissedTriggerKey(null);
      setAppendSlashSubPicker(null);
      openDrawingBoard({ insertIntoPageId: pageId });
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
      option.blockRefBlockId
    ) {
      const ensured = await ensureExplicitBlockId(option.blockRefPageId, option.blockRefBlockId);
      if (appendDraftRef.current !== initialDraft) return;
      if (ensured) {
        insert = `((${ensured}))`;
      }
    }

    const nextText = `${before}${insert}${after}`;
    const sel = customSelection ?? computeAutocompleteSelection(option, before.length, insert.length);

    commitAppendProgrammaticDraft(nextText, sel.start, sel.end, { focus: true });
    setAppendDismissedTriggerKey(null);
    setAppendSlashSubPicker(null);
  };

  const insertAppendDateToken = (token: string) => {
    if (!appendActiveTrigger) return;
    const before = appendDraft.slice(0, appendActiveTrigger.start);
    const after = appendDraft.slice(appendActiveTrigger.end);
    const spacer = after.startsWith(' ') || after.length === 0 ? '' : ' ';
    const nextText = `${before}${token}${spacer}${after}`;
    const nextCaret = before.length + token.length + spacer.length;
    commitAppendProgrammaticDraft(nextText, nextCaret, nextCaret, { focus: true });
    setAppendSlashSubPicker(null);
    setAppendDismissedTriggerKey(null);
  };

  const insertAppendEmbedMarkdown = (markdown: string) => {
    if (!appendActiveTrigger) return;
    const before = appendDraft.slice(0, appendActiveTrigger.start);
    const after = appendDraft.slice(appendActiveTrigger.end);
    const nextText = `${before}${markdown}${after}`;
    const nextCaret = before.length + markdown.length;
    commitAppendProgrammaticDraft(nextText, nextCaret, nextCaret, { focus: true });
    setAppendSlashSubPicker(null);
    setAppendDismissedTriggerKey(null);
  };

  const handleAppendKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    // The row's paste is on its way: no key acts on the text the answer takes away.
    if (appendPastingRef.current !== null) {
      event.preventDefault();
      return;
    }
    // Keys of an IME composition belong to it (Enter confirms the composed word).
    if (event.nativeEvent.isComposing) return;
    const mod = event.ctrlKey || event.metaKey;

    // The row's last block is on its way to the note, and these keys mean it: they wait for it, and
    // the keys after them do.
    const { value, selectionStart, selectionEnd } = event.currentTarget;
    const isAboutTheLast =
      event.key === 'Tab' ||
      event.key === 'ArrowUp' ||
      (event.key === 'Backspace' && value === '');
    const isHeld = steps.isHolding(APPEND_BLOCK_INPUT);
    if (isHeld || (isAboutTheLast && answeredRef.current.has(pageId))) {
      const key = splitKeyOf(event);
      if (!isHeld) {
        const spot = { text: value, start: selectionStart, end: selectionEnd, base: value };
        const row = { blockId: APPEND_BLOCK_INPUT, ...spot };
        void steps.begin('wait', row, event.currentTarget, key);
      }
      if (!isHeld || steps.holdKey(APPEND_BLOCK_INPUT, key)) {
        event.preventDefault();
        event.stopPropagation();
      }
      return;
    }

    // Ctrl/Cmd+Shift+V: plain text (`BlockItem` does the same).
    if (isPlainPasteKey(event)) {
      appendPlainPasteArm.arm();
      const el = event.currentTarget;
      const before = el.value;
      window.setTimeout(() => {
        if (
          !appendPlainPasteArm.consume() ||
          appendTextareaRef.current !== el ||
          el.value !== before
        ) {
          return;
        }
        const read = typeof navigator !== 'undefined' ? navigator.clipboard?.readText : undefined;
        const sayUnavailable = () =>
          pushToast({
            id: 'paste-plain-unavailable',
            message: t('pastePlainUnavailable'),
            tone: 'warning',
          });
        if (!read) {
          sayUnavailable();
          return;
        }
        void read
          .call(navigator.clipboard)
          .then((raw) => {
            if (appendTextareaRef.current !== el || !raw) return;
            const text = raw.replace(/\r\n?/g, '\n');
            // The same rules as a paste event's: a list is blocks, never "- - a" in one block.
            const blocks = plainBlockMarkdown(text);
            if (blocks !== null) {
              placePlainBlocksIntoAppendRow(el, blocks);
              return;
            }
            if (text.length > MAX_PASTE_HTML_BYTES && needsBlockPaste(text)) {
              pushToast({ id: 'paste-html-tooLarge', message: t('pasteHtmlTooLarge'), tone: 'warning' });
            }
            const current = el.value;
            const start = el.selectionStart ?? current.length;
            const end = Math.max(start, el.selectionEnd ?? start);
            const caret = start + text.length;
            const next = `${current.slice(0, start)}${text}${current.slice(end)}`;
            commitAppendProgrammaticDraft(next, caret, caret, { focus: true });
          })
          .catch(sayUnavailable);
      }, 0);
    }

    if (appendSlashSubPicker !== null && event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      setAppendSlashSubPicker(null);
      return;
    }

    if (appendActiveTrigger && appendSlashSubPicker === null) {
      if (event.key === 'ArrowDown' && appendAutocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        setAppendAcIndex((prev) => (prev + 1) % appendAutocompleteOptions.length);
        return;
      }
      if (event.key === 'ArrowUp' && appendAutocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        setAppendAcIndex(
          (prev) => (prev - 1 + appendAutocompleteOptions.length) % appendAutocompleteOptions.length,
        );
        return;
      }
      if (
        !event.altKey &&
        !mod &&
        (event.key === 'Enter' || event.key === 'Tab') &&
        appendAutocompleteOptions.length > 0
      ) {
        event.preventDefault();
        event.stopPropagation();
        const chosen = appendAutocompleteOptions[appendAcIndex] ?? appendAutocompleteOptions[0];
        if (chosen) {
          runSafely(applyAppendAutocompleteOption(chosen));
        }
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setAppendDismissedTriggerKey(appendTriggerKey);
        return;
      }
    }

    // Alt+Enter inside (or on the boundary of) a [[wiki-link]]: save the row, then follow the link.
    if (event.altKey && !mod && !event.shiftKey && event.key === 'Enter') {
      const pos = event.currentTarget.selectionStart ?? appendCaret;
      const wikiLink = findWikiLinkAtCaret(appendDraft, pos);
      if (wikiLink) {
        const openTarget = onOpenLink
          ? () => onOpenLink(wikiLink.target)
          : (() => {
              const resolved = resolvePageByWikilink(allPages, wikiLink.target);
              if (!resolved) return null;
              return onOpenPage
                ? () => onOpenPage(resolved.id)
                : () => runSafely(openPage(resolved.id));
            })();
        if (openTarget) {
          event.preventDefault();
          event.stopPropagation();
          const text = appendDraft;
          const indent = appendIndent;
          const isTask = appendIsTask;
          skipAppendBlurCommitRef.current = true;
          appendPendingSelectionRef.current = null;
          setAppendActive(false);
          setAppendDraft('');
          setAppendIsTask(false);
          setAppendCaret(0);
          setAppendDismissedTriggerKey(null);
          setAppendSlashSubPicker(null);
          const saving = leaveAppendRow(text, indent, isTask);
          void Promise.resolve(saving?.written).then(openTarget, (err: unknown) => {
            reportCommandError(err);
            // Keep the words when saving failed: give the row its draft back, stay on the page.
            if (saving) standForBlock(saving.block);
            skipAppendBlurCommitRef.current = false;
            setAppendDraft(text);
            setAppendIndent(indent);
            setAppendIsTask(isTask);
            setAppendActive(true);
          });
          return;
        }
      }
    }

    if (mod && event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      setAppendIsTask((prev) => !prev);
      return;
    }

    if (event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      if (event.shiftKey) {
        setAppendIndent((prev) => Math.max(minAppendIndent, prev - 1));
      } else {
        setAppendIndent((prev) => Math.min(maxAppendIndent, prev + 1));
      }
      return;
    }

    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      const text = appendDraft;
      const indent = appendIndent;
      const isTask = appendIsTask;

      if (text.trim().length > 0) {
        setAppendDraft('');
        setAppendCaret(0);
        setAppendDismissedTriggerKey(null);
        setAppendSlashSubPicker(null);
        addRowText(
          commitAppendDraft(text, indent, isTask).then(() => {
            // (The caret of the row, empty now, is where the next letters are typed meanwhile.)
            requestAnimationFrame(() => focusIfAllowed(appendTextareaRef.current));
          }),
          text,
        );
        return;
      }

      if (isTask) {
        setAppendIsTask(false);
        return;
      }
      if (indent > minAppendIndent) {
        setAppendIndent(indent - 1);
        return;
      }
      skipAppendBlurCommitRef.current = true;
      setAppendActive(false);
      runSafely(commitAppendDraft(text, indent, isTask));
      event.currentTarget.blur();
      return;
    }

    if (event.key === 'Backspace') {
      const start = event.currentTarget.selectionStart ?? 0;
      const end = event.currentTarget.selectionEnd ?? 0;
      if (start === 0 && end === 0 && appendDraft === '') {
        event.preventDefault();
        event.stopPropagation();
        if (appendIsTask) {
          setAppendIsTask(false);
          return;
        }
        if (appendIndent > minAppendIndent) {
          setAppendIndent((prev) => Math.max(minAppendIndent, prev - 1));
          return;
        }
        if (lastVisibleEntry) {
          skipAppendBlurCommitRef.current = true;
          setAppendActive(false);
          runSafely(commitAppendDraft(appendDraft, appendIndent, appendIsTask));
          setFocusedBlockId(lastVisibleEntry.block.id);
          setPendingCaret({
            blockId: lastVisibleEntry.block.id,
            offset: lastVisibleEntry.block.text.length,
          });
        }
        return;
      }
    }

    if (event.key === 'ArrowUp' && !event.altKey && !mod) {
      const pos = event.currentTarget.selectionStart ?? 0;
      if (!appendDraft.slice(0, pos).includes('\n') && lastVisibleEntry) {
        event.preventDefault();
        const text = appendDraft;
        const indent = appendIndent;
        const isTask = appendIsTask;
        skipAppendBlurCommitRef.current = true;
        setAppendActive(false);
        setAppendDraft('');
        setAppendIsTask(false);
        addRowText(commitAppendDraft(text, indent, isTask), text);
        setFocusedBlockId(lastVisibleEntry.block.id);
        setPendingCaret({
          blockId: lastVisibleEntry.block.id,
          offset: lastVisibleEntry.block.text.length,
        });
        return;
      }
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      event.currentTarget.blur();
    }
  };

  const handleAppendBlur = (event: FocusEvent<HTMLTextAreaElement>) => {
    const nextFocused = event.relatedTarget as Node | null;
    if (nextFocused && appendWrapRef.current?.contains(nextFocused)) {
      return;
    }
    if (heldBlockRef.current === APPEND_BLOCK_INPUT) return;
    // (The keys that waited there are a block of their own.)
    steps.leave(APPEND_BLOCK_INPUT);
    if (skipAppendBlurCommitRef.current) {
      skipAppendBlurCommitRef.current = false;
      return;
    }
    if (appendPastingRef.current?.row.text === appendDraft) {
      // Its text is being pasted into a block (`pasteMarkdownFromAppendRow`), which empties it.
      return;
    }
    const text = appendDraft;
    const indent = appendIndent;
    const isTask = appendIsTask;
    setAppendActive(false);
    setAppendDraft('');
    setAppendIsTask(false);
    setAppendCaret(0);
    addRowText(commitAppendDraft(text, indent, isTask), text);
  };

  const handleEncryptSelection = useCallback(
    (selectedText: string) => {
      if (onEncryptSelection) {
        onEncryptSelection(selectedText);
        return;
      }
      requestInlineEncrypt(pageId, selectedText);
      if (activeDestination !== 'page') {
        runSafely(openPage(pageId));
      }
    },
    [onEncryptSelection, requestInlineEncrypt, pageId, activeDestination, openPage, runSafely],
  );

  // A block's threads are those whose comment file names the block's `^id`.
  const commentCountsByBlockId = useMemo(() => {
    const counts = new Map<string, BlockCommentCount>();
    if (!pageComments || pageComments.pageId !== pageId) return counts;
    for (const thread of pageComments.threads) {
      const blockId = thread.root.blockId;
      if (!blockId) continue;
      const count = counts.get(blockId) ?? { open: 0, total: 0 };
      count.total += 1;
      if (!thread.resolved) count.open += 1;
      counts.set(blockId, count);
    }
    return counts;
  }, [pageComments, pageId]);

  const handleOpenBlockComments = useCallback(
    (editorBlockId: string) => {
      const blockId = blocks.find((b) => b.id === editorBlockId)?.blockId;
      if (!blockId) return;
      setCommentsBlockFilter({ pageId, blockId });
      showCommentsPanel();
    },
    [blocks, pageId, setCommentsBlockFilter, showCommentsPanel],
  );

  const handleAskAiSelection = useCallback(
    (selectedText: string) => {
      if (onAskAiSelection) {
        onAskAiSelection(selectedText);
        return;
      }
      setPendingAgentPrompt(selectedText);
      runSafely(navigate({ destination: 'agents' }));
    },
    [onAskAiSelection, setPendingAgentPrompt, navigate, runSafely],
  );

  // Build dependency candidate list from task blocks on the current page
  const dependencyCandidates = useMemo(
    () => buildDependencyCandidates(blocks, pageTitle, t('emptyBlockPlaceholder')),
    [blocks, pageTitle, t],
  );

  const activeBlockMenuBlock = blockMenuState
    ? blocks.find((b) => b.id === blockMenuState.blockId) ?? null
    : null;
  const activeBlockMenuIdx = activeBlockMenuBlock
    ? blocks.findIndex((b) => b.id === activeBlockMenuBlock.id)
    : -1;
  const activeTaskMenuBlock = taskMenuState
    ? blocks.find((b) => b.id === taskMenuState.blockId) ?? null
    : null;
  const activeTaskDepsBlock = taskDepsBlockId
    ? blocks.find((b) => b.id === taskDepsBlockId) ?? null
    : null;
  const activeDateChipBlock = dateChipMenuState
    ? blocks.find((b) => b.id === dateChipMenuState.blockId) ?? null
    : null;

  const appendDisplayIndent = Math.max(0, appendIndent - baseIndent);
  const appendIndentStyle = { '--indent': appendDisplayIndent } as CSSProperties;
  const appendLineCount = Math.max(1, appendDraft.split('\n').length);
  const lastIsEmptyRootBlock = Boolean(
    lastVisibleEntry &&
      lastVisibleEntry.block.text.trim() === '' &&
      !lastVisibleEntry.block.isTask &&
      lastVisibleEntry.block.indent <= minAppendIndent,
  );
  const showAppendRow = appendActive || !lastIsEmptyRootBlock;

  const handleBulkBarKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const count = 6;
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      const next = (bulkFocusIdx + 1) % count;
      setBulkFocusIdx(next);
      bulkBtnRefs.current[next]?.focus();
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      const prev = (bulkFocusIdx - 1 + count) % count;
      setBulkFocusIdx(prev);
      bulkBtnRefs.current[prev]?.focus();
    } else if (event.key === 'Home') {
      event.preventDefault();
      setBulkFocusIdx(0);
      bulkBtnRefs.current[0]?.focus();
    } else if (event.key === 'End') {
      event.preventDefault();
      setBulkFocusIdx(count - 1);
      bulkBtnRefs.current[count - 1]?.focus();
    }
  };

  const handleCaretPositionChange = useCallback(
    (id: string, col: number) => {
      if (!vimModeEnabled || !onVimCursorChange) return;
      const idx = visibleEntries.findIndex((e) => e.block.id === id);
      if (idx >= 0) onVimCursorChange({ line: idx, column: col });
    },
    [vimModeEnabled, onVimCursorChange, visibleEntries],
  );

  const richOccurrenceByBlockId = useMemo(() => {
    const map = new Map<string, number>();
    const counts: Record<string, number> = {};
    for (const blk of blocks) {
      const probe = detectInlineRichBlock(blk.text, null);
      if (!probe) continue;
      const idx = counts[probe.kind] ?? 0;
      map.set(blk.id, idx);
      counts[probe.kind] = idx + 1;
    }
    return map;
  }, [blocks]);

  // ── The mobile toolbar (`MobileKeyboardBar`) ───────────────────────────────
  const cycleBlockListStyle = async (blockId: string, draft: string): Promise<boolean> => {
    if (!(await flushTextIfDirty(blockId, draft))) return false;
    // Writes nothing (the text is saved): the note's source and lines as they are now.
    const state = await runEditorCommand(pageId, {
      type: 'updateBlock',
      blockId,
      text: draft,
      baseText: draft,
    });
    if (!state) return false;
    const index = state.blocks.findIndex((b) => b.id === blockId);
    const cycle = cycleBlockList(state.source, state.blocks, index, documentMode);
    if (!cycle) return false;
    const next = await runEditorCommand(pageId, { type: 'replaceSource', source: cycle.source });
    const block = next?.blocks.find((b) => b.line === cycle.line) ?? next?.blocks[index];
    if (block) {
      // Only when the editor has to show something else: what is being typed is left alone.
      if (block.text !== draft) setDraftSyncVersion((v) => v + 1);
      if (block.id !== blockId || block.text !== draft) {
        setFocusedBlockId(block.id);
        setPendingCaret({ blockId: block.id, offset: block.text.length });
      }
    }
    return cycle.listed;
  };

  const provideBlockTarget = (field: HTMLElement): MobileBlockTarget => {
    const blockId = field.getAttribute('data-block-input');
    const targetPageId = pageId;
    return {
      cycleList: async (draft) => {
        if (blockId === APPEND_BLOCK_INPUT) {
          // No block yet: it will be a bullet, so a typed marker would double it.
          setAppendDraft(stripLeadingListMarkers(draft).text);
          return false;
        }
        return blockId ? cycleBlockListStyle(blockId, draft) : false;
      },
      hold: (draft) => {
        heldBlockRef.current = blockId;
        // An empty new block is about to get something: leaving it does not delete it.
        if (ephemeralEmptyBlockIdRef.current === blockId) ephemeralEmptyBlockIdRef.current = null;
        // Saved now: the app may be left for the picker, and the editor may not come back.
        if (blockId && blockId !== APPEND_BLOCK_INPUT) {
          runSafely(flushTextIfDirty(blockId, draft));
        }
        return () => {
          if (heldBlockRef.current === blockId) heldBlockRef.current = null;
        };
      },
      insertDetached: async (snippet, offset, draft) => {
        const append = { type: 'appendBlock', text: snippet } as const;
        if (!blockId || blockId === APPEND_BLOCK_INPUT) {
          await runEditorCommand(targetPageId, append);
          return;
        }
        const shown = shownRef.current;
        const current =
          shown.pageId === targetPageId ? shown.blocks.find((b) => b.id === blockId) : undefined;
        const base = current?.text ?? draft;
        const at = Math.min(offset, base.length);
        const text = `${base.slice(0, at)}${insertionSnippet(base, at, snippet)}${base.slice(at)}`;
        try {
          await runEditorCommand(targetPageId, {
            type: 'updateBlock',
            blockId,
            text,
            baseText: base,
          });
        } catch {
          // The block is gone: the picture still goes into its page.
          await runEditorCommand(targetPageId, append);
        }
      },
    };
  };
  const provideBlockTargetRef = useRef(provideBlockTarget);
  provideBlockTargetRef.current = provideBlockTarget;

  useEffect(() => {
    const root = outlinerRootRef.current;
    const onRequest = (event: Event) => {
      const { detail } = event as CustomEvent<MobileBlockTargetRequest>;
      detail.provide(provideBlockTargetRef.current(event.target as HTMLElement));
    };
    root?.addEventListener(MOBILE_BLOCK_TARGET_EVENT, onRequest);
    return () => root?.removeEventListener(MOBILE_BLOCK_TARGET_EVENT, onRequest);
  }, []);

  // ── Desktop & Web image insertion (BlockMenu, SlashMenu, Paste, Drop, Toolbar) ──
  const releaseImageTargetHold = (target: PendingImageTarget | null) => {
    if (!target) return;
    if (target.kind === 'block' && heldBlockRef.current === target.blockId) {
      heldBlockRef.current = null;
    } else if (target.kind === 'append' && heldBlockRef.current === APPEND_BLOCK_INPUT) {
      heldBlockRef.current = null;
    }
  };

  const holdImageTarget = (target: PendingImageTarget) => {
    if (target.kind === 'block') {
      heldBlockRef.current = target.blockId;
      if (ephemeralEmptyBlockIdRef.current === target.blockId) {
        ephemeralEmptyBlockIdRef.current = null;
      }
    } else if (target.kind === 'append') {
      heldBlockRef.current = APPEND_BLOCK_INPUT;
    }
  };

  const snapshotCurrentImageTarget = (): PendingImageTarget => {
    const vaultPath = useAppStore.getState().vaultPath;
    if (focusedBlockId) {
      const currentBlock = shownRef.current.blocks.find((b) => b.id === focusedBlockId);
      if (currentBlock) {
        const draft = liveDraftsRef.current.get(focusedBlockId) ?? currentBlock.text;
        const activeEl =
          document.activeElement instanceof HTMLTextAreaElement &&
          document.activeElement.getAttribute('data-block-input') === focusedBlockId
            ? document.activeElement
            : null;
        const start = activeEl?.selectionStart ?? draft.length;
        const end = activeEl?.selectionEnd ?? start;
        return {
          kind: 'block',
          blockId: focusedBlockId,
          start,
          end,
          draft,
          wasFocused: true,
          vaultPath,
        };
      }
    }
    if (appendActiveRef.current) {
      const el = appendTextareaRef.current;
      const draft = appendDraftRef.current;
      const start = el?.selectionStart ?? draft.length;
      const end = el?.selectionEnd ?? start;
      return {
        kind: 'append',
        start,
        end,
        draft,
        vaultPath,
      };
    }
    return { kind: 'page-append', vaultPath };
  };

  const insertImagesIntoTarget = async (
    files: readonly File[],
    target: PendingImageTarget,
  ): Promise<void> => {
    if (files.length === 0) return;
    const { client, vaultPath } = useAppStore.getState();
    if (!client || vaultPath !== target.vaultPath) return;

    const { saved, errors } = await saveVaultImages({
      client,
      files,
      onSaved: async () => {
        const store = useAppStore.getState();
        if (store.activeDestination !== 'attachments') {
          await store.loadAttachments('all', '').catch(() => {});
        } else {
          await store.loadAttachments().catch(() => {});
        }
        await onRichBlocksReload?.();
      },
    });

    for (let i = 0; i < errors.length; i += 1) {
      const err = errors[i]!;
      pushToast({
        id: `outliner-img-err-${Date.now()}-${i}`,
        message: formatVaultImageErrorMessage(err, t),
        tone: 'danger',
      });
    }

    if (saved.length === 0 || !isMountedRef.current) return;
    const activePageId = shownRef.current.pageId;
    const renamed = useAppStore.getState().lastPageRename;
    const targetPageId =
      activePageId === pageId || (renamed?.from === pageId && renamed?.to === activePageId)
        ? activePageId
        : pageId;
    const embedGroup = saved.map((item) => item.embedMarkdown).join(' ');

    if (target.kind === 'block') {
      const existing = shownRef.current.blocks.find((b) => b.id === target.blockId);
      if (existing) {
        const { text: nextText, caret: nextCaret } = insertEmbedIntoText(
          target.draft,
          target.start,
          target.end,
          embedGroup,
        );
        await runEditorCommand(targetPageId, {
          type: 'updateBlock',
          blockId: target.blockId,
          text: nextText,
        });
        if (!isMountedRef.current) return;
        setBlockSyncVersions((prev) => ({
          ...prev,
          [target.blockId]: (prev[target.blockId] ?? 0) + 1,
        }));
        if (target.wasFocused) {
          setFocusedBlockId(target.blockId);
          setPendingCaret({ blockId: target.blockId, offset: nextCaret });
        }
        return;
      }
      await runEditorCommand(targetPageId, {
        type: 'appendBlock',
        text: embedGroup,
        indent: minAppendIndent,
        isTask: false,
      });
      return;
    }

    if (target.kind === 'append') {
      const { text: nextText, caret: nextCaret } = insertEmbedIntoText(
        target.draft,
        target.start,
        target.end,
        embedGroup,
      );
      if (appendActiveRef.current) {
        commitAppendProgrammaticDraft(nextText, nextCaret, nextCaret, { focus: true });
      } else {
        await runEditorCommand(targetPageId, {
          type: 'appendBlock',
          text: nextText,
          indent: appendIndent,
          isTask: appendIsTask,
        });
      }
      return;
    }

    const currentBlocks = shownRef.current.blocks;
    if (
      currentBlocks.length === 1 &&
      currentBlocks[0]!.text.trim() === '' &&
      !currentBlocks[0]!.isTask
    ) {
      await runEditorCommand(targetPageId, {
        type: 'updateBlock',
        blockId: currentBlocks[0]!.id,
        text: embedGroup,
      });
      return;
    }

    await runEditorCommand(targetPageId, {
      type: 'appendBlock',
      text: embedGroup,
      indent: minAppendIndent,
      isTask: false,
    });
  };

  const openImagePickerForTarget = (target: PendingImageTarget) => {
    const input = imageInputRef.current;
    if (!input) return;
    releaseImageTargetHold(pendingImageTargetRef.current);
    pendingImageTargetRef.current = target;
    holdImageTarget(target);
    input.value = '';
    input.click();
  };
  openImagePickerForTargetRef.current = openImagePickerForTarget;

  const cancelPendingImagePicker = () => {
    const prev = pendingImageTargetRef.current;
    pendingImageTargetRef.current = null;
    releaseImageTargetHold(prev);
  };
  const cancelPendingImagePickerRef = useRef(cancelPendingImagePicker);
  cancelPendingImagePickerRef.current = cancelPendingImagePicker;

  useEffect(() => {
    const input = imageInputRef.current;
    if (!input) return;
    const onCancel = () => cancelPendingImagePickerRef.current();
    input.addEventListener('cancel', onCancel);
    return () => input.removeEventListener('cancel', onCancel);
  }, []);

  const handleOutlinerImageInputChange = (event: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(event.target.files ?? []);
    event.target.value = '';
    const target = pendingImageTargetRef.current ?? snapshotCurrentImageTarget();
    pendingImageTargetRef.current = null;
    if (files.length === 0) {
      releaseImageTargetHold(target);
      return;
    }
    void insertImagesIntoTarget(files, target)
      .catch(reportCommandError)
      .finally(() => releaseImageTargetHold(target));
  };

  const handleRequestBlockInsertImage = (
    blockId: string,
    caretOffset: number,
    currentDraft: string,
  ) => {
    openImagePickerForTarget({
      kind: 'block',
      blockId,
      start: caretOffset,
      end: caretOffset,
      draft: currentDraft,
      wasFocused: true,
      vaultPath: useAppStore.getState().vaultPath,
    });
  };

  const handleBlockPasteImageFiles = (
    blockId: string,
    files: File[],
    caretStart: number,
    caretEnd: number,
    currentDraft: string,
  ) => {
    runSafely(
      insertImagesIntoTarget(files, {
        kind: 'block',
        blockId,
        start: caretStart,
        end: caretEnd,
        draft: currentDraft,
        wasFocused: true,
        vaultPath: useAppStore.getState().vaultPath,
      }),
    );
  };

  /**
   * Markdown with blocks pasted into the add-a-block row (a converted rich-text paste, or plain
   * text with block structure): the row's text becomes a block (`appendBlock`, or after the
   * zoomed block's last child) with the paste in it — one command, so one undo step, which also
   * says where the caret goes — and the row empties. Until then the row keeps its text: when no
   * block could be added (or the shell refuses) it stays there, and the failure is said. (Asked to
   * save meanwhile, `flushPendingAppend` waits for the answer.)
   */
  const pasteMarkdownFromAppendRow = async (
    rowText: string,
    rest: string,
    at: number,
    markdown: string,
    plain = false,
  ) => {
    const indent = Math.max(minAppendIndent, Math.min(maxAppendIndent, appendIndent));
    const paste = { markdown, at, ...(plain ? { plain: true } : {}) };
    const afterBlockId = zoomBlockId && lastVisibleEntry ? lastVisibleEntry.block.id : null;
    // A blur meanwhile must not save the row's plain text as a block of its own as well, and the
    // row is read-only until the answer: what it holds is what the answer takes away.
    let isPlaced = false;
    let answered = () => {};
    appendPastingRef.current = {
      pageId,
      row: { text: rowText, indent, isTask: appendIsTask, afterBlockId },
      placed: new Promise((resolve) => {
        answered = () => resolve(isPlaced);
      }),
      saving: null,
    };
    setAppendPasting(true);
    try {
      // The block the row was saved as while it stayed open gives way to the one with the paste.
      const { saved, saving } = appendRowBlockRef.current;
      const insteadOf = replacedBlock(saving ? await saving : saved);
      const created = await runEditorCommand(
        pageId,
        afterBlockId
          ? {
              type: 'insertBlockAfter',
              afterBlockId,
              text: rest,
              indent,
              isTask: appendIsTask,
              paste,
              insteadOf,
            }
          : { type: 'appendBlock', text: rest, indent, isTask: appendIsTask, paste, insteadOf },
      );
      // (Saved as the note locked: no block of it is there to put the caret into.)
      const isLocked = created?.locked === true;
      const focus = isLocked ? undefined : created?.focus;
      if (!focus && !isLocked) {
        // Nothing was added: the row keeps its text.
        return;
      }
      isPlaced = true;
      // (The row is another page's by now, with a text of its own.)
      const given = givenPageIdRef.current;
      if (given !== pageId && !wasRenamed(pageId, given)) return;
      // The row's text is in the block now (it was read-only meanwhile): the row empties, and
      // the caret goes to the block unless the person has gone to another field.
      const stillHere = document.activeElement === appendTextareaRef.current;
      if (stillHere) {
        skipAppendBlurCommitRef.current = true;
        appendTextareaRef.current?.blur();
      }
      // (At once in the refs too: a flush may come before the row is drawn.)
      appendPendingRef.current = null;
      appendDraftRef.current = '';
      setAppendDraft('');
      setAppendCaret(0);
      setAppendIsTask(false);
      setAppendActive(false);
      if (stillHere && focus) {
        setFocusedBlockId(focus.blockId);
        setPendingCaret(focus);
      }
    } catch (err) {
      reportCommandError(err);
    } finally {
      appendPastingRef.current = null;
      setAppendPasting(false);
      answered();
    }
  };

  /** A rich-text paste into the add-a-block row (`htmlPaste.ts`, as `BlockItem` does it). */
  const pasteRichTextIntoAppendRow = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const paste = readHtmlPaste(event.clipboardData);
    if (!paste) return;
    event.preventDefault();
    event.stopPropagation();
    const el = event.currentTarget;
    const current = el.value;
    const start = el.selectionStart ?? current.length;
    const end = Math.max(start, el.selectionEnd ?? start);
    const rowText = `${current.slice(0, start)}${paste.text}${current.slice(end)}`;
    const caretAfter = start + paste.text.length;
    commitAppendProgrammaticDraft(rowText, caretAfter, caretAfter, { focus: true });
    void requestHtmlPaste(pasteHtml, paste.html, paste.text).then((answer) => {
      if (answer.kind !== 'result') {
        pushToast({
          id: `paste-html-${answer.kind}`,
          message: t(answer.kind === 'tooLarge' ? 'pasteHtmlTooLarge' : 'pasteHtmlFailed'),
          tone: 'warning',
        });
        return;
      }
      const { result } = answer;
      if (result.droppedImages > 0) {
        pushToast({
          id: 'paste-html-images-dropped',
          message: t('pasteHtmlImagesDropped', { count: result.droppedImages }),
          tone: 'neutral',
        });
      }
      const markdown = result.markdown;
      // Only over the plain text as it went in: what was typed since stays as typed.
      if (
        result.outcome !== 'converted' ||
        markdown === undefined ||
        appendDraftRef.current !== rowText
      ) {
        return;
      }
      // The plain text's spaces at its edges stay around the Markdown (`plainEdges`).
      const edges = plainEdges(paste.text);
      const from = start + edges.lead;
      const to = caretAfter - edges.trail;
      const rest = `${rowText.slice(0, from)}${rowText.slice(to)}`;
      if (needsBlockPaste(markdown)) {
        runSafely(pasteMarkdownFromAppendRow(rowText, rest, from, markdown));
        return;
      }
      const caret = from + markdown.length + edges.trail;
      commitAppendProgrammaticDraft(
        `${rowText.slice(0, from)}${markdown}${rowText.slice(to)}`,
        caret,
        caret,
        { focus: true },
      );
    });
  };

  /**
   * Puts `markdown` (plain text with block structure) over the selection of the add-a-block row's
   * field `el`: the row's text and the paste become a block, as for a converted rich-text paste.
   */
  const placePlainBlocksIntoAppendRow = (el: HTMLTextAreaElement, markdown: string) => {
    const current = el.value;
    const start = el.selectionStart ?? current.length;
    const end = Math.max(start, el.selectionEnd ?? start);
    const rest = `${current.slice(0, start)}${current.slice(end)}`;
    const rowText = `${current.slice(0, start)}${markdown}${current.slice(end)}`;
    const caretAfter = start + markdown.length;
    // The row shows the text until the block takes it (and keeps it when no block could be added).
    commitAppendProgrammaticDraft(rowText, caretAfter, caretAfter, { focus: true });
    runSafely(pasteMarkdownFromAppendRow(rowText, rest, start, markdown, true));
  };

  /**
   * A paste of plain text only that needs the block rules (`readPlainBlockPaste`: a list, several
   * lines) into the add-a-block row. Returns whether the paste was taken.
   */
  const pastePlainBlocksIntoAppendRow = (
    event: ClipboardEvent<HTMLTextAreaElement>,
    plain: boolean,
  ): boolean => {
    const markdown = readPlainBlockPaste(event.clipboardData, plain);
    if (markdown === null) {
      if (isTooLargePlainBlockPaste(event.clipboardData, plain)) {
        pushToast({ id: 'paste-html-tooLarge', message: t('pasteHtmlTooLarge'), tone: 'warning' });
      }
      return false;
    }
    event.preventDefault();
    event.stopPropagation();
    placePlainBlocksIntoAppendRow(event.currentTarget, markdown);
    return true;
  };

  const handleAppendPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    if (appendPastingRef.current !== null) {
      event.preventDefault();
      return;
    }
    const plain = appendPlainPasteArm.consume();
    const imageFiles = extractImageFilesFromDataTransfer(event.clipboardData);
    if (imageFiles.length === 0) {
      if (pastePlainBlocksIntoAppendRow(event, plain)) return;
      if (!plain) pasteRichTextIntoAppendRow(event);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const start = event.currentTarget.selectionStart ?? appendDraft.length;
    const end = event.currentTarget.selectionEnd ?? start;
    runSafely(
      insertImagesIntoTarget(imageFiles, {
        kind: 'append',
        start,
        end,
        draft: appendDraft,
        vaultPath: useAppStore.getState().vaultPath,
      }),
    );
  };

  const handleOutlinerDragOver = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFileTransfer(event.dataTransfer)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
    if (!fileDragOver) setFileDragOver(true);
  };

  const handleOutlinerDragLeave = (event: DragEvent<HTMLDivElement>) => {
    if (!fileDragOver) return;
    const nextTarget = event.relatedTarget as Node | null;
    if (nextTarget && event.currentTarget.contains(nextTarget)) return;
    setFileDragOver(false);
  };

  const handleOutlinerDrop = (event: DragEvent<HTMLDivElement>) => {
    setFileDragOver(false);
    if (!hasFileTransfer(event.dataTransfer)) return;
    const droppedFiles = extractDataTransferFiles(event.dataTransfer);
    if (droppedFiles.length === 0) return;
    event.preventDefault();
    event.stopPropagation();

    const vaultPath = useAppStore.getState().vaultPath;
    const targetEl = event.target instanceof Element ? event.target : null;
    const blockRow = targetEl?.closest<HTMLElement>('[data-block-id]');
    const dropBlockId = blockRow?.dataset.blockId;

    let target: PendingImageTarget;
    if (dropBlockId) {
      const foundBlock = shownRef.current.blocks.find((b) => b.id === dropBlockId);
      if (foundBlock) {
        const wasFocused = focusedBlockId === dropBlockId;
        const draft = liveDraftsRef.current.get(dropBlockId) ?? foundBlock.text;
        const activeEl =
          wasFocused &&
          document.activeElement instanceof HTMLTextAreaElement &&
          document.activeElement.getAttribute('data-block-input') === dropBlockId
            ? document.activeElement
            : null;
        const start = activeEl?.selectionStart ?? draft.length;
        const end = activeEl?.selectionEnd ?? start;
        target = {
          kind: 'block',
          blockId: dropBlockId,
          start,
          end,
          draft,
          wasFocused,
          vaultPath,
        };
      } else {
        target = { kind: 'page-append', vaultPath };
      }
    } else if (targetEl?.closest('[data-testid="outliner-append-row"]') && appendActiveRef.current) {
      const el = appendTextareaRef.current;
      const draft = appendDraftRef.current;
      const start = el?.selectionStart ?? draft.length;
      const end = el?.selectionEnd ?? start;
      target = { kind: 'append', start, end, draft, vaultPath };
    } else {
      target = snapshotCurrentImageTarget();
    }

    runSafely(insertImagesIntoTarget(droppedFiles, target));
  };

  const imageHandleImplRef = useRef<BlockOutlinerImageHandle>({
    openImagePicker: () => {},
    insertImageFiles: async () => {},
    captureTargetForExternalPicker: () => () => {},
  });
  imageHandleImplRef.current = {
    openImagePicker: () => {
      openImagePickerForTarget(snapshotCurrentImageTarget());
    },
    insertImageFiles: async (files) => {
      const target = pendingImageTargetRef.current ?? snapshotCurrentImageTarget();
      pendingImageTargetRef.current = null;
      try {
        await insertImagesIntoTarget(files, target);
      } finally {
        releaseImageTargetHold(target);
      }
    },
    captureTargetForExternalPicker: () => {
      releaseImageTargetHold(pendingImageTargetRef.current);
      const target = snapshotCurrentImageTarget();
      pendingImageTargetRef.current = target;
      holdImageTarget(target);
      return () => {
        if (pendingImageTargetRef.current === target) {
          pendingImageTargetRef.current = null;
        }
        releaseImageTargetHold(target);
      };
    },
  };

  const onImageHandleChangeRef = useRef(onImageHandleChange);
  onImageHandleChangeRef.current = onImageHandleChange;
  useEffect(() => {
    const register = onImageHandleChangeRef.current;
    if (!register) return;
    const proxy: BlockOutlinerImageHandle = {
      openImagePicker: () => imageHandleImplRef.current.openImagePicker(),
      insertImageFiles: (files) => imageHandleImplRef.current.insertImageFiles(files),
      captureTargetForExternalPicker: () =>
        imageHandleImplRef.current.captureTargetForExternalPicker(),
    };
    register(proxy);
    return () => {
      onImageHandleChangeRef.current?.(null);
    };
  }, [pageId]);

  return (
    <div
      ref={outlinerRootRef}
      data-focus-scope="outliner"
      className={[
        'block-outliner',
        documentMode ? 'block-outliner--document' : '',
        dragState ? 'block-outliner--dragging' : '',
        fileDragOver ? 'block-outliner--file-drag-over' : '',
        selectionRange ? 'block-outliner--selecting' : '',
        mobileSelectionMode ? 'block-outliner--selection-mode' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      data-file-drag-over={fileDragOver ? 'true' : undefined}
      style={dragState?.invalid ? { cursor: 'not-allowed' } : undefined}
      onDragOver={handleOutlinerDragOver}
      onDragLeave={handleOutlinerDragLeave}
      onDrop={handleOutlinerDrop}
    >
      <input
        ref={imageInputRef}
        type="file"
        accept={VAULT_IMAGE_ACCEPT}
        multiple
        hidden
        tabIndex={-1}
        aria-hidden="true"
        data-testid="outliner-image-file-input"
        onChange={handleOutlinerImageInputChange}
      />
      <div className="eo-sr-only" aria-live="polite" data-testid="outliner-live">
        {liveMessage}
      </div>

      {breadcrumbs.length > 0 ? (
        <nav
          className="zoom-breadcrumbs"
          aria-label={t('zoomBreadcrumbsAria')}
          data-testid="zoom-breadcrumbs"
        >
          <button
            type="button"
            className="zoom-breadcrumbs__item"
            title={t('zoomReset')}
            onClick={() => setZoomBlockId(null)}
          >
            {pageTitle}
          </button>
          {breadcrumbs.map((crumb, index) => {
            const isCurrent = index === breadcrumbs.length - 1;
            return (
              <span key={crumb.id} className="zoom-breadcrumbs__seg">
                <BrulionIcon name="chevron-right-bold" size={12} className="zoom-breadcrumbs__sep" />
                {isCurrent ? (
                  <span className="zoom-breadcrumbs__current" aria-current="location">
                    {summarizeBreadcrumb(crumb.text)}
                  </span>
                ) : (
                  <button
                    type="button"
                    className="zoom-breadcrumbs__item"
                    onClick={() => setZoomBlockId(crumb.id)}
                  >
                    {summarizeBreadcrumb(crumb.text)}
                  </button>
                )}
              </span>
            );
          })}
        </nav>
      ) : null}

      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- the list receives the keys of the blocks inside it (selection, movement); it is a container, not a control */}
      <div
        ref={blockListRef}
        className="block-list"
        tabIndex={selectionRange ? -1 : undefined}
        aria-label={selectionRange ? t('blockSelectionListAria') : undefined}
        onKeyDown={handleListKeyDown}
      >
        {visibleEntries.map(({ block, displayIndent }, visIdx) => {
          const inVimVisual =
            vimVisualRange !== null &&
            visIdx >= vimVisualRange.start &&
            visIdx <= vimVisualRange.end;
          const isSelected = selectedBlockIds.has(block.id) || inVimVisual;
          const isSelectedFirst =
            (selectedBounds !== null && visIdx === selectedBounds.lo) ||
            (vimVisualRange !== null && visIdx === vimVisualRange.start);
          const isSelectedLast =
            (selectedBounds !== null && visIdx === selectedBounds.hi) ||
            (vimVisualRange !== null && visIdx === vimVisualRange.end);
          const isSelectionAnchor = selectionRange !== null && visIdx === selectionRange.anchor;

          return (
            <BlockItem
              key={block.id}
              block={block}
              displayIndent={displayIndent}
              documentMode={documentMode}
              editable
              activePageId={pageId}
              isFocused={focusedBlockId === block.id}
              pendingCaretOffset={
                pendingCaret?.blockId === block.id ? pendingCaret.offset : null
              }
              onConsumePendingCaret={handleConsumePendingCaret}
              pages={allPages}
              tags={tags}
              extensions={extensions}
              todayDate={todayDate}
              onFocusBlock={handleFocusRealBlock}
              onBlurBlock={handleBlurBlock}
              onCommitText={handleCommitText}
              onDraftBase={handleDraftBase}
              onDraftOrphaned={handleDraftOrphaned}
              onSplitBlock={handleSplitBlock}
              onMergePrevious={handleMergePrevious}
              onIndentBlock={handleIndentBlock}
              onOutdentBlock={handleOutdentBlock}
              onMoveBlock={handleMoveBlock}
              onNavigateVertical={handleNavigateVertical}
              onUndo={handleUndo}
              onRedo={handleRedoBlock}
              onToggleTask={handleToggleTask}
              onToggleFold={handleToggleFold}
              onZoomBlock={handleZoomBlock}
              onOpenLink={onOpenLink}
              onClickTag={onClickTag}
              onClickTick={onClickTick}
              onRunExtensionCommand={runExtensionCommand}
              vimModeEnabled={vimModeEnabled}
              vimMode={vimMode}
              onVimFeed={(key) => feedVimKey({ ...key, pageId })}
              onCrossBlockVimKey={handleCrossBlockVimKey}
              onOpenDrawingBoard={() => openDrawingBoard({ insertIntoPageId: pageId })}
              onRequestInsertImage={handleRequestBlockInsertImage}
              onPasteImageFiles={handleBlockPasteImageFiles}
              onPasteMarkdown={handlePasteMarkdown}
              onEncryptSelection={handleEncryptSelection}
              onCommentSelection={handleCommentSelection}
              commentCount={
                block.blockId ? commentCountsByBlockId.get(block.blockId) : undefined
              }
              onOpenBlockComments={handleOpenBlockComments}
              onAskAiSelection={handleAskAiSelection}
              isSelected={isSelected}
              isSelectedFirst={isSelectedFirst}
              isSelectedLast={isSelectedLast}
              isSelectionAnchor={isSelectionAnchor}
              isDragging={dragState?.dragIds.has(block.id) ?? false}
              isLifted={liftedBlockId === block.id}
              isDropParent={dragState?.dropParentId === block.id}
              isJustMoved={justMovedIds.has(block.id)}
              isVimVisual={inVimVisual}
              isVimCursor={vimModeEnabled && focusedBlockId === block.id}
              isMenuOpen={blockMenuState?.blockId === block.id}
              mobileSelectionMode={mobileSelectionMode}
              spellEnabled={spellEnabled}
              spellMarks={spellMarksByBlock[block.id] ?? []}
              activeSpellWord={
                spellPopoverState?.blockId === block.id ? spellPopoverState.mark.word : null
              }
              findQuery={findQuery}
              findOptions={findOptions}
              activeFindLocalIndex={findLocalActiveByBlockId.get(block.id) ?? -1}
              onBulletPointerDown={handleBulletPointerDown}
              onToggleSelectBlock={handleToggleSelectBlock}
              onStartBlockBandSelection={handleStartBlockBandSelection}
              onSelectAllBlocks={handleSelectAllBlocks}
              onOpenBlockMenu={(id, anchor) => setBlockMenuState({ blockId: id, anchor })}
              onOpenSpellPopover={(id, mark, anchor) =>
                setSpellPopoverState({ blockId: id, mark, anchor })
              }
              onOpenTaskStatusMenu={(id, anchor) => setTaskMenuState({ blockId: id, anchor })}
              onOpenTaskDepsDialog={(id) => setTaskDepsBlockId(id)}
              onOpenDateChipMenu={(id, kind, anchor) =>
                setDateChipMenuState({ blockId: id, kind, anchor })
              }
              onOpenAiWriting={(id, text, scope) =>
                openWritingDialog({
                  pageId,
                  blockId: id,
                  sourceText: text,
                  scope,
                  pageContext: pageTitle,
                  onApplyReplace: (next) => {
                    applyWritingResult(
                      runEditorCommand(pageId, { type: 'updateBlock', blockId: id, text: next }),
                      next,
                    );
                  },
                  onApplyInsertBelow: (next) => {
                    applyWritingResult(
                      runEditorCommand(pageId, {
                        type: 'insertBlockAfter',
                        afterBlockId: id,
                        text: next,
                        indent: block.indent,
                        isTask: false,
                      }),
                      next,
                    );
                  },
                })
              }
              onEnsureBlockRefId={ensureExplicitBlockId}
              onRowPointerDown={handleRowPointerDown}
              onRowPointerEnter={handleRowPointerEnter}
              onCaretPositionChange={handleCaretPositionChange}
              richBlocks={richBlocks}
              richOccurrenceIndex={richOccurrenceByBlockId.get(block.id) ?? 0}
              onRichBlocksReload={onRichBlocksReload}
              inlineCalcs={inlineCalcs}
              onOpenPage={onOpenPage ?? ((id) => runSafely(openPage(id)))}
              onOpenImage={onOpenImage}
              draftSyncVersion={draftSyncVersion + (blockSyncVersions[block.id] ?? 0)}
              canNavigateUp={visIdx > 0}
              onEscapeBlock={handleEscapeBlock}
              onLiveDraftChange={handleLiveDraftChange}
              resolveAssetUrl={resolveAssetUrl}
              footnotes={footnotes}
              refLinks={refLinks}
              onClickFootnote={onClickFootnote}
              stepKeys={steps}
              pendingDraft={pendingDraft?.blockId === block.id ? pendingDraft : null}
              onConsumePendingDraft={handleConsumePendingDraft}
            />
          );
        })}

        {dragState && !dragState.invalid ? (
          <div
            className="block-drop-line"
            data-testid="block-drop-line"
            data-depth={dragState.targetDepth}
            aria-hidden="true"
            style={
              {
                top: `${dragState.lineTop}px`,
                '--drop-depth': Math.max(0, dragState.targetDepth - baseIndent),
              } as CSSProperties
            }
          />
        ) : null}

        {/* Logseq-style inline dynamic ghost block right beneath the last bullet */}
        {showAppendRow ? (
          <div
            className={[
              'block-append-row',
              appendActive ? 'block-append-row--active' : '',
              visibleEntries.length === 0 ? 'block-append-row--empty-page' : '',
            ]
              .filter(Boolean)
              .join(' ')}
            data-testid="outliner-append-row"
            data-indent={appendIndent}
            data-focused={appendActive ? 'true' : 'false'}
          >
            <div className="margin-gutter">
              {appendActive ? (
                <span className="margin-tick-btn" aria-hidden="true">
                  <span className="margin-label">{t('marginEditing')}</span>
                  <span className="margin-dot-edit" />
                </span>
              ) : null}
            </div>

            <div
              className={[
                'block-body',
                appendDisplayIndent > 0 ? 'block-body--indented' : '',
                appendActive ? 'block-body--editing' : '',
              ]
                .filter(Boolean)
                .join(' ')}
              style={appendIndentStyle}
            >
              {appendActive && appendIsTask ? (
                <button
                  type="button"
                  className="task-check-btn"
                  role="checkbox"
                  aria-checked="false"
                  aria-label={t('addTaskAction')}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => setAppendIsTask(false)}
                >
                  <span className="task-box" />
                </button>
              ) : documentMode ? null : (
                <span className="block-bullet-btn block-bullet-btn--ghost" aria-hidden="true">
                  <span className="block-bullet block-bullet--ghost" />
                </span>
              )}

              <div className="block-content">
                {appendActive ? (
                  <div ref={appendWrapRef} className="block-editor-wrap">
                    <textarea
                      ref={appendTextareaRef}
                      rows={appendLineCount}
                      className="block-input block-input--append"
                      aria-label={t('outlinerAppendBlockAria')}
                      data-block-input={APPEND_BLOCK_INPUT}
                      data-testid="outliner-append-input"
                      placeholder={
                        visibleEntries.length === 0
                          ? t('outlinerClickToWrite')
                          : t('outlinerAddBlockHint')
                      }
                      value={appendDraft}
                      readOnly={appendPasting}
                      aria-busy={appendPasting || undefined}
                      onChange={(e) => {
                        const isComposing = (e.nativeEvent as InputEvent).isComposing;
                        if (steps.isHolding(APPEND_BLOCK_INPUT) && !isComposing) {
                          for (const op of extractSplitChangeOps(appendDraft, e.target.value)) {
                            steps.holdOp(APPEND_BLOCK_INPUT, op);
                          }
                          return;
                        }
                        appendPendingSelectionRef.current = null;
                        setAppendDraft(e.target.value);
                        setAppendCaret(e.target.selectionStart ?? e.target.value.length);
                      }}
                      onPaste={handleAppendPaste}
                      onSelect={(e) => syncAppendCaret(e.currentTarget)}
                      onKeyUp={(e) => syncAppendCaret(e.currentTarget)}
                      onKeyDown={handleAppendKeyDown}
                      onBlur={handleAppendBlur}
                    />
                    {appendActiveTrigger ? (
                      appendActiveTrigger.kind === 'slash' ? (
                        <SlashMenu
                          trigger={appendActiveTrigger}
                          options={appendAutocompleteOptions}
                          selectedIndex={appendAcIndex}
                          datePickerOpen={appendSlashSubPicker === 'date'}
                          subPicker={appendSlashSubPicker}
                          onHighlight={setAppendAcIndex}
                          onSelect={(option) => runSafely(applyAppendAutocompleteOption(option))}
                          onOpenDatePicker={() => setAppendSlashSubPicker('date')}
                          onCloseDatePicker={() => {
                            setAppendSlashSubPicker(null);
                            requestAnimationFrame(() =>
                              focusIfAllowed(appendTextareaRef.current),
                            );
                          }}
                          onCloseSubPicker={() => {
                            setAppendSlashSubPicker(null);
                            requestAnimationFrame(() =>
                              focusIfAllowed(appendTextareaRef.current),
                            );
                          }}
                          onInsertDateToken={insertAppendDateToken}
                          onInsertEmbedMarkdown={insertAppendEmbedMarkdown}
                        />
                      ) : (
                        <EditorAutocomplete
                          trigger={appendActiveTrigger}
                          options={appendAutocompleteOptions}
                          selectedIndex={appendAcIndex}
                          onHighlight={setAppendAcIndex}
                          onSelect={(option) => runSafely(applyAppendAutocompleteOption(option))}
                        />
                      )
                    ) : null}
                  </div>
                ) : (
                  <button
                    type="button"
                    className="block-append-trigger"
                    data-testid="outliner-append-trigger"
                    aria-label={t('outlinerAppendBlockAria')}
                    onClick={() => activateAppendRow(minAppendIndent)}
                  >
                    <span className="block-append-trigger__text">
                      {visibleEntries.length === 0
                        ? t('outlinerClickToWrite')
                        : t('outlinerAddBlockHint')}
                    </span>
                  </button>
                )}
              </div>
            </div>
          </div>
        ) : null}
      </div>

      {/* Floating Bulk Action Bar */}
      {showBulkBar ? (
        <div
          tabIndex={-1}
          className="block-bulk-bar"
          role="toolbar"
          aria-label={t('bulkBarAria')}
          data-testid="block-bulk-bar"
          onKeyDown={handleBulkBarKeyDown}
        >
          <span className="block-bulk-bar__count" data-testid="block-bulk-count">
            {t('bulkSelectedCount', { count: selectedCount })}
          </span>
          <button
            ref={(el) => {
              bulkBtnRefs.current[0] = el;
            }}
            type="button"
            className="block-bulk-bar__btn"
            tabIndex={bulkFocusIdx === 0 ? 0 : -1}
            aria-label={t('bulkCopy')}
            title={t('bulkCopy')}
            data-testid="block-bulk-copy"
            onClick={() => runSafely(copySelectedMarkdown())}
          >
            <Copy size={15} aria-hidden="true" />
            <span className="block-bulk-bar__label">{t('bulkCopy')}</span>
          </button>
          <button
            ref={(el) => {
              bulkBtnRefs.current[1] = el;
            }}
            type="button"
            className="block-bulk-bar__btn"
            tabIndex={bulkFocusIdx === 1 ? 0 : -1}
            aria-label={t('bulkCut')}
            title={t('bulkCut')}
            data-testid="block-bulk-cut"
            onClick={() => runSafely(deleteSelectedBlocks(true))}
          >
            <Scissors size={15} aria-hidden="true" />
            <span className="block-bulk-bar__label">{t('bulkCut')}</span>
          </button>
          <span className="block-bulk-bar__sep" aria-hidden="true" />
          <button
            ref={(el) => {
              bulkBtnRefs.current[2] = el;
            }}
            type="button"
            className="block-bulk-bar__btn"
            tabIndex={bulkFocusIdx === 2 ? 0 : -1}
            aria-label={t('bulkIndent')}
            title={t('bulkIndent')}
            data-testid="block-bulk-indent"
            onClick={() => runSafely(indentSelectedBlocks())}
          >
            <IndentIncrease size={15} aria-hidden="true" />
            <span className="block-bulk-bar__label">{t('bulkIndent')}</span>
          </button>
          <button
            ref={(el) => {
              bulkBtnRefs.current[3] = el;
            }}
            type="button"
            className="block-bulk-bar__btn"
            tabIndex={bulkFocusIdx === 3 ? 0 : -1}
            aria-label={t('bulkOutdent')}
            title={t('bulkOutdent')}
            data-testid="block-bulk-outdent"
            onClick={() => runSafely(outdentSelectedBlocks())}
          >
            <IndentDecrease size={15} aria-hidden="true" />
            <span className="block-bulk-bar__label">{t('bulkOutdent')}</span>
          </button>
          <span className="block-bulk-bar__sep" aria-hidden="true" />
          <button
            ref={(el) => {
              bulkBtnRefs.current[4] = el;
            }}
            type="button"
            className="block-bulk-bar__btn block-bulk-bar__btn--danger"
            tabIndex={bulkFocusIdx === 4 ? 0 : -1}
            aria-label={t('bulkDelete')}
            title={t('bulkDelete')}
            data-testid="block-bulk-delete"
            onClick={() => runSafely(deleteSelectedBlocks(false))}
          >
            <Trash2 size={15} aria-hidden="true" />
            <span className="block-bulk-bar__label">{t('bulkDelete')}</span>
          </button>
          <span className="block-bulk-bar__sep" aria-hidden="true" />
          <button
            ref={(el) => {
              bulkBtnRefs.current[5] = el;
            }}
            type="button"
            className="block-bulk-bar__btn block-bulk-bar__btn--icon"
            tabIndex={bulkFocusIdx === 5 ? 0 : -1}
            aria-label={t('bulkClear')}
            title={t('bulkClear')}
            data-testid="block-bulk-clear"
            onClick={clearSelection}
          >
            <X size={15} aria-hidden="true" />
          </button>
        </div>
      ) : null}

      {/* Floating Drag Ghost */}
      {dragState ? (
        <div
          className="block-drag-ghost"
          data-testid="block-drag-ghost"
          style={{
            left: `${dragState.pointerX + 14}px`,
            top: `${dragState.pointerY + 14}px`,
          }}
        >
          <span className="block-drag-ghost__text">{dragState.previewText}</span>
          {dragState.extraCount > 0 ? (
            <span className="block-drag-ghost__count">+{dragState.extraCount}</span>
          ) : null}
        </div>
      ) : null}

      {/* Block Context Menu */}
      <BlockMenu
        open={Boolean(blockMenuState && activeBlockMenuBlock)}
        anchor={blockMenuState?.anchor ?? null}
        blockPreview={activeBlockMenuBlock?.text ?? ''}
        hasExplicitId={Boolean(activeBlockMenuBlock?.blockId)}
        isHeading={Boolean(activeBlockMenuBlock && /^#{1,6}\s+/.test(activeBlockMenuBlock.text))}
        selectedCount={
          activeBlockMenuBlock && selectedBlockIds.has(activeBlockMenuBlock.id)
            ? selectedCount
            : 1
        }
        canMoveUp={activeBlockMenuIdx > 0}
        canMoveDown={activeBlockMenuIdx >= 0 && activeBlockMenuIdx < blocks.length - 1}
        canIndent={activeBlockMenuIdx > 0}
        canOutdent={Boolean(activeBlockMenuBlock && activeBlockMenuBlock.indent > 0)}
        onAction={(act) => runSafely(handleBlockMenuAction(act))}
        onClose={() => setBlockMenuState(null)}
      />

      {/* Spellcheck Suggestions Popover */}
      <SpellPopover
        open={Boolean(spellPopoverState)}
        anchor={spellPopoverState?.anchor ?? null}
        word={spellPopoverState?.mark.word ?? ''}
        loadSuggestions={suggestSpelling}
        onApplySuggestion={(rep) => runSafely(handleApplySpellSuggestion(rep))}
        onAddToDictionary={(word) => runSafely(addSpellWord(word))}
        onIgnore={(word) => runSafely(ignoreSpellWord(word))}
        onMoreBlockActions={() => {
          if (spellPopoverState) {
            setBlockMenuState({
              blockId: spellPopoverState.blockId,
              anchor: spellPopoverState.anchor,
            });
          }
        }}
        onClose={() => setSpellPopoverState(null)}
      />

      {/* Multi-state Task Status & Priority Menu */}
      <TaskStatusMenu
        open={Boolean(taskMenuState && activeTaskMenuBlock)}
        anchor={taskMenuState?.anchor ?? null}
        currentStatus={activeTaskMenuBlock ? normalizeTaskStatus(activeTaskMenuBlock) : 'todo'}
        currentPriority={activeTaskMenuBlock ? normalizePriority(activeTaskMenuBlock) : 'none'}
        dependencyCount={activeTaskMenuBlock?.dependsOn?.length ?? 0}
        onSelectStatus={(status) => {
          if (!activeTaskMenuBlock) return;
          runSafely(
            runEditorCommand(pageId, {
              type: 'setTaskStatus',
              blockId: activeTaskMenuBlock.id,
              status,
            }),
          );
        }}
        onSelectPriority={(priority) => {
          if (!activeTaskMenuBlock) return;
          runSafely(
            runEditorCommand(pageId, {
              type: 'setBlockPriority',
              blockId: activeTaskMenuBlock.id,
              priority,
            }),
          );
        }}
        onOpenDependencies={() => {
          if (activeTaskMenuBlock) {
            setTaskDepsBlockId(activeTaskMenuBlock.id);
          }
        }}
        onClose={() => setTaskMenuState(null)}
      />

      {/* Task Dependency Picker Dialog */}
      <TaskDependencyDialog
        open={Boolean(taskDepsBlockId && activeTaskDepsBlock)}
        subjectTitle={activeTaskDepsBlock?.text ?? ''}
        subjectBlockId={activeTaskDepsBlock?.id ?? ''}
        subjectTaskId={activeTaskDepsBlock?.taskId}
        currentBlockerIds={activeTaskDepsBlock?.dependsOn ?? []}
        candidates={dependencyCandidates}
        onAddBlocker={(candidate) => {
          if (!activeTaskDepsBlock) return;
          runSafely(
            runEditorCommand(pageId, addBlockerCommand(activeTaskDepsBlock.id, candidate)),
          );
        }}
        onRemoveBlocker={(depId) => {
          if (!activeTaskDepsBlock) return;
          runSafely(
            runEditorCommand(pageId, removeBlockerCommand(activeTaskDepsBlock.id, depId)),
          );
        }}
        onClose={() => setTaskDepsBlockId(null)}
      />

      {/* Interactive Date & Reminder Chip Menu */}
      <DateChipMenu
        open={Boolean(dateChipMenuState && activeDateChipBlock)}
        anchor={dateChipMenuState?.anchor ?? null}
        kind={dateChipMenuState?.kind ?? 'due'}
        todayIso={todayDate}
        value={{
          date:
            dateChipMenuState?.kind === 'due'
              ? activeDateChipBlock?.dueIso ?? todayDate
              : dateChipMenuState?.kind === 'scheduled'
                ? activeDateChipBlock?.scheduledIso ?? todayDate
                : dateChipMenuState?.kind === 'start'
                  ? activeDateChipBlock?.startIso ?? todayDate
                  : activeDateChipBlock?.reminderIso ?? todayDate,
          time:
            dateChipMenuState?.kind === 'reminder' || dateChipMenuState?.kind === 'alarm'
              ? activeDateChipBlock?.reminderTime ?? ''
              : '',
          alarm: Boolean(activeDateChipBlock?.reminderAlarm),
          recurrence: activeDateChipBlock?.recurrence ?? '',
        }}
        onChange={(next: DateChipMenuValue) => {
          if (!dateChipMenuState || !activeDateChipBlock) return;
          const rpcKind =
            dateChipMenuState.kind === 'alarm' ? 'reminder' : dateChipMenuState.kind;
          runSafely(
            runEditorCommand(pageId, {
              type: 'setBlockDate',
              blockId: activeDateChipBlock.id,
              kind: rpcKind,
              date: next.date,
              time: next.time || undefined,
              alarm: rpcKind === 'reminder' ? next.alarm : undefined,
              recurrence: next.recurrence,
            }),
          );
        }}
        onRemove={() => {
          if (!dateChipMenuState || !activeDateChipBlock) return;
          const rpcKind =
            dateChipMenuState.kind === 'alarm' ? 'reminder' : dateChipMenuState.kind;
          runSafely(
            runEditorCommand(pageId, {
              type: 'setBlockDate',
              blockId: activeDateChipBlock.id,
              kind: rpcKind,
              date: '',
              time: '',
            }),
          );
        }}
        onClose={() => setDateChipMenuState(null)}
      />

      {enableCanvasSpacer ? (
        <div
          className="block-outliner__canvas-spacer"
          data-testid="outliner-canvas-spacer"
          role="presentation"
          onClick={() => {
            if (selectionRange) {
              clearSelection();
            } else {
              activateAppendRow(minAppendIndent);
            }
          }}
        />
      ) : null}
    </div>
  );
}
