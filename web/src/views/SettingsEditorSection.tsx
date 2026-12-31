import { Check, Minus, Plus } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  gymPhotoCacheClear,
  gymPhotoCacheStatus,
  linkPreviewCacheClear,
  linkPreviewCacheStatus,
  type AppSettingsSnapshot,
  type BrulionClient,
  type GymPhotoCacheStatusDto,
  type LinkPreviewCacheStatus,
  type SpellConfigResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { FontPickerDialog } from './SettingsM7Dialogs';
import {
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  TokenField,
  useSaveStatus,
} from './SettingsM7Primitives';

type EditorWidthKind = 'narrow' | 'normal' | 'wide' | 'full';

/** The spellcheck settings this section shows and changes, as the engine answers them. */
type SpellSettings = Pick<SpellConfigResult, 'enabled' | 'languages' | 'dictionaryWords'>;

/** What the section shows until the engine has answered `spell.getConfig`. */
const SPELL_DEFAULTS: SpellSettings = {
  enabled: true,
  languages: ['en', 'pl', 'de'],
  dictionaryWords: [],
};

function withLanguage(languages: string[], code: string, on: boolean): string[] {
  if (!on) return languages.filter((l) => l !== code);
  return languages.includes(code) ? languages : [...languages, code];
}

function formatPhotoCacheBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} kB`;
  return bytes > 0 ? `${bytes} B` : '0 kB';
}

export function SettingsEditorSection({
  isRowHighlighted,
}: {
  isRowHighlighted?: (section: 'editor', rowId: string) => boolean;
}) {
  const { t, tp } = useI18n();
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const client = useAppStore((s) => s.client);

  const {
    status: saveStatus,
    isMounted,
    runPatch,
    runAction,
    retryFailed,
  } = useSaveStatus<Partial<AppSettingsSnapshot>>();
  const [fontPickerOpen, setFontPickerOpen] = useState(false);
  const [spellEnabled, setSpellEnabled] = useState(SPELL_DEFAULTS.enabled);
  const [spellLanguages, setSpellLanguages] = useState<string[]>(SPELL_DEFAULTS.languages);
  const [spellDictionary, setSpellDictionary] = useState<string[]>(SPELL_DEFAULTS.dictionaryWords);
  const [spellMinWarn, setSpellMinWarn] = useState(false);
  const [photoCacheStatus, setPhotoCacheStatus] = useState<GymPhotoCacheStatusDto | null>(null);
  const [clearingPhotoCache, setClearingPhotoCache] = useState(false);
  const [photoCacheCleared, setPhotoCacheCleared] = useState(false);
  const [linkPreviewStatus, setLinkPreviewStatus] = useState<LinkPreviewCacheStatus | null>(null);
  const [clearingLinkPreviewCache, setClearingLinkPreviewCache] = useState(false);
  const [linkPreviewCacheCleared, setLinkPreviewCacheCleared] = useState(false);
  /** The engine's last answer: what the next spellcheck change is worked out from. */
  const spellKnownRef = useRef<SpellSettings>(SPELL_DEFAULTS);
  /** Settles once the spellcheck requests on their way have; `null` while none is. */
  const spellQueueRef = useRef<Promise<void> | null>(null);
  /** The client whose spellcheck settings are shown: answers of any other one are dropped. */
  const spellClientRef = useRef<BrulionClient | null>(null);
  const fontSizeInputRef = useRef<HTMLInputElement | null>(null);
  const lineSpacingInputRef = useRef<HTMLInputElement | null>(null);

  /**
   * Runs `turn` after the spellcheck requests on their way: they go one at a time, so no answer
   * arrives after the answer of a later request and puts older settings back.
   *
   * When the last of them has settled, everything is shown as the engine last answered it. A
   * refresh only notes the engine's answer, so it cannot take back what a save behind it shows
   * ahead; what it read of the other settings is shown here.
   */
  const queueSpell = useCallback(
    (turn: () => Promise<void>): Promise<void> => {
      const before = spellQueueRef.current;
      const done = before ? before.then(turn) : turn();
      const settled: Promise<void> = done
        .catch(() => {})
        .then(() => {
          if (spellQueueRef.current !== settled) return;
          spellQueueRef.current = null;
          if (!isMounted()) return;
          const known = spellKnownRef.current;
          setSpellEnabled(known.enabled);
          setSpellLanguages(known.languages);
          setSpellDictionary(known.dictionaryWords);
        });
      spellQueueRef.current = settled;
      return done;
    },
    [isMounted],
  );

  // Reads the spellcheck settings when the section opens and whenever the notebook changes: the
  // personal dictionary is a file of the notebook, which another device, a restore or an editor
  // changes while the section stays open (the engine then reads it again and says
  // `vault.changed`).
  useEffect(() => {
    if (!client) return;
    spellClientRef.current = client;
    let active = true;
    /** A read that has not been sent yet answers every change reported until it is. */
    let waiting = false;
    const refresh = () => {
      if (waiting) return;
      waiting = true;
      void queueSpell(async () => {
        waiting = false;
        if (!active) return;
        const answer = await client.call('spell.getConfig', {});
        if (active) spellKnownRef.current = answer;
      }).catch(() => {});
    };
    refresh();
    const unsubscribe = client.on('vault.changed', refresh);
    return () => {
      active = false;
      unsubscribe();
      spellClientRef.current = null;
      // The next client's requests (or the next mount's) do not wait for this one's answers.
      spellQueueRef.current = null;
    };
  }, [client, queueSpell]);

  useEffect(() => {
    let active = true;
    void gymPhotoCacheStatus()
      .then((next) => {
        if (active) setPhotoCacheStatus(next);
      })
      .catch(() => {
        if (active) {
          setPhotoCacheStatus({ count: 0, totalBytes: 0, maxBytes: 0, cacheDir: '' });
        }
      });
    return () => {
      active = false;
    };
  }, []);

  const handleClearPhotoCache = useCallback(async () => {
    if (clearingPhotoCache) return;
    setClearingPhotoCache(true);
    try {
      await gymPhotoCacheClear();
      const next = await gymPhotoCacheStatus();
      if (!isMounted()) return;
      setPhotoCacheStatus(next);
      setPhotoCacheCleared(true);
    } catch {
      // Keep current count on failure.
    } finally {
      if (isMounted()) setClearingPhotoCache(false);
    }
  }, [clearingPhotoCache, isMounted]);

  useEffect(() => {
    let active = true;
    void linkPreviewCacheStatus()
      .then((next) => {
        if (active) setLinkPreviewStatus(next);
      })
      .catch(() => {
        if (active) {
          setLinkPreviewStatus({
            supported: false,
            count: 0,
            totalBytes: 0,
            maxBytes: 0,
            cacheDir: '',
          });
        }
      });
    return () => {
      active = false;
    };
  }, []);

  const handleClearLinkPreviewCache = useCallback(async () => {
    if (clearingLinkPreviewCache) return;
    setClearingLinkPreviewCache(true);
    try {
      await linkPreviewCacheClear();
      const next = await linkPreviewCacheStatus();
      if (!isMounted()) return;
      setLinkPreviewStatus(next);
      setLinkPreviewCacheCleared(true);
    } catch (err) {
      const reason = err instanceof Error ? err.message : String(err ?? '');
      void diagLogEvent('app', 'warning', `clearing link preview cache failed: ${reason}`);
    } finally {
      if (isMounted()) setClearingLinkPreviewCache(false);
    }
  }, [clearingLinkPreviewCache, isMounted]);

  const savePatch = useCallback(
    (patch: Partial<AppSettingsSnapshot>) => runPatch(patch, updateSettings),
    [runPatch, updateSettings],
  );

  /** "Try again": the failed settings patches and the failed spellcheck saves alike. */
  const retryFailedSaves = useCallback(
    () => retryFailed(updateSettings),
    [retryFailed, updateSettings],
  );

  const editorSourceMode = settings?.editorSourceMode ?? false;
  const editorFont = settings?.editorFont ?? '';
  const editorFontSize = Math.min(24, Math.max(12, settings?.editorFontSize ?? 15));
  const editorLineSpacing = Math.min(2.2, Math.max(1.2, (settings?.editorLineSpacing ?? 160) / 100));
  const [fontSizeDraft, setFontSizeDraft] = useState(() => String(editorFontSize));
  const [lineSpacingDraft, setLineSpacingDraft] = useState(() => editorLineSpacing.toFixed(1));

  useEffect(() => {
    if (document.activeElement !== fontSizeInputRef.current) {
      setFontSizeDraft(String(editorFontSize));
    }
  }, [editorFontSize]);

  useEffect(() => {
    if (document.activeElement !== lineSpacingInputRef.current) {
      setLineSpacingDraft(editorLineSpacing.toFixed(1));
    }
  }, [editorLineSpacing]);

  const commitFontSize = () => {
    const raw = fontSizeDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setFontSizeDraft(String(editorFontSize));
      return;
    }
    const clamped = Math.min(24, Math.max(12, Math.round(parsed)));
    setFontSizeDraft(String(clamped));
    if (clamped !== editorFontSize) {
      void savePatch({ editorFontSize: clamped });
    }
  };

  const commitLineSpacing = () => {
    const raw = lineSpacingDraft.trim();
    const parsed = raw ? Number(raw) : Number.NaN;
    if (!Number.isFinite(parsed)) {
      setLineSpacingDraft(editorLineSpacing.toFixed(1));
      return;
    }
    const clampedPct = Math.min(220, Math.max(120, Math.round(parsed * 100)));
    setLineSpacingDraft((clampedPct / 100).toFixed(1));
    if (clampedPct !== Math.round(editorLineSpacing * 100)) {
      void savePatch({ editorLineSpacing: clampedPct });
    }
  };

  const rawWidth = settings?.editorWidth ?? 'normal';
  const editorWidth: EditorWidthKind =
    rawWidth === 'narrow' || rawWidth === 'wide' || rawWidth === 'full' ? rawWidth : 'normal';
  const wordCountShown = settings?.wordCountShown ?? true;
  const typewriterScrolling = settings?.typewriterScrolling ?? false;
  const taskStatusHistory = settings?.taskStatusHistory ?? true;
  const propertiesExpanded = settings?.propertiesExpanded ?? false;
  const pictureFrames = settings?.pictureFrames ?? true;
  const lightPictureBacking = settings?.lightPictureBacking ?? false;
  const codeLineNumbers = settings?.codeLineNumbers ?? true;
  // Off until settings load: an unknown answer never lets web pictures through.
  const webPicturesShown = settings?.webPicturesShown === true;
  const autoLoadXEmbeds = settings?.autoLoadXEmbeds === true;
  const autoLoadYouTubeEmbeds = settings?.autoLoadYouTubeEmbeds === true;
  const autoLoadMediaEmbeds = settings?.autoLoadMediaEmbeds === true;
  const autoLoadSocialEmbeds = settings?.autoLoadSocialEmbeds === true;
  const autoLoadLinkPreviews = settings?.autoLoadLinkPreviews === true;
  const autoSaveLinksOffline = settings?.autoSaveLinksOffline === true;

  const showSpell = (field: keyof SpellSettings, config: SpellSettings) => {
    if (!isMounted()) return;
    if (field === 'enabled') setSpellEnabled(config.enabled);
    else if (field === 'languages') setSpellLanguages(config.languages);
    else setSpellDictionary(config.dictionaryWords);
  };

  /**
   * Saves one spellcheck change on the status line, where "Try again" runs it again if it fails.
   *
   * Spellcheck saves go one at a time, and `send` works its request out from the engine's last
   * answer when the change's turn comes: the languages and the dictionary travel as whole lists,
   * so a list worked out earlier — before a neighbouring save was answered, or before the attempt
   * that failed — would undo what the engine has saved since. With `readFirst` the turn asks the
   * engine for its settings before it sends, for a list that something else than this section
   * changes too. `showAhead` shows the change before the answer; a failed save shows the engine's
   * last answer again.
   */
  const saveSpell = (
    field: keyof SpellSettings,
    send: (rpc: BrulionClient, known: SpellSettings) => Promise<SpellSettings>,
    { showAhead, readFirst = false }: { showAhead?: () => void; readFirst?: boolean } = {},
  ) => {
    if (!client) return;
    /** The section still shows this client's settings: its answers count. */
    const shown = () => spellClientRef.current === client;
    const turn = async () => {
      try {
        let known = spellKnownRef.current;
        if (readFirst) {
          known = await client.call('spell.getConfig', {});
          if (shown()) spellKnownRef.current = known;
        }
        const answer = await send(client, known);
        if (!shown()) return;
        spellKnownRef.current = answer;
        showSpell(field, answer);
      } catch (error) {
        if (shown()) showSpell(field, spellKnownRef.current);
        throw error;
      }
    };
    void runAction(() => {
      showAhead?.();
      return queueSpell(turn);
    });
  };

  const toggleSpellLang = (code: 'en' | 'pl' | 'de') => {
    if (!client) return;
    const on = !spellLanguages.includes(code);
    if (!on && spellLanguages.length <= 1) {
      setSpellMinWarn(true);
      return;
    }
    setSpellMinWarn(false);
    saveSpell(
      'languages',
      (rpc, known) =>
        rpc.call('spell.setConfig', { languages: withLanguage(known.languages, code, on) }),
      { showAhead: () => setSpellLanguages((shown) => withLanguage(shown, code, on)) },
    );
  };

  const handleToggleSpellEnabled = (next: boolean) => {
    if (!client) {
      setSpellEnabled(next);
      return;
    }
    saveSpell('enabled', (rpc) => rpc.call('spell.setConfig', { enabled: next }), {
      showAhead: () => setSpellEnabled(next),
    });
  };

  const handleAddDictWord = (word: string) => {
    saveSpell('dictionaryWords', (rpc) => rpc.call('spell.addWord', { word }));
  };

  /**
   * The dictionary is saved as a whole list, so the word is taken out of the list the engine has
   * when the removal's turn comes, read then: a word that another device, a restore or the editor
   * added since the section last heard of the dictionary stays in it.
   */
  const handleRemoveDictWord = (word: string) => {
    saveSpell(
      'dictionaryWords',
      (rpc, known) =>
        rpc.call('spell.setConfig', {
          dictionaryWords: known.dictionaryWords.filter((w) => w !== word),
        }),
      { readFirst: true },
    );
  };

  return (
    <div className="sheet-list" data-testid="settings-section-editor">
      <div className="sp-section-head">
        <h1 className="view-title settings-section-title">{t('settingsSectionEditor')}</h1>
        <SettingsSaveStatus
          status={saveStatus}
          testId="settings-editor-status"
          onRetry={retryFailedSaves}
        />
      </div>

      <div className="sp-stack">
        {/* 1. Writing & display */}
        <SettingsCard title={t('editorSetWritingTitle')}>
          <div
            className="sp-editor-sample"
            aria-hidden="true"
            data-testid="settings-editor-sample"
            style={{
              fontFamily: editorFont || undefined,
              fontSize: `${editorFontSize}px`,
              lineHeight: editorLineSpacing,
            }}
          >
            {t('editorSetSample')}
          </div>

          <SettingsSwitchRow
            title={t('editorSetSourceMode')}
            description={t('editorSetSourceModeDesc')}
            checked={editorSourceMode}
            testId="settings-editor-editorSourceMode"
            highlighted={isRowHighlighted?.('editor', 'editor-writing')}
            onChange={(next) => void savePatch({ editorSourceMode: next })}
          />

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{t('editorSetFont')}</div>
              <div className="settings-field-desc">
                <span
                  className="sp-font-current"
                  style={editorFont ? { fontFamily: editorFont } : undefined}
                >
                  {editorFont || t('lookFontDefault', { name: 'Literata' })}
                </span>
              </div>
            </div>
            <div className="sp-row__control">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                aria-haspopup="dialog"
                data-testid="settings-editor-editorFont"
                onClick={() => setFontPickerOpen(true)}
              >
                {t('lookFontChange')}
              </Button>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{t('editorSetFontSize')}</div>
            </div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={editorFontSize <= 12}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() => {
                    const next = Math.max(12, editorFontSize - 1);
                    setFontSizeDraft(String(next));
                    void savePatch({ editorFontSize: next });
                  }}
                />
                <input
                  ref={fontSizeInputRef}
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={12}
                  max={24}
                  step={1}
                  aria-label={t('editorSetFontSize')}
                  data-testid="settings-editor-editorFontSize"
                  value={fontSizeDraft}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setFontSizeDraft(raw);
                    const n = raw.trim() ? Number(raw) : Number.NaN;
                    if (Number.isInteger(n) && n >= 12 && n <= 24) {
                      void savePatch({ editorFontSize: n });
                    }
                  }}
                  onBlur={commitFontSize}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitFontSize();
                    }
                  }}
                />
                <span className="settings-stepper__unit">{t('editorSetUnitPx')}</span>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={editorFontSize >= 24}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() => {
                    const next = Math.min(24, editorFontSize + 1);
                    setFontSizeDraft(String(next));
                    void savePatch({ editorFontSize: next });
                  }}
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{t('editorSetLineSpacing')}</div>
            </div>
            <div className="sp-row__control">
              <div className="settings-stepper">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={editorLineSpacing <= 1.2}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  onClick={() => {
                    const nextPct = Math.max(120, Math.round((editorLineSpacing - 0.1) * 100));
                    setLineSpacingDraft((nextPct / 100).toFixed(1));
                    void savePatch({ editorLineSpacing: nextPct });
                  }}
                />
                <input
                  ref={lineSpacingInputRef}
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={1.2}
                  max={2.2}
                  step={0.1}
                  inputMode="decimal"
                  aria-label={t('editorSetLineSpacing')}
                  data-testid="settings-editor-editorLineSpacing"
                  value={lineSpacingDraft}
                  onChange={(e) => setLineSpacingDraft(e.target.value)}
                  onBlur={commitLineSpacing}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitLineSpacing();
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={editorLineSpacing >= 2.2}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  onClick={() => {
                    const nextPct = Math.min(220, Math.round((editorLineSpacing + 0.1) * 100));
                    setLineSpacingDraft((nextPct / 100).toFixed(1));
                    void savePatch({ editorLineSpacing: nextPct });
                  }}
                />
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div className="sheet-row sp-row settings-row--stack-mobile">
            <div>
              <div className="settings-field-title">{t('editorSetWidth')}</div>
            </div>
            <div className="sp-row__control">
              <SegmentedControl<EditorWidthKind>
                role="radiogroup"
                ariaLabel={t('editorSetWidth')}
                testIdPrefix="settings-editor-width"
                value={editorWidth}
                onChange={(next) => void savePatch({ editorWidth: next })}
                options={[
                  { value: 'narrow', label: t('editorSetWidthNarrow') },
                  { value: 'normal', label: t('editorSetWidthNormal') },
                  { value: 'wide', label: t('editorSetWidthWide') },
                  { value: 'full', label: t('editorSetWidthFull') },
                ]}
              />
            </div>
          </div>

          <div className="sheet-divider" />

          <SettingsSwitchRow
            title={t('editorSetWordCount')}
            checked={wordCountShown}
            testId="settings-editor-wordCountShown"
            onChange={(next) => void savePatch({ wordCountShown: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetTypewriter')}
            description={t('editorSetTypewriterDesc')}
            checked={typewriterScrolling}
            testId="settings-editor-typewriterScrolling"
            onChange={(next) => void savePatch({ typewriterScrolling: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetTaskHistory')}
            description={t('editorSetTaskHistoryDesc')}
            checked={taskStatusHistory}
            testId="settings-editor-taskStatusHistory"
            onChange={(next) => void savePatch({ taskStatusHistory: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetPropsExpanded')}
            checked={propertiesExpanded}
            testId="settings-editor-propertiesExpanded"
            onChange={(next) => void savePatch({ propertiesExpanded: next })}
          />
        </SettingsCard>

        {/* 2. Media & code */}
        <SettingsCard title={t('editorSetMediaTitle')}>
          <SettingsSwitchRow
            title={t('editorSetPictureFrames')}
            checked={pictureFrames}
            testId="settings-editor-pictureFrames"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ pictureFrames: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetLightBacking')}
            description={t('editorSetLightBackingDesc')}
            checked={lightPictureBacking}
            testId="settings-editor-lightPictureBacking"
            onChange={(next) => void savePatch({ lightPictureBacking: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetCodeLines')}
            checked={codeLineNumbers}
            testId="settings-editor-codeLineNumbers"
            onChange={(next) => void savePatch({ codeLineNumbers: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetWebPictures')}
            description={t('editorSetWebPicturesDesc')}
            checked={webPicturesShown}
            testId="settings-editor-webPicturesShown"
            onChange={(next) => void savePatch({ webPicturesShown: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetAutoLoadXEmbeds')}
            description={t('editorSetAutoLoadXEmbedsDesc')}
            checked={autoLoadXEmbeds}
            testId="settings-editor-autoLoadXEmbeds"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ autoLoadXEmbeds: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetAutoLoadYouTubeEmbeds')}
            description={t('editorSetAutoLoadYouTubeEmbedsDesc')}
            checked={autoLoadYouTubeEmbeds}
            testId="settings-editor-autoLoadYouTubeEmbeds"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ autoLoadYouTubeEmbeds: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetAutoLoadMediaEmbeds')}
            description={t('editorSetAutoLoadMediaEmbedsDesc')}
            checked={autoLoadMediaEmbeds}
            testId="settings-editor-autoLoadMediaEmbeds"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ autoLoadMediaEmbeds: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetAutoLoadSocialEmbeds')}
            description={t('editorSetAutoLoadSocialEmbedsDesc')}
            checked={autoLoadSocialEmbeds}
            testId="settings-editor-autoLoadSocialEmbeds"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ autoLoadSocialEmbeds: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetAutoLoadLinkPreviews')}
            description={t('editorSetAutoLoadLinkPreviewsDesc')}
            checked={autoLoadLinkPreviews}
            testId="settings-editor-autoLoadLinkPreviews"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ autoLoadLinkPreviews: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('editorSetAutoSaveLinksOffline')}
            description={t('editorSetAutoSaveLinksOfflineDesc')}
            checked={autoSaveLinksOffline}
            testId="settings-editor-autoSaveLinksOffline"
            highlighted={isRowHighlighted?.('editor', 'editor-media')}
            onChange={(next) => void savePatch({ autoSaveLinksOffline: next })}
          />
          {linkPreviewStatus?.supported ? (
            <>
              <div className="sheet-divider" />
              <div
                className="sheet-row sp-row settings-row--stack-mobile"
                data-testid="settings-link-preview-cache-row"
              >
                <div>
                  <div className="settings-field-title">{t('editorSetLinkPreviewCacheTitle')}</div>
                  <div className="settings-field-desc">{t('editorSetLinkPreviewCacheDesc')}</div>
                  <div
                    className="settings-field-desc"
                    role="status"
                    aria-live="polite"
                    data-testid="settings-link-preview-cache-status"
                  >
                    {linkPreviewCacheCleared
                      ? t('editorSetLinkPreviewCacheCleared')
                      : linkPreviewStatus.count === 0
                        ? t('editorSetLinkPreviewCacheEmpty')
                        : t('editorSetLinkPreviewCacheUsage', {
                            count: linkPreviewStatus.count,
                            size: formatPhotoCacheBytes(linkPreviewStatus.totalBytes),
                          })}
                  </div>
                </div>
                <div className="sp-row__control">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    loading={clearingLinkPreviewCache}
                    disabled={clearingLinkPreviewCache || linkPreviewStatus.count === 0}
                    data-testid="settings-link-preview-cache-clear"
                    onClick={() => void handleClearLinkPreviewCache()}
                  >
                    {t('editorSetLinkPreviewCacheClear')}
                  </Button>
                </div>
              </div>
            </>
          ) : null}
          <div className="sheet-divider" />
          <div
            className={`sheet-row sp-row settings-row--stack-mobile ${
              isRowHighlighted?.('editor', 'editor-gym-photo-cache')
                ? 'settings-row--search-match'
                : ''
            }`.trim()}
            data-testid="settings-gym-photo-cache-row"
          >
            <div>
              <div className="settings-field-title">{t('editorSetGymPhotoCacheTitle')}</div>
              <div className="settings-field-desc">{t('editorSetGymPhotoCacheDesc')}</div>
              <div
                className="settings-field-desc"
                role="status"
                aria-live="polite"
                data-testid="settings-gym-photo-cache-status"
              >
                {photoCacheCleared
                  ? t('editorSetGymPhotoCacheCleared')
                  : photoCacheStatus === null || photoCacheStatus.count === 0
                    ? t('editorSetGymPhotoCacheEmpty')
                    : t('editorSetGymPhotoCacheUsage', {
                        count: photoCacheStatus.count,
                        size: formatPhotoCacheBytes(photoCacheStatus.totalBytes),
                      })}
              </div>
            </div>
            <div className="sp-row__control">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={clearingPhotoCache}
                disabled={
                  clearingPhotoCache ||
                  photoCacheStatus === null ||
                  photoCacheStatus.count === 0
                }
                data-testid="settings-gym-photo-cache-clear"
                onClick={() => void handleClearPhotoCache()}
              >
                {t('editorSetGymPhotoCacheClear')}
              </Button>
            </div>
          </div>
        </SettingsCard>

        {/* 3. Spellcheck */}
        <SettingsCard title={t('editorSetSpellTitle')} testId="settings-editor-spellcheck">
          <SettingsSwitchRow
            title={t('editorSetSpellCheck')}
            checked={spellEnabled}
            testId="settings-editor-spellCheck"
            highlighted={isRowHighlighted?.('editor', 'editor-spellcheck')}
            onChange={handleToggleSpellEnabled}
          />

          <fieldset className="sp-fieldset" disabled={!spellEnabled}>
            <div className="sheet-divider" />
            <div className="sheet-row sp-row settings-row--stack-mobile">
              <div>
                <div className="settings-field-title">{t('editorSetSpellLangs')}</div>
                {spellMinWarn ? (
                  <div className="settings-field-desc">{t('editorSetSpellLangMin')}</div>
                ) : null}
              </div>
              <div className="sp-row__control">
                <div className="sp-chiprow" role="group" aria-label={t('editorSetSpellLangs')}>
                  {(
                    [
                      { code: 'en' as const, label: t('editorSetSpellLangEn') },
                      { code: 'pl' as const, label: t('editorSetSpellLangPl') },
                      { code: 'de' as const, label: t('editorSetSpellLangDe') },
                    ] as const
                  ).map((lang) => {
                    const active = spellLanguages.includes(lang.code);
                    return (
                      <Chip
                        key={lang.code}
                        kind={active ? 'accent' : 'neutral'}
                        active={active}
                        ariaPressed={active}
                        icon={active ? <Check size={12} aria-hidden="true" /> : undefined}
                        data-testid={`settings-spell-lang-${lang.code}`}
                        onClick={() => toggleSpellLang(lang.code)}
                      >
                        {lang.label}
                      </Chip>
                    );
                  })}
                </div>
              </div>
            </div>

            <div className="sheet-divider" />
            <div className="sp-subgroup">
              <div className="sp-subgroup__title">
                <span>{t('editorSetDictTitle')}</span>
                <span className="sp-count">
                  {tp('editorSetDictCount', spellDictionary.length)}
                </span>
              </div>
              <TokenField
                items={spellDictionary}
                onAdd={handleAddDictWord}
                onRemove={handleRemoveDictWord}
                placeholder={t('editorSetDictPlaceholder')}
                emptyText={t('editorSetDictEmpty')}
                inputTestId="settings-spell-dict-input"
                addTestId="settings-spell-dict-add"
                itemTestIdPrefix="settings-spell-dict-word"
                removeTestIdPrefix="settings-spell-dict-remove"
                emptyTestId="settings-spell-dict-empty"
                disabled={!spellEnabled}
              />
            </div>
          </fieldset>
        </SettingsCard>
      </div>

      <FontPickerDialog
        open={fontPickerOpen}
        target="editor"
        currentFont={editorFont}
        onApply={(fontName) => void savePatch({ editorFont: fontName })}
        onClose={() => setFontPickerOpen(false)}
      />
    </div>
  );
}
