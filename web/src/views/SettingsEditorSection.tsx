import { Check, Minus, Plus } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { AppSettingsSnapshot } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { FontPickerDialog } from './SettingsM7Dialogs';
import {
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  TokenField,
  type SaveStatusState,
} from './SettingsM7Primitives';

type EditorWidthKind = 'narrow' | 'normal' | 'wide' | 'full';

export function SettingsEditorSection({
  isRowHighlighted,
}: {
  isRowHighlighted?: (section: 'editor', rowId: string) => boolean;
}) {
  const { t } = useI18n();
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const client = useAppStore((s) => s.client);

  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [fontPickerOpen, setFontPickerOpen] = useState(false);
  const [spellEnabled, setSpellEnabled] = useState(true);
  const [spellLanguages, setSpellLanguages] = useState<string[]>(['en', 'pl', 'de']);
  const [spellDictionary, setSpellDictionary] = useState<string[]>([]);
  const [spellWholePage, setSpellWholePage] = useState(false);
  const [spellMinWarn, setSpellMinWarn] = useState(false);
  const lastPatchRef = useRef<Partial<AppSettingsSnapshot> | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!client) return;
    let active = true;
    void client
      .call('spell.getConfig', {})
      .then((res) => {
        if (!active) return;
        setSpellEnabled(res.enabled);
        setSpellLanguages(res.languages);
        setSpellDictionary(res.dictionaryWords);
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

  const editorSourceMode = settings?.editorSourceMode ?? false;
  const editorFont = settings?.editorFont ?? '';
  const editorFontSize = Math.min(24, Math.max(12, settings?.editorFontSize ?? 15));
  const editorLineSpacing = Math.min(2.2, Math.max(1.2, (settings?.editorLineSpacing ?? 160) / 100));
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
  const webPicturesShown = settings?.webPicturesShown ?? true;

  const toggleSpellLang = async (code: 'en' | 'pl' | 'de') => {
    if (!client) return;
    const active = spellLanguages.includes(code);
    if (active && spellLanguages.length <= 1) {
      setSpellMinWarn(true);
      return;
    }
    setSpellMinWarn(false);
    const next = active
      ? spellLanguages.filter((l) => l !== code)
      : [...spellLanguages, code];
    setSpellLanguages(next);
    setSaveStatus('saving');
    try {
      const res = await client.call('spell.setConfig', { languages: next });
      setSpellLanguages(res.languages);
      setSaveStatus('saved');
      timerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
    } catch {
      setSaveStatus('error');
    }
  };

  const handleToggleSpellEnabled = async (next: boolean) => {
    setSpellEnabled(next);
    if (!client) return;
    setSaveStatus('saving');
    try {
      const res = await client.call('spell.setConfig', { enabled: next });
      setSpellEnabled(res.enabled);
      setSaveStatus('saved');
      timerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
    } catch {
      setSaveStatus('error');
    }
  };

  const handleAddDictWord = async (word: string) => {
    if (!client) return;
    setSaveStatus('saving');
    try {
      const res = await client.call('spell.addWord', { word });
      setSpellDictionary(res.dictionaryWords);
      setSaveStatus('saved');
      timerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
    } catch {
      setSaveStatus('error');
    }
  };

  const handleRemoveDictWord = async (word: string) => {
    if (!client) return;
    setSaveStatus('saving');
    try {
      const nextWords = spellDictionary.filter((w) => w !== word);
      const res = await client.call('spell.setConfig', { dictionaryWords: nextWords });
      setSpellDictionary(res.dictionaryWords);
      setSaveStatus('saved');
      timerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
    } catch {
      setSaveStatus('error');
    }
  };

  return (
    <div className="sheet-list" data-testid="settings-section-editor">
      <div className="sp-section-head">
        <h1 className="view-title settings-section-title">{t('settingsSectionEditor')}</h1>
        <SettingsSaveStatus
          status={saveStatus}
          testId="settings-editor-status"
          onRetry={() => {
            if (lastPatchRef.current) void savePatch(lastPatchRef.current);
          }}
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
                  onClick={() => void savePatch({ editorFontSize: Math.max(12, editorFontSize - 1) })}
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={12}
                  max={24}
                  step={1}
                  aria-label={t('editorSetFontSize')}
                  data-testid="settings-editor-editorFontSize"
                  value={editorFontSize}
                  onChange={(e) => {
                    const n = Number(e.target.value);
                    if (Number.isFinite(n)) {
                      void savePatch({ editorFontSize: Math.min(24, Math.max(12, Math.round(n))) });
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
                  onClick={() => void savePatch({ editorFontSize: Math.min(24, editorFontSize + 1) })}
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
                  onClick={() =>
                    void savePatch({
                      editorLineSpacing: Math.max(120, Math.round((editorLineSpacing - 0.1) * 100)),
                    })
                  }
                />
                <input
                  type="number"
                  className="b-field settings-stepper__input sp-field--short"
                  min={1.2}
                  max={2.2}
                  step={0.1}
                  inputMode="decimal"
                  aria-label={t('editorSetLineSpacing')}
                  data-testid="settings-editor-editorLineSpacing"
                  value={editorLineSpacing.toFixed(1)}
                  onChange={(e) => {
                    const n = Number(e.target.value);
                    if (Number.isFinite(n)) {
                      void savePatch({
                        editorLineSpacing: Math.min(220, Math.max(120, Math.round(n * 100))),
                      });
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
                  onClick={() =>
                    void savePatch({
                      editorLineSpacing: Math.min(220, Math.round((editorLineSpacing + 0.1) * 100)),
                    })
                  }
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
        </SettingsCard>

        {/* 3. Spellcheck */}
        <SettingsCard title={t('editorSetSpellTitle')} testId="settings-editor-spellcheck">
          <SettingsSwitchRow
            title={t('editorSetSpellCheck')}
            checked={spellEnabled}
            testId="settings-editor-spellCheck"
            highlighted={isRowHighlighted?.('editor', 'editor-spellcheck')}
            onChange={(next) => void handleToggleSpellEnabled(next)}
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
                        kind="neutral"
                        active={active}
                        ariaPressed={active}
                        icon={active ? <Check size={12} aria-hidden="true" /> : undefined}
                        data-testid={`settings-spell-lang-${lang.code}`}
                        onClick={() => void toggleSpellLang(lang.code)}
                      >
                        {lang.label}
                      </Chip>
                    );
                  })}
                </div>
              </div>
            </div>

            <div className="sheet-divider" />
            <SettingsSwitchRow
              title={t('editorSetSpellWholePage')}
              description={t('editorSetSpellWholePageDesc')}
              checked={spellWholePage}
              testId="settings-editor-spellWholePage"
              onChange={(next) => setSpellWholePage(next)}
            />

            <div className="sheet-divider" />
            <div className="sp-subgroup">
              <div className="sp-subgroup__title">
                <span>{t('editorSetDictTitle')}</span>
                <span className="sp-count">
                  {t('editorSetDictCount', { count: spellDictionary.length })}
                </span>
              </div>
              <TokenField
                items={spellDictionary}
                onAdd={(w) => void handleAddDictWord(w)}
                onRemove={(w) => void handleRemoveDictWord(w)}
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
