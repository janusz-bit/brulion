import {
  Archive,
  ArrowLeftRight,
  FolderOpen,
  GitCompare,
  Globe,
  HardDriveDownload,
  Lock,
  Moon,
  Palette,
  RefreshCw,
  ShieldCheck,
  Sun,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { SUPPORTED_LANGUAGES } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import {
  getAndroidPermissions,
  getStoredCloseToTray,
  getSyncConfig,
  isDesktopTauri,
  isTauriRuntime,
  normalizeRpcError,
  pickVaultDirectory,
  requestAndroidPermission,
  saveSyncConfig,
  setCloseToTray,
  testSyncConnection,
  type AccentName,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type OutlineStyle,
  type SaveSyncConfigPayload,
  type SyncProviderKind,
  type SyncTestResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

type SettingsSection = 'appearance' | 'language' | 'sync' | 'backups' | 'io' | 'vault';

const ACCENTS: Array<{
  id: AccentName;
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

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function SettingsView({ compact = false }: { compact?: boolean }) {
  const { t, language } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const dark = useAppStore((s) => s.dark);
  const newLook = useAppStore((s) => s.newLook);
  const accent = useAppStore((s) => s.accent);
  const outlineStyle = useAppStore((s) => s.outlineStyle);
  const reduceMotion = useAppStore((s) => s.reduceMotion);
  const syncStatus = useAppStore((s) => s.syncStatus);
  const vaultName = useAppStore((s) => s.vaultName);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const tree = useAppStore((s) => s.tree);
  const backupsInfo = useAppStore((s) => s.backupsInfo);
  const ioFormats = useAppStore((s) => s.ioFormats);
  const ioExportPlan = useAppStore((s) => s.ioExportPlan);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const conflicts = useAppStore((s) => s.conflicts);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const lockVault = useAppStore((s) => s.lockVault);
  const openVault = useAppStore((s) => s.openVault);
  const createBackup = useAppStore((s) => s.createBackup);
  const previewExportPlan = useAppStore((s) => s.previewExportPlan);
  const pushToast = useAppStore((s) => s.pushToast);

  const [section, setSection] = useState<SettingsSection>('appearance');
  const [creatingBackup, setCreatingBackup] = useState(false);

  const desktopNative = isDesktopTauri(platform);
  const nativeTauri = isTauriRuntime();
  const isAndroid = platform === 'android';
  const [closeToTray, setCloseToTrayState] = useState<boolean>(() => getStoredCloseToTray());

  // Native remote/local-folder sync configuration state (Tauri runtime only)
  const [syncProvider, setSyncProvider] = useState<SyncProviderKind>('local');
  const [syncServerUrl, setSyncServerUrl] = useState('');
  const [syncRemoteFolder, setSyncRemoteFolder] = useState('Brulion');
  const [syncUsername, setSyncUsername] = useState('');
  const [syncPassword, setSyncPassword] = useState('');
  const [syncHasPassword, setSyncHasPassword] = useState(false);
  const [syncClearPassword, setSyncClearPassword] = useState(false);
  const [syncLocalFolder, setSyncLocalFolder] = useState('');
  const [testingSync, setTestingSync] = useState(false);
  const [savingSync, setSavingSync] = useState(false);
  const [syncTestResult, setSyncTestResult] = useState<SyncTestResult | null>(null);
  const [androidPermissions, setAndroidPermissions] = useState<AndroidPermissionsState>({
    allFiles: true,
    notifications: true,
    exactAlarms: true,
    fullScreenIntent: true,
  });
  const [requestingPermission, setRequestingPermission] = useState<AndroidPermissionKind | null>(
    null,
  );

  const refreshAndroidPermissions = useCallback(async () => {
    if (!isAndroid) return;
    const next = await getAndroidPermissions();
    setAndroidPermissions(next);
  }, [isAndroid]);

  useEffect(() => {
    if (!isAndroid) return;
    let active = true;
    const refresh = () => {
      void getAndroidPermissions().then((next) => {
        if (active) {
          setAndroidPermissions(next);
        }
      });
    };
    refresh();
    const onVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        refresh();
      }
    };
    window.addEventListener('focus', refresh);
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      active = false;
      window.removeEventListener('focus', refresh);
      document.removeEventListener('visibilitychange', onVisibilityChange);
    };
  }, [isAndroid]);

  useEffect(() => {
    if (!nativeTauri || section !== 'sync') return;
    let active = true;
    void getSyncConfig().then((cfg) => {
      if (!active) return;
      setSyncProvider(cfg.provider);
      setSyncServerUrl(cfg.serverUrl);
      setSyncRemoteFolder(cfg.remoteFolder || 'Brulion');
      setSyncUsername(cfg.username);
      setSyncHasPassword(cfg.hasPassword);
      setSyncPassword('');
      setSyncClearPassword(false);
      setSyncLocalFolder(cfg.localFolder);
      setSyncTestResult(null);
    });
    return () => {
      active = false;
    };
  }, [nativeTauri, section]);

  const buildSyncDraftPayload = (): SaveSyncConfigPayload => ({
    provider: syncProvider,
    serverUrl: syncServerUrl.trim(),
    remoteFolder: syncRemoteFolder.trim(),
    username: syncUsername.trim(),
    password: syncPassword.length > 0 ? syncPassword : null,
    clearPassword: syncClearPassword,
    localFolder: syncLocalFolder.trim(),
  });

  const handleSyncProviderChange = (next: SyncProviderKind) => {
    setSyncProvider(next);
    setSyncTestResult(null);
  };

  const handleBrowseSyncFolder = async () => {
    const picked = await pickVaultDirectory({
      defaultPath: syncLocalFolder.trim() || vaultPath || undefined,
      title: t('settingsSyncLocalFolderLabel'),
    });
    if (picked) {
      setSyncLocalFolder(picked);
      setSyncTestResult(null);
    }
  };

  const handleTestSyncConnection = async () => {
    if (testingSync) return;
    setTestingSync(true);
    setSyncTestResult(null);
    try {
      const result = await testSyncConnection(buildSyncDraftPayload());
      setSyncTestResult(result);
    } finally {
      setTestingSync(false);
    }
  };

  const handleSaveSyncConfig = async () => {
    if (savingSync) return;
    setSavingSync(true);
    try {
      const saved = await saveSyncConfig(buildSyncDraftPayload());
      setSyncProvider(saved.provider);
      setSyncServerUrl(saved.serverUrl);
      setSyncRemoteFolder(saved.remoteFolder);
      setSyncUsername(saved.username);
      setSyncHasPassword(saved.hasPassword);
      setSyncPassword('');
      setSyncClearPassword(false);
      setSyncLocalFolder(saved.localFolder);
      const providerLabel = (() => {
        switch (saved.provider) {
          case 'nextcloud':
            return t('settingsSyncProviderNextcloud');
          case 'webdav':
            return t('settingsSyncProviderWebdav');
          case 'folder':
            return t('settingsSyncProviderFolder');
          case 'local':
            return t('settingsSyncProviderLocal');
        }
      })();
      pushToast({
        id: `sync-config-saved-${Date.now()}`,
        message: t('settingsSyncSavedToast', { provider: providerLabel }),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `sync-config-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSavingSync(false);
    }
  };

  const handleToggleCloseToTray = async () => {
    const next = !closeToTray;
    setCloseToTrayState(next);
    await setCloseToTray(next);
  };

  const handleRequestAndroidPermission = async (kind: AndroidPermissionKind) => {
    setRequestingPermission(kind);
    try {
      const immediate = await requestAndroidPermission(kind);
      if (typeof immediate === 'boolean') {
        setAndroidPermissions((prev) => ({ ...prev, [kind]: immediate }));
      } else {
        await refreshAndroidPermissions();
      }
    } finally {
      setRequestingPermission(null);
    }
  };

  const androidPermissionRows: Array<{
    kind: AndroidPermissionKind;
    title: string;
    desc: string;
    granted: boolean;
  }> = [
    {
      kind: 'allFiles',
      title: t('settingsAndroidPermAllFilesTitle'),
      desc: t('settingsAndroidPermAllFilesDesc'),
      granted: androidPermissions.allFiles,
    },
    {
      kind: 'notifications',
      title: t('settingsAndroidPermNotificationsTitle'),
      desc: t('settingsAndroidPermNotificationsDesc'),
      granted: androidPermissions.notifications,
    },
    {
      kind: 'exactAlarms',
      title: t('settingsAndroidPermExactAlarmsTitle'),
      desc: t('settingsAndroidPermExactAlarmsDesc'),
      granted: androidPermissions.exactAlarms,
    },
    {
      kind: 'fullScreenIntent',
      title: t('settingsAndroidPermFullScreenTitle'),
      desc: t('settingsAndroidPermFullScreenDesc'),
      granted: androidPermissions.fullScreenIntent,
    },
  ];

  // Interactive IO export planner state
  const allPages = useMemo(() => tree?.folders.flatMap((f) => f.pages) ?? [], [tree]);
  const [exportFormat, setExportFormat] = useState<string>('markdown');
  const [exportScope, setExportScope] = useState<'vault' | 'page'>('vault');
  const [exportPageId, setExportPageId] = useState<string>(allPages[0]?.id ?? '');

  useEffect(() => {
    if (!exportPageId && allPages[0]?.id) {
      setExportPageId(allPages[0].id);
    }
  }, [allPages, exportPageId]);

  useEffect(() => {
    if (section === 'io') {
      void previewExportPlan({
        format: exportFormat,
        scope: exportScope,
        pageId: exportScope === 'page' ? exportPageId || allPages[0]?.id : undefined,
      });
    }
  }, [section, exportFormat, exportScope, exportPageId, allPages, previewExportPlan]);

  const handleCreateBackup = async () => {
    setCreatingBackup(true);
    try {
      await createBackup();
    } finally {
      setCreatingBackup(false);
    }
  };

  const syncStateLabel = (() => {
    switch (syncStatus.state) {
      case 'synced':
        return t('syncSynced');
      case 'syncing':
        return t('syncSyncing');
      case 'conflict':
        return t('syncConflict', { count: syncStatus.conflictCount });
      case 'offline':
        return t('syncOffline');
      case 'local':
        return t('syncLocal');
    }
  })();

  const navItems: Array<{ id: SettingsSection; label: string; icon: React.ReactNode }> = [
    { id: 'appearance', label: t('settingsSectionAppearance'), icon: <Palette size={17} /> },
    { id: 'language', label: t('settingsSectionLanguage'), icon: <Globe size={17} /> },
    { id: 'sync', label: t('settingsSectionSync'), icon: <RefreshCw size={17} /> },
    { id: 'backups', label: t('settingsSectionBackups'), icon: <Archive size={17} /> },
    { id: 'io', label: t('settingsSectionIo'), icon: <ArrowLeftRight size={17} /> },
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
            <span className="settings-nav__item">
              <span className="settings-nav__icon">{item.icon}</span>
              <span>{item.label}</span>
            </span>
          </button>
        ))}
      </nav>

      <div>
        {section === 'appearance' ? (
          <div className="sheet-list">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionAppearance')}
            </h1>

            <div className="settings-block">
              <div className="settings-field-title">{t('settingsTheme')}</div>
              <div className="settings-field-desc">{t('settingsThemeDesc')}</div>

              <div className="settings-theme-cards" role="radiogroup" aria-label={t('settingsTheme')}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={dark}
                  className={`theme-card ${dark ? 'theme-card--selected' : ''}`.trim()}
                  onClick={() => void setAppearance({ dark: true })}
                >
                  <div className="theme-card__preview theme-card__preview--dark">
                    <div className="theme-card__rail" />
                    <div className="theme-card__lines">
                      <div className="theme-card__line theme-card__line--ink" />
                      <div className="theme-card__line theme-card__line--accent" />
                      <div className="theme-card__line theme-card__line--warn" />
                    </div>
                  </div>
                  <span className="theme-card__label">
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
                  <div className="theme-card__preview theme-card__preview--light">
                    <div className="theme-card__rail" />
                    <div className="theme-card__lines">
                      <div className="theme-card__line theme-card__line--ink" />
                      <div className="theme-card__line theme-card__line--accent" />
                      <div className="theme-card__line theme-card__line--warn" />
                    </div>
                  </div>
                  <span className="theme-card__label">
                    <Sun size={15} />
                    {t('settingsThemeLight')}
                  </span>
                </button>
              </div>
            </div>

            <div className="sheet-divider" />

            <div className="sheet-row settings-row-col">
              <div>
                <div className="settings-field-title">{t('settingsAccent')}</div>
                <div className="settings-field-desc">{t('settingsAccentDesc')}</div>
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
                    <span className={`accent-swatch__dot accent-swatch__dot--${item.id}`} />
                    <span>{t(item.labelKey)}</span>
                  </button>
                ))}
              </div>
            </div>

            <div className="sheet-divider" />

            <div className="sheet-row">
              <div>
                <div className="settings-field-title">{t('settingsOutlineStyle')}</div>
                <div className="settings-field-desc">{t('settingsOutlineStyleDesc')}</div>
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
                <div className="settings-field-title">{t('settingsReduceMotion')}</div>
                <div className="settings-field-desc">{t('settingsReduceMotionDesc')}</div>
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
                <div className="settings-field-title">{t('settingsNewLook')}</div>
                <div className="settings-field-desc">{t('settingsNewLookDesc')}</div>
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
            <h1 className="view-title settings-section-title">
              {t('settingsLanguageTitle')}
            </h1>
            <p className="settings-intro">{t('settingsLanguageDesc')}</p>
            {SUPPORTED_LANGUAGES.map((lang) => (
              <button
                key={lang.code}
                type="button"
                className={`sheet-row sheet-row--interactive ${language === lang.code ? 'sheet-row--active' : ''}`.trim()}
                aria-pressed={language === lang.code}
                onClick={() => void updateSettings({ language: lang.code })}
              >
                <span>{lang.nativeLabel}</span>
                <span className="voice-meta settings-code-meta">
                  {lang.code.toUpperCase()}
                </span>
              </button>
            ))}
          </div>
        ) : null}

        {section === 'sync' ? (
          <div className="sheet-list" data-testid="settings-sync-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionSync')}
            </h1>
            <div className="sheet-row">
              <div>
                <div className="settings-field-title">{t('settingsSyncStatusTitle')}</div>
                <div className="settings-sync-meta">
                  <span
                    className={`status-dot ${syncStatus.state === 'conflict' ? 'status-dot--conflict' : syncStatus.state === 'offline' ? 'status-dot--offline' : ''}`.trim()}
                    aria-hidden="true"
                  />
                  <span>{syncStateLabel}</span>
                  <span>·</span>
                  <span>{syncStatus.provider}</span>
                  <span>·</span>
                  <span className="voice-meta">
                    {t('settingsLastSync', { time: syncStatus.lastSyncedAt })}
                  </span>
                </div>
              </div>
              <Button
                variant="primary"
                loading={syncStatus.state === 'syncing'}
                icon={<RefreshCw size={15} />}
                onClick={() => void triggerSync()}
              >
                {t('settingsSyncNow')}
              </Button>
            </div>

            {nativeTauri ? (
              <>
                <div className="sheet-divider" />
                <div className="settings-sync-config" data-testid="settings-sync-config">
                  <div className="settings-sync-config__header">
                    <div className="settings-field-title">{t('settingsSyncConfigTitle')}</div>
                    <div className="settings-field-desc">{t('settingsSyncConfigDesc')}</div>
                  </div>

                  <div className="settings-sync-provider-row">
                    <SegmentedControl<SyncProviderKind>
                      ariaLabel={t('settingsSyncProvider')}
                      value={syncProvider}
                      onChange={handleSyncProviderChange}
                      block={compact}
                      options={[
                        { value: 'local', label: t('settingsSyncProviderLocal') },
                        { value: 'nextcloud', label: t('settingsSyncProviderNextcloud') },
                        { value: 'webdav', label: t('settingsSyncProviderWebdav') },
                        { value: 'folder', label: t('settingsSyncProviderFolder') },
                      ]}
                    />
                  </div>

                  {syncProvider === 'nextcloud' || syncProvider === 'webdav' ? (
                    <div className="settings-sync-form">
                      <label className="settings-sync-field" htmlFor="sync-server-url">
                        <span className="settings-sync-label">{t('settingsSyncServerUrlLabel')}</span>
                        <input
                          id="sync-server-url"
                          type="url"
                          className="b-field"
                          data-testid="sync-server-url-input"
                          placeholder={
                            syncProvider === 'nextcloud'
                              ? t('settingsSyncNextcloudUrlPlaceholder')
                              : t('settingsSyncWebdavUrlPlaceholder')
                          }
                          value={syncServerUrl}
                          onChange={(e) => {
                            setSyncServerUrl(e.target.value);
                            setSyncTestResult(null);
                          }}
                        />
                      </label>

                      <label className="settings-sync-field" htmlFor="sync-remote-folder">
                        <span className="settings-sync-label">
                          {t('settingsSyncRemoteFolderLabel')}
                        </span>
                        <input
                          id="sync-remote-folder"
                          type="text"
                          className="b-field"
                          data-testid="sync-remote-folder-input"
                          placeholder={t('settingsSyncRemoteFolderPlaceholder')}
                          value={syncRemoteFolder}
                          onChange={(e) => {
                            setSyncRemoteFolder(e.target.value);
                            setSyncTestResult(null);
                          }}
                        />
                      </label>

                      <label className="settings-sync-field" htmlFor="sync-username">
                        <span className="settings-sync-label">{t('settingsSyncUsernameLabel')}</span>
                        <input
                          id="sync-username"
                          type="text"
                          autoComplete="username"
                          className="b-field"
                          data-testid="sync-username-input"
                          placeholder={t('settingsSyncUsernamePlaceholder')}
                          value={syncUsername}
                          onChange={(e) => {
                            setSyncUsername(e.target.value);
                            setSyncTestResult(null);
                          }}
                        />
                      </label>

                      <div className="settings-sync-field">
                        <label className="settings-sync-label" htmlFor="sync-password">
                          {t('settingsSyncPasswordLabel')}
                        </label>
                        <div className="settings-sync-input-row">
                          <input
                            id="sync-password"
                            type="password"
                            autoComplete="current-password"
                            className="b-field"
                            data-testid="sync-password-input"
                            placeholder={
                              syncHasPassword && !syncClearPassword
                                ? t('settingsSyncPasswordSavedPlaceholder')
                                : t('settingsSyncPasswordPlaceholder')
                            }
                            value={syncPassword}
                            onChange={(e) => {
                              setSyncPassword(e.target.value);
                              if (e.target.value.length > 0) {
                                setSyncClearPassword(false);
                              }
                              setSyncTestResult(null);
                            }}
                          />
                          {syncHasPassword && !syncClearPassword ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              data-testid="sync-clear-password-btn"
                              onClick={() => {
                                setSyncClearPassword(true);
                                setSyncPassword('');
                                setSyncTestResult(null);
                              }}
                            >
                              {t('settingsSyncClearPassword')}
                            </Button>
                          ) : null}
                        </div>
                      </div>
                    </div>
                  ) : null}

                  {syncProvider === 'folder' ? (
                    <div className="settings-sync-form">
                      <div className="settings-sync-field">
                        <label className="settings-sync-label" htmlFor="sync-local-folder">
                          {t('settingsSyncLocalFolderLabel')}
                        </label>
                        <div className="settings-sync-input-row">
                          <input
                            id="sync-local-folder"
                            type="text"
                            className="b-field voice-meta"
                            data-testid="sync-local-folder-input"
                            placeholder={t('settingsSyncLocalFolderPlaceholder')}
                            value={syncLocalFolder}
                            onChange={(e) => {
                              setSyncLocalFolder(e.target.value);
                              setSyncTestResult(null);
                            }}
                          />
                          {desktopNative ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              data-testid="sync-browse-folder-btn"
                              onClick={() => void handleBrowseSyncFolder()}
                            >
                              {t('vaultSwitcherBrowse')}
                            </Button>
                          ) : null}
                        </div>
                      </div>
                    </div>
                  ) : null}

                  <div className="settings-sync-actions">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="sync-test-btn"
                      loading={testingSync}
                      disabled={savingSync}
                      onClick={() => void handleTestSyncConnection()}
                    >
                      {t('settingsSyncTestBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      data-testid="sync-save-btn"
                      loading={savingSync}
                      disabled={testingSync}
                      onClick={() => void handleSaveSyncConfig()}
                    >
                      {t('settingsSyncSaveBtn')}
                    </Button>
                  </div>

                  {syncTestResult ? (
                    <div
                      className={`settings-sync-test-result ${syncTestResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                      data-testid="sync-test-result"
                      role="status"
                    >
                      <Chip kind={syncTestResult.ok ? 'done' : 'overdue'}>
                        {syncTestResult.ok
                          ? t('settingsSyncTestOk')
                          : t('settingsSyncTestFailed')}
                      </Chip>
                      <div className="settings-sync-test-result__text">
                        <span>{syncTestResult.message}</span>
                        {syncTestResult.resolvedUrl ? (
                          <code className="inline-code settings-sync-resolved-url">
                            {syncTestResult.resolvedUrl}
                          </code>
                        ) : null}
                      </div>
                    </div>
                  ) : null}
                </div>
              </>
            ) : null}

            <div className="sheet-divider" />

            <div className="sheet-row">
              <span className="settings-field-desc">{t('settingsSyncProvider')}</span>
              <span className="voice-meta">{syncStatus.provider}</span>
            </div>
            <div className="sheet-row">
              <span className="settings-field-desc">{t('settingsSyncStatusTitle')}</span>
              <div className="settings-conflicts-actions">
                <Chip kind={syncStatus.conflictCount > 0 ? 'overdue' : 'done'}>
                  <span className="voice-meta">
                    {t('settingsSyncConflicts', { count: syncStatus.conflictCount })}
                  </span>
                </Chip>
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<GitCompare size={14} />}
                  onClick={() => setConflictModalOpen(true)}
                >
                  {t('conflictsOpenResolver')}
                  {conflicts.length > 0 ? ` (${conflicts.length})` : ''}
                </Button>
              </div>
            </div>
          </div>
        ) : null}

        {section === 'backups' ? (
          <div className="sheet-list" data-testid="settings-backups-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionBackups')}
            </h1>
            <p className="settings-intro">{t('settingsBackupsDesc')}</p>

            <div className="sheet-row">
              <div>
                <div className="settings-field-title">{t('settingsBackupsFolder')}</div>
                <div className="voice-meta settings-code-meta">
                  {backupsInfo?.folder ?? '—'}
                </div>
                {backupsInfo ? (
                  <div className="settings-field-desc voice-meta">
                    {t('settingsBackupsKeep', { count: backupsInfo.keep })}
                  </div>
                ) : null}
              </div>
              <Button
                variant="primary"
                loading={creatingBackup}
                icon={<HardDriveDownload size={15} />}
                onClick={() => void handleCreateBackup()}
              >
                {t('settingsBackupsCreate')}
              </Button>
            </div>

            <div className="sheet-divider" />

            {backupsInfo && backupsInfo.backups.length > 0 ? (
              <div className="settings-table-wrap">
                <table className="settings-table">
                  <thead>
                    <tr>
                      <th>{t('settingsBackupsColName')}</th>
                      <th>{t('settingsBackupsColDate')}</th>
                      <th>{t('settingsBackupsColSize')}</th>
                      <th>{t('settingsBackupsColStatus')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {backupsInfo.backups.map((entry) => (
                      <tr key={entry.name}>
                        <td className="voice-meta">{entry.name}</td>
                        <td className="voice-meta">{entry.createdAt}</td>
                        <td className="voice-meta">{formatBytes(entry.sizeBytes)}</td>
                        <td>
                          <Chip kind={entry.complete ? 'done' : 'overdue'}>
                            {entry.complete
                              ? t('settingsBackupsComplete')
                              : t('settingsBackupsIncomplete')}
                          </Chip>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              <EmptyState message={t('settingsBackupsEmpty')} />
            )}
          </div>
        ) : null}

        {section === 'io' ? (
          <div className="sheet-list" data-testid="settings-io-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionIo')}
            </h1>

            <div className="shell-tree__section-title">{t('settingsIoImportTitle')}</div>
            <div className="io-format-list">
              {(ioFormats?.importFormats ?? []).map((fmt) => (
                <div key={fmt.id} className="sheet-row">
                  <div>
                    <div className="settings-field-title">{fmt.name}</div>
                    <div className="settings-field-desc">{fmt.description}</div>
                  </div>
                  <div className="io-ext-chips">
                    {fmt.extensions.map((ext) => (
                      <Chip key={ext} kind="neutral">
                        <span className="voice-meta">{ext}</span>
                      </Chip>
                    ))}
                  </div>
                </div>
              ))}
            </div>

            <div className="sheet-divider" />

            <div className="shell-tree__section-title">{t('settingsIoExportTitle')}</div>

            <div className="settings-block">
              <div className="settings-field-desc">{t('settingsIoFormatLabel')}</div>
              <div className="io-export-formats" role="group" aria-label={t('settingsIoFormatLabel')}>
                {(ioFormats?.exportFormats ?? []).map((fmt) => (
                  <Chip
                    key={fmt.id}
                    kind="neutral"
                    active={exportFormat === fmt.id}
                    onClick={() => setExportFormat(fmt.id)}
                  >
                    {fmt.name}
                  </Chip>
                ))}
              </div>
            </div>

            <div className="sheet-row">
              <span className="settings-field-title">{t('settingsIoScopeLabel')}</span>
              <SegmentedControl<'vault' | 'page'>
                ariaLabel={t('settingsIoScopeLabel')}
                value={exportScope}
                onChange={setExportScope}
                options={[
                  { value: 'vault', label: t('settingsIoScopeVault') },
                  { value: 'page', label: t('settingsIoScopePage') },
                ]}
              />
            </div>

            {exportScope === 'page' ? (
              <div className="sheet-row">
                <label htmlFor="io-export-page-select" className="settings-field-title">
                  {t('settingsIoPageLabel')}
                </label>
                <select
                  id="io-export-page-select"
                  className="b-field io-page-select"
                  value={exportPageId}
                  onChange={(e) => setExportPageId(e.target.value)}
                >
                  {allPages.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.title}
                    </option>
                  ))}
                </select>
              </div>
            ) : null}

            <div className="settings-block">
              <Button
                variant="primary"
                onClick={() =>
                  void previewExportPlan({
                    format: exportFormat,
                    scope: exportScope,
                    pageId: exportScope === 'page' ? exportPageId : undefined,
                  })
                }
              >
                {t('settingsIoPreviewBtn')}
              </Button>
            </div>

            {ioExportPlan ? (
              <div className="io-plan-card" data-testid="io-export-plan-preview">
                <div className="io-plan-card__summary">{ioExportPlan.summary}</div>
                <div className="io-plan-card__meta">
                  <Chip kind="neutral">
                    <span className="voice-meta">
                      {t('settingsIoPlanFiles', { count: ioExportPlan.fileCount })}
                    </span>
                  </Chip>
                  <span className="settings-field-desc">{t('settingsIoPlanTarget')}:</span>
                  <code className="inline-code">{ioExportPlan.previewPath}</code>
                </div>
              </div>
            ) : null}
          </div>
        ) : null}

        {section === 'vault' ? (
          <div className="sheet-list" data-testid="settings-vault-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionVault')}
            </h1>
            <div className="sheet-row">
              <div>
                <div className="settings-field-title">{vaultName}</div>
                <div className="voice-meta settings-code-meta">{vaultPath}</div>
              </div>
              <Button
                variant="secondary"
                size="sm"
                icon={<FolderOpen size={14} />}
                onClick={() => setVaultSwitcherOpen(true)}
              >
                {t('vaultSwitcherManageBtn')}
              </Button>
            </div>
            <div className="sheet-divider" />
            <div className="sheet-row">
              <div>
                <div className="settings-field-title">{t('settingsSecurityTitle')}</div>
                <div className="settings-sync-meta">
                  {lockStatus.encryptedVault ? (
                    <Chip kind="accent" icon={<ShieldCheck size={12} />}>
                      {t('lockEncryptedBadge')}
                    </Chip>
                  ) : null}
                  <span className="voice-meta">
                    {t('settingsSecurityDesc', { minutes: lockStatus.autoLockMinutes })}
                  </span>
                </div>
              </div>
              <Button
                variant="secondary"
                size="sm"
                data-testid="settings-lock-btn"
                icon={<Lock size={14} />}
                onClick={() => void lockVault()}
              >
                {t('lockNowButton')}
              </Button>
            </div>
            {desktopNative ? (
              <>
                <div className="sheet-divider" />
                <div className="sheet-row" data-testid="settings-close-to-tray-row">
                  <div>
                    <div className="settings-field-title">{t('settingsCloseToTrayTitle')}</div>
                    <div className="settings-field-desc">{t('settingsCloseToTrayDesc')}</div>
                  </div>
                  <Button
                    variant={closeToTray ? 'primary' : 'secondary'}
                    size="sm"
                    data-testid="settings-close-to-tray-toggle"
                    aria-pressed={closeToTray}
                    onClick={() => void handleToggleCloseToTray()}
                  >
                    {closeToTray ? 'ON' : 'OFF'}
                  </Button>
                </div>
              </>
            ) : null}
            {isAndroid ? (
              <>
                <div className="sheet-divider" />
                <div
                  className="settings-android-permissions"
                  data-testid="settings-android-permissions"
                >
                  <div className="shell-tree__section-title">
                    {t('settingsAndroidPermissionsHeading')}
                  </div>
                  {androidPermissionRows.map((perm) => (
                    <div
                      key={perm.kind}
                      className="sheet-row"
                      data-testid={`settings-android-perm-${perm.kind}`}
                    >
                      <div>
                        <div className="settings-field-title">{perm.title}</div>
                        <div className="settings-field-desc">{perm.desc}</div>
                      </div>
                      <div className="settings-perm-actions">
                        <Chip kind={perm.granted ? 'done' : 'reminder'}>
                          {perm.granted
                            ? t('settingsAndroidPermGranted')
                            : t('settingsAndroidPermActionNeeded')}
                        </Chip>
                        {!perm.granted ? (
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid={`settings-android-perm-btn-${perm.kind}`}
                            loading={requestingPermission === perm.kind}
                            onClick={() => void handleRequestAndroidPermission(perm.kind)}
                          >
                            {t('settingsAndroidPermRequestBtn')}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  ))}
                </div>
              </>
            ) : null}
            <div className="sheet-divider" />
            <div className="shell-tree__section-title">{t('settingsRecentVaults')}</div>
            {recentVaults.map((vault) => (
              <div key={vault.path} className="sheet-row">
                <div>
                  <div className="settings-field-title">{vault.name}</div>
                  <div className="voice-meta settings-code-meta">{vault.path}</div>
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
