import {
  AlertCircle,
  BarChart3,
  BookmarkPlus,
  Check,
  CheckSquare,
  Columns2,
  Eye,
  History,
  Image,
  KeyRound,
  Lock,
  Maximize2,
  MessageSquare,
  PenTool,
  Plus,
  QrCode,
  Redo2,
  ShieldCheck,
  Square,
  Star,
  Terminal,
  Trash2,
  Undo2,
  Unlock,
  X,
} from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import { Badge, BrulionIcon, Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import type { EditorBlock, MarginTick, PageDetail, PageProperty, RichInlineCalc } from '@/rpc';
import { BlockOutliner } from '@/shell/BlockOutliner';
import { foldText } from '@/shell/fuzzy';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import {
  NoteEncryptionModal,
  type NoteEncryptionModalMode,
} from '@/shell/NoteEncryptionModal';
import { PageHistoryModal } from '@/shell/PageHistoryModal';
import { PageQrModal } from '@/shell/PageQrModal';
import { hasRichBlocks, RichPageBlocks } from '@/shell/RichPageBlocks';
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
  onCloseSplitPane?: () => void;
  onPromoteSplitPane?: () => void;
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

function applyInlineCalcResults(text: string, inlineCalcs: RichInlineCalc[]): string {
  let rendered = text;
  for (const calc of inlineCalcs) {
    if (calc.result && rendered.includes(calc.token)) {
      rendered = rendered.replace(calc.token, calc.result);
    }
  }
  return rendered;
}

function isRichFenceOpener(text: string): boolean {
  return /^(?:```|~~~)\s*(?:calc|dataview|mermaid|chart)\b/i.test(text.trim());
}

function filterReadingBlocks(blocks: EditorBlock[]): EditorBlock[] {
  const result: EditorBlock[] = [];
  let inSkippedFence = false;
  for (const block of blocks) {
    const trimmed = block.text.trim();
    if (!inSkippedFence) {
      if (isRichFenceOpener(trimmed)) {
        if (!trimmed.includes('\n')) {
          inSkippedFence = true;
        }
        continue;
      }
      if (/^\|.*\|$/.test(trimmed)) {
        continue;
      }
      result.push(block);
    } else if (/^(?:```+|~~~+)$/.test(trimmed)) {
      inSkippedFence = false;
    }
  }
  return result;
}

