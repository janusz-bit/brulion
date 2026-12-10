import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Badge, Button, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  semanticModelDelete,
  semanticModelDownload,
  semanticModelPause,
  semanticModelsStatus,
  semanticReindex,
  semanticStatus,
  speechModelDelete,
  speechModelDownload,
  speechModelPause,
  speechModelsStatus,
  subscribeLocalModelProgress,
  type AppSettingsSnapshot,
  type LocalModelProgressDto,
  type MediaModelsStatusResult,
  type SemanticModelsStatusDto,
  type SemanticStatusDto,
  type SpeechModelsStatusDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  ModelDownloadBlock,
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  TokenField,
  type ModelDownloadState,
  type SaveStatusState,
} from './SettingsM7Primitives';

const OCR_FORMATS = ['pdf', 'docx', 'pptx', 'odt', 'epub', 'xlsx'] as const;
type WhisperTier = 'base' | 'small' | 'large-v3-turbo';

function normalizeWhisperTier(raw: string | undefined): WhisperTier {
  const v = (raw ?? 'small').trim().toLowerCase();
  if (v === 'tiny' || v === 'base' || v === 'whisper-base') return 'base';
  if (v === 'medium' || v === 'large' || v === 'large-v3-turbo' || v === 'whisper-large-v3-turbo') {
    return 'large-v3-turbo';
  }
  return 'small';
}

function canonicalWhisperId(tier: WhisperTier): string {
  switch (tier) {
    case 'base':
      return 'whisper-base';
    case 'large-v3-turbo':
      return 'whisper-large-v3-turbo';
    default:
      return 'whisper-small';
  }
}

