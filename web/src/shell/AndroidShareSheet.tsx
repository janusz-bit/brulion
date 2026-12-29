import {
  AlertCircle,
  Check,
  FileText,
  Image as ImageIcon,
  Link2,
  ListChecks,
  StickyNote,
  Workflow,
  X,
} from 'lucide-react';
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type TouchEvent,
} from 'react';
import { Button, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  resolveVaultAssetUrl,
  type AndroidSharedFileDto,
  type AndroidSharePayload,
  type ExtensionContributionDto,
} from '@/rpc';
import { InlineConfirm } from '@/views/SettingsM7Primitives';
import { useAppStore } from '@/store/appStore';
import {
  ContributionIcon,
  contributionKey,
  useContributionRunner,
  useSlotItems,
} from './ShellContributionItems';

export type AndroidShareTarget = 'journal' | 'newPage' | 'currentPage';

export interface AndroidShareSaveRequest {
  target: AndroidShareTarget;
  title: string;
  text: string;
  url?: string;
  files: AndroidSharedFileDto[];
}

export interface AndroidInboxSummaryItem {
  id: string;
  kind: 'task' | 'note' | 'automation';
  text: string;
  ok: boolean;
  error?: string;
}

function extractFirstUrl(raw: string | undefined): { url?: string; host?: string } {
  if (!raw) return {};
  const match = raw.match(/https?:\/\/[^\s<>()]+/i);
  if (!match) return {};
  try {
    const parsed = new URL(match[0]);
    return { url: parsed.toString(), host: parsed.host };
  } catch {
    return {};
  }
}

function initialTitleOf(payload: AndroidSharePayload): string {
  const candidate =
    payload.subject?.trim() ||
    payload.text
      ?.split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0) ||
    '';
  return candidate.slice(0, 80);
}

