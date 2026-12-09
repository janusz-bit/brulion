import { Check, Minus, Monitor, Moon, Pipette, Plus, Sun } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { AccentName, ThemeMode, UiDensity } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CustomAccentDialog, FontPickerDialog, type FontTargetKind } from './SettingsM7Dialogs';
import { InlineConfirm, SettingsCard } from './SettingsM7Primitives';

const PRESET_ACCENTS: Array<{
  id: Exclude<AccentName, 'custom'>;
  labelKey:
    | 'accentCoral'
    | 'accentRed'
    | 'accentBlue'
    | 'accentGreen'
    | 'accentTeal'
    | 'accentViolet'
    | 'accentGraphite';
}> = [
  { id: 'coral', labelKey: 'accentCoral' },
  { id: 'blue', labelKey: 'accentBlue' },
  { id: 'green', labelKey: 'accentGreen' },
  { id: 'teal', labelKey: 'accentTeal' },
  { id: 'violet', labelKey: 'accentViolet' },
  { id: 'red', labelKey: 'accentRed' },
  { id: 'graphite', labelKey: 'accentGraphite' },
];

const LIGHT_SURFACES = [
  { id: 'papier2', labelKey: 'lookSurfacePapier2' as const },
  { id: 'paper', labelKey: 'lookSurfacePaper' as const },
  { id: 'white', labelKey: 'lookSurfaceWhite' as const },
];

const DARK_SURFACES = [
  { id: 'nocny2', labelKey: 'lookSurfaceNocny2' as const },
  { id: 'graphite', labelKey: 'lookSurfaceGraphite' as const },
  { id: 'ink', labelKey: 'lookSurfaceInk' as const },
  { id: 'black', labelKey: 'lookSurfaceBlack' as const },
  { id: 'slate', labelKey: 'lookSurfaceSlate' as const },
];

