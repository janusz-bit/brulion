import { RotateCcw, Sparkles, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Badge, Button, Chip, Modal, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { FlashcardsFitResult, FlashcardsSettingsDto, FlashcardsStatsResult } from '@/rpc';

export interface FlashcardsSettingsModalProps {
  open: boolean;
  focusFsrs?: boolean;
  settings: FlashcardsSettingsDto | null;
  stats: FlashcardsStatsResult | null;
  onClose: () => void;
  onSaveSettings: (patch: Partial<FlashcardsSettingsDto>) => Promise<FlashcardsSettingsDto | null>;
  onFitFsrs: (params: {
    fromDefaults?: boolean;
    resetToDefaults?: boolean;
  }) => Promise<FlashcardsFitResult | null>;
}

function validateSeparators(single: string, bidi: string, multi: string): boolean {
  const vals = [single, bidi, multi];
  if (vals.some((v) => v.length === 0 || /\s/.test(v))) return false;
  return new Set(vals).size === vals.length;
}

export function FlashcardsSettingsModal({
  open,
  focusFsrs = false,
  settings,
  stats,
  onClose,
  onSaveSettings,
  onFitFsrs,
}: FlashcardsSettingsModalProps) {
  const { t, tp } = useI18n();

  const [sepSingle, setSepSingle] = useState(settings?.singleLineSeparator ?? '::');
  const [sepBidi, setSepBidi] = useState(settings?.singleLineReversedSeparator ?? ':::');
  const [sepMulti, setSepMulti] = useState(settings?.multilineSeparator ?? '?');
  const [deckTagsInput, setDeckTagsInput] = useState(
    (settings?.tags ?? ['flashcards', 'fiszki']).join(', '),
  );
  const [fitting, setFitting] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [fitResult, setFitResult] = useState<FlashcardsFitResult | null>(null);
  const [fitError, setFitError] = useState<string | null>(null);

  const fsrsSectionRef = useRef<HTMLElement | null>(null);
  const fitBtnRef = useRef<HTMLButtonElement | null>(null);
  const wasOpenRef = useRef(false);

  useEffect(() => {
    if (!open) {
      wasOpenRef.current = false;
      return;
    }
    if (!wasOpenRef.current) {
      wasOpenRef.current = true;
      setSepSingle(settings?.singleLineSeparator ?? '::');
      setSepBidi(settings?.singleLineReversedSeparator ?? ':::');
      setSepMulti(settings?.multilineSeparator ?? '?');
      setDeckTagsInput((settings?.tags ?? ['flashcards', 'fiszki']).join(', '));
      setConfirmReset(false);
      setFitError(null);
      if (focusFsrs) {
        queueMicrotask(() => {
          fsrsSectionRef.current?.scrollIntoView?.({ block: 'start' });
          fitBtnRef.current?.focus();
        });
      }
    }
  }, [open, focusFsrs, settings]);

  const sepValid = validateSeparators(sepSingle, sepBidi, sepMulti);

  const handleSepChange = (nextSingle: string, nextBidi: string, nextMulti: string) => {
    setSepSingle(nextSingle);
    setSepBidi(nextBidi);
    setSepMulti(nextMulti);
    if (validateSeparators(nextSingle, nextBidi, nextMulti)) {
      void onSaveSettings({
        singleLineSeparator: nextSingle,
        singleLineReversedSeparator: nextBidi,
        multilineSeparator: nextMulti,
      });
    }
  };

  const commitDeckTags = () => {
    const parsed = deckTagsInput
      .split(',')
      .map((s) => s.trim().replace(/^#/, ''))
      .filter(Boolean);
    const nextTags = parsed.length > 0 ? parsed : ['flashcards', 'fiszki'];
    void onSaveSettings({ tags: nextTags });
  };

  const loggedReviews = stats?.loggedReviews ?? 0;
  const minReviewsForFit = stats?.minReviewsForFit ?? 64;
  const canFit = loggedReviews >= minReviewsForFit;
  const usingCustomWeights =
    settings?.usingCustomWeights ?? stats?.usingCustomWeights ?? false;
  const progressPct = Math.min(
    100,
    Math.round((loggedReviews / Math.max(1, minReviewsForFit)) * 100),
  );

  const runFit = async (params: { fromDefaults?: boolean; resetToDefaults?: boolean }) => {
    if (fitting) return;
    setFitting(true);
    setFitError(null);
    setFitResult(null);
    setConfirmReset(false);
    try {
      const res = await onFitFsrs(params);
      if (res) {
        setFitResult(res);
      } else {
        setFitError(t('commonUnavailableInBuild'));
      }
    } catch (err) {
      setFitError(err instanceof Error ? err.message : String(err));
    } finally {
      setFitting(false);
    }
  };

  const parsedTagChips = deckTagsInput
    .split(',')
    .map((s) => s.trim().replace(/^#/, ''))
    .filter(Boolean);

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('flashcardsSettingsTitle')}
      className="b-modal--flashcards-settings"
    >
      <div className="suite-modal flashcards-settings" data-testid="flashcards-settings-modal">
        <div className="suite-modal__head">
          <h2 className="suite-modal__title">{t('flashcardsSettingsTitle')}</h2>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </div>

        <div className="suite-modal__body">
          {/* Section 1: Review and input */}
          <section className="flashcards-settings__section">
            <h3 className="suite-section-title">{t('flashcardsSettingsSectionReview')}</h3>

            <label className="flashcards-settings__row">
              <div>
                <div className="suite-field-label">{t('flashcardsTypeAnswer')}</div>
                <div className="settings-field-desc">{t('flashcardsSettingTypeAnswerDesc')}</div>
              </div>
              <input
                type="checkbox"
                className="b-switch"
                aria-label={t('flashcardsTypeAnswer')}
                data-testid="flashcards-setting-type-answer"
                checked={Boolean(settings?.typeAnswer)}
                onChange={(e) => void onSaveSettings({ typeAnswer: e.target.checked })}
              />
            </label>

            <label className="flashcards-settings__row">
              <div>
                <div className="suite-field-label">{t('flashcardsSettingFoldersDecks')}</div>
                <div className="settings-field-desc">{t('flashcardsSettingFoldersDecksDesc')}</div>
              </div>
              <input
                type="checkbox"
                className="b-switch"
                aria-label={t('flashcardsSettingFoldersDecks')}
                data-testid="flashcards-setting-folders-decks"
                checked={settings?.foldersAsDecks ?? true}
                onChange={(e) => void onSaveSettings({ foldersAsDecks: e.target.checked })}
              />
            </label>
          </section>

          <div className="sheet-divider" />

          {/* Section 2: Card syntax and cloze */}
          <section className="flashcards-settings__section">
            <h3 className="suite-section-title">{t('flashcardsSettingsSectionSyntax')}</h3>

            <label className="flashcards-settings__row">
              <span className="suite-field-label">{t('flashcardsSettingSepSingle')}</span>
              <input
                type="text"
                className="b-field voice-meta flashcards-settings__sep-field"
                data-testid="flashcards-setting-sep-single"
                value={sepSingle}
                onChange={(e) => handleSepChange(e.target.value, sepBidi, sepMulti)}
              />
            </label>

            <label className="flashcards-settings__row">
              <span className="suite-field-label">{t('flashcardsSettingSepBidi')}</span>
              <input
                type="text"
                className="b-field voice-meta flashcards-settings__sep-field"
                data-testid="flashcards-setting-sep-bidi"
                value={sepBidi}
                onChange={(e) => handleSepChange(sepSingle, e.target.value, sepMulti)}
              />
            </label>

            <label className="flashcards-settings__row">
              <span className="suite-field-label">{t('flashcardsSettingSepMulti')}</span>
              <input
                type="text"
                className="b-field voice-meta flashcards-settings__sep-field"
                data-testid="flashcards-setting-sep-multi"
                value={sepMulti}
                onChange={(e) => handleSepChange(sepSingle, sepBidi, e.target.value)}
              />
            </label>

            {!sepValid ? (
              <span className="suite-field-error" role="alert">
                {t('flashcardsSettingSepInvalid')}
              </span>
            ) : null}

            <div className="suite-field-group">
              <span className="suite-field-label">{t('flashcardsSettingClozeFormats')}</span>
              <div className="flashcards-settings__cloze">
                <button
                  type="button"
                  className={`b-chip b-chip--interactive ${settings?.clozeHighlights ?? true ? 'b-chip--active' : ''}`.trim()}
                  data-testid="flashcards-setting-cloze-highlight"
                  aria-pressed={settings?.clozeHighlights ?? true}
                  onClick={() =>
                    void onSaveSettings({ clozeHighlights: !(settings?.clozeHighlights ?? true) })
                  }
                >
                  <span className="voice-meta">=={t('flashcardsSettingClozeHighlight')}==</span>
                </button>
                <button
                  type="button"
                  className={`b-chip b-chip--interactive ${settings?.clozeBold ?? false ? 'b-chip--active' : ''}`.trim()}
                  data-testid="flashcards-setting-cloze-bold"
                  aria-pressed={settings?.clozeBold ?? false}
                  onClick={() =>
                    void onSaveSettings({ clozeBold: !(settings?.clozeBold ?? false) })
                  }
                >
                  <span className="voice-meta">**{t('flashcardsSettingClozeBold')}**</span>
                </button>
                <button
                  type="button"
                  className={`b-chip b-chip--interactive ${settings?.clozeCurly ?? true ? 'b-chip--active' : ''}`.trim()}
                  data-testid="flashcards-setting-cloze-curly"
                  aria-pressed={settings?.clozeCurly ?? true}
                  onClick={() =>
                    void onSaveSettings({ clozeCurly: !(settings?.clozeCurly ?? true) })
                  }
                >
                  <span className="voice-meta">{`{{${t('flashcardsSettingClozeCurly')}}}`}</span>
                </button>
              </div>
            </div>

            <div className="suite-field-group">
              <label htmlFor="flashcards-setting-deck-tags" className="suite-field-label">
                {t('flashcardsSettingDeckTags')}
              </label>
              <span className="settings-field-desc">{t('flashcardsSettingDeckTagsDesc')}</span>
              <input
                id="flashcards-setting-deck-tags"
                type="text"
                className="b-field"
                data-testid="flashcards-setting-deck-tags"
                value={deckTagsInput}
                onChange={(e) => setDeckTagsInput(e.target.value)}
                onBlur={commitDeckTags}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    commitDeckTags();
                  }
                }}
              />
              {parsedTagChips.length > 0 ? (
                <div className="flashcards-settings__cloze">
                  {parsedTagChips.map((tag) => (
                    <Chip key={tag} kind="tag">
                      #{tag}
                    </Chip>
                  ))}
                </div>
              ) : null}
            </div>
          </section>

          <div className="sheet-divider" />

          {/* Section 3: FSRS-6 optimizer */}
          <section
            ref={fsrsSectionRef}
            className="flashcards-settings__section"
            aria-busy={fitting ? 'true' : undefined}
          >
            <h3 className="suite-section-title">{t('flashcardsSettingsSectionFsrs')}</h3>

            <div className="fsrs-card__status">
              <Badge kind={usingCustomWeights ? 'success' : 'neutral'}>
                {usingCustomWeights ? t('fsrsStatusFitted') : t('fsrsStatusDefault')}
              </Badge>
              <span className="voice-meta" data-testid="fsrs-review-count">
                {canFit
                  ? tp('fsrsReady', loggedReviews)
                  : t('fsrsProgress', { count: loggedReviews, needed: minReviewsForFit })}
              </span>
            </div>

            <div className="suite-meter" aria-hidden="true">
              <div
                className={`suite-meter__fill ${canFit ? 'suite-meter__fill--success' : ''}`.trim()}
                style={{ width: `${progressPct}%` }}
              />
            </div>

            {fitting ? (
              <div className="settings-field-desc">
                {tp('fsrsFitting', loggedReviews)}
              </div>
            ) : null}

            <div className="flashcards-settings__fsrs-actions">
              <Button
                ref={fitBtnRef}
                type="button"
                variant={canFit ? 'primary' : 'secondary'}
                size="sm"
                data-testid="fsrs-fit-btn"
                disabled={!canFit || fitting}
                icon={fitting ? <Spinner size={14} /> : <Sparkles size={14} />}
                onClick={() => void runFit({ fromDefaults: false })}
              >
                {t('fsrsFitBtn')}
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="fsrs-fit-defaults-btn"
                disabled={!canFit || fitting}
                onClick={() => void runFit({ fromDefaults: true })}
              >
                {t('fsrsFitDefaultsBtn')}
              </Button>
              {!confirmReset ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="fsrs-reset-btn"
                  disabled={fitting}
                  icon={<RotateCcw size={14} />}
                  onClick={() => setConfirmReset(true)}
                >
                  {t('fsrsResetBtn')}
                </Button>
              ) : (
                <div className="suite-inline-row">
                  <span className="settings-field-desc">{t('fsrsResetConfirm')}</span>
                  <Button
                    type="button"
                    variant="danger"
                    size="sm"
                    data-testid="fsrs-reset-confirm-btn"
                    disabled={fitting}
                    onClick={() => void runFit({ resetToDefaults: true })}
                  >
                    {t('fsrsResetBtn')}
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => setConfirmReset(false)}
                  >
                    {t('commonCancel')}
                  </Button>
                </div>
              )}
            </div>

            {fitError ? (
              <div className="suite-banner suite-banner--danger" data-testid="fsrs-result-banner" role="status">
                {fitError}
              </div>
            ) : fitResult ? (
              <div
                className={`suite-banner ${
                  fitResult.reset
                    ? 'suite-banner--info'
                    : fitResult.fitted && fitResult.saved
                      ? 'suite-banner--success'
                      : 'suite-banner--info'
                }`.trim()}
                data-testid="fsrs-result-banner"
                role="status"
              >
                {fitResult.reset
                  ? t('fsrsResultReset')
                  : fitResult.fitted && fitResult.saved
                    ? t('fsrsResultBetter', {
                        reviews: tp('countReviews', fitResult.reviews),
                        cards: tp('fsrsResultCards', fitResult.cards),
                        percent: Math.max(0, Math.round(fitResult.improvementPct)),
                      })
                    : fitResult.fitted
                      ? t('fsrsResultNoGain')
                      : fitResult.summary || t('fsrsMissingHint', { missing: Math.max(0, fitResult.needed - fitResult.reviews) })}
              </div>
            ) : null}
          </section>
        </div>

        <div className="suite-modal__footer">
          <div />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="flashcards-settings-close"
            onClick={onClose}
          >
            {t('close')}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