export function AndroidShareSheet({
  mode,
  payload,
  queueIndex = 1,
  queueTotal = 1,
  defaultTarget = 'journal',
  todayLabel,
  currentPageTitle,
  saving = false,
  error,
  summaryItems = [],
  onSave,
  onRetryFailed,
  onClose,
}: {
  mode: 'review' | 'summary';
  payload?: AndroidSharePayload | null;
  queueIndex?: number;
  queueTotal?: number;
  defaultTarget?: 'journal' | 'newNote';
  todayLabel: string;
  currentPageTitle?: string | null;
  saving?: boolean;
  error?: string | null;
  summaryItems?: AndroidInboxSummaryItem[];
  onSave: (request: AndroidShareSaveRequest) => Promise<void> | void;
  onRetryFailed?: () => Promise<void> | void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const titleId = useId();
  const sheetRef = useRef<HTMLDivElement | null>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const touchStartYRef = useRef<number | null>(null);
  const swipeEligibleRef = useRef(false);

  const initialTarget: AndroidShareTarget =
    defaultTarget === 'newNote' ? 'newPage' : 'journal';
  const initTitle = useMemo(() => (payload ? initialTitleOf(payload) : ''), [payload]);
  const initText = useMemo(() => payload?.text?.trim() ?? '', [payload]);
  const initFiles = useMemo(
    () => (payload?.files ?? []).filter((f) => !f.error && Boolean(f.path || f.name)),
    [payload],
  );
  const skippedFiles = useMemo(
    () => (payload?.files ?? []).filter((f) => Boolean(f.error)),
    [payload],
  );
  const detectedLink = useMemo(() => extractFirstUrl(payload?.text), [payload]);

  const [target, setTarget] = useState<AndroidShareTarget>(initialTarget);
  const [pageTitle, setPageTitle] = useState(initTitle);
  const [noteText, setNoteText] = useState(initText);
  const [files, setFiles] = useState<AndroidSharedFileDto[]>(initFiles);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const shareItems = useSlotItems('share');
  const { busyKey: shareBusyKey, run: runContribution } = useContributionRunner();

  useEffect(() => {
    setTarget(initialTarget);
    setPageTitle(initTitle);
    setNoteText(initText);
    setFiles(initFiles);
    setConfirmDiscard(false);
  }, [initialTarget, initTitle, initText, initFiles]);

  // Focus initial target segment (never textarea so IME stays closed); Modal handles focus return.
  useEffect(() => {
    const raf = requestAnimationFrame(() => {
      const sheet = sheetRef.current;
      if (!sheet) return;
      if (mode === 'review') {
        const activeSeg = sheet.querySelector<HTMLButtonElement>(
          '[role="radio"][aria-checked="true"]',
        );
        if (activeSeg) {
          activeSeg.focus();
          return;
        }
      }
      const firstBtn = sheet.querySelector<HTMLElement>('button:not([disabled])');
      firstBtn?.focus();
    });
    return () => {
      cancelAnimationFrame(raf);
    };
  }, [mode, payload]);

  const isDirty =
    mode === 'review' &&
    (noteText !== initText || pageTitle !== initTitle || files.length !== initFiles.length);

  const canSave =
    mode === 'review' &&
    (noteText.trim().length > 0 || Boolean(detectedLink.url) || files.length > 0);

  const requestClose = () => {
    if (saving) return;
    if (isDirty && !confirmDiscard) {
      setConfirmDiscard(true);
      return;
    }
    onClose();
  };

  const handleEscape = () => {
    if (saving) return true;
    if (isDirty && !confirmDiscard) {
      setConfirmDiscard(true);
      return true;
    }
    return false;
  };

  const hasScrolledBody = (target: EventTarget | null): boolean => {
    const body = bodyRef.current;
    if (!body || !(target instanceof HTMLElement)) return false;
    if (!body.contains(target)) return false;
    let cur: HTMLElement | null = target;
    while (cur) {
      if (cur.scrollTop > 0) return true;
      if (cur === body) break;
      cur = cur.parentElement;
    }
    return false;
  };

  const handleTouchStart = (event: TouchEvent<HTMLElement>) => {
    if (hasScrolledBody(event.target)) {
      touchStartYRef.current = null;
      swipeEligibleRef.current = false;
      return;
    }
    touchStartYRef.current = event.touches[0]?.clientY ?? null;
    swipeEligibleRef.current = true;
  };

  const handleTouchEnd = (event: TouchEvent<HTMLElement>) => {
    const startY = touchStartYRef.current;
    const eligible = swipeEligibleRef.current;
    touchStartYRef.current = null;
    swipeEligibleRef.current = false;
    if (!eligible || startY === null) return;
    if (hasScrolledBody(event.target)) return;
    const endY = event.changedTouches[0]?.clientY;
    if (endY !== undefined && endY - startY > 72) {
      requestClose();
    }
  };

  const saveLabel =
    target === 'newPage'
      ? t('androidShareSaveNew')
      : target === 'currentPage'
        ? t('androidShareSaveCurrent')
        : t('androidShareSaveJournal');

  const hasFailedSummary = summaryItems.some((item) => !item.ok);

  // An extension's share action takes the share (docs/EXTENSIONS.md "Items of the UI"): its
  // command gets what is shared, as edited here, and the dialog closes without saving anything.
  const takeShare = async (item: ExtensionContributionDto) => {
    await runContribution(item, {
      shared: {
        text: noteText,
        title: pageTitle.trim() || initTitle,
        incoming: true,
      },
    });
    onClose();
  };

  // (In the body, where the dialogs are: what is shared while one is open comes over it.)
  return (
    <Modal
      open
      onClose={onClose}
      onEscape={handleEscape}
      onBack={() => {
        requestClose();
        return true;
      }}
      dismissOnBackdrop={!saving}
      bare
      backdropClassName="as-scrim"
      backdropTestId="android-share-scrim"
      className="as-sheet"
      ariaLabelledBy={titleId}
      testId="android-share-sheet"
      dialogData={{ 'data-mode': mode }}
      dialogRef={sheetRef}
      initialFocus="none"
      onTouchStart={handleTouchStart}
      onTouchEnd={handleTouchEnd}
    >
        <span className="mobile-sheet-handle" aria-hidden="true" />

        <header className="as-sheet__head">
          <div className="as-sheet__title-wrap">
            <h2 id={titleId} className="as-sheet__title">
              {mode === 'review' ? t('androidShareTitle') : t('androidShareInboxTitle')}
            </h2>
            {mode === 'review' && (payload?.sourceApp || queueTotal > 1) ? (
              <span className="as-sheet__source">
                {payload?.sourceApp ? t('androidShareFrom', { app: payload.sourceApp }) : null}
                {payload?.sourceApp && queueTotal > 1 ? ' · ' : null}
                {queueTotal > 1 ? (
                  <span aria-live="polite" data-testid="android-share-queue">
                    {t('androidShareQueue', { index: queueIndex, total: queueTotal })}
                  </span>
                ) : null}
              </span>
            ) : null}
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={18} />}
            data-testid="android-share-close"
            onClick={requestClose}
          />
        </header>

        <div ref={bodyRef} className="as-sheet__body">
          {mode === 'review' ? (
            <>
              <SegmentedControl<AndroidShareTarget>
                role="radiogroup"
                ariaLabel={t('androidShareTargetLabel')}
                testIdPrefix="android-share-target"
                block
                value={target}
                onChange={(next) => setTarget(next)}
                options={[
                  { value: 'journal', label: t('androidShareTargetJournal') },
                  { value: 'newPage', label: t('androidShareTargetNew') },
                  {
                    value: 'currentPage',
                    label: t('androidShareTargetCurrent'),
                    disabled: !currentPageTitle,
                    title: currentPageTitle ? undefined : t('androidShareTargetCurrentNone'),
                  },
                ]}
              />

              <span className="as-target-hint">
                {target === 'currentPage' && currentPageTitle
                  ? t('androidShareTargetCurrentHint', { title: currentPageTitle })
                  : target === 'journal'
                    ? todayLabel
                    : null}
              </span>

              {target === 'newPage' ? (
                <input
                  type="text"
                  className="b-field"
                  aria-label={t('androidShareTitleLabel')}
                  placeholder={t('androidShareTitlePlaceholder')}
                  value={pageTitle}
                  data-testid="android-share-title-input"
                  onChange={(e) => setPageTitle(e.target.value)}
                />
              ) : null}

              {detectedLink.url ? (
                <div className="as-link" data-testid="android-share-link">
                  <Link2 size={18} aria-hidden="true" />
                  <div className="as-link__body">
                    <span className="as-link__title">
                      {payload?.subject?.trim() || detectedLink.url}
                    </span>
                    <span className="as-link__host">{detectedLink.host || detectedLink.url}</span>
                  </div>
                </div>
              ) : null}

              <textarea
                className="b-field as-note"
                rows={4}
                aria-label={t('androidShareNoteLabel')}
                placeholder={t('androidShareNotePlaceholder')}
                value={noteText}
                data-testid="android-share-text"
                onChange={(e) => setNoteText(e.target.value)}
              />

              {files.length > 0 ? (
                <div>
                  <span className="as-target-hint">
                    {t('androidShareAttachmentCount', { count: files.length })}
                  </span>
                  <ul
                    className="as-attachments"
                    // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise
                    role="list"
                    data-testid="android-share-attachments"
                  >
                    {files.map((file, idx) => {
                      const label = file.name || file.path || `file-${idx + 1}`;
                      const isImage =
                        Boolean(file.mime?.startsWith('image/')) ||
                        /\.(png|jpe?g|webp|gif)$/i.test(label);
                      const rawPath = file.path?.trim() ?? '';
                      const isUnsafeSharePath =
                        rawPath.startsWith('/') ||
                        /^[A-Za-z]:[\\/]/.test(rawPath) ||
                        rawPath.startsWith('file://') ||
                        rawPath.includes('/share-in/') ||
                        rawPath.includes('\\share-in\\');
                      const previewUrl =
                        isImage && rawPath
                          ? /^(?:data:|blob:|https?:|asset:)/i.test(rawPath)
                            ? rawPath
                            : isUnsafeSharePath
                              ? null
                              : resolveVaultAssetUrl(vaultPath ?? '', rawPath) ?? null
                          : null;
                      return (
                        <li
                          key={`${label}-${idx}`}
                          className="as-attachment"
                          data-testid={`android-share-attachment-${idx}`}
                        >
                          {previewUrl ? (
                            <img src={previewUrl} alt={label} />
                          ) : (
                            <div className="as-attachment__file">
                              {isImage ? (
                                <ImageIcon size={18} aria-hidden="true" />
                              ) : (
                                <FileText size={18} aria-hidden="true" />
                              )}
                              <span className="as-attachment__name">{label}</span>
                            </div>
                          )}
                          <button
                            type="button"
                            className="as-attachment__remove"
                            aria-label={t('androidShareRemoveAttachment', { name: label })}
                            data-testid={`android-share-attachment-remove-${idx}`}
                            onClick={() =>
                              setFiles((prev) => prev.filter((_, i) => i !== idx))
                            }
                          >
                            <X size={12} aria-hidden="true" />
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              ) : null}

              {skippedFiles.map((file, idx) => (
                <div key={`skip-${idx}`} className="sp-warn-note" role="status">
                  {file.error === 'tooLarge'
                    ? t('androidShareTooLarge', { name: file.name || 'file' })
                    : t('androidShareUnsupported')}
                </div>
              ))}

              {error ? (
                <div
                  className="sp-inline-error"
                  role="alert"
                  data-testid="android-share-error"
                >
                  <AlertCircle size={14} aria-hidden="true" />
                  <span>{t('androidShareSaveFailed', { error })}</span>
                </div>
              ) : null}

              {shareItems.length > 0 ? (
                <div
                  className="ext-share-actions"
                  role="group"
                  aria-label={t('extSlotMenuGroup')}
                  data-testid="ext-contrib-share"
                >
                  {shareItems.map((item) => (
                    <Button
                      key={contributionKey(item)}
                      variant="secondary"
                      icon={<ContributionIcon name={item.icon} size={16} />}
                      disabled={saving || shareBusyKey !== null}
                      loading={shareBusyKey === contributionKey(item)}
                      title={t('extSlotItemAria', { title: item.label, name: item.extensionTitle })}
                      data-testid={`ext-contrib-share-${item.id}`}
                      onClick={() => void takeShare(item)}
                    >
                      {item.label}
                    </Button>
                  ))}
                </div>
              ) : null}
            </>
          ) : (
            // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise
            <ul className="as-inbox" role="list">
              {summaryItems.map((item, idx) => (
                <li
                  key={item.id}
                  className="as-inbox__item"
                  data-status={item.ok ? 'ok' : 'failed'}
                  data-testid={`android-share-inbox-item-${idx}`}
                >
                  {item.kind === 'task' ? (
                    <ListChecks size={18} aria-hidden="true" />
                  ) : item.kind === 'automation' ? (
                    <Workflow size={18} aria-hidden="true" />
                  ) : (
                    <StickyNote size={18} aria-hidden="true" />
                  )}
                  <span className="as-link__title">{item.text}</span>
                  <span>
                    {item.ok ? (
                      <>
                        <Check size={14} aria-hidden="true" /> {t('androidShareInboxItemOk')}
                      </>
                    ) : (
                      <>
                        <AlertCircle size={14} aria-hidden="true" />{' '}
                        {t('androidShareInboxItemFailed', {
                          error: item.error || 'error',
                        })}
                      </>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>

        <footer className="as-sheet__foot">
          {mode === 'review' ? (
            confirmDiscard ? (
              <InlineConfirm
                prompt={t('commonDiscardPrompt')}
                confirmLabel={t('commonDiscard')}
                cancelLabel={t('commonKeepEditing')}
                busy={saving}
                testId="android-share-discard-confirm"
                onConfirm={onClose}
                onCancel={() => setConfirmDiscard(false)}
              />
            ) : (
              <>
                <Button
                  variant="ghost"
                  data-testid="android-share-cancel"
                  onClick={requestClose}
                >
                  {t('cancel')}
                </Button>
                <Button
                  variant="primary"
                  disabled={!canSave}
                  loading={saving}
                  data-testid="android-share-save"
                  onClick={() =>
                    void onSave({
                      target,
                      title: pageTitle.trim() || t('androidShareTitlePlaceholder'),
                      text: noteText,
                      url: detectedLink.url,
                      files,
                    })
                  }
                >
                  {saving ? t('androidShareSaving') : saveLabel}
                </Button>
              </>
            )
          ) : (
            <>
              {hasFailedSummary && onRetryFailed ? (
                <Button
                  variant="secondary"
                  data-testid="android-share-inbox-retry"
                  onClick={() => void onRetryFailed()}
                >
                  {t('androidShareInboxRetry')}
                </Button>
              ) : null}
              <Button variant="primary" onClick={onClose}>
                {t('close')}
              </Button>
            </>
          )}
        </footer>
    </Modal>
  );
}
