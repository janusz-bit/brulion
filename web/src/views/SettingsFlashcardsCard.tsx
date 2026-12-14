import { ChevronRight, CircleAlert, Minus, Plus, Sparkles } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { FlashcardsFitResult, FlashcardsSaveSettingsParams, FlashcardsSettingsDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  TokenField,
  useSaveStatus,
} from './SettingsM7Primitives';

function localTodayIso(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

export function SettingsFlashcardsCard({
  highlighted = false,
}: {
  highlighted?: boolean;
}) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);

  // The notebook's flashcard settings live in the store: the editor draws a deck note's clozes from
  // them, so every change made here has to land there for open notes to redraw at once. `cfg` is
  // the card's working copy of them, holding the drafts of the text fields until they are saved.
  const storeCfg = useAppStore((s) => s.flashcardsSettings);
  const saveFlashcardsSettings = useAppStore((s) => s.saveFlashcardsSettings);
  const [cfg, setCfg] = useState<FlashcardsSettingsDto | null>(storeCfg);
  const {
    status: saveStatus,
    runPatch,
    retryFailed,
  } = useSaveStatus<FlashcardsSaveSettingsParams>();
  const [sepError, setSepError] = useState<string | null>(null);
  const [fitting, setFitting] = useState(false);
  const [fitResult, setFitResult] = useState<FlashcardsFitResult | null>(null);
  const [fitError, setFitError] = useState<string | null>(null);
  const [loggedReviews, setLoggedReviews] = useState<number>(0);
  const [minReviews, setMinReviews] = useState<number>(64);
  const [newPerDayDraft, setNewPerDayDraft] = useState('20');
  const [desiredRetentionDraft, setDesiredRetentionDraft] = useState('90');
  const [baseEaseDraft, setBaseEaseDraft] = useState('250');
  const [easyBonusDraft, setEasyBonusDraft] = useState('1.3');
  const [lapsesPctDraft, setLapsesPctDraft] = useState('50');
  const [maxNoteIntervalDraft, setMaxNoteIntervalDraft] = useState('36525');

  useEffect(() => {
    if (!client) return;
    let active = true;
    void Promise.all([
      client.call('flashcards.getSettings', {}).catch(() => null),
      client.call('flashcards.stats', {}).catch(() => null),
    ]).then(([s, stats]) => {
      if (!active) return;
      if (s) useAppStore.setState({ flashcardsSettings: s });
      if (stats) {
        setLoggedReviews(stats.loggedReviews);
        setMinReviews(stats.minReviewsForFit);
      }
      setFitResult(null);
      setFitError(null);
    });
    return () => {
      active = false;
    };
  }, [client, vaultPath]);

  // Follows the store: this card's own loads, saves and fits, and changes made elsewhere.
  useEffect(() => {
    if (storeCfg) setCfg(storeCfg);
  }, [storeCfg]);

  useEffect(() => {
    if (!cfg) return;
    setNewPerDayDraft(String(cfg.newPerDay ?? 20));
    setDesiredRetentionDraft(String(cfg.desiredRetention ?? 90));
    setBaseEaseDraft(String(cfg.baseEase ?? 250));
    setEasyBonusDraft((cfg.easyBonus ?? 1.3).toFixed(1));
    setLapsesPctDraft(String(Math.round((cfg.lapsesIntervalChange ?? 0.5) * 100)));
    setMaxNoteIntervalDraft(String(cfg.maxNoteInterval ?? 36525));
  }, [
    cfg?.newPerDay,
    cfg?.desiredRetention,
    cfg?.baseEase,
    cfg?.easyBonus,
    cfg?.lapsesIntervalChange,
    cfg?.maxNoteInterval,
  ]);

  const sendPatch = useCallback(
    async (patch: FlashcardsSaveSettingsParams) => {
      // Throws when the save fails, so the status line shows the error and offers a retry.
      await saveFlashcardsSettings(patch);
    },
    [saveFlashcardsSettings],
  );

  const savePatch = useCallback(
    async (patch: FlashcardsSaveSettingsParams) => {
      if (!client) return;
      await runPatch(patch, sendPatch);
    },
    [client, runPatch, sendPatch],
  );

  if (!cfg) return null;

  const newPerDay = cfg.newPerDay ?? 20;
  const desiredRetention = cfg.desiredRetention ?? 90;
  const baseEase = cfg.baseEase ?? 250;
  const easyBonus = cfg.easyBonus ?? 1.3;
  const lapsesPct = Math.round((cfg.lapsesIntervalChange ?? 0.5) * 100);
  const maxNoteInterval = cfg.maxNoteInterval ?? 36525;
  const loadBalance = cfg.loadBalance ?? true;
  const openRandomNote = cfg.openRandomNote ?? false;
  const multilineEndMarker = cfg.multilineEndMarker ?? '';
  const reviewTags = cfg.reviewTags ?? [];
  const tagsToIgnore = cfg.tagsToIgnore ?? [];
  const noteTagsToIgnore = cfg.noteTagsToIgnore ?? [];
  const foldersToIgnore = cfg.foldersToIgnore ?? [];
  const clozePatterns = cfg.clozePatterns ?? [];

  const commitNewPerDay = () => {
    const raw = newPerDayDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setNewPerDayDraft(String(newPerDay));
      return;
    }
    const clamped = Math.min(999, Math.max(0, Math.round(parsed)));
    setNewPerDayDraft(String(clamped));
    if (clamped !== newPerDay) {
      void savePatch({ newPerDay: clamped });
    }
  };

  const commitDesiredRetention = () => {
    const raw = desiredRetentionDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setDesiredRetentionDraft(String(desiredRetention));
      return;
    }
    const clamped = Math.min(97, Math.max(70, Math.round(parsed)));
    setDesiredRetentionDraft(String(clamped));
    if (clamped !== desiredRetention) {
      void savePatch({ desiredRetention: clamped });
    }
  };

  const commitBaseEase = () => {
    const raw = baseEaseDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setBaseEaseDraft(String(baseEase));
      return;
    }
    const clamped = Math.min(1000, Math.max(130, Math.round(parsed)));
    setBaseEaseDraft(String(clamped));
    if (clamped !== baseEase) {
      void savePatch({ baseEase: clamped });
    }
  };

  const commitEasyBonus = () => {
    const raw = easyBonusDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setEasyBonusDraft(easyBonus.toFixed(1));
      return;
    }
    const clamped = Math.min(5.0, Math.max(1.0, Math.round(parsed * 10) / 10));
    setEasyBonusDraft(clamped.toFixed(1));
    if (clamped !== easyBonus) {
      void savePatch({ easyBonus: clamped });
    }
  };

  const commitLapsesPct = () => {
    const raw = lapsesPctDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setLapsesPctDraft(String(lapsesPct));
      return;
    }
    const clampedPct = Math.min(100, Math.max(10, Math.round(parsed)));
    setLapsesPctDraft(String(clampedPct));
    if (clampedPct !== lapsesPct) {
      void savePatch({ lapsesIntervalChange: clampedPct / 100 });
    }
  };

  const commitMaxNoteInterval = () => {
    const raw = maxNoteIntervalDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setMaxNoteIntervalDraft(String(maxNoteInterval));
      return;
    }
    const clamped = Math.min(36525, Math.max(1, Math.round(parsed)));
    setMaxNoteIntervalDraft(String(clamped));
    if (clamped !== maxNoteInterval) {
      void savePatch({ maxNoteInterval: clamped });
    }
  };

  const commitSeparators = (nextValues: {
    singleLineSeparator: string;
    singleLineReversedSeparator: string;
    multilineSeparator: string;
    multilineReversedSeparator: string;
  }) => {
    const s1 = nextValues.singleLineSeparator.trim();
    const s2 = nextValues.singleLineReversedSeparator.trim();
    const m1 = nextValues.multilineSeparator.trim();
    const m2 = nextValues.multilineReversedSeparator.trim();
    if (!s1 || !s2 || !m1 || !m2 || s1 === s2 || m1 === m2) {
      setSepError(t('flashcardsSettingSepInvalid'));
      return;
    }
    setSepError(null);
    void savePatch({
      singleLineSeparator: s1,
      singleLineReversedSeparator: s2,
      multilineSeparator: m1,
      multilineReversedSeparator: m2,
    });
  };

  const handleFit = async (resetToDefaults = false) => {
    if (!client || fitting) return;
    setFitting(true);
    setFitError(null);
    try {
      const res = await client.call('flashcards.fitFsrs', { resetToDefaults });
      setFitResult(res);
      const refreshed = await client.call('flashcards.getSettings', {});
      if (useAppStore.getState().client === client) {
        useAppStore.setState({ flashcardsSettings: refreshed });
      }
    } catch (err) {
      setFitError(err instanceof Error ? err.message : String(err));
    } finally {
      setFitting(false);
    }
  };

  const tooFewReviews = loggedReviews < minReviews && !cfg.usingCustomWeights;
  const fitStatusText = fitting
    ? t('fcSetFitRunning')
    : fitError
      ? t('fcSetFitFailed', { error: fitError })
      : fitResult?.fitted
        ? t('fcSetFitDone', {
            date: localTodayIso(),
            count: fitResult.reviews,
          })
        : cfg.usingCustomWeights
          ? t('fcSetFitDone', { date: '—', count: loggedReviews })
          : tooFewReviews
            ? t('fcSetFitTooFew', { min: minReviews, count: loggedReviews })
            : t('fcSetFitNever');

  return (
    <SettingsCard
      title={t('fcSetTitle')}
      testId="settings-flashcards-card"
      headerRight={
        <SettingsSaveStatus
          status={saveStatus}
          testId="settings-flashcards-status"
          onRetry={() => {
            if (client) retryFailed(sendPatch);
          }}
        />
      }
    >
      {/* Group 1: Study defaults */}
      <details
        className={`sp-details ${highlighted ? 'settings-row--search-match' : ''}`.trim()}
        open
        data-testid="settings-flashcards-group-study"
      >
        <summary className="sp-details__summary">
          <ChevronRight size={15} className="sp-details__chevron" aria-hidden="true" />
          <span>{t('fcSetGroupStudy')}</span>
          <span className="sp-details__summary-meta">
            {newPerDay} / {desiredRetention}%
          </span>
        </summary>
        <div className="sp-details__body">
          <div className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{t('fcSetNewPerDay')}</div>
            </div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={newPerDay <= 0}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() => void savePatch({ newPerDay: Math.max(0, newPerDay - 5) })}
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={0}
                  max={999}
                  aria-label={t('fcSetNewPerDay')}
                  data-testid="settings-flashcards-newPerDay"
                  value={newPerDayDraft}
                  onChange={(e) => setNewPerDayDraft(e.target.value)}
                  onBlur={commitNewPerDay}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitNewPerDay();
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={newPerDay >= 999}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() => void savePatch({ newPerDay: Math.min(999, newPerDay + 5) })}
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{t('fcSetRetention')}</div>
              <div className="settings-field-desc">{t('fcSetRetentionDesc')}</div>
            </div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={desiredRetention <= 70}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() => void savePatch({ desiredRetention: Math.max(70, desiredRetention - 1) })}
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={70}
                  max={97}
                  aria-label={t('fcSetRetention')}
                  data-testid="settings-flashcards-desiredRetention"
                  value={desiredRetentionDraft}
                  onChange={(e) => setDesiredRetentionDraft(e.target.value)}
                  onBlur={commitDesiredRetention}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitDesiredRetention();
                    }
                  }}
                />
                <span className="settings-stepper__unit">%</span>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={desiredRetention >= 97}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() => void savePatch({ desiredRetention: Math.min(97, desiredRetention + 1) })}
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('fcSetTypeAnswer')}
            checked={cfg.typeAnswer}
            testId="settings-flashcards-typeAnswer"
            onChange={(next) => void savePatch({ typeAnswer: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('fcSetOpenRandom')}
            checked={openRandomNote}
            testId="settings-flashcards-openRandomNote"
            onChange={(next) => void savePatch({ openRandomNote: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('flashcardsSettingFoldersDecks')}
            checked={cfg.foldersAsDecks}
            testId="settings-flashcards-foldersAsDecks"
            onChange={(next) => void savePatch({ foldersAsDecks: next })}
          />
        </div>
      </details>

      {/* Group 2: Card syntax & cloze */}
      <details className="sp-details" data-testid="settings-flashcards-group-syntax">
        <summary className="sp-details__summary">
          <ChevronRight size={15} className="sp-details__chevron" aria-hidden="true" />
          <span>{t('fcSetGroupSyntax')}</span>
          <span className="sp-details__summary-meta">
            {cfg.singleLineSeparator} · {cfg.multilineSeparator}
          </span>
        </summary>
        <div className="sp-details__body">
          {(
            [
              { key: 'singleLineSeparator' as const, label: t('flashcardsSettingSepSingle') },
              { key: 'singleLineReversedSeparator' as const, label: t('fcSetSepSingleRev') },
              { key: 'multilineSeparator' as const, label: t('flashcardsSettingSepMulti') },
              { key: 'multilineReversedSeparator' as const, label: t('fcSetSepMultiRev') },
            ] as const
          ).map((field, idx) => (
            <div key={field.key}>
              {idx > 0 ? <div className="sheet-divider" /> : null}
              <div className="sheet-row sp-row">
                <div className="settings-field-title">{field.label}</div>
                <div className="sp-row__control">
                  <input
                    type="text"
                    className="b-field sp-field--mono sp-field--short"
                    aria-label={field.label}
                    data-testid={`settings-flashcards-${field.key}`}
                    value={cfg[field.key]}
                    onChange={(e) => setCfg({ ...cfg, [field.key]: e.target.value })}
                    onBlur={(e) =>
                      commitSeparators({
                        singleLineSeparator: cfg.singleLineSeparator,
                        singleLineReversedSeparator: cfg.singleLineReversedSeparator,
                        multilineSeparator: cfg.multilineSeparator,
                        multilineReversedSeparator: cfg.multilineReversedSeparator,
                        [field.key]: e.target.value,
                      })
                    }
                  />
                </div>
              </div>
            </div>
          ))}

          {sepError ? (
            <div className="sp-inline-error" role="alert">
              <CircleAlert size={13} aria-hidden="true" />
              <span>{sepError}</span>
            </div>
          ) : null}

          <div className="sheet-divider" />
          <div className="sheet-row sp-row">
            <div className="settings-field-title">{t('fcSetEndMarker')}</div>
            <div className="sp-row__control">
              <input
                type="text"
                className="b-field sp-field--mono sp-field--short"
                aria-label={t('fcSetEndMarker')}
                data-testid="settings-flashcards-multilineEndMarker"
                value={multilineEndMarker}
                onChange={(e) => setCfg({ ...cfg, multilineEndMarker: e.target.value })}
                onBlur={(e) => void savePatch({ multilineEndMarker: e.target.value })}
              />
            </div>
          </div>

          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('flashcardsSettingClozeHighlight')}
            checked={cfg.clozeHighlights}
            testId="settings-flashcards-clozeHighlights"
            onChange={(next) => void savePatch({ clozeHighlights: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('flashcardsSettingClozeBold')}
            checked={cfg.clozeBold}
            testId="settings-flashcards-clozeBold"
            onChange={(next) => void savePatch({ clozeBold: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('flashcardsSettingClozeCurly')}
            checked={cfg.clozeCurly}
            testId="settings-flashcards-clozeCurly"
            onChange={(next) => void savePatch({ clozeCurly: next })}
          />

          <div className="sheet-divider" />
          <div className="sp-subgroup">
            <div className="sp-subgroup__title">{t('fcSetClozePatterns')}</div>
            <TokenField
              items={clozePatterns}
              mono
              placeholder={t('fcSetPatternPlaceholder')}
              inputTestId="settings-flashcards-clozePatterns"
              onAdd={(p) => void savePatch({ clozePatterns: [...clozePatterns, p] })}
              onRemove={(p) =>
                void savePatch({ clozePatterns: clozePatterns.filter((x) => x !== p) })
              }
            />
          </div>
        </div>
      </details>

      {/* Group 3: Filters */}
      <details className="sp-details" data-testid="settings-flashcards-group-filters">
        <summary className="sp-details__summary">
          <ChevronRight size={15} className="sp-details__chevron" aria-hidden="true" />
          <span>{t('fcSetGroupFilters')}</span>
          <span className="sp-details__summary-meta">{cfg.tags.join(', ')}</span>
        </summary>
        <div className="sp-details__body">
          <div className="sp-subgroup">
            <div className="sp-subgroup__title">{t('fcSetTags')}</div>
            <TokenField
              items={cfg.tags}
              placeholder={t('fcSetTagPlaceholder')}
              inputTestId="settings-flashcards-tags"
              onAdd={(tag) => void savePatch({ tags: [...cfg.tags, tag] })}
              onRemove={(tag) => void savePatch({ tags: cfg.tags.filter((x) => x !== tag) })}
            />
          </div>
          <div className="sp-subgroup">
            <div className="sp-subgroup__title">{t('fcSetReviewTags')}</div>
            <TokenField
              items={reviewTags}
              placeholder={t('fcSetTagPlaceholder')}
              inputTestId="settings-flashcards-reviewTags"
              onAdd={(tag) => void savePatch({ reviewTags: [...reviewTags, tag] })}
              onRemove={(tag) =>
                void savePatch({ reviewTags: reviewTags.filter((x) => x !== tag) })
              }
            />
          </div>
          <div className="sp-subgroup">
            <div className="sp-subgroup__title">{t('fcSetTagsIgnore')}</div>
            <TokenField
              items={tagsToIgnore}
              placeholder={t('fcSetTagPlaceholder')}
              inputTestId="settings-flashcards-tagsToIgnore"
              onAdd={(tag) => void savePatch({ tagsToIgnore: [...tagsToIgnore, tag] })}
              onRemove={(tag) =>
                void savePatch({ tagsToIgnore: tagsToIgnore.filter((x) => x !== tag) })
              }
            />
          </div>
          <div className="sp-subgroup">
            <div className="sp-subgroup__title">{t('fcSetNoteTagsIgnore')}</div>
            <TokenField
              items={noteTagsToIgnore}
              placeholder={t('fcSetTagPlaceholder')}
              inputTestId="settings-flashcards-noteTagsToIgnore"
              onAdd={(tag) => void savePatch({ noteTagsToIgnore: [...noteTagsToIgnore, tag] })}
              onRemove={(tag) =>
                void savePatch({ noteTagsToIgnore: noteTagsToIgnore.filter((x) => x !== tag) })
              }
            />
          </div>
          <div className="sp-subgroup">
            <div className="sp-subgroup__title">{t('fcSetFoldersIgnore')}</div>
            <TokenField
              items={foldersToIgnore}
              mono
              placeholder={t('fcSetFolderPlaceholder')}
              inputTestId="settings-flashcards-foldersToIgnore"
              onAdd={(folder) => void savePatch({ foldersToIgnore: [...foldersToIgnore, folder] })}
              onRemove={(folder) =>
                void savePatch({ foldersToIgnore: foldersToIgnore.filter((x) => x !== folder) })
              }
            />
          </div>
        </div>
      </details>

      {/* Group 4: Scheduling & FSRS */}
      <details className="sp-details" data-testid="settings-flashcards-group-scheduling">
        <summary className="sp-details__summary">
          <ChevronRight size={15} className="sp-details__chevron" aria-hidden="true" />
          <span>{t('fcSetGroupScheduling')}</span>
          <span className="sp-details__summary-meta">
            {cfg.usingCustomWeights ? 'FSRS custom' : 'FSRS-6'}
          </span>
        </summary>
        <div className="sp-details__body">
          <div className="sheet-row sp-row">
            <div className="settings-field-title">{t('fcSetBaseEase')}</div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={baseEase <= 130}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() => void savePatch({ baseEase: Math.max(130, baseEase - 10) })}
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={130}
                  max={1000}
                  aria-label={t('fcSetBaseEase')}
                  data-testid="settings-flashcards-baseEase"
                  value={baseEaseDraft}
                  onChange={(e) => setBaseEaseDraft(e.target.value)}
                  onBlur={commitBaseEase}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitBaseEase();
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={baseEase >= 1000}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() => void savePatch({ baseEase: Math.min(1000, baseEase + 10) })}
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div className="settings-field-title">{t('fcSetEasyBonus')}</div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={easyBonus <= 1.0}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() =>
                    void savePatch({ easyBonus: Math.max(1.0, Math.round((easyBonus - 0.1) * 10) / 10) })
                  }
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={1.0}
                  max={5.0}
                  step={0.1}
                  aria-label={t('fcSetEasyBonus')}
                  data-testid="settings-flashcards-easyBonus"
                  value={easyBonusDraft}
                  onChange={(e) => setEasyBonusDraft(e.target.value)}
                  onBlur={commitEasyBonus}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitEasyBonus();
                    }
                  }}
                />
                <span className="settings-stepper__unit">×</span>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={easyBonus >= 5.0}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() =>
                    void savePatch({ easyBonus: Math.min(5.0, Math.round((easyBonus + 0.1) * 10) / 10) })
                  }
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{t('fcSetLapses')}</div>
              <div className="settings-field-desc">{t('fcSetLapsesDesc')}</div>
            </div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={lapsesPct <= 10}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() =>
                    void savePatch({ lapsesIntervalChange: Math.max(0.1, (lapsesPct - 5) / 100) })
                  }
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={10}
                  max={100}
                  aria-label={t('fcSetLapses')}
                  data-testid="settings-flashcards-lapsesIntervalChange"
                  value={lapsesPctDraft}
                  onChange={(e) => setLapsesPctDraft(e.target.value)}
                  onBlur={commitLapsesPct}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitLapsesPct();
                    }
                  }}
                />
                <span className="settings-stepper__unit">%</span>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={lapsesPct >= 100}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() =>
                    void savePatch({ lapsesIntervalChange: Math.min(1.0, (lapsesPct + 5) / 100) })
                  }
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div className="settings-field-title">{t('fcSetMaxInterval')}</div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={1}
                  max={36525}
                  aria-label={t('fcSetMaxInterval')}
                  data-testid="settings-flashcards-maxNoteInterval"
                  value={maxNoteIntervalDraft}
                  onChange={(e) => setMaxNoteIntervalDraft(e.target.value)}
                  onBlur={commitMaxNoteInterval}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitMaxNoteInterval();
                    }
                  }}
                />
                <span className="settings-stepper__unit">{t('fcSetUnitDays')}</span>
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <SettingsSwitchRow
            title={t('fcSetLoadBalance')}
            description={t('fcSetLoadBalanceDesc')}
            checked={loadBalance}
            testId="settings-flashcards-loadBalance"
            onChange={(next) => void savePatch({ loadBalance: next })}
          />

          <div className="sheet-divider" />

          <div className="sp-fit">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              icon={<Sparkles size={14} />}
              loading={fitting}
              aria-busy={fitting}
              disabled={tooFewReviews}
              data-testid="settings-flashcards-fit-btn"
              onClick={() => void handleFit(false)}
            >
              {t('fcSetFitBtn')}
            </Button>
            <span className="sp-hint" role="status" data-testid="settings-flashcards-fit-status">
              {fitStatusText}
            </span>
          </div>

          {cfg.usingCustomWeights || fitResult?.fitted ? (
            <details className="sp-details">
              <summary className="sp-details__summary">
                <ChevronRight size={15} className="sp-details__chevron" aria-hidden="true" />
                <span>{t('fcSetFitWeights')}</span>
              </summary>
              <div className="sp-details__body">
                <pre className="sp-code" data-testid="settings-flashcards-fit-weights">
                  {cfg.fsrsWeights.map((w) => w.toFixed(4)).join(', ')}
                </pre>
                <div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="settings-flashcards-fit-reset"
                    onClick={() => void handleFit(true)}
                  >
                    {t('fcSetFitReset')}
                  </Button>
                </div>
              </div>
            </details>
          ) : null}
        </div>
      </details>
    </SettingsCard>
  );
}
