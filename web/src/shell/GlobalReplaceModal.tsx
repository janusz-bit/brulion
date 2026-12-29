import { AlertCircle, CaseSensitive, FileText, Regex, Replace, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, Kbd, Modal, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, type ReplacePreviewResult, type RpcParams } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import '@/styles/views/GlobalReplaceModal.css';
import { applyReplaceInNotebook } from './replaceActions';
import { useViewport } from './useViewport';

const EMPTY_PREVIEW: ReplacePreviewResult = { totalMatches: 0, files: [] };

/** What the question asks about, as it stood when it was asked: exactly this is applied. */
interface ReplaceQuestion {
  params: RpcParams<'replace.apply'>;
  occurrences: number;
  pages: number;
}

/** "Replace in the notebook?" with the counts; Cancel has the focus. */
function ReplaceQuestionDialog({
  question,
  applying,
  onCancel,
  onConfirm,
}: {
  question: ReplaceQuestion | null;
  applying: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { t, tp } = useI18n();
  const cancelRef = useRef<HTMLButtonElement>(null);
  const asked = question !== null;

  useEffect(() => {
    if (asked) cancelRef.current?.focus();
  }, [asked]);

  return (
    <Modal
      open={asked}
      onClose={() => {
        if (!applying) onCancel();
      }}
      ariaLabel={t('replaceConfirmTitle')}
      role="alertdialog"
    >
      {question ? (
        <div data-testid="replace-confirm">
          <header className="modal-header">
            <div className="modal-header__title-group">
              <Replace size={18} className="modal-header__icon" aria-hidden="true" />
              <h2 className="modal-header__title">{t('replaceConfirmTitle')}</h2>
            </div>
          </header>
          <div className="replace-confirm__body">
            <p data-testid="replace-confirm-counts">
              {t('replaceConfirmCounts', {
                occurrences: tp('replaceOccurrencesCount', question.occurrences),
                pages: tp('replacePagesCount', question.pages),
              })}
            </p>
            <p className="replace-confirm__texts">
              {question.params.replace
                ? t('replaceConfirmWith', {
                    find: question.params.find,
                    replace: question.params.replace,
                  })
                : t('replaceConfirmRemove', { find: question.params.find })}
            </p>
            <p className="replace-confirm__note">{t('replaceConfirmUndo')}</p>
          </div>
          <footer className="git-wizard__footer">
            <Button
              ref={cancelRef}
              variant="secondary"
              disabled={applying}
              data-testid="replace-confirm-cancel"
              onClick={onCancel}
            >
              {t('cancel')}
            </Button>
            <Button
              variant="primary"
              loading={applying}
              data-testid="replace-confirm-btn"
              onClick={onConfirm}
            >
              {t('replaceOneBtn')}
            </Button>
          </footer>
        </div>
      ) : null}
    </Modal>
  );
}

export function GlobalReplaceModal() {
  const { t, tp } = useI18n();
  const viewport = useViewport();
  const hideKeyboardHints = viewport.mode === 'phone' || viewport.usesPill;
  const open = useAppStore((s) => s.globalReplaceOpen);
  const setOpen = useAppStore((s) => s.setGlobalReplaceOpen);
  const previewReplace = useAppStore((s) => s.previewReplace);

  const [find, setFind] = useState('');
  const [replace, setReplace] = useState('');
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [regex, setRegex] = useState(false);
  const [preview, setPreview] = useState<ReplacePreviewResult>(EMPTY_PREVIEW);
  const [excludedIds, setExcludedIds] = useState<Set<string>>(() => new Set());
  const [loading, setLoading] = useState(false);
  const [applying, setApplying] = useState(false);
  // The state is known after the next drawing only: a second press can come before it.
  const applyingRef = useRef(false);
  const [question, setQuestion] = useState<ReplaceQuestion | null>(null);
  const [refreshes, setRefreshes] = useState(0);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const findInputRef = useRef<HTMLInputElement>(null);
  const previews = useLatestWins();

  useEffect(() => {
    if (!open) {
      setQuestion(null);
      return undefined;
    }
    document.documentElement.dataset.replaceModalOpen = 'true';
    setErrorMsg(null);
    const rafId = requestAnimationFrame(() => findInputRef.current?.focus());
    return () => {
      cancelAnimationFrame(rafId);
      delete document.documentElement.dataset.replaceModalOpen;
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;

    if (find.length === 0) {
      previews.invalidate();
      setPreview(EMPTY_PREVIEW);
      setExcludedIds(new Set());
      setErrorMsg(null);
      setLoading(false);
      return;
    }

    const ticket = previews.begin();
    setLoading(true);
    setErrorMsg(null);

    const timer = window.setTimeout(() => {
      void previewReplace({ find, replace, caseSensitive, regex })
        .then((res) => {
          if (!ticket.isCurrent()) return;
          setPreview(res);
          setExcludedIds((prev) => {
            const validIds = new Set(res.files.map((f) => f.pageId));
            const next = new Set<string>();
            for (const id of prev) {
              if (validIds.has(id)) next.add(id);
            }
            return next;
          });
          setLoading(false);
        })
        .catch((err: unknown) => {
          if (!ticket.isCurrent()) return;
          setPreview(EMPTY_PREVIEW);
          setErrorMsg(normalizeRpcError(err).message);
          setLoading(false);
        });
    }, 100);

    return () => {
      window.clearTimeout(timer);
    };
  }, [open, find, replace, caseSensitive, regex, refreshes, previewReplace, previews]);

  const selectedPageIds = useMemo(
    () => preview.files.filter((f) => !excludedIds.has(f.pageId)).map((f) => f.pageId),
    [preview.files, excludedIds],
  );

  const selectedMatchesCount = useMemo(
    () =>
      preview.files
        .filter((f) => !excludedIds.has(f.pageId))
        .reduce((sum, f) => sum + f.count, 0),
    [preview.files, excludedIds],
  );

  const allSelected = preview.files.length > 0 && excludedIds.size === 0;

  const togglePage = (pageId: string) => {
    setExcludedIds((prev) => {
      const next = new Set(prev);
      if (next.has(pageId)) {
        next.delete(pageId);
      } else {
        next.add(pageId);
      }
      return next;
    });
  };

  const toggleSelectAll = () => {
    if (allSelected) {
      setExcludedIds(new Set(preview.files.map((f) => f.pageId)));
    } else {
      setExcludedIds(new Set());
    }
  };

  const canApply =
    find.length > 0 && selectedPageIds.length > 0 && !loading && !applying && !errorMsg;

  const askToApply = () => {
    if (!canApply) return;
    const selected = preview.files.filter((f) => !excludedIds.has(f.pageId));
    setQuestion({
      params: {
        find,
        replace,
        caseSensitive,
        regex,
        pageIds: selected.map((f) => f.pageId),
        expectedHashes: Object.fromEntries(selected.map((f) => [f.pageId, f.hash])),
      },
      occurrences: selectedMatchesCount,
      pages: selected.length,
    });
  };

  const handleApply = async () => {
    if (!question || applyingRef.current) return;
    applyingRef.current = true;
    setApplying(true);
    // The matches left, with the ticks as they are; also after an undo.
    const showMatchesAgain = () => setRefreshes((n) => n + 1);
    try {
      await applyReplaceInNotebook(question.params, showMatchesAgain);
      showMatchesAgain();
    } catch (err) {
      setErrorMsg(normalizeRpcError(err).message);
    } finally {
      applyingRef.current = false;
      setQuestion(null);
      setApplying(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('replaceTitle')}
      className="b-modal--wide"
    >
      <div className="replace-modal" data-testid="global-replace-modal">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <Replace size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('replaceTitle')}</h2>
            {!hideKeyboardHints ? <Kbd>Ctrl+Shift+H</Kbd> : null}
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={() => setOpen(false)}
          />
        </header>

        <div className="replace-controls">
          <div className="replace-input-row">
            <div className="replace-input-wrap">
              <Search size={15} className="replace-input-icon" aria-hidden="true" />
              <input
                ref={findInputRef}
                type="text"
                className="b-field replace-field"
                aria-label={t('replaceFindPlaceholder')}
                placeholder={t('replaceFindPlaceholder')}
                value={find}
                onChange={(e) => setFind(e.target.value)}
              />
            </div>

            <div className="replace-toggles">
              <Button
                variant="icon"
                aria-label={t('replaceCaseSensitive')}
                title={t('replaceCaseSensitive')}
                aria-pressed={caseSensitive}
                data-testid="replace-toggle-case"
                onClick={() => setCaseSensitive((v) => !v)}
                icon={<CaseSensitive size={16} />}
              />
              <Button
                variant="icon"
                aria-label={t('replaceRegex')}
                title={t('replaceRegex')}
                aria-pressed={regex}
                data-testid="replace-toggle-regex"
                onClick={() => setRegex((v) => !v)}
                icon={<Regex size={16} />}
              />
            </div>
          </div>

          <div className="replace-input-row">
            <div className="replace-input-wrap">
              <Replace size={15} className="replace-input-icon" aria-hidden="true" />
              <input
                type="text"
                className="b-field replace-field"
                aria-label={t('replaceWithPlaceholder')}
                placeholder={t('replaceWithPlaceholder')}
                value={replace}
                onChange={(e) => setReplace(e.target.value)}
              />
            </div>
          </div>

          {errorMsg ? (
            <div className="replace-error" role="alert" data-testid="replace-error">
              <AlertCircle size={15} aria-hidden="true" />
              <span>{errorMsg}</span>
            </div>
          ) : null}
        </div>

        {preview.files.length > 0 ? (
          <div className="replace-summary-bar" data-testid="replace-summary-bar">
            <div className="replace-summary-bar__left">
              <Badge kind="accent">
                {t('replaceSummary', {
                  matches: tp('replaceMatchesCount', preview.totalMatches),
                  pages: tp('replacePagesCount', preview.files.length),
                })}
              </Badge>
              <span className="voice-meta replace-summary-bar__selected">
                {tp('replaceSelectedPages', preview.files.length, { selected: selectedPageIds.length })}
              </span>
            </div>
            <Button variant="ghost" size="sm" onClick={toggleSelectAll}>
              {allSelected ? t('replaceDeselectAll') : t('replaceSelectAll')}
            </Button>
          </div>
        ) : null}

        <div className="replace-results" data-testid="replace-results">
          {loading ? (
            <div className="replace-empty">
              <Spinner size={18} />
            </div>
          ) : find.length === 0 ? (
            <div className="replace-empty">{t('replacePromptEmpty')}</div>
          ) : errorMsg ? null : preview.files.length === 0 ? (
            <div className="replace-empty">{t('replaceNoMatches', { query: find })}</div>
          ) : (
            preview.files.map((file) => {
              const isSelected = !excludedIds.has(file.pageId);
              return (
                <section
                  key={file.pageId}
                  className={`replace-file-card ${!isSelected ? 'replace-file-card--excluded' : ''}`.trim()}
                  data-testid={`replace-file-${file.pageId}`}
                >
                  <label className="replace-file-card__head">
                    <span className="replace-file-card__left">
                      <input
                        type="checkbox"
                        className="replace-checkbox"
                        checked={isSelected}
                        aria-label={t('replacePageCheckboxAria', { title: file.pageTitle })}
                        onChange={() => togglePage(file.pageId)}
                      />
                      <FileText size={14} className="replace-file-card__icon" aria-hidden="true" />
                      <span className="replace-file-card__title">{file.pageTitle}</span>
                    </span>
                    <Badge kind={isSelected ? 'accent' : 'neutral'}>{file.count}</Badge>
                  </label>

                  <div className="replace-file-card__samples">
                    {file.samples.map((sample, idx) => (
                      <div key={`${file.pageId}-${sample.line}-${idx}`} className="replace-sample">
                        <div className="replace-diff-line replace-diff-line--before">
                          <span className="replace-diff-line__num voice-meta">L{sample.line}</span>
                          <span className="replace-diff-line__sign voice-meta" aria-hidden="true">
                            −
                          </span>
                          <span className="replace-diff-line__text">{sample.before}</span>
                        </div>
                        <div className="replace-diff-line replace-diff-line--after">
                          <span className="replace-diff-line__num voice-meta">L{sample.line}</span>
                          <span className="replace-diff-line__sign voice-meta" aria-hidden="true">
                            +
                          </span>
                          <span className="replace-diff-line__text">{sample.after}</span>
                        </div>
                      </div>
                    ))}
                  </div>
                </section>
              );
            })
          )}
        </div>

        <footer className="replace-footer">
          {!hideKeyboardHints ? (
            <span className="replace-footer__hint">
              <Kbd>Esc</Kbd> {t('paletteFooterClose')}
            </span>
          ) : (
            <span />
          )}
          <div className="replace-footer__actions">
            <Button variant="secondary" onClick={() => setOpen(false)}>
              {t('close')}
            </Button>
            <Button
              variant="primary"
              disabled={!canApply}
              data-testid="replace-apply-btn"
              onClick={askToApply}
            >
              {t('replaceApplyButton')}
              {selectedMatchesCount > 0 ? ` (${selectedMatchesCount})` : ''}
            </Button>
          </div>
        </footer>
      </div>

      <ReplaceQuestionDialog
        question={question}
        applying={applying}
        onCancel={() => setQuestion(null)}
        onConfirm={() => void handleApply()}
      />
    </Modal>
  );
}