export function PageView({
  compact = false,
  focusMode = false,
  pageOverride,
  isSplitPane = false,
  onCloseSplitPane,
  onPromoteSplitPane,
}: PageViewProps) {
  const { t } = useI18n();
  const activePageFromStore = useAppStore((s) => s.activePage);
  const page = pageOverride ?? activePageFromStore;
  const richBlocks = useAppStore((s) => s.activePageRichBlocks);
  const activePageStats = useAppStore((s) => s.activePageStats);
  const activePageEncryption = useAppStore((s) => s.activePageEncryption);
  const activePageComments = useAppStore((s) => s.activePageComments);
  const splitPageId = useAppStore((s) => s.splitPageId);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const vimModeEnabled = useAppStore((s) => s.vimModeEnabled);
  const vimMode = useAppStore((s) => s.vimMode);
  const vimStatusText = useAppStore((s) => s.vimStatusText);
  const tree = useAppStore((s) => s.tree);
  const navigationOrigin = useAppStore((s) => s.navigationOrigin);
  const arrivedFromPage = useAppStore((s) => s.arrivedFromPage);
  const activePageBacklinks = useAppStore((s) => s.activePageBacklinks);
  const pendingInlineEncrypt = useAppStore((s) => s.pendingInlineEncrypt);
  const clearPendingInlineEncrypt = useAppStore((s) => s.clearPendingInlineEncrypt);
  const setPendingCommentQuote = useAppStore((s) => s.setPendingCommentQuote);
  const setPendingAgentPrompt = useAppStore((s) => s.setPendingAgentPrompt);
  const renamePage = useAppStore((s) => s.renamePage);
  const togglePageFavorite = useAppStore((s) => s.togglePageFavorite);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const deletePageProperty = useAppStore((s) => s.deletePageProperty);
  const savePageContent = useAppStore((s) => s.savePageContent);
  const deletePage = useAppStore((s) => s.deletePage);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const openPage = useAppStore((s) => s.openPage);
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
  const setInspectorTab = useAppStore((s) => s.setInspectorTab);
  const setMobileInspectorOpen = useAppStore((s) => s.setMobileInspectorOpen);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const feedVimKey = useAppStore((s) => s.feedVimKey);

  const sourceTextareaRef = useRef<HTMLTextAreaElement>(null);
  const readingBodyRef = useRef<HTMLDivElement>(null);

  const [titleDraft, setTitleDraft] = useState(page?.title ?? '');
  const [sourceDraft, setSourceDraft] = useState(page?.content ?? '');
  const [sourceSelection, setSourceSelection] = useState<{ start: number; end: number } | null>(
    null,
  );
  const [readingSelection, setReadingSelection] = useState('');
  const [focusFirstBlockTick, setFocusFirstBlockTick] = useState(0);
  const [editorView, setEditorView] = useState<PageEditorView>(
    page?.mode === 'document' ? 'source' : 'outline',
  );
  const [savedFlag, setSavedFlag] = useState(false);

  // Inline property editor state
  const [addingProp, setAddingProp] = useState(false);
  const [editingPropKey, setEditingPropKey] = useState<string | null>(null);
  const [propKeyDraft, setPropKeyDraft] = useState('');
  const [propValueDraft, setPropValueDraft] = useState('');

  // Wave 7A modals & Save-as-Template inline bar
  const [historyOpen, setHistoryOpen] = useState(false);
  const [qrOpen, setQrOpen] = useState(false);
  const [savingTemplate, setSavingTemplate] = useState(false);
  const [templateNameDraft, setTemplateNameDraft] = useState('');

  // Wave 9 popovers: Split View note picker & Icon/Cover picker
  const [splitPickerOpen, setSplitPickerOpen] = useState(false);
  const [iconCoverPickerOpen, setIconCoverPickerOpen] = useState(false);
  const [customIconDraft, setCustomIconDraft] = useState('');

  // Phone/Android compact header state (v0.38.3 ContentPageHeader): collapsible properties & overflow actions menu
  const [mobilePropsExpanded, setMobilePropsExpanded] = useState(false);
  const [mobileActionsOpen, setMobileActionsOpen] = useState(false);
  const mobileActionsRef = useRef<HTMLDivElement>(null);

  useAndroidBackHandler(mobileActionsOpen, BACK_PRIORITY.POPOVER, () => {
    setMobileActionsOpen(false);
  });
  useAndroidBackHandler(iconCoverPickerOpen, BACK_PRIORITY.POPOVER, () => {
    setIconCoverPickerOpen(false);
  });
  useAndroidBackHandler(splitPickerOpen, BACK_PRIORITY.POPOVER, () => {
    setSplitPickerOpen(false);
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
    setTitleDraft(page?.title ?? '');
    setSourceDraft(page?.content ?? '');
    setSavedFlag(false);
  }, [page?.id, page?.title, page?.content]);

  useEffect(() => {
    setEditorView('outline');
    setAddingProp(false);
    setEditingPropKey(null);
    setPropKeyDraft('');
    setPropValueDraft('');
    setHistoryOpen(false);
    setQrOpen(false);
    setSavingTemplate(false);
    setTemplateNameDraft('');
    setSplitPickerOpen(false);
    setIconCoverPickerOpen(false);
    setCustomIconDraft('');
    setMobilePropsExpanded(false);
    setMobileActionsOpen(false);
    setEncModalMode(null);
    setEncModalInitialText('');
    setSourceSelection(null);
    setReadingSelection('');
    setUnlockPassword('');
    setUnlockError(null);
    setInlinePasswords({});
    setInlineErrors({});
    if (page?.id && !isSplitPane) {
      void loadStatsSummary(page.id);
      void loadPageEncryptionStatus(page.id);
    }
  }, [page?.id, isSplitPane, loadStatsSummary, loadPageEncryptionStatus]);

  useEffect(() => {
    if (!pendingInlineEncrypt || !page?.id || isSplitPane) return;
    if (pendingInlineEncrypt.pageId !== page.id) return;
    setEncModalInitialText(pendingInlineEncrypt.text);
    setEncModalMode('encrypt-inline');
    clearPendingInlineEncrypt();
  }, [pendingInlineEncrypt, page?.id, isSplitPane, clearPendingInlineEncrypt]);

  useEffect(() => {
    setSourceSelection(null);
    setReadingSelection('');
  }, [editorView]);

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
    if (!readingSelection) return;
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        setReadingSelection('');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [readingSelection]);

  if (!page) {
    return null;
  }

  const commitTitle = () => {
    const trimmed = titleDraft.trim();
    if (trimmed && trimmed !== page.title) {
      void renamePage(page.id, trimmed);
    }
  };

  const handleModeChange = (next: PageEditorView) => {
    setEditorView(next);
    if (next === 'outline' || next === 'source') {
      void runEditorCommand(page.id, {
        type: 'setMode',
        mode: next === 'outline' ? 'outline' : 'document',
      });
    }
  };

  const handleSaveSource = async () => {
    await savePageContent(page.id, sourceDraft, titleDraft);
    setSavedFlag(true);
  };

  const handleSaveProperty = async (event: FormEvent) => {
    event.preventDefault();
    const key = (editingPropKey ?? propKeyDraft).trim();
    const value = propValueDraft.trim();
    if (!key) return;
    await setPageProperty(page.id, key, value);
    setAddingProp(false);
    setEditingPropKey(null);
    setPropKeyDraft('');
    setPropValueDraft('');
  };

  const startEditProperty = (key: string, value: string) => {
    setAddingProp(false);
    setEditingPropKey(key);
    setPropKeyDraft(key);
    setPropValueDraft(value);
  };

  const openPageWithOrigin = (targetPageId: string) => {
    void openPage(targetPageId, {
      title: page.title,
      target: { destination: 'page', pageId: page.id },
      fromLink: true,
    });
  };

  const openLinkedTitle = (title: string) => {
    const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
    const target = allPages.find((p) => foldText(p.title) === foldText(title));
    if (target) {
      openPageWithOrigin(target.id);
    }
  };

  const handleTickClick = (tick: MarginTick) => {
    if (tick.kind === 'overdue') void navigate({ destination: 'tasks' });
    else if (tick.kind === 'reminder') void navigate({ destination: 'calendar' });
    else if (tick.kind === 'agent') void navigate({ destination: 'agents', threadId: tick.targetId });
  };

  const canvasClass = [
    'note-canvas',
    compact ? 'note-canvas--mobile' : '',
    focusMode ? 'note-canvas--focus' : '',
    isSplitPane ? 'note-canvas--split' : '',
    editorView === 'reading' ? 'note-canvas--reading' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const iconProp = findPropertyCaseInsensitive(page.properties, ['icon', 'ikona']);
  const coverProp = findPropertyCaseInsensitive(page.properties, ['cover', 'okladka', 'okładka']);
  const coverBackground = resolveCoverBackground(coverProp?.value);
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
    setSourceDraft(nextText);
    setSavedFlag(false);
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
    setReadingSelection(sel.toString().trim());
  };

  const handleSourceKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (!vimModeEnabled) return;
    const vimKey = mapKeyboardEventToVimKey(event, vimMode);
    if (vimKey === null) return;
    event.preventDefault();
    event.stopPropagation();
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
    }).then((res) => {
      if (!res) return;
      const nextText = res.text;
      const nextOffset = vimPositionToOffset(nextText, {
        line: res.line,
        column: res.column,
      });
      const changed = nextText !== sourceDraft;
      setSourceDraft(nextText);
      if (changed) {
        setSavedFlag(false);
      }
      requestAnimationFrame(() => {
        const el = sourceTextareaRef.current;
        if (el) {
          el.focus();
          el.setSelectionRange(nextOffset, nextOffset);
        }
      });
    });
  };

  const isReading = editorView === 'reading';
  const isEncryptedNote = Boolean(page.encrypted);
  const isLockedEncryptedNote = isEncryptedNote && !page.unlocked;
  const isUnlockedEncryptedNote = isEncryptedNote && Boolean(page.unlocked);
  const activeRich = richBlocks?.pageId === page.id ? richBlocks : null;
  const pageStats = activePageStats?.pageId === page.id ? activePageStats : null;
  const inlineSpans =
    !isLockedEncryptedNote && activePageEncryption?.pageId === page.id
      ? activePageEncryption.inlineSpans
      : [];
  const readingBlocks = isReading ? filterReadingBlocks(page.blocks) : [];
  const inlineCalcs = activeRich?.inlineCalcs ?? [];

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
      }
    } finally {
      setInlineBusyIndex(null);
    }
  };

  const handleSaveAsTemplate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = templateNameDraft.trim();
    if (!trimmed) return;
    const ok = await saveTemplateFromPage(page.id, trimmed);
    if (ok) {
      setSavingTemplate(false);
      setTemplateNameDraft('');
    }
  };

  return (
    <article className={canvasClass} data-testid={isSplitPane ? 'split-view-pane' : 'page-view'}>
      {isSplitPane ? (
        <div className="split-pane-bar">
          <span className="split-pane-bar__label voice-meta">{t('splitPaneBadge')}</span>
          <div className="split-pane-bar__actions">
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

      {coverBackground ? (
        <div
          className="page-cover-banner"
          data-testid="page-cover-banner"
          data-cover-value={coverProp?.value ?? ''}
          style={{ background: coverBackground }}
        />
      ) : null}

      <div className="page-header">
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
                      <div className="page-mobile-menu__mode">
                        <SegmentedControl
                          ariaLabel="Editor mode"
                          value={editorView}
                          onChange={(nextMode) => {
                            handleModeChange(nextMode);
                            setMobileActionsOpen(false);
                          }}
                          options={[
                            { value: 'outline', label: t('modeOutline') },
                            { value: 'source', label: t('modeSource') },
                            { value: 'reading', label: t('modeReading') },
                          ]}
                        />
                      </div>

                      {editorView === 'outline' ? (
                        <div className="page-mobile-menu__undo-row">
                          <button
                            type="button"
                            role="menuitem"
                            className="page-mobile-menu__item"
                            onClick={() => {
                              void runEditorCommand(page.id, { type: 'undo' });
                              setMobileActionsOpen(false);
                            }}
                          >
                            <Undo2 size={15} />
                            <span>{t('editorUndo')}</span>
                          </button>
                          <button
                            type="button"
                            role="menuitem"
                            className="page-mobile-menu__item"
                            onClick={() => {
                              void runEditorCommand(page.id, { type: 'redo' });
                              setMobileActionsOpen(false);
                            }}
                          >
                            <Redo2 size={15} />
                            <span>{t('editorRedo')}</span>
                          </button>
                        </div>
                      ) : null}

                      <div className="mobile-overflow-menu__sep" />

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
                          <BrulionIcon name="link" size={16} />
                          <span>{t('pageBacklinksCount', { count: backlinksCount })}</span>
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
                          <MessageSquare size={15} />
                          <span>
                            {openCommentsCount > 0
                              ? `${t('commentsTitle')} (${openCommentsCount})`
                              : t('commentsTitle')}
                          </span>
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
                        <Image size={15} />
                        <span>{t('pageIconCoverButton')}</span>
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
                        <PenTool size={15} />
                        <span>{t('drawingOpenButton')}</span>
                      </button>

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
                            <History size={15} />
                            <span>{t('lifecycleHistoryButton')}</span>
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
                            <QrCode size={15} />
                            <span>{t('lifecycleQrButton')}</span>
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
                              <BookmarkPlus size={15} />
                              <span>{t('lifecycleTemplatesSaveButton')}</span>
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
                              <Lock size={15} />
                              <span>{t('encEncryptButton')}</span>
                            </button>
                          ) : null}
                        </>
                      ) : null}

                      {pageStats ? (
                        <button
                          type="button"
                          role="menuitem"
                          className="page-mobile-menu__item page-mobile-menu__item--meta"
                          data-testid="page-stats-pill"
                          onClick={() => {
                            setMobileActionsOpen(false);
                            void openMaintenanceTab('stats');
                          }}
                        >
                          <BarChart3 size={15} />
                          <span className="voice-meta">
                            {t('lifecycleStatsPagePill', {
                              words: pageStats.words,
                              chars: pageStats.characters,
                              minutes: pageStats.readingMinutes,
                            })}
                          </span>
                        </button>
                      ) : null}
                    </>
                  ) : null}

                  {!isReading ? (
                    <>
                      <div className="mobile-overflow-menu__sep" />
                      <button
                        type="button"
                        role="menuitem"
                        className="page-mobile-menu__item page-mobile-menu__item--danger"
                        onClick={() => {
                          setMobileActionsOpen(false);
                          void deletePage(page.id);
                        }}
                      >
                        <Trash2 size={15} />
                        <span>{t('deletePage')}</span>
                      </button>
                    </>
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
              type="text"
              className="page-title-input"
              aria-label={t('pageTitleAria')}
              value={titleDraft}
              onChange={(e) => setTitleDraft(e.target.value)}
              onBlur={commitTitle}
              onKeyDown={(e) => {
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
            <Button
              variant="icon"
              aria-pressed={page.favorite}
              aria-label={page.favorite ? t('unfavoritePage') : t('favoritePage')}
              title={page.favorite ? t('unfavoritePage') : t('favoritePage')}
              onClick={() => void togglePageFavorite(page.id)}
              icon={<Star size={18} fill={page.favorite ? 'currentColor' : 'none'} />}
            />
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

        {!compact || mobilePropsExpanded ? (
        <div className="page-meta-row">
          <div className="page-props" data-testid="page-properties">
            {page.properties.map((prop) =>
              !isReading && editingPropKey === prop.key ? (
                <form
                  key={prop.key}
                  className="prop-inline-form"
                  onSubmit={(e) => void handleSaveProperty(e)}
                >
                  <span className="prop-inline-form__key">{prop.key}:</span>
                  <input
                    type="text"
                    className="prop-inline-input"
                    aria-label={t('propertyValuePlaceholder')}
                    value={propValueDraft}
                    autoFocus
                    onChange={(e) => setPropValueDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Escape') {
                        setEditingPropKey(null);
                      }
                    }}
                  />
                  <Button type="submit" variant="secondary" size="sm">
                    {t('propertySave')}
                  </Button>
                </form>
              ) : isReading ? (
                <span key={prop.key} className="prop-pill prop-pill--readonly">
                  <span className="prop-pill__key">{prop.key}:</span>{' '}
                  <span>{prop.value}</span>
                </span>
              ) : (
                <span key={prop.key} className="prop-pill">
                  <button
                    type="button"
                    className="prop-pill__edit"
                    aria-label={t('propertyEditAria', { key: prop.key })}
                    onClick={() => startEditProperty(prop.key, prop.value)}
                  >
                    <span className="prop-pill__key">{prop.key}:</span>{' '}
                    <span>{prop.value}</span>
                  </button>
                  <button
                    type="button"
                    className="prop-pill__del"
                    aria-label={t('propertyDeleteAria', { key: prop.key })}
                    onClick={() => void deletePageProperty(page.id, prop.key)}
                  >
                    <X size={12} />
                  </button>
                </span>
              ),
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
                    autoFocus
                    onChange={(e) => setPropKeyDraft(e.target.value)}
                  />
                  <input
                    type="text"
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
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<Plus size={13} />}
                  onClick={() => {
                    setEditingPropKey(null);
                    setPropKeyDraft('');
                    setPropValueDraft('');
                    setAddingProp(true);
                  }}
                >
                  {t('propertyAdd')}
                </Button>
              )
            ) : null}

            {!compact
              ? page.tags.map((tag) => (
                  <Chip
                    key={tag}
                    kind="tag"
                    onClick={() => void navigate({ destination: 'tags', tag })}
                  >
                    #{tag}
                  </Chip>
                ))
              : null}

            {!isSplitPane && !compact ? (
              <button
                type="button"
                className="page-backlinks-chip"
                data-testid="page-backlinks-chip"
                onClick={handleOpenBacklinks}
              >
                <BrulionIcon name="link" size={13} />
                <span>{t('pageBacklinksCount', { count: backlinksCount })}</span>
              </button>
            ) : null}
          </div>

          {!compact ? (
          <div className="page-toolbar">
            {!isLockedEncryptedNote && editorView === 'outline' ? (
              <div className="page-toolbar__history">
                <Button
                  variant="icon"
                  aria-label={t('editorUndo')}
                  title={`${t('editorUndo')} (Ctrl+Z)`}
                  onClick={() => void runEditorCommand(page.id, { type: 'undo' })}
                  icon={<Undo2 size={15} />}
                />
                <Button
                  variant="icon"
                  aria-label={t('editorRedo')}
                  title={`${t('editorRedo')} (Ctrl+Shift+Z)`}
                  onClick={() => void runEditorCommand(page.id, { type: 'redo' })}
                  icon={<Redo2 size={15} />}
                />
              </div>
            ) : null}

            {!isLockedEncryptedNote ? (
              <>
                <SegmentedControl
                  ariaLabel="Editor mode"
                  value={editorView}
                  onChange={handleModeChange}
                  options={[
                    { value: 'outline', label: t('modeOutline') },
                    { value: 'source', label: t('modeSource') },
                    { value: 'reading', label: t('modeReading') },
                  ]}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<Image size={14} />}
                  data-testid="page-icon-cover-btn"
                  onClick={() => {
                    setSplitPickerOpen(false);
                    setIconCoverPickerOpen((prev) => !prev);
                  }}
                >
                  {t('pageIconCoverButton')}
                </Button>
                {!isSplitPane && !compact ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={<Columns2 size={14} />}
                    data-testid="page-split-btn"
                    onClick={() => {
                      setIconCoverPickerOpen(false);
                      setSplitPickerOpen((prev) => !prev);
                    }}
                  >
                    {t('splitViewButton')}
                  </Button>
                ) : null}
                {!isSplitPane ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={<MessageSquare size={14} />}
                    data-testid="page-comments-btn"
                    onClick={handleOpenComments}
                  >
                    {openCommentsCount > 0
                      ? `${t('commentsTitle')} (${openCommentsCount})`
                      : t('commentsTitle')}
                  </Button>
                ) : null}
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<PenTool size={14} />}
                  data-testid="page-drawing-btn"
                  onClick={() => openDrawingBoard({ insertIntoPageId: page.id })}
                >
                  {t('drawingOpenButton')}
                </Button>
                {!isSplitPane ? (
                  <>
                    <Button
                      variant="ghost"
                      size="sm"
                      icon={<History size={14} />}
                      data-testid="page-history-btn"
                      onClick={() => setHistoryOpen(true)}
                    >
                      {t('lifecycleHistoryButton')}
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      icon={<QrCode size={14} />}
                      data-testid="page-qr-btn"
                      onClick={() => setQrOpen(true)}
                    >
                      {t('lifecycleQrButton')}
                    </Button>
                    {!isEncryptedNote ? (
                      <Button
                        variant="ghost"
                        size="sm"
                        icon={<BookmarkPlus size={14} />}
                        data-testid="page-save-template-btn"
                        onClick={() => {
                          setTemplateNameDraft(page.title);
                          setSavingTemplate((prev) => !prev);
                        }}
                      >
                        {t('lifecycleTemplatesSaveButton')}
                      </Button>
                    ) : null}
                    {!isEncryptedNote ? (
                      <Button
                        variant="ghost"
                        size="sm"
                        icon={<Lock size={14} />}
                        data-testid="page-encrypt-btn"
                        onClick={() => setEncModalMode('encrypt-note')}
                      >
                        {t('encEncryptButton')}
                      </Button>
                    ) : null}
                  </>
                ) : null}
              </>
            ) : null}
            {!isReading ? (
              <Button
                variant="danger"
                size="sm"
                icon={<Trash2 size={14} />}
                onClick={() => void deletePage(page.id)}
              >
                {t('deletePage')}
              </Button>
            ) : null}
          </div>
          ) : null}
        </div>
        ) : null}

        {iconCoverPickerOpen && !isLockedEncryptedNote ? (
          <div className="page-visual-picker" data-testid="page-icon-cover-popover">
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
              <div className="page-visual-picker__covers">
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
            </div>
          </div>
        ) : null}

        {splitPickerOpen && !isSplitPane ? (
          <div className="split-view-picker" data-testid="split-view-picker">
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

        {(!compact && pageStats) || vimModeEnabled ? (
          <div className="page-stats-bar">
            {!compact && pageStats ? (
              <button
                type="button"
                className="page-stats-pill voice-meta"
                data-testid="page-stats-pill"
                onClick={() => void openMaintenanceTab('stats')}
              >
                <BarChart3 size={13} aria-hidden="true" />
                <span>
                  {t('lifecycleStatsPagePill', {
                    words: pageStats.words,
                    chars: pageStats.characters,
                    minutes: pageStats.readingMinutes,
                  })}
                </span>
              </button>
            ) : null}
            {vimModeEnabled ? (
              <span className="page-vim-pill voice-meta" data-testid="page-vim-pill">
                <Terminal size={12} aria-hidden="true" />
                <span>VIM · {vimStatusText}</span>
              </span>
            ) : null}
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
                onClick={() => void lockEncryptedNote(page.id)}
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
      </div>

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
            blocks={page.blocks}
            enableCanvasSpacer
            focusFirstTrigger={focusFirstBlockTick}
            onOpenLink={openLinkedTitle}
            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
            onClickTick={handleTickClick}
            onEncryptSelection={!isSplitPane ? handleSelectionEncrypt : undefined}
            onCommentSelection={!isSplitPane ? handleSelectionComment : undefined}
            onAskAiSelection={handleSelectionAskAi}
          />

          {hasRichBlocks(activeRich) ? (
            <div className="page-rich-region">
              <RichPageBlocks
                richBlocks={activeRich}
                onOpenPage={openPageWithOrigin}
                compact={compact || focusMode}
              />
            </div>
          ) : null}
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
            <textarea
              ref={sourceTextareaRef}
              className="page-source-editor"
              aria-label={t('pageSourceAria')}
              value={sourceDraft}
              onKeyDown={handleSourceKeyDown}
              onSelect={(e) => syncSourceSelection(e.currentTarget)}
              onMouseUp={(e) => syncSourceSelection(e.currentTarget)}
              onKeyUp={(e) => syncSourceSelection(e.currentTarget)}
              onChange={(e) => {
                setSourceDraft(e.target.value);
                setSavedFlag(false);
                syncSourceSelection(e.target);
              }}
            />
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
                onOpenPage={openPageWithOrigin}
                compact={compact || focusMode}
              />
            </div>
          ) : null}
        </>
      ) : (
        <div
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
              onComment={!isSplitPane ? handleSelectionComment : undefined}
              onAskAi={handleSelectionAskAi}
            />
          ) : null}
          {readingBlocks.length === 0 && !hasRichBlocks(activeRich, true) ? (
            <p className="rich-empty">{t('readingModeEmpty')}</p>
          ) : (
            <>
              <div className="reading-blocks">
                {readingBlocks.map((block) => {
                  const text = applyInlineCalcResults(block.text, inlineCalcs);
                  const trimmed = text.trim();
                  if (!trimmed) return null;

                  const headingMatch = /^(#{1,3})\s+(.+)$/.exec(trimmed);
                  if (headingMatch) {
                    const level = headingMatch[1]!.length;
                    const headingText = headingMatch[2]!;
                    if (level === 1) {
                      return (
                        <h1 key={block.id} className="reading-heading reading-heading--h1">
                          <InlineMarkdown
                            text={headingText}
                            onOpenLink={openLinkedTitle}
                            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                          />
                        </h1>
                      );
                    }
                    if (level === 2) {
                      return (
                        <h2 key={block.id} className="reading-heading reading-heading--h2">
                          <InlineMarkdown
                            text={headingText}
                            onOpenLink={openLinkedTitle}
                            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                          />
                        </h2>
                      );
                    }
                    return (
                      <h3 key={block.id} className="reading-heading reading-heading--h3">
                        <InlineMarkdown
                          text={headingText}
                          onOpenLink={openLinkedTitle}
                          onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                        />
                      </h3>
                    );
                  }

                  if (/^(?:---+|\*\*\*+)$/.test(trimmed)) {
                    return <hr key={block.id} className="reading-rule" />;
                  }

                  if (trimmed.startsWith('> ')) {
                    return (
                      <blockquote key={block.id} className="reading-quote">
                        <InlineMarkdown
                          text={trimmed.slice(2)}
                          onOpenLink={openLinkedTitle}
                          onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                        />
                      </blockquote>
                    );
                  }

                  if (block.isTask) {
                    return (
                      <div
                        key={block.id}
                        className="reading-task"
                        style={{ paddingLeft: block.indent * 20 }}
                      >
                        <span className="reading-task__icon" aria-hidden="true">
                          {block.done ? <CheckSquare size={15} /> : <Square size={15} />}
                        </span>
                        <span className={block.done ? 'reading-task__done' : undefined}>
                          <InlineMarkdown
                            text={trimmed}
                            onOpenLink={openLinkedTitle}
                            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                          />
                        </span>
                        {block.due ? (
                          <Chip kind={block.overdue ? 'overdue' : 'due'}>{block.due}</Chip>
                        ) : null}
                      </div>
                    );
                  }

                  return (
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
                        onOpenLink={openLinkedTitle}
                        onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                      />
                    </p>
                  );
                })}
              </div>

              {hasRichBlocks(activeRich, true) ? (
                <RichPageBlocks
                  richBlocks={activeRich}
                  onOpenPage={openPageWithOrigin}
                  showPlainTables
                  compact={compact || focusMode}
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

      {!isSplitPane ? (
        <>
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
    </article>
  );
}
