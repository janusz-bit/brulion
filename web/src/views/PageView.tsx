import {
  AlertCircle,
  ArrowLeft,
  BarChart3,
  BookmarkPlus,
  Check,
  CheckSquare,
  Eye,
  History,
  KeyRound,
  Lock,
  Plus,
  QrCode,
  Redo2,
  ShieldCheck,
  Square,
  Star,
  Trash2,
  Undo2,
  Unlock,
  X,
} from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { EditorBlock, MarginTick, RichInlineCalc } from '@/rpc';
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
import { useAppStore } from '@/store/appStore';

export interface PageViewProps {
  compact?: boolean;
  focusMode?: boolean;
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

export function PageView({ compact = false, focusMode = false }: PageViewProps) {
  const { t } = useI18n();
  const page = useAppStore((s) => s.activePage);
  const richBlocks = useAppStore((s) => s.activePageRichBlocks);
  const activePageStats = useAppStore((s) => s.activePageStats);
  const activePageEncryption = useAppStore((s) => s.activePageEncryption);
  const tree = useAppStore((s) => s.tree);
  const navigationOrigin = useAppStore((s) => s.navigationOrigin);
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

  const [titleDraft, setTitleDraft] = useState(page?.title ?? '');
  const [sourceDraft, setSourceDraft] = useState(page?.content ?? '');
  const [newBlockText, setNewBlockText] = useState('');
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

  // Wave 8 encryption UI state
  const [encModalMode, setEncModalMode] = useState<NoteEncryptionModalMode | null>(null);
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
    setEncModalMode(null);
    setUnlockPassword('');
    setUnlockError(null);
    setInlinePasswords({});
    setInlineErrors({});
    if (page?.id) {
      void loadStatsSummary(page.id);
      void loadPageEncryptionStatus(page.id);
    }
  }, [page?.id, loadStatsSummary, loadPageEncryptionStatus]);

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

  const handleAddBlock = async (event: FormEvent) => {
    event.preventDefault();
    if (!newBlockText.trim()) return;
    await runEditorCommand(page.id, { type: 'appendBlock', text: newBlockText });
    setNewBlockText('');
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
    editorView === 'reading' ? 'note-canvas--reading' : '',
  ]
    .filter(Boolean)
    .join(' ');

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
    <article className={canvasClass} data-testid="page-view">
      <div className="page-header">
        {navigationOrigin ? (
          <div style={{ marginBottom: 8 }}>
            <Button
              variant="ghost"
              size="sm"
              icon={<ArrowLeft size={14} />}
              onClick={() => void navigate(navigationOrigin.target)}
            >
              {t('fromOrigin', { title: navigationOrigin.title })}
            </Button>
          </div>
        ) : null}

        <div className="page-title-row">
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
                  e.currentTarget.blur();
                }
              }}
            />
          )}
          <Button
            variant="icon"
            aria-pressed={page.favorite}
            aria-label={page.favorite ? t('unfavoritePage') : t('favoritePage')}
            title={page.favorite ? t('unfavoritePage') : t('favoritePage')}
            onClick={() => void togglePageFavorite(page.id)}
            icon={<Star size={18} fill={page.favorite ? 'currentColor' : 'none'} />}
          />
        </div>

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

            {page.tags.map((tag) => (
              <Chip
                key={tag}
                kind="tag"
                onClick={() => void navigate({ destination: 'tags', tag })}
              >
                #{tag}
              </Chip>
            ))}
          </div>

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
        </div>

        {pageStats ? (
          <div className="page-stats-bar">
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
            onOpenLink={openLinkedTitle}
            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
            onClickTick={handleTickClick}
          />

          <form className="quick-capture" onSubmit={(e) => void handleAddBlock(e)}>
            <input
              type="text"
              className="b-field"
              placeholder={t('addBlockPlaceholder')}
              aria-label={t('addBlockPlaceholder')}
              value={newBlockText}
              onChange={(e) => setNewBlockText(e.target.value)}
            />
            <Button type="submit" variant="primary" icon={<Plus size={15} />}>
              {t('quickCaptureButton')}
            </Button>
          </form>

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
          <div className="page-source-region">
            <textarea
              className="page-source-editor"
              aria-label={t('pageSourceAria')}
              value={sourceDraft}
              onChange={(e) => {
                setSourceDraft(e.target.value);
                setSavedFlag(false);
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
        <div className="page-reading-body" data-testid="page-reading-view">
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
        onClose={() => setEncModalMode(null)}
      />
    </article>
  );
}
