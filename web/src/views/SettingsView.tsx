import { FolderOpen, Globe, Moon, Palette, RefreshCw, Sun } from 'lucide-react';
import { useState } from 'react';
import { Button, SegmentedControl } from '@/components';
import { SUPPORTED_LANGUAGES } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type { AccentName, OutlineStyle } from '@/rpc';
import { useAppStore } from '@/store/appStore';

type SettingsSection = 'appearance' | 'language' | 'sync' | 'vault';

const ACCENTS: Array<{
  id: AccentName;
  swatch: string;
  labelKey:
    | 'accentCoral'
    | 'accentRed'
    | 'accentBlue'
    | 'accentGreen'
    | 'accentTeal'
    | 'accentViolet'
    | 'accentGraphite';
}> = [
  { id: 'coral', swatch: '#ff7a66', labelKey: 'accentCoral' },
  { id: 'blue', swatch: '#6ea8fe', labelKey: 'accentBlue' },
  { id: 'green', swatch: '#64c995', labelKey: 'accentGreen' },
  { id: 'teal', swatch: '#4ec7be', labelKey: 'accentTeal' },
  { id: 'violet', swatch: '#b9a2ff', labelKey: 'accentViolet' },
  { id: 'red', swatch: '#e2574c', labelKey: 'accentRed' },
  { id: 'graphite', swatch: '#9aa1b0', labelKey: 'accentGraphite' },
];