export function SettingsMediaSection({
  isRowHighlighted,
}: {
  isRowHighlighted?: (section: 'media', rowId: string) => boolean;
}) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const platform = useAppStore((s) => s.platform);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);

  const fallbackDescId = useId();
  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [modelsStatus, setModelsStatus] = useState<MediaModelsStatusResult | null>(null);
  const [nativeSemStatus, setNativeSemStatus] = useState<SemanticStatusDto | null>(null);
  const [nativeSemModels, setNativeSemModels] = useState<SemanticModelsStatusDto | null>(null);
  const [nativeSpeechModels, setNativeSpeechModels] = useState<SpeechModelsStatusDto | null>(null);
  const [liveProgress, setLiveProgress] = useState<Record<string, LocalModelProgressDto>>({});
  const [downloadingSemantic, setDownloadingSemantic] = useState(false);
  const [downloadingWhisper, setDownloadingWhisper] = useState(false);
  const [semanticError, setSemanticError] = useState<string | null>(null);
  const [whisperError, setWhisperError] = useState<string | null>(null);
  const [reindexing, setReindexing] = useState(false);
  const [modelChangedNeedsReindex, setModelChangedNeedsReindex] = useState(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastPatchRef = useRef<Partial<AppSettingsSnapshot> | null>(null);

  const isWeb = platform === 'web';
  const nativeTauri = isTauriRuntime();

  const refreshNativeStatuses = useCallback(async () => {
    if (!nativeTauri) return;
    const [semStat, semMod, spMod] = await Promise.all([
      semanticStatus(),
      semanticModelsStatus(),
      speechModelsStatus(),
    ]);
    setNativeSemStatus(semStat);
    setNativeSemModels(semMod);
    setNativeSpeechModels(spMod);
  }, [nativeTauri]);

  useEffect(() => {
    if (!client) return;
    let active = true;
    void client
      .call('media.modelsStatus', {})
      .then((res) => {
        if (active) setModelsStatus(res);
      })
      .catch(() => {});
    if (nativeTauri) {
      void refreshNativeStatuses();
    }
    return () => {
      active = false;
    };
  }, [client, nativeTauri, refreshNativeStatuses]);

  useEffect(() => {
    if (!nativeTauri) return;
    return subscribeLocalModelProgress((ev) => {
      if (ev.kind !== 'semantic' && ev.kind !== 'speech') return;
      setLiveProgress((prev) => ({ ...prev, [`${ev.kind}:${ev.modelId}`]: ev }));
      if (ev.status === 'ready' || ev.status === 'paused' || ev.status === 'error') {
        void refreshNativeStatuses();
        if (ev.kind === 'semantic' && ev.status === 'ready') {
          setModelChangedNeedsReindex(true);
        }
      }
    });
  }, [nativeTauri, refreshNativeStatuses]);

  useEffect(() => {
    return () => {
      if (timerRef.current) clearTimeout(timerRef.current);
    };
  }, []);

  const savePatch = useCallback(
    async (patch: Partial<AppSettingsSnapshot>) => {
      lastPatchRef.current = patch;
      setSaveStatus('saving');
      if (timerRef.current) clearTimeout(timerRef.current);
      try {
        await updateSettings(patch);
        setSaveStatus('saved');
        timerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
      } catch {
        setSaveStatus('error');
      }
    },
    [updateSettings],
  );

  const ocrEnabled = settings?.ocrEnabled ?? false;
  const ocrFormats = settings?.ocrFormats ?? ['pdf', 'docx', 'pptx', 'odt', 'epub', 'xlsx'];
  const ocrLangTokens = (settings?.ocrLanguages ?? 'pol+eng')
    .split(/[+,\s]+/)
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean);
  const semanticModel = settings?.semanticModel ?? 'multilingual-e5-small';
  const semanticAutoIndex = settings?.semanticAutoIndex ?? true;
  const whisperTier: WhisperTier = normalizeWhisperTier(settings?.whisperModel);
  const whisperCanonId = canonicalWhisperId(whisperTier);
  const whisperLanguage = settings?.whisperLanguage ?? 'auto';
  const whisperAutoTranscribe = settings?.whisperAutoTranscribe ?? false;
  const whisperLiveDictation = settings?.whisperLiveDictation ?? false;

  const semanticCatalog = [
    {
      id: 'multilingual-e5-small',
      kind: 'semantic',
      name: 'Multilingual E5 Small (Q8 GGUF · 132 MB)',
      sizeMb: 132,
      installed:
        nativeSemModels?.models.find((m) => m.id === 'multilingual-e5-small')?.installed ??
        modelsStatus?.semanticModels.find((m) => m.id.includes('e5'))?.installed ??
        false,
      active: true,
      languages: 'pl, en, de',
    },
    ...(modelsStatus?.semanticModels ?? []).filter((m) => !m.id.includes('e5')),
  ];

  const activeSemanticInfo =
    semanticCatalog.find((m) => m.id === semanticModel) ?? semanticCatalog[0]!;
  const isE5Model = activeSemanticInfo.id.includes('e5');

  const nativeSemModelInfo = nativeSemModels?.models[0];
  const liveSemProg = liveProgress[`semantic:${nativeSemModelInfo?.id ?? 'multilingual-e5-small'}`];

  const semanticState: ModelDownloadState = (() => {
    const raw = liveSemProg?.status ?? nativeSemModelInfo?.status;
    if (downloadingSemantic || raw === 'downloading') return 'downloading';
    if (raw === 'verifying') return 'verifying';
    if (raw === 'paused') return 'paused';
    if (semanticError || raw === 'error') return 'failed';
    if (activeSemanticInfo.installed || raw === 'ready') return 'ready';
    return 'missing';
  })();

  const semanticProgressPct =
    liveSemProg?.percent ?? nativeSemModelInfo?.percent ?? (downloadingSemantic ? 62 : 0);

  const nativeWhisperInfo = nativeSpeechModels?.models.find((m) => m.id === whisperCanonId);
  const rpcWhisperInfo = modelsStatus?.whisperModels.find(
    (m) => m.id === whisperTier || m.id === whisperCanonId || normalizeWhisperTier(m.id) === whisperTier,
  );
  const whisperSizeMb = nativeWhisperInfo
    ? Math.max(1, Math.round(nativeWhisperInfo.bytes / (1024 * 1024)))
    : whisperTier === 'base'
      ? 142
      : whisperTier === 'large-v3-turbo'
        ? 574
        : 466;
  const whisperName =
    nativeWhisperInfo?.name ??
    (whisperTier === 'base'
      ? 'Whisper Base'
      : whisperTier === 'large-v3-turbo'
        ? 'Whisper Large v3 Turbo'
        : 'Whisper Small');
  const whisperInstalled = Boolean(nativeWhisperInfo?.installed ?? rpcWhisperInfo?.installed);
  const liveWhisperProg = liveProgress[`speech:${whisperCanonId}`];

  const whisperState: ModelDownloadState = (() => {
    const raw = liveWhisperProg?.status ?? nativeWhisperInfo?.status;
    if (downloadingWhisper || raw === 'downloading') return 'downloading';
    if (raw === 'verifying') return 'verifying';
    if (raw === 'paused') return 'paused';
    if (whisperError || raw === 'error') return 'failed';
    if (whisperInstalled || raw === 'ready') return 'ready';
    return 'missing';
  })();

  const whisperProgressPct =
    liveWhisperProg?.percent ?? nativeWhisperInfo?.percent ?? (downloadingWhisper ? 48 : 0);

  const semanticEngineKind = nativeSemStatus?.engine ?? (semanticState === 'ready' ? 'llama-gguf-e5' : 'local-fallback');
  const semanticEngineLabel =
    semanticEngineKind === 'llama-gguf-e5'
      ? t('mediaSetEngineLlama')
      : semanticEngineKind === 'openai-embeddings'
        ? t('mediaSetEngineOpenai')
        : t('mediaSetEngineFallback');
  const semanticEngineBadgeKind =
    semanticEngineKind === 'llama-gguf-e5'
      ? 'success'
      : semanticEngineKind === 'openai-embeddings'
        ? 'info'
        : 'neutral';

  const whisperRuntimeReady = Boolean(nativeSpeechModels?.runtimeAvailable && whisperInstalled);

  const runModelAction = async (
    kind: 'semantic' | 'whisper',
    modelId: string,
    action: 'download' | 'pause' | 'delete',
  ) => {
    if (kind === 'semantic') {
      setSemanticError(null);
      if (action === 'download') setDownloadingSemantic(true);
    } else {
      setWhisperError(null);
      if (action === 'download') setDownloadingWhisper(true);
    }
    try {
      if (nativeTauri) {
        if (kind === 'semantic') {
          if (action === 'download') {
            const res = await semanticModelDownload(modelId);
            if (res.status === 'error' && res.error) setSemanticError(res.error);
          } else if (action === 'pause') {
            await semanticModelPause(modelId);
          } else {
            await semanticModelDelete(modelId);
          }
        } else {
          if (action === 'download') {
            const res = await speechModelDownload(whisperCanonId);
            if (res.status === 'error' && res.error) setWhisperError(res.error);
          } else if (action === 'pause') {
            await speechModelPause(whisperCanonId);
          } else {
            await speechModelDelete(whisperCanonId);
          }
        }
        await refreshNativeStatuses();
      }
      if (client && action !== 'pause') {
        const rpcModelId =
          kind === 'whisper'
            ? whisperTier === 'large-v3-turbo'
              ? 'medium'
              : whisperTier
            : modelId;
        const next = await client.call('media.modelAction', {
          kind,
          modelId: rpcModelId,
          action,
        });
        setModelsStatus(next);
      }
      if (kind === 'semantic' && action === 'download') {
        setModelChangedNeedsReindex(true);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (kind === 'semantic') setSemanticError(msg);
      else setWhisperError(msg);
    } finally {
      if (kind === 'semantic') setDownloadingSemantic(false);
      else setDownloadingWhisper(false);
    }
  };

  const handleReindex = async () => {
    if (reindexing) return;
    setReindexing(true);
    try {
      if (nativeTauri) {
        await semanticReindex();
        await refreshNativeStatuses();
      } else if (client) {
        const next = await client.call('media.modelAction', {
          kind: 'semantic',
          action: 'reindex',
        });
        setModelsStatus(next);
      }
      setModelChangedNeedsReindex(false);
    } finally {
      setReindexing(false);
    }
  };

  const toggleOcrFormat = (fmt: string) => {
    const exists = ocrFormats.includes(fmt);
    const next = exists ? ocrFormats.filter((f) => f !== fmt) : [...ocrFormats, fmt];
    void savePatch({ ocrFormats: next });
  };

  const updateOcrLangs = (tokens: string[]) => {
    void savePatch({ ocrLanguages: tokens.join('+') });
  };

  const indexedNotesCount =
    nativeSemStatus?.indexedNotes ?? modelsStatus?.semanticIndexedCount ?? 0;
  const totalNotesCount = modelsStatus?.totalNotes ?? indexedNotesCount;

  return (
    <div className="sheet-list" data-testid="settings-section-media">
      <div className="sp-section-head">
        <h1 className="view-title settings-section-title">{t('settingsSectionMedia')}</h1>
        <SettingsSaveStatus
          status={saveStatus}
          testId="settings-media-status"
          onRetry={() => {
            if (lastPatchRef.current) void savePatch(lastPatchRef.current);
          }}
        />
      </div>
      <p className="settings-intro">{t('mediaSetIntro')}</p>

      <div className="sp-stack">
        {/* 1. OCR */}
        <SettingsCard title={t('mediaSetOcrTitle')} testId="settings-ocr-card">
          {isWeb ? (
            <div className="io-web-notice">{t('commonUnavailableInBuild')}</div>
          ) : (
            <>
              <SettingsSwitchRow
                title={t('mediaSetOcrToggle')}
                description={t('mediaSetOcrToggleDesc')}
                checked={ocrEnabled}
                testId="settings-ocr-toggle"
                highlighted={isRowHighlighted?.('media', 'media-ocr')}
                onChange={(next) => void savePatch({ ocrEnabled: next })}
              />

              <fieldset className="sp-fieldset" disabled={!ocrEnabled}>
                <div className="sheet-divider" />
                <div className="sp-subgroup">
                  <div className="sp-subgroup__title">{t('mediaSetOcrFormats')}</div>
                  <div className="sp-checkgrid" role="group" aria-label={t('mediaSetOcrFormats')}>
                    {OCR_FORMATS.map((fmt) => (
                      <label key={fmt} className="sp-check">
                        <input
                          type="checkbox"
                          checked={ocrFormats.includes(fmt)}
                          data-testid={`settings-ocr-format-${fmt}`}
                          onChange={() => toggleOcrFormat(fmt)}
                        />
                        <span>.{fmt}</span>
                      </label>
                    ))}
                  </div>
                </div>

                <div className="sheet-divider" />
                <div className="sp-subgroup">
                  <div className="sp-subgroup__title">{t('mediaSetOcrLangs')}</div>
                  <p className="sp-hint">{t('mediaSetOcrLangsDesc')}</p>
                  <TokenField
                    items={ocrLangTokens}
                    mono
                    disabled={!ocrEnabled}
                    placeholder={t('mediaSetOcrLangPlaceholder')}
                    inputTestId="settings-ocr-lang-input"
                    addTestId="settings-ocr-lang-add"
                    itemTestIdPrefix="settings-ocr-lang"
                    validate={(raw) =>
                      /^[a-z]{3}$/i.test(raw) ? null : t('mediaSetOcrLangInvalid')
                    }
                    onAdd={(code) => updateOcrLangs([...ocrLangTokens, code.toLowerCase()])}
                    onRemove={(code) =>
                      updateOcrLangs(ocrLangTokens.filter((c) => c !== code))
                    }
                  />
                </div>
              </fieldset>
            </>
          )}
        </SettingsCard>

        {/* 2. Local semantic search model (Neural E5 GGUF + PL↔EN Calibration) */}
        <SettingsCard
          title={t('mediaSetSemanticTitle')}
          testId="settings-semantic-model-card"
          headerRight={
            !isWeb ? (
              <Badge
                kind={semanticEngineBadgeKind}
                title={semanticEngineKind === 'local-fallback' ? t('mediaSetEngineFallbackDesc') : undefined}
                aria-describedby={semanticEngineKind === 'local-fallback' ? fallbackDescId : undefined}
                data-testid="settings-semantic-engine"
              >
                {semanticEngineLabel}
              </Badge>
            ) : null
          }
        >
          {isWeb ? (
            <div className="io-web-notice">{t('commonUnavailableInBuild')}</div>
          ) : (
            <>
              <div
                className={`sheet-row sp-row settings-row--stack-mobile ${
                  isRowHighlighted?.('media', 'media-semantic') ? 'settings-row--search-match' : ''
                }`.trim()}
              >
                <div className="sp-model-name">
                  <div className="settings-field-title">{activeSemanticInfo.name}</div>
                  {isE5Model ? (
                    <Badge kind="accent" data-testid="settings-semantic-calibrated">
                      {t('mediaSetBadgeCalibrated')}
                    </Badge>
                  ) : null}
                </div>
                <div className="sp-row__control">
                  <select
                    className="b-field"
                    aria-label={t('mediaSetModel')}
                    data-testid="settings-semantic-model-select"
                    value={activeSemanticInfo.id}
                    onChange={(e) => {
                      setModelChangedNeedsReindex(true);
                      void savePatch({ semanticModel: e.target.value });
                    }}
                  >
                    {semanticCatalog.map((m) => (
                      <option key={m.id} value={m.id}>
                        {t('mediaSetModelOption', { name: m.name, size: `${m.sizeMb} MB` })}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {semanticEngineKind === 'local-fallback' ? (
                <p id={fallbackDescId} className="sp-hint">
                  {t('mediaSetEngineFallbackDesc')}
                </p>
              ) : null}

              <ModelDownloadBlock
                modelName={activeSemanticInfo.name}
                sizeMb={activeSemanticInfo.sizeMb}
                state={semanticState}
                progressPct={semanticProgressPct}
                verified={semanticState === 'ready'}
                errorMessage={semanticError ?? nativeSemModelInfo?.error}
                testIdPrefix="settings-semantic-model"
                onDownload={() => void runModelAction('semantic', activeSemanticInfo.id, 'download')}
                onPause={() => void runModelAction('semantic', activeSemanticInfo.id, 'pause')}
                onResume={() => void runModelAction('semantic', activeSemanticInfo.id, 'download')}
                onCancel={() => void runModelAction('semantic', activeSemanticInfo.id, 'pause')}
                onDelete={() => void runModelAction('semantic', activeSemanticInfo.id, 'delete')}
              />

              <div className="sheet-divider" />

              <div
                className={`sp-engine-row ${modelChangedNeedsReindex ? 'settings-row--search-match' : ''}`.trim()}
                data-testid="settings-semantic-reindex-row"
              >
                <span>
                  {reindexing
                    ? t('mediaSetReindexing', {
                        done: indexedNotesCount,
                        total: Math.max(totalNotesCount, 1),
                      })
                    : modelChangedNeedsReindex
                      ? t('mediaSetReindexNeeded')
                      : t('mediaSetReindexDone', { count: indexedNotesCount })}
                </span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  loading={reindexing}
                  data-testid="settings-semantic-reindex"
                  onClick={() => void handleReindex()}
                >
                  {t('mediaSetReindex')}
                </Button>
              </div>

              <div className="sheet-divider" />
              <SettingsSwitchRow
                title={t('mediaSetAutoReindex')}
                description={t('mediaSetAutoReindexDesc')}
                checked={semanticAutoIndex}
                testId="settings-semantic-auto-reindex"
                onChange={(next) => void savePatch({ semanticAutoIndex: next })}
              />
            </>
          )}
        </SettingsCard>

        {/* 3. Speech (Whisper) */}
        <SettingsCard
          title={t('mediaSetWhisperTitle')}
          testId="settings-whisper-card"
          headerRight={
            !isWeb ? (
              <Badge
                kind={whisperRuntimeReady ? 'success' : 'neutral'}
                data-testid="settings-whisper-runtime"
              >
                {whisperRuntimeReady
                  ? t('mediaSetWhisperRuntimeReady')
                  : t('mediaSetWhisperRuntimeFallback')}
              </Badge>
            ) : null
          }
        >
          {isWeb ? (
            <div className="io-web-notice">{t('commonUnavailableInBuild')}</div>
          ) : (
            <>
              <div
                className={`sheet-row sp-row settings-row--stack-mobile ${
                  isRowHighlighted?.('media', 'media-whisper') ? 'settings-row--search-match' : ''
                }`.trim()}
              >
                <div>
                  <div className="settings-field-title">{t('mediaSetWhisperSize')}</div>
                  <div className="settings-field-desc">
                    {t('mediaSetWhisperSizeHint', { size: `${whisperSizeMb} MB` })}
                  </div>
                </div>
                <div className="sp-row__control">
                  <SegmentedControl<WhisperTier>
                    role="radiogroup"
                    ariaLabel={t('mediaSetWhisperSize')}
                    testIdPrefix="settings-whisper-model"
                    value={whisperTier}
                    onChange={(next) => void savePatch({ whisperModel: next })}
                    options={[
                      { value: 'base', label: t('mediaSetWhisperBase') },
                      { value: 'small', label: t('mediaSetWhisperSmall') },
                      { value: 'large-v3-turbo', label: t('mediaSetWhisperLargeTurbo') },
                    ]}
                  />
                </div>
              </div>

              <ModelDownloadBlock
                modelName={whisperName}
                sizeMb={whisperSizeMb}
                state={whisperState}
                progressPct={whisperProgressPct}
                verified={whisperState === 'ready'}
                errorMessage={whisperError ?? nativeWhisperInfo?.error}
                testIdPrefix="settings-whisper"
                onDownload={() => void runModelAction('whisper', whisperCanonId, 'download')}
                onPause={() => void runModelAction('whisper', whisperCanonId, 'pause')}
                onResume={() => void runModelAction('whisper', whisperCanonId, 'download')}
                onCancel={() => void runModelAction('whisper', whisperCanonId, 'pause')}
                onDelete={() => void runModelAction('whisper', whisperCanonId, 'delete')}
              />

              {!whisperRuntimeReady ? (
                <p className="sp-hint">{t('mediaSetWhisperRuntimeFallbackDesc')}</p>
              ) : null}

              <div className="sheet-divider" />

              <div className="sheet-row sp-row settings-row--stack-mobile">
                <div>
                  <div className="settings-field-title">{t('mediaSetWhisperLang')}</div>
                </div>
                <div className="sp-row__control">
                  <select
                    className="b-field"
                    aria-label={t('mediaSetWhisperLang')}
                    data-testid="settings-whisper-language"
                    value={whisperLanguage}
                    onChange={(e) => void savePatch({ whisperLanguage: e.target.value })}
                  >
                    <option value="auto">{t('mediaSetWhisperLangAuto')}</option>
                    <option value="en">{t('editorSetSpellLangEn')}</option>
                    <option value="pl">{t('editorSetSpellLangPl')}</option>
                    <option value="de">{t('editorSetSpellLangDe')}</option>
                  </select>
                </div>
              </div>

              <div className="sheet-divider" />

              <SettingsSwitchRow
                title={t('mediaSetWhisperAuto')}
                description={!whisperInstalled ? t('mediaSetNeedsModel') : undefined}
                checked={whisperAutoTranscribe}
                disabled={!whisperInstalled}
                testId="settings-whisper-auto-transcribe"
                onChange={(next) => void savePatch({ whisperAutoTranscribe: next })}
              />

              <div className="sheet-divider" />

              <SettingsSwitchRow
                title={t('mediaSetWhisperDictation')}
                description={
                  whisperInstalled
                    ? t('mediaSetWhisperDictationDesc')
                    : t('mediaSetNeedsModel')
                }
                checked={whisperLiveDictation}
                disabled={!whisperInstalled}
                testId="settings-whisper-dictation"
                onChange={(next) => void savePatch({ whisperLiveDictation: next })}
              />
            </>
          )}
        </SettingsCard>
      </div>
    </div>
  );
}
