import { useCallback, useEffect, useRef, useState } from 'react';
import { SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { AppSettingsSnapshot, MediaModelsStatusResult } from '@/rpc';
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
type WhisperSize = 'tiny' | 'base' | 'small' | 'medium';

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

  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [modelsStatus, setModelsStatus] = useState<MediaModelsStatusResult | null>(null);
  const [downloadingSemantic, setDownloadingSemantic] = useState(false);
  const [downloadingWhisper, setDownloadingWhisper] = useState(false);
  const [semanticError, setSemanticError] = useState<string | null>(null);
  const [whisperError, setWhisperError] = useState<string | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastPatchRef = useRef<Partial<AppSettingsSnapshot> | null>(null);

  const isWeb = platform === 'web';

  useEffect(() => {
    if (!client) return;
    let active = true;
    void client
      .call('media.modelsStatus', {})
      .then((res) => {
        if (active) setModelsStatus(res);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [client]);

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
  const semanticModel = settings?.semanticModel ?? 'bge-small-en-v1.5-q4';
  const semanticAutoIndex = settings?.semanticAutoIndex ?? true;
  const whisperModelRaw = settings?.whisperModel ?? 'small';
  const whisperModel: WhisperSize =
    whisperModelRaw === 'tiny' ||
    whisperModelRaw === 'base' ||
    whisperModelRaw === 'medium'
      ? whisperModelRaw
      : 'small';
  const whisperLanguage = settings?.whisperLanguage ?? 'auto';
  const whisperAutoTranscribe = settings?.whisperAutoTranscribe ?? false;
  const whisperLiveDictation = settings?.whisperLiveDictation ?? false;

  const semanticCatalog = modelsStatus?.semanticModels ?? [
    { id: 'bge-small-en-v1.5-q4', kind: 'semantic', name: 'BGE Small v1.5 (Q4 GGUF)', sizeMb: 24, installed: false, active: true, languages: 'en' },
    { id: 'multilingual-e5-small-q4', kind: 'semantic', name: 'Multilingual E5 Small (Q4 GGUF)', sizeMb: 82, installed: false, active: false, languages: 'pl, en, de' },
    { id: 'nomic-embed-text-v1.5-q4', kind: 'semantic', name: 'Nomic Embed Text v1.5 (Q4 GGUF)', sizeMb: 84, installed: false, active: false, languages: 'en, pl, de' },
  ];
  const whisperCatalog = modelsStatus?.whisperModels ?? [
    { id: 'tiny', kind: 'whisper', name: 'Whisper Tiny', sizeMb: 75, installed: false, active: false, languages: 'multilingual' },
    { id: 'base', kind: 'whisper', name: 'Whisper Base', sizeMb: 142, installed: false, active: false, languages: 'multilingual' },
    { id: 'small', kind: 'whisper', name: 'Whisper Small', sizeMb: 466, installed: false, active: true, languages: 'multilingual' },
    { id: 'medium', kind: 'whisper', name: 'Whisper Medium', sizeMb: 1530, installed: false, active: false, languages: 'multilingual' },
  ];

  const activeSemanticInfo =
    semanticCatalog.find((m) => m.id === semanticModel) ?? semanticCatalog[0]!;
  const activeWhisperInfo =
    whisperCatalog.find((m) => m.id === whisperModel) ?? whisperCatalog[2]!;

  const semanticState: ModelDownloadState = downloadingSemantic
    ? 'downloading'
    : semanticError
      ? 'failed'
      : activeSemanticInfo.installed
        ? 'ready'
        : 'missing';

  const whisperState: ModelDownloadState = downloadingWhisper
    ? 'downloading'
    : whisperError
      ? 'failed'
      : activeWhisperInfo.installed
        ? 'ready'
        : 'missing';

  const runModelAction = async (
    kind: 'semantic' | 'whisper',
    modelId: string,
    action: 'download' | 'delete',
  ) => {
    if (!client) return;
    if (kind === 'semantic') {
      setSemanticError(null);
      if (action === 'download') setDownloadingSemantic(true);
    } else {
      setWhisperError(null);
      if (action === 'download') setDownloadingWhisper(true);
    }
    try {
      const next = await client.call('media.modelAction', { kind, modelId, action });
      setModelsStatus(next);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (kind === 'semantic') setSemanticError(msg);
      else setWhisperError(msg);
    } finally {
      if (kind === 'semantic') setDownloadingSemantic(false);
      else setDownloadingWhisper(false);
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

        {/* 2. Local semantic search model */}
        <SettingsCard title={t('mediaSetSemanticTitle')} testId="settings-semantic-model-card">
          {isWeb ? (
            <div className="io-web-notice">{t('commonUnavailableInBuild')}</div>
          ) : (
            <>
              <div
                className={`sheet-row sp-row settings-row--stack-mobile ${
                  isRowHighlighted?.('media', 'media-semantic') ? 'settings-row--search-match' : ''
                }`.trim()}
              >
                <div>
                  <div className="settings-field-title">{t('mediaSetModel')}</div>
                </div>
                <div className="sp-row__control">
                  <select
                    className="b-field"
                    aria-label={t('mediaSetModel')}
                    data-testid="settings-semantic-model-select"
                    value={semanticModel}
                    onChange={(e) => void savePatch({ semanticModel: e.target.value })}
                  >
                    {semanticCatalog.map((m) => (
                      <option key={m.id} value={m.id}>
                        {t('mediaSetModelOption', { name: m.name, size: `${m.sizeMb} MB` })}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <ModelDownloadBlock
                modelName={activeSemanticInfo.name}
                sizeMb={activeSemanticInfo.sizeMb}
                state={semanticState}
                progressPct={downloadingSemantic ? 62 : 0}
                errorMessage={semanticError}
                testIdPrefix="settings-semantic-model"
                onDownload={() => void runModelAction('semantic', activeSemanticInfo.id, 'download')}
                onCancel={() => setDownloadingSemantic(false)}
                onDelete={() => void runModelAction('semantic', activeSemanticInfo.id, 'delete')}
              />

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
        <SettingsCard title={t('mediaSetWhisperTitle')} testId="settings-whisper-card">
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
                    {t('mediaSetWhisperSizeHint', { size: `${activeWhisperInfo.sizeMb} MB` })}
                  </div>
                </div>
                <div className="sp-row__control">
                  <SegmentedControl<WhisperSize>
                    role="radiogroup"
                    ariaLabel={t('mediaSetWhisperSize')}
                    testIdPrefix="settings-whisper-model"
                    value={whisperModel}
                    onChange={(next) => void savePatch({ whisperModel: next })}
                    options={[
                      { value: 'tiny', label: t('mediaSetWhisperTiny') },
                      { value: 'base', label: t('mediaSetWhisperBase') },
                      { value: 'small', label: t('mediaSetWhisperSmall') },
                      { value: 'medium', label: t('mediaSetWhisperMedium') },
                    ]}
                  />
                </div>
              </div>

              <ModelDownloadBlock
                modelName={activeWhisperInfo.name}
                sizeMb={activeWhisperInfo.sizeMb}
                state={whisperState}
                progressPct={downloadingWhisper ? 48 : 0}
                errorMessage={whisperError}
                testIdPrefix="settings-whisper"
                onDownload={() => void runModelAction('whisper', activeWhisperInfo.id, 'download')}
                onCancel={() => setDownloadingWhisper(false)}
                onDelete={() => void runModelAction('whisper', activeWhisperInfo.id, 'delete')}
              />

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
                description={!activeWhisperInfo.installed ? t('mediaSetNeedsModel') : undefined}
                checked={whisperAutoTranscribe}
                disabled={!activeWhisperInfo.installed}
                testId="settings-whisper-auto-transcribe"
                onChange={(next) => void savePatch({ whisperAutoTranscribe: next })}
              />

              <div className="sheet-divider" />

              <SettingsSwitchRow
                title={t('mediaSetWhisperDictation')}
                description={
                  activeWhisperInfo.installed
                    ? t('mediaSetWhisperDictationDesc')
                    : t('mediaSetNeedsModel')
                }
                checked={whisperLiveDictation}
                disabled={!activeWhisperInfo.installed}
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