export function SettingsView({ compact = false }: { compact?: boolean }) {
  const { t, language } = useI18n();
  const dark = useAppStore((s) => s.dark);
  const newLook = useAppStore((s) => s.newLook);
  const accent = useAppStore((s) => s.accent);
  const outlineStyle = useAppStore((s) => s.outlineStyle);
  const reduceMotion = useAppStore((s) => s.reduceMotion);
  const syncStatus = useAppStore((s) => s.syncStatus);
  const vaultName = useAppStore((s) => s.vaultName);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const openVault = useAppStore((s) => s.openVault);

  const [section, setSection] = useState<SettingsSection>('appearance');

  const navItems: Array<{ id: SettingsSection; label: string; icon: React.ReactNode }> = [
    { id: 'appearance', label: t('settingsSectionAppearance'), icon: <Palette size={17} /> },
    { id: 'language', label: t('settingsSectionLanguage'), icon: <Globe size={17} /> },
    { id: 'sync', label: t('settingsSectionSync'), icon: <RefreshCw size={17} /> },
    { id: 'vault', label: t('settingsSectionVault'), icon: <FolderOpen size={17} /> },
  ];

  return (
    <div
      className={`settings-layout ${compact ? 'settings-layout--mobile' : ''}`.trim()}
      data-testid="settings-view"
    >
      <nav className="settings-nav" aria-label={t('navSettings')}>
        {navItems.map((item) => (
          <button
            key={item.id}
            type="button"
            className={`sheet-row sheet-row--interactive ${section === item.id ? 'sheet-row--active' : ''}`.trim()}
            aria-current={section === item.id ? 'true' : undefined}
            onClick={() => setSection(item.id)}
          >
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
              <span style={{ color: 'var(--brulion-fg-muted)', display: 'inline-flex' }}>
                {item.icon}
              </span>
              <span>{item.label}</span>
            </span>
          </button>
        ))}
      </nav>

      <div>
        {section === 'appearance' ? (
          <div className="sheet-list">
            <h1 className="view-title" style={{ marginBottom: 16 }}>
              {t('settingsSectionAppearance')}
            </h1>

            <div style={{ padding: '8px 12px' }}>
              <div style={{ fontWeight: 600 }}>{t('settingsTheme')}</div>
              <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                {t('settingsThemeDesc')}
              </div>

              <div className="settings-theme-cards" role="radiogroup" aria-label={t('settingsTheme')}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={dark}
                  className={`theme-card ${dark ? 'theme-card--selected' : ''}`.trim()}
                  onClick={() => void setAppearance({ dark: true })}
                >
                  <div className="theme-card__preview" style={{ background: '#000000' }}>
                    <div style={{ background: '#08080a' }} />
                    <div style={{ padding: 8, display: 'flex', flexDirection: 'column', gap: 5 }}>
                      <div style={{ height: 4, width: '65%', background: '#ededf0', borderRadius: 2 }} />
                      <div style={{ height: 3, width: '45%', background: '#ff7a66', borderRadius: 2 }} />
                      <div style={{ height: 3, width: '55%', background: '#f2b33d', borderRadius: 2 }} />
                    </div>
                  </div>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontWeight: 500 }}>
                    <Moon size={15} />
                    {t('settingsThemeDark')}
                  </span>
                </button>

                <button
                  type="button"
                  role="radio"
                  aria-checked={!dark}
                  className={`theme-card ${!dark ? 'theme-card--selected' : ''}`.trim()}
                  onClick={() => void setAppearance({ dark: false })}
                >
                  <div className="theme-card__preview" style={{ background: '#fbfcfd' }}>
                    <div style={{ background: '#e9ecf0' }} />
                    <div style={{ padding: 8, display: 'flex', flexDirection: 'column', gap: 5 }}>
                      <div style={{ height: 4, width: '65%', background: '#1f2430', borderRadius: 2 }} />
                      <div style={{ height: 3, width: '45%', background: '#b8461c', borderRadius: 2 }} />
                      <div style={{ height: 3, width: '55%', background: '#8a5900', borderRadius: 2 }} />
                    </div>
                  </div>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontWeight: 500 }}>
                    <Sun size={15} />
                    {t('settingsThemeLight')}
                  </span>
                </button>
              </div>
            </div>

            <div className="sheet-divider" />

            <div className="sheet-row" style={{ flexDirection: 'column', alignItems: 'flex-start' }}>
              <div>
                <div style={{ fontWeight: 600 }}>{t('settingsAccent')}</div>
                <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                  {t('settingsAccentDesc')}
                </div>
              </div>
              <div className="accent-swatches">
                {ACCENTS.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className={`accent-swatch ${accent === item.id ? 'accent-swatch--active' : ''}`.trim()}
                    aria-pressed={accent === item.id}
                    onClick={() => void setAppearance({ accent: item.id })}
                  >
                    <span className="accent-swatch__dot" style={{ background: item.swatch }} />
                    <span>{t(item.labelKey)}</span>
                  </button>
                ))}
              </div>
            </div>

            <div className="sheet-divider" />

            <div className="sheet-row">
              <div>
                <div style={{ fontWeight: 600 }}>{t('settingsOutlineStyle')}</div>
                <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                  {t('settingsOutlineStyleDesc')}
                </div>
              </div>
              <SegmentedControl<OutlineStyle>
                ariaLabel={t('settingsOutlineStyle')}
                value={outlineStyle}
                onChange={(value) => void setAppearance({ outlineStyle: value })}
                options={[
                  { value: 'dots', label: t('settingsOutlineDots') },
                  { value: 'lines', label: t('settingsOutlineLines') },
                ]}
              />
            </div>

            <div className="sheet-divider" />

            <div className="sheet-row">
              <div>
                <div style={{ fontWeight: 600 }}>{t('settingsReduceMotion')}</div>
                <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                  {t('settingsReduceMotionDesc')}
                </div>
              </div>
              <Button
                variant={reduceMotion ? 'primary' : 'secondary'}
                size="sm"
                aria-pressed={reduceMotion}
                onClick={() => void setAppearance({ reduceMotion: !reduceMotion })}
              >
                {reduceMotion ? 'ON' : 'OFF'}
              </Button>
            </div>

            <div className="sheet-row">
              <div>
                <div style={{ fontWeight: 600 }}>{t('settingsNewLook')}</div>
                <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                  {t('settingsNewLookDesc')}
                </div>
              </div>
              <Button
                variant={newLook ? 'primary' : 'secondary'}
                size="sm"
                aria-pressed={newLook}
                onClick={() => void setAppearance({ newLook: !newLook })}
              >
                {newLook ? 'ON' : 'OFF'}
              </Button>
            </div>
          </div>
        ) : null}

        {section === 'language' ? (
          <div className="sheet-list">
            <h1 className="view-title" style={{ marginBottom: 8 }}>
              {t('settingsLanguageTitle')}
            </h1>
            <p style={{ margin: '0 0 16px', color: 'var(--brulion-fg-muted)', fontSize: 14 }}>
              {t('settingsLanguageDesc')}
            </p>
            {SUPPORTED_LANGUAGES.map((lang) => (
              <button
                key={lang.code}
                type="button"
                className={`sheet-row sheet-row--interactive ${language === lang.code ? 'sheet-row--active' : ''}`.trim()}
                aria-pressed={language === lang.code}
                onClick={() => void updateSettings({ language: lang.code })}
              >
                <span>{lang.nativeLabel}</span>
                <span className="voice-meta" style={{ color: 'var(--brulion-fg-muted)', fontSize: 12 }}>
                  {lang.code.toUpperCase()}
                </span>
              </button>
            ))}
          </div>
        ) : null}

        {section === 'sync' ? (
          <div className="sheet-list">
            <h1 className="view-title" style={{ marginBottom: 16 }}>
              {t('settingsSectionSync')}
            </h1>
            <div className="sheet-row">
              <div>
                <div style={{ fontWeight: 600 }}>{t('settingsSyncStatusTitle')}</div>
                <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                  {syncStatus.provider} · {t('settingsLastSync', { time: syncStatus.lastSyncedAt })}
                </div>
              </div>
              <Button
                variant="primary"
                icon={<RefreshCw size={15} />}
                onClick={() => void triggerSync()}
              >
                {t('settingsSyncNow')}
              </Button>
            </div>
          </div>
        ) : null}

        {section === 'vault' ? (
          <div className="sheet-list">
            <h1 className="view-title" style={{ marginBottom: 16 }}>
              {t('settingsSectionVault')}
            </h1>
            <div className="sheet-row">
              <div>
                <div style={{ fontWeight: 600 }}>{vaultName}</div>
                <div className="voice-meta" style={{ fontSize: 12, color: 'var(--brulion-fg-muted)' }}>
                  {vaultPath}
                </div>
              </div>
            </div>
            <div className="sheet-divider" />
            <div className="shell-tree__section-title">{t('settingsRecentVaults')}</div>
            {recentVaults.map((vault) => (
              <div key={vault.path} className="sheet-row">
                <div>
                  <div style={{ fontWeight: 500 }}>{vault.name}</div>
                  <div className="voice-meta" style={{ fontSize: 12, color: 'var(--brulion-fg-muted)' }}>
                    {vault.path}
                  </div>
                </div>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void openVault(vault.path)}
                >
                  {t('settingsOpenVault')}
                </Button>
              </div>
            ))}
          </div>
        ) : null}
      </div>
    </div>
  );
}
