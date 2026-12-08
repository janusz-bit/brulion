import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
} from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { EditorBlock, MarginTick } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { BlockItem } from './BlockItem';
import {
  buildAutocompleteOptions,
  detectAutocompleteTrigger,
  EditorAutocomplete,
  type AutocompleteOption,
} from './EditorAutocomplete';
import { SlashMenu } from './SlashMenu';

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
  onCommentSelection?: (text: string) => void;
  onAskAiSelection?: (text: string) => void;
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
}: BlockOutlinerProps) {
  const { t } = useI18n();
  const tree = useAppStore((s) => s.tree);
  const tags = useAppStore((s) => s.tags);
  const extensions = useAppStore((s) => s.extensions);
  const todaySummary = useAppStore((s) => s.todaySummary);
  const calendarToday = useAppStore((s) => s.calendarToday);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const vimModeEnabled = useAppStore((s) => s.vimModeEnabled);
  const vimMode = useAppStore((s) => s.vimMode);
  const feedVimKey = useAppStore((s) => s.feedVimKey);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const setInspectorTab = useAppStore((s) => s.setInspectorTab);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const requestInlineEncrypt = useAppStore((s) => s.requestInlineEncrypt);
  const setPendingCommentQuote = useAppStore((s) => s.setPendingCommentQuote);
  const setPendingAgentPrompt = useAppStore((s) => s.setPendingAgentPrompt);

  const [zoomBlockId, setZoomBlockId] = useState<string | null>(null);
  const [focusedBlockId, setFocusedBlockId] = useState<string | null>(null);
  const [pendingCaret, setPendingCaret] = useState<{ blockId: string; offset: number } | null>(
    null,
  );

  // Ephemeral trailing Logseq-style dynamic block composer (commits cleanly on Enter/blur,
  // disappears without leaving empty `- ` bullets in Markdown if abandoned empty).
  const [appendActive, setAppendActive] = useState(false);
  const [appendDraft, setAppendDraft] = useState('');
  const [appendIndent, setAppendIndent] = useState(0);
  const [appendIsTask, setAppendIsTask] = useState(false);
  const [appendCaret, setAppendCaret] = useState(0);
  const [appendAcIndex, setAppendAcIndex] = useState(0);
  const [appendDismissedTriggerKey, setAppendDismissedTriggerKey] = useState<string | null>(null);
  const [appendDatePickerOpen, setAppendDatePickerOpen] = useState(false);

  useAndroidBackHandler(appendDatePickerOpen, BACK_PRIORITY.EDITOR_MENU, () => {
    setAppendDatePickerOpen(false);
  });
  useAndroidBackHandler(zoomBlockId !== null, BACK_PRIORITY.BLOCK_ZOOM, () => {
    setZoomBlockId(null);
  });

  const appendWrapRef = useRef<HTMLDivElement>(null);
  const appendTextareaRef = useRef<HTMLTextAreaElement>(null);
  const skipAppendBlurCommitRef = useRef(false);
  const ephemeralEmptyBlockIdRef = useRef<string | null>(null);

  // Reset zoom, focus, and ghost append draft when switching to a different page
  useEffect(() => {
    setZoomBlockId(null);
    setFocusedBlockId(null);
    setPendingCaret(null);
    setAppendActive(false);
    setAppendDraft('');
    setAppendIndent(0);
    setAppendIsTask(false);
    setAppendCaret(0);
    setAppendDismissedTriggerKey(null);
    setAppendDatePickerOpen(false);
    ephemeralEmptyBlockIdRef.current = null;
  }, [pageId]);

  // If the zoomed block no longer exists (e.g. deleted or undone), zoom back out
  useEffect(() => {
    if (zoomBlockId && !blocks.some((b) => b.id === zoomBlockId)) {
      setZoomBlockId(null);
    }
  }, [blocks, zoomBlockId]);

  const allPages = useMemo(() => tree?.folders.flatMap((f) => f.pages) ?? [], [tree]);
  const todayDate = todaySummary?.date ?? calendarToday;

  const breadcrumbs = useMemo(
    () => getBlockBreadcrumbChain(blocks, zoomBlockId),
    [blocks, zoomBlockId],
  );
  const visibleEntries = useMemo(
    () => getVisibleBlocks(blocks, zoomBlockId),
    [blocks, zoomBlockId],
  );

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

  // Focus the inline ghost textarea whenever appendActive turns on
  useEffect(() => {
    if (!appendActive) {
      setAppendDismissedTriggerKey(null);
      setAppendDatePickerOpen(false);
      return;
    }
    const el = appendTextareaRef.current;
    if (el && document.activeElement !== el) {
      el.focus();
      const len = el.value.length;
      el.setSelectionRange(len, len);
      setAppendCaret(len);
    }
  }, [appendActive]);

  // Allow PageView title Enter key to jump right into the first block or activate dynamic append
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

  const flushTextIfDirty = useCallback(
    async (blockId: string, currentText?: string) => {
      if (currentText === undefined) return;
      const existing = blocks.find((b) => b.id === blockId);
      if (existing && existing.text !== currentText) {
        if (ephemeralEmptyBlockIdRef.current === blockId && currentText.trim().length > 0) {
          ephemeralEmptyBlockIdRef.current = null;
        }
        await runEditorCommand(pageId, { type: 'updateBlock', blockId, text: currentText });
      }
    },
    [blocks, pageId, runEditorCommand],
  );

  const commitAppendDraft = useCallback(
    async (text: string, indent: number, isTask: boolean) => {
      const trimmed = text.trim();
      if (!trimmed) return false;
      const clampedIndent = Math.max(minAppendIndent, Math.min(maxAppendIndent, indent));
      if (zoomBlockId && lastVisibleEntry) {
        await runEditorCommand(pageId, {
          type: 'insertBlockAfter',
          afterBlockId: lastVisibleEntry.block.id,
          text: trimmed,
          indent: clampedIndent,
          isTask,
        });
      } else {
        await runEditorCommand(pageId, {
          type: 'appendBlock',
          text: trimmed,
          indent: clampedIndent,
          isTask,
        });
      }
      return true;
    },
    [lastVisibleEntry, maxAppendIndent, minAppendIndent, pageId, runEditorCommand, zoomBlockId],
  );

  const activateAppendRow = useCallback(
    (initialIndent?: number) => {
      // Logseq UX: if the last visible block is already an empty plain bullet at root/min indent,
      // focus it directly instead of spawning duplicate empty bullets.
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
        if (el) {
          el.focus();
          const len = el.value.length;
          el.setSelectionRange(len, len);
          setAppendCaret(len);
        }
      });
    },
    [lastVisibleEntry, maxAppendIndent, minAppendIndent],
  );

  const handleFocusRealBlock = useCallback(
    (blockId: string) => {
      if (appendActive) {
        const pendingText = appendDraft;
        const pendingIndent = appendIndent;
        const pendingTask = appendIsTask;
        skipAppendBlurCommitRef.current = true;
        setAppendActive(false);
        setAppendDraft('');
        setAppendIsTask(false);
        if (pendingText.trim().length > 0) {
          void commitAppendDraft(pendingText, pendingIndent, pendingTask);
        }
      }
      setFocusedBlockId(blockId);
    },
    [appendActive, appendDraft, appendIndent, appendIsTask, commitAppendDraft],
  );

  const handleCommitText = useCallback(
    async (blockId: string, text: string) => {
      await flushTextIfDirty(blockId, text);
    },
    [flushTextIfDirty],
  );

  const handleSplitBlock = useCallback(
    async (blockId: string, offset: number, currentText: string) => {
      const target = blocks.find((b) => b.id === blockId);

      // Logseq outliner ergonomics on empty blocks:
      // 1) Empty task -> clear task checkbox back to plain bullet
      // 2) Empty indented block -> outdent one level instead of creating endless empty children
      if (target && currentText.trim() === '') {
        if (target.isTask) {
          await flushTextIfDirty(blockId, currentText);
          await runEditorCommand(pageId, { type: 'toggleBlockTask', blockId });
          setFocusedBlockId(blockId);
          setPendingCaret({ blockId, offset: 0 });
          return;
        }
        if (target.indent > minAppendIndent) {
          await flushTextIfDirty(blockId, currentText);
          await runEditorCommand(pageId, { type: 'outdentBlock', blockId });
          setFocusedBlockId(blockId);
          setPendingCaret({ blockId, offset: 0 });
          return;
        }
      }

      const prevIds = new Set(blocks.map((b) => b.id));
      await flushTextIfDirty(blockId, currentText);
      const res = await runEditorCommand(pageId, { type: 'splitBlock', blockId, offset });
      const created = res?.blocks.find((b) => !prevIds.has(b.id));
      if (created) {
        ephemeralEmptyBlockIdRef.current = created.text.trim() === '' ? created.id : null;
        setFocusedBlockId(created.id);
        setPendingCaret({ blockId: created.id, offset: 0 });
      }
    },
    [blocks, flushTextIfDirty, minAppendIndent, pageId, runEditorCommand],
  );

  const handleMergePrevious = useCallback(
    async (blockId: string, currentText: string) => {
      const idx = blocks.findIndex((b) => b.id === blockId);
      const target = idx >= 0 ? blocks[idx] : undefined;

      // Empty task block on Backspace: clear checkbox first (Logseq behavior)
      if (target && target.isTask && currentText === '') {
        await runEditorCommand(pageId, { type: 'toggleBlockTask', blockId });
        setFocusedBlockId(blockId);
        setPendingCaret({ blockId, offset: 0 });
        return;
      }

      if (idx <= 0) {
        if (target && target.indent > 0 && currentText === '') {
          await runEditorCommand(pageId, { type: 'outdentBlock', blockId });
          setFocusedBlockId(blockId);
          setPendingCaret({ blockId, offset: 0 });
        }
        return;
      }
      // Do not merge the zoom root with a block outside the zoom view
      if (zoomBlockId === blockId) return;
      const prevBlock = blocks[idx - 1]!;
      const mergeOffset = prevBlock.text.length;
      if (ephemeralEmptyBlockIdRef.current === blockId) {
        ephemeralEmptyBlockIdRef.current = null;
      }
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'mergeWithPrevious', blockId });
      setFocusedBlockId(prevBlock.id);
      setPendingCaret({ blockId: prevBlock.id, offset: mergeOffset });
    },
    [blocks, flushTextIfDirty, pageId, runEditorCommand, zoomBlockId],
  );

  const handleIndentBlock = useCallback(
    async (blockId: string, currentText: string) => {
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'indentBlock', blockId });
      setFocusedBlockId(blockId);
    },
    [flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleOutdentBlock = useCallback(
    async (blockId: string, currentText: string) => {
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'outdentBlock', blockId });
      setFocusedBlockId(blockId);
    },
    [flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleMoveBlock = useCallback(
    async (blockId: string, direction: 'up' | 'down', currentText: string) => {
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'moveBlock', blockId, direction });
      setFocusedBlockId(blockId);
    },
    [flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleToggleTask = useCallback(
    async (blockId: string, currentText?: string) => {
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'toggleBlockTask', blockId });
    },
    [flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleToggleFold = useCallback(
    async (blockId: string, currentText?: string) => {
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'toggleBlockFold', blockId });
    },
    [flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleUndo = useCallback(
    async (blockId: string, currentText: string) => {
      await flushTextIfDirty(blockId, currentText);
      await runEditorCommand(pageId, { type: 'undo' });
    },
    [flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleRedo = useCallback(async () => {
    await runEditorCommand(pageId, { type: 'redo' });
  }, [pageId, runEditorCommand]);

  const handleNavigateVertical = useCallback(
    async (blockId: string, direction: 'up' | 'down', currentText: string) => {
      const visIdx = visibleEntries.findIndex((entry) => entry.block.id === blockId);
      if (visIdx < 0) return;
      const nextIdx = direction === 'up' ? visIdx - 1 : visIdx + 1;
      const target = visibleEntries[nextIdx];
      await flushTextIfDirty(blockId, currentText);
      if (!target) {
        // ArrowDown past the final visible block activates Logseq's dynamic append row seamlessly
        if (direction === 'down') {
          activateAppendRow(minAppendIndent);
        }
        return;
      }
      setFocusedBlockId(target.block.id);
      setPendingCaret({ blockId: target.block.id, offset: target.block.text.length });
    },
    [visibleEntries, flushTextIfDirty, activateAppendRow, minAppendIndent],
  );

  const handleBlurBlock = useCallback(
    (blockId: string) => {
      setFocusedBlockId((current) => (current === blockId ? null : current));
      // Auto-prune an empty block freshly created by Enter if blurred still empty (Logseq style)
      if (ephemeralEmptyBlockIdRef.current === blockId) {
        ephemeralEmptyBlockIdRef.current = null;
        const block = blocks.find((b) => b.id === blockId);
        if (block && block.text.trim() === '' && !block.hasChildren && blocks.length > 1) {
          void runEditorCommand(pageId, { type: 'deleteBlock', blockId });
        }
      }
    },
    [blocks, pageId, runEditorCommand],
  );

  const handleConsumePendingCaret = useCallback(() => {
    setPendingCaret(null);
  }, []);

  // Autocomplete & Slash menu inside the dynamic ghost append block
  const appendRawTrigger = useMemo(
    () => (appendActive ? detectAutocompleteTrigger(appendDraft, appendCaret) : null),
    [appendActive, appendDraft, appendCaret],
  );
  const appendTriggerKey = appendRawTrigger
    ? `${appendRawTrigger.kind}:${appendRawTrigger.start}:${appendRawTrigger.query}`
    : null;
  const appendActiveTrigger =
    appendRawTrigger && appendTriggerKey !== appendDismissedTriggerKey ? appendRawTrigger : null;

  const appendAutocompleteOptions = useMemo(() => {
    if (!appendActiveTrigger) return [];
    return buildAutocompleteOptions({
      trigger: appendActiveTrigger,
      pages: allPages,
      tags,
      extensions,
      todayDate,
      t,
    });
  }, [appendActiveTrigger, allPages, tags, extensions, todayDate, t]);

  useEffect(() => {
    setAppendAcIndex(0);
  }, [appendTriggerKey]);

  const applyAppendAutocompleteOption = (option: AutocompleteOption) => {
    if (!appendActiveTrigger) return;
    const before = appendDraft.slice(0, appendActiveTrigger.start);
    let after = appendDraft.slice(appendActiveTrigger.end);

    if (option.kind === 'wikilink' && after.startsWith(']]')) {
      after = after.slice(2);
    }

    if (option.action === 'todo') {
      const cleaned = `${before}${after}`.replace(/^\s+/, '');
      setAppendDraft(cleaned);
      setAppendCaret(before.length);
      setAppendIsTask(true);
      setAppendDismissedTriggerKey(null);
      requestAnimationFrame(() => appendTextareaRef.current?.focus());
      return;
    }

    if (option.action === 'extension' && option.extensionId && option.commandId) {
      const cleaned = `${before}${after}`.trimEnd();
      setAppendDraft(cleaned);
      setAppendCaret(Math.min(before.length, cleaned.length));
      setAppendDismissedTriggerKey(null);
      void runExtensionCommand(option.extensionId, option.commandId);
      return;
    }

    if (option.action === 'date-picker') {
      setAppendDatePickerOpen(true);
      return;
    }

    if (option.action === 'drawing') {
      const cleaned = `${before}${after}`.trimEnd();
      setAppendDraft(cleaned);
      setAppendCaret(Math.min(before.length, cleaned.length));
      setAppendDismissedTriggerKey(null);
      setAppendDatePickerOpen(false);
      openDrawingBoard({ insertIntoPageId: pageId });
      return;
    }

    const insert = option.insertText ?? '';
    const nextText = `${before}${insert}${after}`;
    const nextCaret =
      option.action === 'code'
        ? before.length + 4
        : option.action === 'calc'
          ? before.length + 8
          : before.length + insert.length;

    setAppendDraft(nextText);
    setAppendCaret(nextCaret);
    setAppendDismissedTriggerKey(null);
    setAppendDatePickerOpen(false);

    requestAnimationFrame(() => {
      const el = appendTextareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextCaret, nextCaret);
      }
    });
  };

  const insertAppendDateToken = (token: string) => {
    if (!appendActiveTrigger) return;
    const before = appendDraft.slice(0, appendActiveTrigger.start);
    const after = appendDraft.slice(appendActiveTrigger.end);
    const spacer = after.startsWith(' ') || after.length === 0 ? '' : ' ';
    const nextText = `${before}${token}${spacer}${after}`;
    const nextCaret = before.length + token.length + spacer.length;
    setAppendDraft(nextText);
    setAppendCaret(nextCaret);
    setAppendDatePickerOpen(false);
    setAppendDismissedTriggerKey(null);
    requestAnimationFrame(() => {
      const el = appendTextareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextCaret, nextCaret);
      }
    });
  };

  const handleAppendKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const mod = event.ctrlKey || event.metaKey;

    if (appendActiveTrigger && !appendDatePickerOpen) {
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
      if ((event.key === 'Enter' || event.key === 'Tab') && appendAutocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        const chosen = appendAutocompleteOptions[appendAcIndex] ?? appendAutocompleteOptions[0];
        if (chosen) {
          applyAppendAutocompleteOption(chosen);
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

    // Ctrl+Enter / Cmd+Enter toggles task checkbox inline
    if (mod && event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      setAppendIsTask((prev) => !prev);
      return;
    }

    // Tab / Shift+Tab dynamically adjusts indent level of the new block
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

    // Enter without Shift commits and stays in continuous Logseq block-entry flow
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
        setAppendDatePickerOpen(false);
        void commitAppendDraft(text, indent, isTask).then(() => {
          requestAnimationFrame(() => {
            const el = appendTextareaRef.current;
            if (el) {
              el.focus();
              el.setSelectionRange(0, 0);
            }
          });
        });
        return;
      }

      // Empty Enter: clear task -> outdent -> exit ghost block cleanly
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
      event.currentTarget.blur();
      return;
    }

    // Backspace at start of empty ghost block: clear task -> outdent -> focus previous block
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
          setFocusedBlockId(lastVisibleEntry.block.id);
          setPendingCaret({
            blockId: lastVisibleEntry.block.id,
            offset: lastVisibleEntry.block.text.length,
          });
        }
        return;
      }
    }

    // ArrowUp on first line jumps smoothly back into the last real block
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
        if (text.trim().length > 0) {
          void commitAppendDraft(text, indent, isTask);
        }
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
    if (skipAppendBlurCommitRef.current) {
      skipAppendBlurCommitRef.current = false;
      return;
    }
    const text = appendDraft;
    const indent = appendIndent;
    const isTask = appendIsTask;
    setAppendActive(false);
    setAppendDraft('');
    setAppendIsTask(false);
    setAppendCaret(0);
    if (text.trim().length > 0) {
      void commitAppendDraft(text, indent, isTask);
    }
  };

  const handleEncryptSelection = useCallback(
    (selectedText: string) => {
      if (onEncryptSelection) {
        onEncryptSelection(selectedText);
        return;
      }
      requestInlineEncrypt(pageId, selectedText);
      if (activeDestination !== 'page') {
        void openPage(pageId);
      }
    },
    [onEncryptSelection, requestInlineEncrypt, pageId, activeDestination, openPage],
  );

  const handleCommentSelection = useCallback(
    (selectedText: string) => {
      if (onCommentSelection) {
        onCommentSelection(selectedText);
        return;
      }
      setPendingCommentQuote(selectedText);
      setInspectorTab('comments');
      if (!inspectorOpen) {
        toggleInspector();
      }
    },
    [
      onCommentSelection,
      setPendingCommentQuote,
      setInspectorTab,
      inspectorOpen,
      toggleInspector,
    ],
  );

  const handleAskAiSelection = useCallback(
    (selectedText: string) => {
      if (onAskAiSelection) {
        onAskAiSelection(selectedText);
        return;
      }
      setPendingAgentPrompt(selectedText);
      void navigate({ destination: 'agents' });
    },
    [onAskAiSelection, setPendingAgentPrompt, navigate],
  );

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

  return (
    <div className="block-outliner">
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

      <div className="block-list">
        {visibleEntries.map(({ block, displayIndent }) => (
          <BlockItem
            key={block.id}
            block={block}
            displayIndent={displayIndent}
            editable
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
            onSplitBlock={handleSplitBlock}
            onMergePrevious={handleMergePrevious}
            onIndentBlock={handleIndentBlock}
            onOutdentBlock={handleOutdentBlock}
            onMoveBlock={handleMoveBlock}
            onNavigateVertical={handleNavigateVertical}
            onToggleTask={handleToggleTask}
            onToggleFold={handleToggleFold}
            onUndo={handleUndo}
            onRedo={handleRedo}
            onZoomBlock={setZoomBlockId}
            onOpenLink={onOpenLink}
            onClickTag={onClickTag}
            onClickTick={onClickTick}
            onRunExtensionCommand={runExtensionCommand}
            vimModeEnabled={vimModeEnabled}
            vimMode={vimMode}
            onVimFeed={feedVimKey}
            onOpenDrawingBoard={() => openDrawingBoard({ insertIntoPageId: pageId })}
            onEncryptSelection={handleEncryptSelection}
            onCommentSelection={handleCommentSelection}
            onAskAiSelection={handleAskAiSelection}
          />
        ))}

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
              ) : (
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
                      data-block-input="__append__"
                      data-testid="outliner-append-input"
                      placeholder={
                        visibleEntries.length === 0
                          ? t('outlinerClickToWrite')
                          : t('outlinerAddBlockHint')
                      }
                      value={appendDraft}
                      onChange={(e) => {
                        setAppendDraft(e.target.value);
                        setAppendCaret(e.target.selectionStart ?? e.target.value.length);
                      }}
                      onSelect={(e) => {
                        setAppendCaret(e.currentTarget.selectionStart ?? e.currentTarget.value.length);
                      }}
                      onKeyUp={(e) => {
                        setAppendCaret(e.currentTarget.selectionStart ?? e.currentTarget.value.length);
                      }}
                      onKeyDown={handleAppendKeyDown}
                      onBlur={handleAppendBlur}
                    />
                    {appendActiveTrigger ? (
                      appendActiveTrigger.kind === 'slash' ? (
                        <SlashMenu
                          trigger={appendActiveTrigger}
                          options={appendAutocompleteOptions}
                          selectedIndex={appendAcIndex}
                          datePickerOpen={appendDatePickerOpen}
                          onHighlight={setAppendAcIndex}
                          onSelect={applyAppendAutocompleteOption}
                          onOpenDatePicker={() => setAppendDatePickerOpen(true)}
                          onCloseDatePicker={() => {
                            setAppendDatePickerOpen(false);
                            requestAnimationFrame(() => appendTextareaRef.current?.focus());
                          }}
                          onInsertDateToken={insertAppendDateToken}
                        />
                      ) : (
                        <EditorAutocomplete
                          trigger={appendActiveTrigger}
                          options={appendAutocompleteOptions}
                          selectedIndex={appendAcIndex}
                          onHighlight={setAppendAcIndex}
                          onSelect={applyAppendAutocompleteOption}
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

      {enableCanvasSpacer ? (
        <div
          className="block-outliner__canvas-spacer"
          data-testid="outliner-canvas-spacer"
          role="presentation"
          onClick={() => activateAppendRow(minAppendIndent)}
        />
      ) : null}
    </div>
  );
}
