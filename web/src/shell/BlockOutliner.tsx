import { useCallback, useEffect, useMemo, useState } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { EditorBlock, MarginTick } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem } from './BlockItem';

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

  // Reset zoom and focus when switching to a different page
  useEffect(() => {
    setZoomBlockId(null);
    setFocusedBlockId(null);
    setPendingCaret(null);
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

  const flushTextIfDirty = useCallback(
    async (blockId: string, currentText?: string) => {
      if (currentText === undefined) return;
      const existing = blocks.find((b) => b.id === blockId);
      if (existing && existing.text !== currentText) {
        await runEditorCommand(pageId, { type: 'updateBlock', blockId, text: currentText });
      }
    },
    [blocks, pageId, runEditorCommand],
  );

  const handleCommitText = useCallback(
    async (blockId: string, text: string) => {
      await flushTextIfDirty(blockId, text);
    },
    [flushTextIfDirty],
  );

  const handleSplitBlock = useCallback(
    async (blockId: string, offset: number, currentText: string) => {
      const prevIds = new Set(blocks.map((b) => b.id));
      await flushTextIfDirty(blockId, currentText);
      const res = await runEditorCommand(pageId, { type: 'splitBlock', blockId, offset });
      const created = res?.blocks.find((b) => !prevIds.has(b.id));
      if (created) {
        setFocusedBlockId(created.id);
        setPendingCaret({ blockId: created.id, offset: 0 });
      }
    },
    [blocks, flushTextIfDirty, pageId, runEditorCommand],
  );

  const handleMergePrevious = useCallback(
    async (blockId: string, currentText: string) => {
      const idx = blocks.findIndex((b) => b.id === blockId);
      if (idx <= 0) return;
      // Do not merge the zoom root with a block outside the zoom view
      if (zoomBlockId === blockId) return;
      const prevBlock = blocks[idx - 1]!;
      const mergeOffset = prevBlock.text.length;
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
      if (!target) return;
      await flushTextIfDirty(blockId, currentText);
      setFocusedBlockId(target.block.id);
      setPendingCaret({ blockId: target.block.id, offset: target.block.text.length });
    },
    [visibleEntries, flushTextIfDirty],
  );

  const handleBlurBlock = useCallback((blockId: string) => {
    setFocusedBlockId((current) => (current === blockId ? null : current));
  }, []);

  const handleConsumePendingCaret = useCallback(() => {
    setPendingCaret(null);
  }, []);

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
            onFocusBlock={setFocusedBlockId}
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
      </div>
    </div>
  );
}
