import { AlertCircle, RefreshCw, Sparkles, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Chip, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  isWasmRuntime,
  isWritingErrorCode,
  type AiWritingMode,
  type WritingErrorCode,
  type WritingDiffChangeDto,
} from '@/rpc';
import { isAiConfigConfigured, useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { InlineConfirm } from '@/views/SettingsM7Primitives';
import { useDialogText } from './dialogText';

const PRESET_IDS = ['shorter', 'clearer', 'grammar', 'formal', 'casual', 'translate'] as const;
type PresetId = (typeof PRESET_IDS)[number];

const TARGET_LANGUAGES = [
  { code: 'English', label: 'English' },
  { code: 'Polish', label: 'Polski' },
  { code: 'German', label: 'Deutsch' },
  { code: 'French', label: 'Français' },
  { code: 'Spanish', label: 'Español' },
];

/** Where `joined`, the text with a continuation as Rust joined it, differs from `text`. */
function addedPart(text: string, joined: string): { before: string; text: string; after: string } {
  const most = Math.min(text.length, joined.length);
  let start = 0;
  while (start < most && text[start] === joined[start]) start += 1;
  let end = 0;
  while (end < most - start && text[text.length - 1 - end] === joined[joined.length - 1 - end]) end += 1;
  return {
    before: joined.slice(0, start),
    text: joined.slice(start, joined.length - end),
    after: joined.slice(joined.length - end),
  };
}

export function WritingDialog() {
  const { t } = useI18n();
  const writingDialog = useAppStore((s) => s.writingDialog);
  const closeWritingDialog = useAppStore((s) => s.closeWritingDialog);
  const runWritingAssistant = useAppStore((s) => s.runWritingAssistant);
  const aiConfig = useAppStore((s) => s.aiConfig);
  const aiConfigLoading = useAppStore((s) => s.aiConfigLoading);
  const aiConfigHydrated = useAppStore((s) => s.aiConfigHydrated);
  const loadAiConfig = useAppStore((s) => s.loadAiConfig);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);

  const [mode, setMode] = useState<AiWritingMode>('rewrite');
  const [preset, setPreset] = useState<PresetId | null>(null);
  const [targetLanguage, setTargetLanguage] = useState('English');
  const [instruction, setInstruction] = useState('');
  const [viewMode, setViewMode] = useState<'diff' | 'result'>('diff');
  const [status, setStatus] = useState<'idle' | 'streaming' | 'done' | 'error'>('idle');
  const [resultText, setResultText] = useState('');
  // What made the suggestion: "Replace" and "Insert below" and the preview follow it, not the
  // action chosen since.
  const [resultMode, setResultMode] = useState<AiWritingMode>('rewrite');
  // What "Replace" writes, worked out in Rust from the text and the result.
  const [replacementText, setReplacementText] = useState('');
  const [cutOff, setCutOff] = useState(false);
  const [changes, setChanges] = useState<WritingDiffChangeDto[]>([]);
  const [errorMessage, setErrorMessage] = useState('');
  const [liveAnnounce, setLiveAnnounce] = useState('');

  const generations = useLatestWins();
  const retryBtnRef = useRef<HTMLButtonElement | null>(null);
  const instructionRef = useRef<HTMLTextAreaElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);

  const open = Boolean(writingDialog?.open);
  const sourceText = writingDialog?.sourceText ?? '';
  const isEmptySource = sourceText.trim().length === 0;
  // What "Replace" adds for a continuation, with the blank or the line break Rust put before it.
  const added = useMemo(() => addedPart(sourceText, replacementText), [sourceText, replacementText]);

  const isAiConfigPending =
    aiConfigLoading ||
    ((isTauriRuntime() || isWasmRuntime()) && !aiConfigHydrated && aiConfig.provider === 'none');
  const isAiConfigured = useMemo(() => isAiConfigConfigured(aiConfig), [aiConfig]);

  useEffect(() => {
    if (!open || aiConfigHydrated || aiConfigLoading) return;
    if (!isTauriRuntime() && !isWasmRuntime()) return;
    void loadAiConfig().catch(() => {});
  }, [open, aiConfigHydrated, aiConfigLoading, loadAiConfig]);

  // Ends the request in flight (the browser edition's) — a stop, a close, another block.
  const abortRequest = () => {
    abortRef.current?.abort();
    abortRef.current = null;
  };
  useEffect(() => abortRequest, []);

  // A dialog that is closed keeps nothing (a lock closes it over a text that is a secret), and
  // every opening of it starts from nothing: `writingDialog` is a new object for each
  // (another block with the very same text included), so neither a running answer nor a
  // suggestion goes over to it.
  useEffect(() => {
    abortRequest();
    generations.invalidate();
    setMode('rewrite');
    setPreset(null);
    setInstruction('');
    setViewMode('diff');
    setStatus('idle');
    setResultText('');
    setReplacementText('');
    setResultMode('rewrite');
    setCutOff(false);
    setChanges([]);
    setErrorMessage('');
    setLiveAnnounce('');
    setConfirmDiscard(false);
  }, [generations, open, writingDialog]);

  // After an error the retry button takes the focus. It is disabled while the answer streams, so
  // the focus is asked for once the error is on screen and the button is enabled again.
  useEffect(() => {
    if (status === 'error') retryBtnRef.current?.focus();
  }, [status]);

  // Work that would be lost by closing: an instruction typed, or a suggestion not yet used.
  const hasInstruction = instruction.trim().length > 0;
  // A result stays unused until "Replace" / "Insert below" use it or a new answer replaces it
  // (a run that fails or is stopped keeps it), whatever the status is meanwhile.
  const hasUnusedResult = resultText.length > 0;
  const hasWork = hasInstruction || hasUnusedResult;
  const isPutAside = useDialogText(() => (open ? [instruction, resultText] : []));

  /**
   * Every way out except "Replace" and "Insert below". An answer that is coming is stopped first;
   * work that would be lost is asked about, and a second attempt never gets past the question
   * (only its own buttons, and Esc back to the work, answer it).
   */
  const requestClose = () => {
    if (status === 'streaming') {
      handleStop();
      return;
    }
    if (confirmDiscard) return;
    if (hasWork) {
      setConfirmDiscard(true);
      return;
    }
    closeWritingDialog();
  };

  const keepWorking = () => {
    setConfirmDiscard(false);
    window.requestAnimationFrame(() => instructionRef.current?.focus());
  };

  const handleGenerate = async (overridePreset?: PresetId | null, overrideMode?: AiWritingMode) => {
    if (!writingDialog || isEmptySource || status === 'streaming') return;
    const activeMode = overrideMode ?? mode;
    const activePreset = overridePreset !== undefined ? overridePreset : preset;
    const ticket = generations.begin();
    abortRequest();
    const controller = new AbortController();
    abortRef.current = controller;
    setStatus('streaming');
    setConfirmDiscard(false);
    setErrorMessage('');
    setLiveAnnounce('');

    try {
      const response = await runWritingAssistant(
        {
          action: activeMode,
          text: sourceText,
          page: writingDialog.pageContext,
          preset: activeMode === 'rewrite' && activePreset ? activePreset : undefined,
          instruction: instruction.trim() || undefined,
          targetLanguage: activePreset === 'translate' ? targetLanguage : undefined,
          inline: writingDialog.scope === 'selection',
        },
        { signal: controller.signal },
      );
      if (!ticket.isCurrent()) return;
      if (!response.ok && response.error === 'aborted') {
        // Stopped, not failed: what was there before stays, no error.
        setStatus(resultText ? 'done' : 'idle');
        return;
      }
      if (!response.ok) {
        setStatus('error');
        setErrorMessage(
          !response.configured || response.error === 'not_configured'
            ? t('writingNotConfigured')
            : t('writingErrorGeneric', {
                message: isWritingErrorCode(response.error)
                  ? errorCodeText(response.error)
                  : (response.error ?? ''),
              }),
        );
        return;
      }
      if (!response.result.trim() && activeMode !== 'continue') {
        // A rewrite or a summary with nothing in it is no answer (a continuation with nothing
        // to add is one: the window says so).
        setStatus('error');
        setErrorMessage(t('writingErrorGeneric', { message: errorCodeText('empty_answer') }));
        return;
      }
      setResultText(response.result);
      setReplacementText(response.replacement);
      setResultMode(activeMode);
      setCutOff(Boolean(response.cutOff));
      setChanges(response.diff);
      setStatus('done');
      setLiveAnnounce(t('writingDoneAnnounce'));
    } catch (err) {
      if (!ticket.isCurrent()) return;
      const msg = err instanceof Error ? err.message : String(err);
      setStatus('error');
      setErrorMessage(t('writingErrorGeneric', { message: msg }));
    }
  };

  const handleStop = () => {
    generations.invalidate();
    abortRequest();
    setStatus(resultText ? 'done' : 'idle');
    // What was pressed (a style, "Generate") is disabled or gone now and the focus fell to
    // <body>: bring it back to the instruction field unless it is still inside the dialog.
    window.requestAnimationFrame(() => {
      const root = rootRef.current;
      if (root && !root.contains(document.activeElement)) {
        instructionRef.current?.focus();
      }
    });
  };

  const errorCodeText = (code: WritingErrorCode): string => {
    switch (code) {
      case 'not_configured':
        return t('writingNotConfigured');
      case 'not_available':
        return t('writingErrNotAvailable');
      case 'notebook_not_open':
        return t('writingErrNotebookNotOpen');
      case 'provider_no_answer':
        return t('writingErrProviderNoAnswer');
      case 'empty_answer':
        return t('writingErrEmptyAnswer');
      case 'refused':
        return t('writingErrRefused');
      case 'timeout':
        return t('writingErrTimeout');
      case 'aborted':
        return t('writingErrAborted');
    }
  };

  const handleOpenAiSettings = () => {
    closeWritingDialog();
    void openSettingsSection('ai');
  };

  if (!open || !writingDialog || isPutAside) return null;

  const presetLabel = (id: PresetId): string => {
    switch (id) {
      case 'shorter':
        return t('writingPresetShorter');
      case 'clearer':
        return t('writingPresetClearer');
      case 'grammar':
        return t('writingPresetGrammar');
      case 'formal':
        return t('writingPresetFormal');
      case 'casual':
        return t('writingPresetCasual');
      case 'translate':
        return t('writingPresetTranslate');
    }
  };

  // A suggestion can be used while no run is coming — also beside the error of a later run.
  const hasResult = status !== 'streaming' && resultText.length > 0;
  const showDiffToggle = resultMode !== 'summarize' && hasResult && status === 'done';

  // A continuation that had nothing to add: said, with nothing to press.
  const nothingToAdd = status === 'done' && resultText.length === 0;

  return (
    <Modal
      open={open}
      onClose={requestClose}
      onEscape={() => {
        // Esc stops an answer that is streaming first; in the question it goes back to the work.
        if (status === 'streaming') {
          handleStop();
          return true;
        }
        if (confirmDiscard) {
          keepWorking();
          return true;
        }
        return false;
      }}
      ariaLabel={t('writingTitle')}
      className="b-modal--writing"
    >
      <div ref={rootRef} className="writing-dialog" data-testid="writing-dialog">
        <div className="modal-header">
          <div className="writing-dialog__head-meta">
            <Sparkles size={18} className="eo-menu__icon--agent" aria-hidden="true" />
            <h2 className="modal-title">{t('writingTitle')}</h2>
            <span className="writing-dialog__scope" data-testid="writing-scope">
              {writingDialog.scope === 'selection'
                ? t('writingScopeSelection')
                : t('writingScopeBlock')}
            </span>
            {status === 'streaming' ? (
              <Spinner size={14} className="writing-dialog__spinner" />
            ) : null}
          </div>
          <Button
            variant="ghost"
            size="sm"
            aria-label={t('close')}
            data-testid="writing-close"
            onClick={requestClose}
          >
            <X size={16} />
          </Button>
        </div>

        <div className="writing-dialog__body" data-testid="writing-body">
          {isAiConfigPending ? (
            <div
              className="shell-lazy-fallback"
              data-testid="writing-config-loading"
              role="status"
            >
              <Spinner size={18} label={t('loading')} />
            </div>
          ) : !isAiConfigured ? (
            <div data-testid="writing-not-configured">
              <EmptyState
                message={t('writingNotConfigured')}
                action={
                  <Button
                    variant="secondary"
                    data-testid="writing-open-settings"
                    onClick={handleOpenAiSettings}
                  >
                    {t('writingOpenSettings')}
                  </Button>
                }
              />
            </div>
          ) : (
            <>
              <SegmentedControl<AiWritingMode>
                ariaLabel={t('writingActionAria')}
                data-testid="writing-action"
                testIdPrefix="writing-action"
                value={mode}
                onChange={(next) => {
                  setMode(next);
                  if (next !== 'rewrite') {
                    setPreset(null);
                  }
                }}
                options={[
                  { value: 'rewrite', label: t('writingActionRewrite'), disabled: isEmptySource },
                  { value: 'continue', label: t('writingActionContinue'), disabled: isEmptySource },
                  {
                    value: 'summarize',
                    label: t('writingActionSummarize'),
                    disabled: isEmptySource,
                  },
                ]}
              />

              {mode === 'rewrite' ? (
                <>
                  <div
                    className="writing-dialog__presets"
                    role="group"
                    data-testid="writing-presets"
                    aria-label={t('writingPresetsAria')}
                  >
                    {PRESET_IDS.map((id) => (
                      <Chip
                        key={id}
                        kind={preset === id ? 'tag' : 'neutral'}
                        ariaPressed={preset === id}
                        data-testid={`writing-preset-${id}`}
                        onClick={
                          isEmptySource || status === 'streaming'
                            ? undefined
                            : () => {
                                const next = preset === id ? null : id;
                                setPreset(next);
                                if (next && next !== 'translate') {
                                  void handleGenerate(next, 'rewrite');
                                }
                              }
                        }
                      >
                        {presetLabel(id)}
                      </Chip>
                    ))}
                  </div>

                  {preset === 'translate' ? (
                    <div className="writing-dialog__lang">
                      <label htmlFor="writing-translate-select" className="writing-dialog__lang-label">
                        {t('writingTranslateLangLabel')}
                      </label>
                      <select
                        id="writing-translate-select"
                        className="b-field"
                        value={targetLanguage}
                        data-testid="writing-translate-lang"
                        onChange={(e) => setTargetLanguage(e.target.value)}
                      >
                        {TARGET_LANGUAGES.map((lang) => (
                          <option key={lang.code} value={lang.code}>
                            {lang.label}
                          </option>
                        ))}
                      </select>
                    </div>
                  ) : null}
                </>
              ) : null}

              <div className="writing-dialog__instruction-row">
                <textarea
                  className="b-field writing-dialog__instruction"
                  rows={2}
                  value={instruction}
                  disabled={isEmptySource}
                  placeholder={t('writingInstructionPlaceholder')}
                  aria-label={t('writingInstructionLabel')}
                  data-testid="writing-instruction"
                  ref={instructionRef}
                  onChange={(e) => setInstruction(e.target.value)}
                  onKeyDown={(e) => {
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                      e.preventDefault();
                      if (status !== 'streaming') {
                        void handleGenerate();
                      }
                    }
                  }}
                />
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={isEmptySource || status === 'streaming'}
                  data-testid="writing-generate"
                  onClick={() => void handleGenerate()}
                >
                  {t('writingGenerate')}
                </Button>
              </div>

              <div
                className="writing-dialog__preview"
                role="region"
                aria-label={t('writingPreviewAria')}
                aria-busy={status === 'streaming'}
                aria-live="off"
                data-testid="writing-preview"
              >
                {showDiffToggle ? (
                  <div className="writing-dialog__preview-head">
                    <SegmentedControl<'diff' | 'result'>
                      ariaLabel={t('writingPreviewAria')}
                      data-testid="writing-diff-toggle"
                      testIdPrefix="writing-diff-toggle"
                      value={viewMode}
                      onChange={setViewMode}
                      options={[
                        { value: 'diff', label: t('writingViewDiff') },
                        { value: 'result', label: t('writingViewResult') },
                      ]}
                    />
                  </div>
                ) : null}

                {isEmptySource ? (
                  <div className="writing-dialog__hint">{t('writingEmptySource')}</div>
                ) : status === 'error' ? (
                  <>
                    <div className="writing-dialog__error" role="alert" data-testid="writing-error">
                      <AlertCircle size={16} aria-hidden="true" />
                      <span>{errorMessage}</span>
                    </div>
                    {resultText ? (
                      <div data-testid="writing-earlier-result">
                        <div className="writing-dialog__hint">{t('writingEarlierSuggestion')}</div>
                        <div className="writing-dialog__preview-content">{resultText}</div>
                      </div>
                    ) : null}
                  </>
                ) : status === 'idle' ? (
                  <div className="writing-dialog__hint">{t('writingIdleHint')}</div>
                ) : nothingToAdd ? (
                  <div className="writing-dialog__hint" data-testid="writing-nothing-to-add">
                    {t('writingNothingToAdd')}
                  </div>
                ) : status === 'streaming' ? (
                  <div className="writing-dialog__preview-content">
                    <span className="writing-dialog__caret" aria-hidden="true" />
                  </div>
                ) : resultMode === 'summarize' || viewMode === 'result' ? (
                  <div className="writing-dialog__preview-content">{resultText}</div>
                ) : resultMode === 'continue' ? (
                  <div className="writing-dialog__preview-content">
                    <span className="writing-diff__same writing-diff__same--muted" data-testid="writing-diff-same">
                      {added.before}
                    </span>
                    <ins className="writing-diff__add" data-testid="writing-diff-add">
                      {added.text}
                    </ins>
                    <span className="writing-diff__same writing-diff__same--muted">{added.after}</span>
                  </div>
                ) : (
                  <div className="writing-dialog__preview-content">
                    {changes.map((part, idx) => {
                      if (part.kind === 'removed') {
                        return (
                          <del key={idx} className="writing-diff__del" data-testid="writing-diff-del">
                            {part.text}
                          </del>
                        );
                      }
                      if (part.kind === 'added') {
                        return (
                          <ins key={idx} className="writing-diff__add" data-testid="writing-diff-add">
                            {part.text}
                          </ins>
                        );
                      }
                      return (
                        <span key={idx} className="writing-diff__same" data-testid="writing-diff-same">
                          {part.text}
                        </span>
                      );
                    })}
                  </div>
                )}
                {status === 'done' && cutOff ? (
                  <div className="writing-dialog__hint" data-testid="writing-cut-off">
                    {t('writingCutOff')}
                  </div>
                ) : null}
              </div>
            </>
          )}
        </div>

        <div className="eo-sr-only" aria-live="polite">
          {liveAnnounce}
        </div>

        <div className="writing-dialog__footer">
          {confirmDiscard ? (
            <InlineConfirm
              prompt={
                hasInstruction && hasUnusedResult
                  ? t('writingDiscardBoth')
                  : hasUnusedResult
                    ? t('writingDiscardResult')
                    : t('writingDiscardInstruction')
              }
              confirmLabel={t('writingDiscardBtn')}
              cancelLabel={t('writingKeepEditing')}
              testId="writing-discard-confirm"
              confirmTestId="writing-discard"
              cancelTestId="writing-keep-editing"
              onConfirm={closeWritingDialog}
              onCancel={keepWorking}
            />
          ) : (
            <>
              <div className="writing-dialog__footer-left">
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid="writing-cancel"
                  onClick={status === 'streaming' ? handleStop : requestClose}
                >
                  {status === 'streaming' ? t('writingStop') : t('cancel')}
                </Button>
                {!isAiConfigPending && isAiConfigured ? (
                  <Button
                    ref={retryBtnRef}
                    variant="ghost"
                    size="sm"
                    disabled={isEmptySource || status === 'streaming'}
                    data-testid="writing-retry"
                    onClick={() => void handleGenerate()}
                  >
                    <RefreshCw size={14} aria-hidden="true" />
                    <span>{t('retry')}</span>
                  </Button>
                ) : null}
              </div>

              {!isAiConfigPending && isAiConfigured ? (
                <div className="writing-dialog__footer-right">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!hasResult}
                    data-testid="writing-insert-below"
                    onClick={() => {
                      writingDialog.onApplyInsertBelow?.(resultText);
                      closeWritingDialog();
                    }}
                  >
                    {t('writingInsertBelow')}
                  </Button>
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={!hasResult}
                    data-testid="writing-replace"
                    onClick={() => {
                      // Joined in Rust (the text and a continuation by the note's rules, the
                      // blanks around a selection kept): the dialog only writes it.
                      writingDialog.onApplyReplace?.(replacementText);
                      closeWritingDialog();
                    }}
                  >
                    {t('writingReplace')}
                  </Button>
                </div>
              ) : null}
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