function SurfaceGroup({
  title,
  inUse,
  themeAttr,
  surfaces,
  selected,
  testIdPrefix,
  onSelect,
}: {
  title: string;
  inUse: boolean;
  themeAttr: 'light' | 'dark';
  surfaces: Array<{ id: string; label: string }>;
  selected: string;
  testIdPrefix: string;
  onSelect: (id: string) => void;
}) {
  const { t } = useI18n();
  const refs = useRef<Array<HTMLButtonElement | null>>([]);

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    let nextIdx: number | null = null;
    if (event.key === 'ArrowRight') nextIdx = (idx + 1) % surfaces.length;
    else if (event.key === 'ArrowLeft') nextIdx = (idx - 1 + surfaces.length) % surfaces.length;
    else if (event.key === 'Home') nextIdx = 0;
    else if (event.key === 'End') nextIdx = surfaces.length - 1;
    if (nextIdx !== null) {
      event.preventDefault();
      const target = surfaces[nextIdx];
      if (target) {
        onSelect(target.id);
        refs.current[nextIdx]?.focus();
      }
    }
  };

  return (
    <div className="sp-surface-group">
      <div className="sp-surface-group__head">
        <span className="settings-field-title">{title}</span>
        {inUse ? <Chip kind="neutral">{t('lookSurfaceInUse')}</Chip> : null}
      </div>
      <div className="sp-surfaces" role="radiogroup" aria-label={title}>
        {surfaces.map((s, idx) => {
          const checked = selected === s.id;
          return (
            <button
              key={s.id}
              ref={(el) => {
                refs.current[idx] = el;
              }}
              type="button"
              role="radio"
              aria-checked={checked}
              tabIndex={checked ? 0 : -1}
              className="sp-surface"
              data-testid={`${testIdPrefix}-${s.id}`}
              onClick={() => onSelect(s.id)}
              onKeyDown={(e) => handleKeyDown(e, idx)}
            >
              <div
                className="sp-surface__preview"
                data-theme={themeAttr}
                data-surface-preview={s.id}
                aria-hidden="true"
              >
                <div className="sp-surface__rail" />
                <div className="sp-surface__lines">
                  <span className="sp-surface__line sp-surface__line--ink" />
                  <span className="sp-surface__line sp-surface__line--accent" />
                  <span className="sp-surface__line" />
                </div>
              </div>
              <span className="sp-surface__name">
                <span>{s.label}</span>
                {checked ? <Check size={14} aria-hidden="true" /> : null}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function SettingsAppearanceLook({
  shouldShowRow,
  isRowHighlighted,
}: {
  shouldShowRow: (section: 'appearance', rowId: string) => boolean;
  isRowHighlighted: (section: 'appearance', rowId: string) => boolean;
}) {
  const { t } = useI18n();
  const dark = useAppStore((s) => s.dark);
  const themeMode = useAppStore((s) => s.themeMode);
  const accent = useAppStore((s) => s.accent);
  const customAccent = useAppStore((s) => s.customAccent);
  const lightSurface = useAppStore((s) => s.lightSurface);
  const darkSurface = useAppStore((s) => s.darkSurface);
  const interfaceScale = useAppStore((s) => s.interfaceScale);
  const density = useAppStore((s) => s.density);
  const uiFont = useAppStore((s) => s.uiFont);
  const readingFont = useAppStore((s) => s.readingFont);
  const monoFont = useAppStore((s) => s.monoFont);
  const setAppearance = useAppStore((s) => s.setAppearance);

  const [scaleDraft, setScaleDraft] = useState(interfaceScale);
  const [customAccentOpen, setCustomAccentOpen] = useState(false);
  const [fontPickerTarget, setFontPickerTarget] = useState<FontTargetKind | null>(null);

  useEffect(() => {
    setScaleDraft(interfaceScale);
  }, [interfaceScale]);

  // Listen to OS color-scheme changes while in `system` mode.
  useEffect(() => {
    if (themeMode !== 'system' || typeof window === 'undefined' || !window.matchMedia) return;
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const apply = (isDark: boolean) => {
      if (isDark !== dark) {
        void setAppearance({ themeMode: 'system', dark: isDark });
      }
    };
    const onChange = (e: MediaQueryListEvent) => apply(e.matches);
    mq.addEventListener?.('change', onChange);
    return () => mq.removeEventListener?.('change', onChange);
  }, [themeMode, dark, setAppearance]);

  const handleModeChange = (nextMode: ThemeMode) => {
    if (nextMode === 'system') {
      const osDark =
        typeof window !== 'undefined' && window.matchMedia
          ? window.matchMedia('(prefers-color-scheme: dark)').matches
          : dark;
      void setAppearance({ themeMode: 'system', dark: osDark });
    } else {
      void setAppearance({ themeMode: nextMode, dark: nextMode === 'dark' });
    }
  };

  const commitScale = (next: number) => {
    const clamped = Math.min(125, Math.max(85, Math.round(next / 5) * 5));
    setScaleDraft(clamped);
    if (clamped !== interfaceScale) {
      void setAppearance({ interfaceScale: clamped });
    }
  };

  const currentFontFor = (target: FontTargetKind): string => {
    if (target === 'ui') return uiFont;
    if (target === 'reading') return readingFont;
    return monoFont;
  };

  return (
    <div className="sp-stack">
      {/* Theme Mode & Surfaces */}
      {shouldShowRow('appearance', 'appearance-mode') ||
      shouldShowRow('appearance', 'appearance-surface') ||
      shouldShowRow('appearance', 'appearance-theme') ? (
        <SettingsCard title={t('settingsTheme')} description={t('lookModeDesc')}>
          <div
            className={`sheet-row sp-row settings-row--stack-mobile ${
              isRowHighlighted('appearance', 'appearance-mode') ||
              isRowHighlighted('appearance', 'appearance-theme')
                ? 'settings-row--search-match'
                : ''
            }`.trim()}
          >
            <div>
              <div className="settings-field-title">{t('settingsTheme')}</div>
            </div>
            <div className="sp-row__control">
              <SegmentedControl<ThemeMode>
                role="radiogroup"
                ariaLabel={t('settingsTheme')}
                testIdPrefix="settings-theme-mode"
                value={themeMode}
                onChange={handleModeChange}
                options={[
                  { value: 'system', label: t('lookModeSystem'), icon: <Monitor size={14} aria-hidden="true" /> },
                  { value: 'light', label: t('settingsThemeLight'), icon: <Sun size={14} aria-hidden="true" /> },
                  { value: 'dark', label: t('settingsThemeDark'), icon: <Moon size={14} aria-hidden="true" /> },
                ]}
              />
            </div>
          </div>

          <div className="sheet-divider" />

          <SurfaceGroup
            title={t('lookLightSurface')}
            inUse={!dark}
            themeAttr="light"
            selected={lightSurface}
            testIdPrefix="settings-light-surface"
            surfaces={LIGHT_SURFACES.map((s) => ({ id: s.id, label: t(s.labelKey) }))}
            onSelect={(id) => {
              void setAppearance({ lightSurface: id });
            }}
          />

          <SurfaceGroup
            title={t('lookDarkSurface')}
            inUse={dark}
            themeAttr="dark"
            selected={darkSurface}
            testIdPrefix="settings-dark-surface"
            surfaces={DARK_SURFACES.map((s) => ({ id: s.id, label: t(s.labelKey) }))}
            onSelect={(id) => {
              void setAppearance({ darkSurface: id });
            }}
          />
        </SettingsCard>
      ) : null}

      {/* Accent swatches + Custom accent */}
      {shouldShowRow('appearance', 'appearance-accent') ? (
        <SettingsCard title={t('settingsAccent')}>
          <div
            className={`settings-block ${
              isRowHighlighted('appearance', 'appearance-accent')
                ? 'settings-row--search-match'
                : ''
            }`.trim()}
            data-testid="settings-accent-block"
          >
            <div className="accent-swatches" role="radiogroup" aria-label={t('settingsAccent')}>
              {PRESET_ACCENTS.map((item) => {
                const active = accent === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    className={`accent-swatch ${active ? 'accent-swatch--active' : ''}`}
                    data-testid={`accent-${item.id}`}
                    onClick={() => void setAppearance({ accent: item.id })}
                  >
                    <span className={`accent-swatch__dot accent-swatch__dot--${item.id}`} />
                    <span>{t(item.labelKey)}</span>
                  </button>
                );
              })}
              <button
                type="button"
                aria-haspopup="dialog"
                className={`accent-swatch ${accent === 'custom' ? 'accent-swatch--active' : ''}`}
                data-testid="settings-custom-accent-btn"
                onClick={() => setCustomAccentOpen(true)}
              >
                {customAccent ? (
                  <span
                    className="accent-swatch__dot"
                    style={{ backgroundColor: customAccent }}
                    aria-hidden="true"
                  />
                ) : (
                  <Pipette size={13} aria-hidden="true" />
                )}
                <span>{t('accentCustomBtn')}</span>
              </button>
            </div>
          </div>
        </SettingsCard>
      ) : null}

      {/* Size & Density */}
      {shouldShowRow('appearance', 'appearance-scale') ||
      shouldShowRow('appearance', 'appearance-density') ? (
        <SettingsCard title={`${t('lookScaleTitle')} & ${t('lookDensityTitle')}`}>
          <div
            className={`sheet-row sp-row settings-row--stack-mobile ${
              isRowHighlighted('appearance', 'appearance-scale') ? 'settings-row--search-match' : ''
            }`.trim()}
          >
            <div>
              <div className="settings-field-title">{t('lookScaleTitle')}</div>
              <div className="settings-field-desc">{t('lookScaleDesc')}</div>
            </div>
            <div className="sp-row__control">
              <div className="sp-scale">
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={scaleDraft <= 85}
                  aria-label={t('lookScaleSmaller')}
                  icon={<Minus size={14} />}
                  data-testid="settings-interface-scale-dec"
                  onClick={() => commitScale(scaleDraft - 5)}
                />
                <input
                  type="range"
                  className="sp-range"
                  min={85}
                  max={125}
                  step={5}
                  value={scaleDraft}
                  aria-label={t('lookScaleTitle')}
                  aria-valuetext={`${scaleDraft}%`}
                  data-testid="settings-interface-scale"
                  onChange={(e) => setScaleDraft(Number(e.target.value))}
                  onPointerUp={() => commitScale(scaleDraft)}
                  onKeyUp={(e) => {
                    if (
                      e.key === 'ArrowLeft' ||
                      e.key === 'ArrowRight' ||
                      e.key === 'ArrowUp' ||
                      e.key === 'ArrowDown' ||
                      e.key === 'Home' ||
                      e.key === 'End'
                    ) {
                      commitScale(scaleDraft);
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  disabled={scaleDraft >= 125}
                  aria-label={t('lookScaleLarger')}
                  icon={<Plus size={14} />}
                  data-testid="settings-interface-scale-inc"
                  onClick={() => commitScale(scaleDraft + 5)}
                />
                <output className="sp-scale__value" htmlFor="settings-interface-scale">
                  {scaleDraft}%
                </output>
              </div>
            </div>
          </div>

          <div className="sheet-divider" />

          <div
            className={`sheet-row sp-row settings-row--stack-mobile ${
              isRowHighlighted('appearance', 'appearance-density')
                ? 'settings-row--search-match'
                : ''
            }`.trim()}
          >
            <div>
              <div className="settings-field-title">{t('lookDensityTitle')}</div>
              <div className="settings-field-desc">{t('lookDensityDesc')}</div>
            </div>
            <div className="sp-row__control">
              <SegmentedControl<UiDensity>
                role="radiogroup"
                ariaLabel={t('lookDensityTitle')}
                testIdPrefix="settings-density"
                value={density}
                onChange={(next) => void setAppearance({ density: next })}
                options={[
                  { value: 'compact', label: t('lookDensityCompact') },
                  { value: 'comfortable', label: t('lookDensityComfortable') },
                  { value: 'spacious', label: t('lookDensitySpacious') },
                ]}
              />
            </div>
          </div>
        </SettingsCard>
      ) : null}

      {/* Fonts */}
      {shouldShowRow('appearance', 'appearance-fonts') ? (
        <SettingsCard title={t('lookFontsTitle')}>
          {(
            [
              { target: 'ui' as const, label: t('lookFontUi'), value: uiFont, fallback: 'Inter' },
              { target: 'reading' as const, label: t('lookFontReading'), value: readingFont, fallback: 'Literata' },
              { target: 'mono' as const, label: t('lookFontMono'), value: monoFont, fallback: 'JetBrains Mono' },
            ] as const
          ).map((row, idx) => (
            <div key={row.target}>
              {idx > 0 ? <div className="sheet-divider" /> : null}
              <div
                className={`sheet-row sp-row ${
                  isRowHighlighted('appearance', 'appearance-fonts')
                    ? 'settings-row--search-match'
                    : ''
                }`.trim()}
              >
                <div>
                  <div className="settings-field-title">{row.label}</div>
                  <div className="settings-field-desc">
                    <span
                      className="sp-font-current"
                      style={row.value ? { fontFamily: row.value } : undefined}
                    >
                      {row.value || t('lookFontDefault', { name: row.fallback })}
                    </span>
                  </div>
                </div>
                <div className="sp-row__control">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    aria-haspopup="dialog"
                    data-testid={`settings-font-pick-${row.target}`}
                    onClick={() => setFontPickerTarget(row.target)}
                  >
                    {t('lookFontChange')}
                  </Button>
                </div>
              </div>
            </div>
          ))}
        </SettingsCard>
      ) : null}

      {/* Dialogs */}
      <CustomAccentDialog
        open={customAccentOpen}
        initialHex={customAccent}
        dark={dark}
        onApply={(hex) => {
          void setAppearance({ accent: 'custom', customAccent: hex });
        }}
        onReset={() => {
          void setAppearance({ accent: 'coral', customAccent: '' });
        }}
        onClose={() => setCustomAccentOpen(false)}
      />

      <FontPickerDialog
        open={fontPickerTarget !== null}
        target={fontPickerTarget ?? 'ui'}
        currentFont={fontPickerTarget ? currentFontFor(fontPickerTarget) : ''}
        onApply={(fontName) => {
          if (fontPickerTarget === 'ui') void setAppearance({ uiFont: fontName });
          else if (fontPickerTarget === 'reading') void setAppearance({ readingFont: fontName });
          else if (fontPickerTarget === 'mono') void setAppearance({ monoFont: fontName });
        }}
        onClose={() => setFontPickerTarget(null)}
      />
    </div>
  );
}

export function SettingsResetLookRow() {
  const { t } = useI18n();
  const resetLook = useAppStore((s) => s.resetLook);
  const pushToast = useAppStore((s) => s.pushToast);
  const [confirming, setConfirming] = useState(false);

  return (
    <div className="sheet-row sp-row">
      <div>
        <div className="settings-field-title">{t('lookResetTitle')}</div>
        <div className="settings-field-desc">{t('lookResetDesc')}</div>
      </div>
      <div className="sp-row__control">
        {confirming ? (
          <InlineConfirm
            prompt={t('lookResetConfirm')}
            confirmLabel={t('settingsConfirmReset')}
            testId="settings-reset-look-confirm"
            onConfirm={() => {
              setConfirming(false);
              void resetLook().then(() => {
                pushToast({
                  id: `look-reset-${Date.now()}`,
                  message: t('lookResetDone'),
                  tone: 'neutral',
                });
              });
            }}
            onCancel={() => setConfirming(false)}
          />
        ) : (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="settings-reset-look-btn"
            onClick={() => setConfirming(true)}
          >
            {t('lookResetTitle')}
          </Button>
        )}
      </div>
    </div>
  );
}
