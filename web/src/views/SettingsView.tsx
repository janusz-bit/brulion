import {
  Archive,
  ArrowLeftRight,
  Copy,
  Download,
  ExternalLink,
  Eye,
  FileUp,
  FolderOpen,
  GitCompare,
  Globe,
  HardDriveDownload,
  KeyRound,
  Lock,
  Moon,
  Palette,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Sun,
  Upload,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { SUPPORTED_LANGUAGES } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import {
  getAiConfig,
  getAndroidPermissions,
  getStoredCloseToTray,
  getSyncConfig,
  ioRunExport,
  ioRunImport,
  isDesktopTauri,
  isTauriRuntime,
  normalizeRpcError,
  openExternalPath,
  pickImportFile,
  pickVaultDirectory,
  publishPreview,
  publishToFolder,
  requestAndroidPermission,
  saveAiConfig,
  saveSyncConfig,
  setCloseToTray,
  testAiConnection,
  testSyncConnection,
  type AccentName,
  type AiProviderKind,
  type AiTestResult,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type ExportRunResult,
  type ImportRunResult,
  type OutlineStyle,
  type PublishFolderResult,
  type PublishPreviewResult,
  type PublishScopeKind,
  type SaveAiConfigPayload,
  type SaveSyncConfigPayload,
  type SyncProviderKind,
  type SyncTestResult,
} from '@/rpc';
import { useAppStore, type SettingsSectionId } from '@/store/appStore';

type SettingsSection = SettingsSectionId;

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
  const syncRecoveryKey = useAppStore((s) => s.syncRecoveryKey);
  const vaultName = useAppStore((s) => s.vaultName);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const tree = useAppStore((s) => s.tree);
  const activePageId = useAppStore((s) => s.activePageId);
  const tags = useAppStore((s) => s.tags);
  const backupsInfo = useAppStore((s) => s.backupsInfo);
  const ioFormats = useAppStore((s) => s.ioFormats);
  const ioCapabilities = useAppStore((s) => s.ioCapabilities);
  const ioExportPlan = useAppStore((s) => s.ioExportPlan);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const dismissSyncRecoveryKey = useAppStore((s) => s.dismissSyncRecoveryKey);
  const conflicts = useAppStore((s) => s.conflicts);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const lockVault = useAppStore((s) => s.lockVault);
  const openVault = useAppStore((s) => s.openVault);
  const createBackup = useAppStore((s) => s.createBackup);
  const loadIoCapabilities = useAppStore((s) => s.loadIoCapabilities);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const previewExportPlan = useAppStore((s) => s.previewExportPlan);
  const pushToast = useAppStore((s) => s.pushToast);
  const setAiConfigStore = useAppStore((s) => s.setAiConfig);
  const preferredSettingsSection = useAppStore((s) => s.preferredSettingsSection);
  const clearPreferredSettingsSection = useAppStore((s) => s.clearPreferredSettingsSection);

  const [section, setSection] = useState<SettingsSection>(
    () => preferredSettingsSection ?? 'appearance',
  );
  const [creatingBackup, setCreatingBackup] = useState(false);

  const desktopNative = isDesktopTauri(platform);
  const nativeTauri = isTauriRuntime();
  const isAndroid = platform === 'android';
  const [closeToTray, setCloseToTrayState] = useState<boolean>(() => getStoredCloseToTray());

  // Native AI provider configuration state (Tauri runtime only)
  const [aiProvider, setAiProvider] = useState<AiProviderKind>('none');
  const [aiModel, setAiModel] = useState('');
  const [aiBaseUrl, setAiBaseUrl] = useState('');
  const [aiApiKey, setAiApiKey] = useState('');
  const [aiHasApiKey, setAiHasApiKey] = useState(false);
  const [aiClearApiKey, setAiClearApiKey] = useState(false);
  const [aiSystemPrompt, setAiSystemPrompt] = useState('');
  const [testingAi, setTestingAi] = useState(false);
  const [savingAi, setSavingAi] = useState(false);
  const [aiTestResult, setAiTestResult] = useState<AiTestResult | null>(null);

  // Native remote/local-folder sync configuration state (Tauri runtime only)
  const [syncProvider, setSyncProvider] = useState<SyncProviderKind>('local');
  const [syncServerUrl, setSyncServerUrl] = useState('');
  const [syncRemoteFolder, setSyncRemoteFolder] = useState('Brulion');
  const [syncUsername, setSyncUsername] = useState('');
  const [syncPassword, setSyncPassword] = useState('');
  const [syncHasPassword, setSyncHasPassword] = useState(false);
  const [syncClearPassword, setSyncClearPassword] = useState(false);
  const [syncLocalFolder, setSyncLocalFolder] = useState('');
  const [syncE2eEnabled, setSyncE2eEnabled] = useState(false);
  const [syncE2ePassphrase, setSyncE2ePassphrase] = useState('');
  const [syncHasE2ePassphrase, setSyncHasE2ePassphrase] = useState(false);
  const [syncClearE2ePassphrase, setSyncClearE2ePassphrase] = useState(false);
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
      setSyncE2eEnabled(cfg.e2eEnabled);
      setSyncHasE2ePassphrase(cfg.hasE2ePassphrase);
      setSyncE2ePassphrase('');
      setSyncClearE2ePassphrase(false);
      setSyncTestResult(null);
    });
    return () => {
      active = false;
    };
  }, [nativeTauri, section]);

  useEffect(() => {
    if (preferredSettingsSection) {
      setSection(preferredSettingsSection);
      clearPreferredSettingsSection();
    }
  }, [preferredSettingsSection, clearPreferredSettingsSection]);

  useEffect(() => {
    if (!nativeTauri || section !== 'ai') return;
    let active = true;
    void getAiConfig().then((cfg) => {
      if (!active) return;
      setAiProvider(cfg.provider);
      setAiModel(cfg.model);
      setAiBaseUrl(cfg.baseUrl);
      setAiHasApiKey(cfg.hasApiKey);
      setAiApiKey('');
      setAiClearApiKey(false);
      setAiSystemPrompt(cfg.systemPrompt);
      setAiTestResult(null);
      setAiConfigStore(cfg);
    });
    return () => {
      active = false;
    };
  }, [nativeTauri, section, setAiConfigStore]);

  const buildAiDraftPayload = (): SaveAiConfigPayload => ({
    provider: aiProvider,
    baseUrl: aiBaseUrl.trim(),
    model: aiModel.trim(),
    apiKey: aiApiKey.trim().length > 0 ? aiApiKey.trim() : null,
    clearApiKey: aiClearApiKey,
    systemPrompt: aiSystemPrompt.trim(),
  });

  const handleAiProviderChange = (next: AiProviderKind) => {
    setAiProvider(next);
    setAiTestResult(null);
  };

  const handleTestAiConnection = async () => {
    if (testingAi) return;
    setTestingAi(true);
    setAiTestResult(null);
    try {
      const result = await testAiConnection(buildAiDraftPayload());
      setAiTestResult(result);
    } finally {
      setTestingAi(false);
    }
  };

  const handleSaveAiConfig = async () => {
    if (savingAi) return;
    setSavingAi(true);
    try {
      const saved = await saveAiConfig(buildAiDraftPayload());
      setAiProvider(saved.provider);
      setAiModel(saved.model);
      setAiBaseUrl(saved.baseUrl);
      setAiHasApiKey(saved.hasApiKey);
      setAiApiKey('');
      setAiClearApiKey(false);
      setAiSystemPrompt(saved.systemPrompt);
      setAiConfigStore(saved);
      const providerLabel = (() => {
        switch (saved.provider) {
          case 'anthropic':
            return t('settingsAiProviderAnthropic');
          case 'openai':
            return t('settingsAiProviderOpenai');
          case 'none':
            return t('settingsAiProviderNone');
        }
      })();
      pushToast({
        id: `ai-config-saved-${Date.now()}`,
        message: t('settingsAiSavedToast', { provider: providerLabel }),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `ai-config-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSavingAi(false);
    }
  };

  const buildSyncDraftPayload = (): SaveSyncConfigPayload => ({
    provider: syncProvider,
    serverUrl: syncServerUrl.trim(),
    remoteFolder: syncRemoteFolder.trim(),
    username: syncUsername.trim(),
    password: syncPassword.length > 0 ? syncPassword : null,
    clearPassword: syncClearPassword,
    localFolder: syncLocalFolder.trim(),
    e2eEnabled: syncProvider !== 'local' ? syncE2eEnabled : false,
    e2ePassphrase: syncE2ePassphrase.length > 0 ? syncE2ePassphrase : null,
    clearE2ePassphrase: syncClearE2ePassphrase,
  });

  const handleCopyRecoveryKey = async () => {
    if (!syncRecoveryKey) return;
    try {
      await navigator.clipboard?.writeText(syncRecoveryKey);
      pushToast({
        id: `sync-recovery-copied-${Date.now()}`,
        message: t('settingsSyncRecoveryKeyCopiedToast'),
        tone: 'success',
      });
    } catch {
      // Clipboard API may be restricted; the user can still select the monospace key manually.
    }
  };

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
      setSyncE2eEnabled(saved.e2eEnabled);
      setSyncHasE2ePassphrase(saved.hasE2ePassphrase);
      setSyncE2ePassphrase('');
      setSyncClearE2ePassphrase(false);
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

  // Interactive IO export planner & native Import / Export / Publish state
  const allPages = useMemo(() => tree?.folders.flatMap((f) => f.pages) ?? [], [tree]);
  const [exportFormat, setExportFormat] = useState<string>('markdown');
  const [exportScope, setExportScope] = useState<'vault' | 'page'>('vault');
  const [exportPageId, setExportPageId] = useState<string>(
    () => activePageId ?? allPages[0]?.id ?? '',
  );

  // Wave 7B: Native import state
  const [selectedImporterId, setSelectedImporterId] = useState<string>('obsidian');
  const [importSourcePath, setImportSourcePath] = useState<string>('');
  const [importTargetFolder, setImportTargetFolder] = useState<string>('Imported');
  const [runningImport, setRunningImport] = useState<boolean>(false);
  const [importResult, setImportResult] = useState<ImportRunResult | null>(null);
  const [importError, setImportError] = useState<string | null>(null);

  // Wave 7B: Native export state
  const [selectedExporterId, setSelectedExporterId] = useState<string>('markdown-zip');
  const [exportDestPath, setExportDestPath] = useState<string>('');
  const [runningExport, setRunningExport] = useState<boolean>(false);
  const [exportResult, setExportResult] = useState<ExportRunResult | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);

  // Wave 7B: Static site publish state
  const [publishScope, setPublishScope] = useState<PublishScopeKind>('vault');
  const [publishPageId, setPublishPageId] = useState<string>(
    () => activePageId ?? allPages[0]?.id ?? '',
  );
  const [publishTag, setPublishTag] = useState<string>('');
  const [publishSiteTitle, setPublishSiteTitle] = useState<string>(() => vaultName || 'Brulion');
  const [publishIncludeAttachments, setPublishIncludeAttachments] = useState<boolean>(true);
  const [publishProtect, setPublishProtect] = useState<boolean>(false);
  const [publishPassword, setPublishPassword] = useState<string>('');
  const [publishPasswordHint, setPublishPasswordHint] = useState<string>('');
  const [publishDestDir, setPublishDestDir] = useState<string>('');
  const [previewingPublish, setPreviewingPublish] = useState<boolean>(false);
  const [publishingSite, setPublishingSite] = useState<boolean>(false);
  const [publishPreviewResult, setPublishPreviewResult] = useState<PublishPreviewResult | null>(
    null,
  );
  const [publishFolderResult, setPublishFolderResult] = useState<PublishFolderResult | null>(null);
  const [publishError, setPublishError] = useState<string | null>(null);

  useEffect(() => {
    if (!exportPageId && (activePageId || allPages[0]?.id)) {
      setExportPageId(activePageId ?? allPages[0]?.id ?? '');
    }
    if (!publishPageId && (activePageId || allPages[0]?.id)) {
      setPublishPageId(activePageId ?? allPages[0]?.id ?? '');
    }
  }, [activePageId, allPages, exportPageId, publishPageId]);

  useEffect(() => {
    if (nativeTauri && section === 'io') {
      void loadIoCapabilities();
    }
  }, [nativeTauri, section, loadIoCapabilities]);

  useEffect(() => {
    const importers = ioCapabilities?.importers ?? [];
    if (importers.length > 0 && !importers.some((imp) => imp.id === selectedImporterId)) {
      setSelectedImporterId(importers[0]!.id);
    }
    const exporters = ioCapabilities?.exporters ?? [];
    if (exporters.length > 0 && !exporters.some((exp) => exp.id === selectedExporterId)) {
      setSelectedExporterId(exporters[0]!.id);
    }
  }, [ioCapabilities, selectedImporterId, selectedExporterId]);

  useEffect(() => {
    if (section === 'io') {
      void previewExportPlan({
        format: exportFormat,
        scope: exportScope,
        pageId: exportScope === 'page' ? exportPageId || allPages[0]?.id : undefined,
      });
    }
  }, [section, exportFormat, exportScope, exportPageId, allPages, previewExportPlan]);

  const nativeImporters = ioCapabilities?.importers ?? [];
  const nativeExporters = ioCapabilities?.exporters ?? [];
  const selectedImporter =
    nativeImporters.find((imp) => imp.id === selectedImporterId) ?? nativeImporters[0] ?? null;
  const selectedExporter =
    nativeExporters.find((exp) => exp.id === selectedExporterId) ?? nativeExporters[0] ?? null;

  const handleBrowseImportFile = async () => {
    const picked = await pickImportFile({
      defaultPath: vaultPath || undefined,
      title: t('settingsIoImportSourceLabel'),
      extensions: selectedImporter?.extensions,
      filterName: selectedImporter?.name,
    });
    if (picked) {
      setImportSourcePath(picked);
      setImportError(null);
    }
  };

  const handleBrowseImportFolder = async () => {
    const picked = await pickVaultDirectory({
      defaultPath: importSourcePath.trim() || vaultPath || undefined,
      title: t('settingsIoImportSourceLabel'),
    });
    if (picked) {
      setImportSourcePath(picked);
      setImportError(null);
    }
  };

  const handleRunImport = async () => {
    if (runningImport) return;
    const sourcePath = importSourcePath.trim();
    if (!sourcePath) {
      setImportError(t('settingsIoPathRequired'));
      return;
    }
    setRunningImport(true);
    setImportError(null);
    setImportResult(null);
    try {
      const result = await ioRunImport({
        importerId: selectedImporterId,
        sourcePath,
        targetFolder: importTargetFolder.trim(),
      });
      setImportResult(result);
      await refreshCoreData();
      pushToast({
        id: `io-import-ok-${Date.now()}`,
        message: t('settingsIoImportSuccessToast', {
          pages: result.importedPages,
          assets: result.importedAssets,
        }),
        tone: 'success',
      });
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      setImportError(msg);
      pushToast({
        id: `io-import-err-${Date.now()}`,
        message: msg,
        tone: 'danger',
      });
    } finally {
      setRunningImport(false);
    }
  };

  const handleBrowseExportFolder = async () => {
    const picked = await pickVaultDirectory({
      defaultPath: exportDestPath.trim() || vaultPath || undefined,
      title: t('settingsIoExportDestLabel'),
    });
    if (picked) {
      setExportDestPath(picked);
      setExportError(null);
    }
  };

  const handleRunExport = async () => {
    if (runningExport) return;
    const destinationPath = exportDestPath.trim();
    if (!destinationPath) {
      setExportError(t('settingsIoPathRequired'));
      return;
    }
    setRunningExport(true);
    setExportError(null);
    setExportResult(null);
    try {
      const effectivePageId = exportPageId || activePageId || allPages[0]?.id || '';
      const result = await ioRunExport({
        exporterId: selectedExporterId,
        destinationPath,
        pageIds: exportScope === 'page' && effectivePageId ? [effectivePageId] : [],
      });
      setExportResult(result);
      pushToast({
        id: `io-export-ok-${Date.now()}`,
        message: t('settingsIoExportSuccessToast', { files: result.filesWritten }),
        tone: 'success',
      });
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      setExportError(msg);
      pushToast({
        id: `io-export-err-${Date.now()}`,
        message: msg,
        tone: 'danger',
      });
    } finally {
      setRunningExport(false);
    }
  };

  const handleBrowsePublishFolder = async () => {
    const picked = await pickVaultDirectory({
      defaultPath: publishDestDir.trim() || vaultPath || undefined,
      title: t('settingsIoPublishDestLabel'),
    });
    if (picked) {
      setPublishDestDir(picked);
      setPublishError(null);
    }
  };

  const handlePreviewPublish = async () => {
    if (previewingPublish) return;
    setPreviewingPublish(true);
    setPublishError(null);
    try {
      const effectivePageId = publishPageId || activePageId || allPages[0]?.id || '';
      const result = await publishPreview({
        scope: publishScope,
        pageId: publishScope === 'page' ? effectivePageId : undefined,
        tag: publishScope === 'tag' ? publishTag.trim() : undefined,
        siteTitle: publishSiteTitle.trim() || vaultName || 'Brulion',
        includeAttachments: publishIncludeAttachments,
      });
      setPublishPreviewResult(result);
    } catch (err) {
      setPublishError(normalizeRpcError(err).message);
    } finally {
      setPreviewingPublish(false);
    }
  };

  const handlePublishSite = async () => {
    if (publishingSite) return;
    const destinationDir = publishDestDir.trim();
    if (!destinationDir) {
      setPublishError(t('settingsIoPathRequired'));
      return;
    }
    if (publishProtect && publishPassword.length === 0) {
      setPublishError(t('settingsIoPublishPasswordRequired'));
      return;
    }
    setPublishingSite(true);
    setPublishError(null);
    setPublishFolderResult(null);
    try {
      const effectivePageId = publishPageId || activePageId || allPages[0]?.id || '';
      const result = await publishToFolder({
        destinationDir,
        scope: publishScope,
        pageId: publishScope === 'page' ? effectivePageId : undefined,
        tag: publishScope === 'tag' ? publishTag.trim() : undefined,
        siteTitle: publishSiteTitle.trim() || vaultName || 'Brulion',
        includeAttachments: publishIncludeAttachments,
        password: publishProtect ? publishPassword : undefined,
        passwordHint:
          publishProtect && publishPasswordHint.trim().length > 0
            ? publishPasswordHint.trim()
            : undefined,
      });
      setPublishFolderResult(result);
      pushToast({
        id: `io-publish-ok-${Date.now()}`,
        message: t('settingsIoPublishSuccessToast', { files: result.filesWritten }),
        tone: 'success',
      });
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      setPublishError(msg);
      pushToast({
        id: `io-publish-err-${Date.now()}`,
        message: msg,
        tone: 'danger',
      });
    } finally {
      setPublishingSite(false);
    }
  };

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
    { id: 'ai', label: t('settingsSectionAi'), icon: <Sparkles size={17} /> },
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

                  {syncProvider !== 'local' ? (
                    <div className="settings-sync-e2e" data-testid="settings-sync-e2e">
                      <div className="settings-sync-e2e__row">
                        <div>
                          <div className="settings-field-title settings-sync-e2e__heading">
                            <ShieldCheck size={15} />
                            <span>{t('settingsSyncE2eTitle')}</span>
                          </div>
                          <div className="settings-field-desc">{t('settingsSyncE2eDesc')}</div>
                        </div>
                        <Button
                          type="button"
                          variant={syncE2eEnabled ? 'primary' : 'secondary'}
                          size="sm"
                          data-testid="sync-e2e-toggle"
                          aria-pressed={syncE2eEnabled}
                          onClick={() => {
                            setSyncE2eEnabled((prev) => !prev);
                            setSyncTestResult(null);
                          }}
                        >
                          {syncE2eEnabled ? 'ON' : 'OFF'}
                        </Button>
                      </div>

                      {syncE2eEnabled ? (
                        <div className="settings-sync-field">
                          <label className="settings-sync-label" htmlFor="sync-e2e-passphrase">
                            {t('settingsSyncE2ePassphraseLabel')}
                          </label>
                          <div className="settings-sync-input-row">
                            <input
                              id="sync-e2e-passphrase"
                              type="password"
                              autoComplete="new-password"
                              className="b-field"
                              data-testid="sync-e2e-passphrase-input"
                              placeholder={
                                syncHasE2ePassphrase && !syncClearE2ePassphrase
                                  ? t('settingsSyncE2ePassphraseSavedPlaceholder')
                                  : t('settingsSyncE2ePassphrasePlaceholder')
                              }
                              value={syncE2ePassphrase}
                              onChange={(e) => {
                                setSyncE2ePassphrase(e.target.value);
                                if (e.target.value.length > 0) {
                                  setSyncClearE2ePassphrase(false);
                                }
                                setSyncTestResult(null);
                              }}
                            />
                            {syncHasE2ePassphrase && !syncClearE2ePassphrase ? (
                              <Button
                                type="button"
                                variant="secondary"
                                size="sm"
                                data-testid="sync-clear-e2e-passphrase-btn"
                                onClick={() => {
                                  setSyncClearE2ePassphrase(true);
                                  setSyncE2ePassphrase('');
                                  setSyncTestResult(null);
                                }}
                              >
                                {t('settingsSyncClearE2ePassphrase')}
                              </Button>
                            ) : null}
                          </div>
                          <div className="settings-sync-e2e__hint">
                            {t('settingsSyncE2ePassphraseHint')}
                          </div>
                        </div>
                      ) : null}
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
                  {syncRecoveryKey ? (
                    <div
                      className="settings-sync-recovery"
                      data-testid="sync-recovery-key-callout"
                      role="status"
                    >
                      <div className="settings-field-title settings-sync-recovery__header">
                        <KeyRound size={15} />
                        <span>{t('settingsSyncRecoveryKeyTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsSyncRecoveryKeyDesc')}</div>
                      <code
                        className="inline-code settings-sync-recovery__code"
                        data-testid="sync-recovery-key-value"
                      >
                        {syncRecoveryKey}
                      </code>
                      <div className="settings-sync-recovery__actions">
                        <Button
                          type="button"
                          variant="primary"
                          size="sm"
                          icon={<Copy size={14} />}
                          data-testid="sync-recovery-key-copy-btn"
                          onClick={() => void handleCopyRecoveryKey()}
                        >
                          {t('settingsSyncRecoveryKeyCopy')}
                        </Button>
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          icon={<X size={14} />}
                          data-testid="sync-recovery-key-dismiss-btn"
                          onClick={() => dismissSyncRecoveryKey()}
                        >
                          {t('settingsSyncRecoveryKeyDismiss')}
                        </Button>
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

        {section === 'ai' ? (
          <div className="sheet-list" data-testid="settings-ai-section">
            <h1 className="view-title settings-section-title">{t('settingsSectionAi')}</h1>
            <p className="settings-intro">{t('settingsAiDesc')}</p>

            {nativeTauri ? (
              <div className="settings-sync-config" data-testid="settings-ai-config">
                <div className="settings-sync-config__header">
                  <div className="settings-field-title">{t('settingsAiConfigTitle')}</div>
                  <div className="settings-field-desc">{t('settingsAiConfigDesc')}</div>
                </div>

                <div className="settings-sync-provider-row">
                  <SegmentedControl<AiProviderKind>
                    ariaLabel={t('settingsAiProviderLabel')}
                    value={aiProvider}
                    onChange={handleAiProviderChange}
                    block={compact}
                    options={[
                      { value: 'none', label: t('settingsAiProviderNone') },
                      { value: 'anthropic', label: t('settingsAiProviderAnthropic') },
                      { value: 'openai', label: t('settingsAiProviderOpenai') },
                    ]}
                  />
                </div>

                {aiProvider !== 'none' ? (
                  <div className="settings-sync-form">
                    <label className="settings-sync-field" htmlFor="ai-model">
                      <span className="settings-sync-label">{t('settingsAiModelLabel')}</span>
                      <input
                        id="ai-model"
                        type="text"
                        className="b-field"
                        data-testid="ai-model-input"
                        placeholder={
                          aiProvider === 'anthropic'
                            ? t('settingsAiModelPlaceholderAnthropic')
                            : t('settingsAiModelPlaceholderOpenai')
                        }
                        value={aiModel}
                        onChange={(e) => {
                          setAiModel(e.target.value);
                          setAiTestResult(null);
                        }}
                      />
                    </label>

                    <label className="settings-sync-field" htmlFor="ai-base-url">
                      <span className="settings-sync-label">{t('settingsAiBaseUrlLabel')}</span>
                      <input
                        id="ai-base-url"
                        type="url"
                        className="b-field"
                        data-testid="ai-base-url-input"
                        placeholder={
                          aiProvider === 'anthropic'
                            ? t('settingsAiBaseUrlPlaceholderAnthropic')
                            : t('settingsAiBaseUrlPlaceholderOpenai')
                        }
                        value={aiBaseUrl}
                        onChange={(e) => {
                          setAiBaseUrl(e.target.value);
                          setAiTestResult(null);
                        }}
                      />
                    </label>

                    <div className="settings-sync-field">
                      <label className="settings-sync-label" htmlFor="ai-api-key">
                        {t('settingsAiApiKeyLabel')}
                      </label>
                      <div className="settings-sync-input-row">
                        <input
                          id="ai-api-key"
                          type="password"
                          autoComplete="off"
                          className="b-field"
                          data-testid="ai-api-key-input"
                          placeholder={
                            aiHasApiKey && !aiClearApiKey
                              ? t('settingsAiApiKeySavedPlaceholder')
                              : t('settingsAiApiKeyPlaceholder')
                          }
                          value={aiApiKey}
                          onChange={(e) => {
                            setAiApiKey(e.target.value);
                            if (e.target.value.length > 0) {
                              setAiClearApiKey(false);
                            }
                            setAiTestResult(null);
                          }}
                        />
                        {aiHasApiKey && !aiClearApiKey ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-testid="ai-clear-api-key-btn"
                            onClick={() => {
                              setAiClearApiKey(true);
                              setAiApiKey('');
                              setAiTestResult(null);
                            }}
                          >
                            {t('settingsAiClearApiKey')}
                          </Button>
                        ) : null}
                      </div>
                    </div>

                    <label className="settings-sync-field" htmlFor="ai-system-prompt">
                      <span className="settings-sync-label">{t('settingsAiSystemPromptLabel')}</span>
                      <textarea
                        id="ai-system-prompt"
                        rows={3}
                        className="b-field settings-ai-textarea"
                        data-testid="ai-system-prompt-input"
                        placeholder={t('settingsAiSystemPromptPlaceholder')}
                        value={aiSystemPrompt}
                        onChange={(e) => {
                          setAiSystemPrompt(e.target.value);
                          setAiTestResult(null);
                        }}
                      />
                    </label>
                  </div>
                ) : null}

                <div className="settings-sync-actions">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid="ai-test-btn"
                    loading={testingAi}
                    disabled={savingAi}
                    onClick={() => void handleTestAiConnection()}
                  >
                    {t('settingsAiTestBtn')}
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    data-testid="ai-save-btn"
                    loading={savingAi}
                    disabled={testingAi}
                    onClick={() => void handleSaveAiConfig()}
                  >
                    {t('settingsAiSaveBtn')}
                  </Button>
                </div>

                {aiTestResult ? (
                  <div
                    className={`settings-sync-test-result ${aiTestResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                    data-testid="ai-test-result"
                    role="status"
                  >
                    <Chip kind={aiTestResult.ok ? 'done' : 'overdue'}>
                      {aiTestResult.ok ? t('settingsAiTestOk') : t('settingsAiTestFailed')}
                    </Chip>
                    <div className="settings-sync-test-result__text">
                      <span>{aiTestResult.message}</span>
                      {aiTestResult.model ? (
                        <code className="inline-code settings-sync-resolved-url">
                          {aiTestResult.model}
                        </code>
                      ) : null}
                    </div>
                  </div>
                ) : null}
              </div>
            ) : (
              <div className="settings-sync-config" data-testid="settings-ai-web-notice">
                <div className="settings-field-desc">{t('settingsAiWebOnlyNotice')}</div>
              </div>
            )}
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

            {!nativeTauri ? (
              <div className="io-web-notice" data-testid="io-web-only-notice">
                <div className="settings-field-desc">{t('settingsIoWebOnlyNotice')}</div>
              </div>
            ) : null}

            {/* Wave 7B: Real Native Import Card */}
            {nativeTauri ? (
              <div className="io-card" data-testid="io-import-card">
                <div className="io-card__header">
                  <div className="settings-field-title io-card__title">
                    <Upload size={16} />
                    <span>{t('settingsIoImportCardTitle')}</span>
                  </div>
                  <div className="settings-field-desc">{t('settingsIoImportCardDesc')}</div>
                </div>

                <div className="settings-sync-form">
                  <label className="settings-sync-field" htmlFor="io-importer-select">
                    <span className="settings-sync-label">{t('settingsIoImporterLabel')}</span>
                    <select
                      id="io-importer-select"
                      className="b-field"
                      data-testid="io-importer-select"
                      value={selectedImporterId}
                      onChange={(e) => {
                        setSelectedImporterId(e.target.value);
                        setImportResult(null);
                        setImportError(null);
                      }}
                    >
                      {(nativeImporters.length > 0
                        ? nativeImporters
                        : (ioFormats?.importFormats ?? []).map((fmt) => ({
                            id: fmt.id,
                            name: fmt.name,
                            description: fmt.description,
                            extensions: fmt.extensions,
                            acceptsDirectory: true,
                            acceptsFile: true,
                          }))
                      ).map((imp) => (
                        <option key={imp.id} value={imp.id}>
                          {imp.name}
                        </option>
                      ))}
                    </select>
                  </label>

                  {selectedImporter ? (
                    <div className="io-capability-meta">
                      <span className="settings-field-desc">{selectedImporter.description}</span>
                      <div className="io-ext-chips">
                        {selectedImporter.extensions.map((ext) => (
                          <Chip key={ext} kind="neutral">
                            <span className="voice-meta">{ext}</span>
                          </Chip>
                        ))}
                      </div>
                    </div>
                  ) : null}

                  <div className="settings-sync-field">
                    <label className="settings-sync-label" htmlFor="io-import-source">
                      {t('settingsIoImportSourceLabel')}
                    </label>
                    <div className="settings-sync-input-row">
                      <input
                        id="io-import-source"
                        type="text"
                        className="b-field voice-meta"
                        data-testid="io-import-source-input"
                        placeholder={t('settingsIoImportSourcePlaceholder')}
                        value={importSourcePath}
                        onChange={(e) => {
                          setImportSourcePath(e.target.value);
                          setImportError(null);
                        }}
                      />
                      {desktopNative ? (
                        <div className="io-browse-group">
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<FileUp size={14} />}
                            data-testid="io-import-browse-file-btn"
                            onClick={() => void handleBrowseImportFile()}
                          >
                            {t('settingsIoBrowseFileBtn')}
                          </Button>
                          {selectedImporter?.acceptsDirectory !== false ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              icon={<FolderOpen size={14} />}
                              data-testid="io-import-browse-folder-btn"
                              onClick={() => void handleBrowseImportFolder()}
                            >
                              {t('settingsIoBrowseFolderBtn')}
                            </Button>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  </div>

                  <label className="settings-sync-field" htmlFor="io-import-target">
                    <span className="settings-sync-label">{t('settingsIoImportTargetLabel')}</span>
                    <input
                      id="io-import-target"
                      type="text"
                      className="b-field"
                      data-testid="io-import-target-input"
                      placeholder={t('settingsIoImportTargetPlaceholder')}
                      value={importTargetFolder}
                      onChange={(e) => setImportTargetFolder(e.target.value)}
                    />
                  </label>
                </div>

                <div className="settings-sync-actions">
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    icon={<Upload size={14} />}
                    loading={runningImport}
                    data-testid="io-import-run-btn"
                    onClick={() => void handleRunImport()}
                  >
                    {t('settingsIoImportRunBtn')}
                  </Button>
                </div>

                {importError ? (
                  <div
                    className="io-result-banner io-result-banner--error"
                    data-testid="io-import-error"
                    role="alert"
                  >
                    <span>{importError}</span>
                  </div>
                ) : null}

                {importResult ? (
                  <div
                    className="io-result-banner io-result-banner--ok"
                    data-testid="io-import-result"
                    role="status"
                  >
                    <div className="io-result-banner__summary">
                      <Chip kind="done">
                        {t('settingsIoImportSummary', {
                          pages: importResult.importedPages,
                          assets: importResult.importedAssets,
                        })}
                      </Chip>
                      {importResult.targetFolder ? (
                        <Chip kind="neutral">
                          {t('settingsIoImportTargetChip', { folder: importResult.targetFolder })}
                        </Chip>
                      ) : null}
                      {importResult.skipped > 0 ? (
                        <Chip kind="reminder">
                          {t('settingsIoImportSkipped', { count: importResult.skipped })}
                        </Chip>
                      ) : null}
                    </div>
                    {importResult.warnings.length > 0 ? (
                      <div className="io-warnings-box" data-testid="io-import-warnings">
                        <div className="io-warnings-box__title">
                          {t('settingsIoImportWarningsTitle', {
                            count: importResult.warnings.length,
                          })}
                        </div>
                        <ul className="io-warnings-list">
                          {importResult.warnings.slice(0, 8).map((warn, idx) => (
                            <li key={`${idx}-${warn}`}>{warn}</li>
                          ))}
                        </ul>
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : (
              <>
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
              </>
            )}

            <div className="sheet-divider" />

            {/* Export Card (native disk export on Tauri + non-destructive export plan preview everywhere) */}
            <div className="io-card" data-testid="io-export-card">
              <div className="io-card__header">
                <div className="settings-field-title io-card__title">
                  <Download size={16} />
                  <span>
                    {nativeTauri ? t('settingsIoExportCardTitle') : t('settingsIoExportTitle')}
                  </span>
                </div>
                {nativeTauri ? (
                  <div className="settings-field-desc">{t('settingsIoExportCardDesc')}</div>
                ) : null}
              </div>

              {nativeTauri ? (
                <div className="settings-sync-form">
                  <label className="settings-sync-field" htmlFor="io-exporter-select">
                    <span className="settings-sync-label">{t('settingsIoExporterLabel')}</span>
                    <select
                      id="io-exporter-select"
                      className="b-field"
                      data-testid="io-exporter-select"
                      value={selectedExporterId}
                      onChange={(e) => {
                        const nextId = e.target.value;
                        setSelectedExporterId(nextId);
                        setExportResult(null);
                        setExportError(null);
                        if ((ioFormats?.exportFormats ?? []).some((fmt) => fmt.id === nextId)) {
                          setExportFormat(nextId);
                        }
                      }}
                    >
                      {(nativeExporters.length > 0
                        ? nativeExporters
                        : (ioFormats?.exportFormats ?? []).map((fmt) => ({
                            id: fmt.id,
                            name: fmt.name,
                            description: fmt.description,
                            defaultExtension: fmt.extensions[0]?.replace(/^\*/, '') ?? '',
                            producesDirectory: false,
                          }))
                      ).map((exp) => (
                        <option key={exp.id} value={exp.id}>
                          {exp.name}
                        </option>
                      ))}
                    </select>
                  </label>

                  {selectedExporter ? (
                    <div className="io-capability-meta">
                      <span className="settings-field-desc">{selectedExporter.description}</span>
                      {selectedExporter.defaultExtension ? (
                        <Chip kind="neutral">
                          <span className="voice-meta">{selectedExporter.defaultExtension}</span>
                        </Chip>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              ) : (
                <div className="settings-block">
                  <div className="settings-field-desc">{t('settingsIoFormatLabel')}</div>
                  <div
                    className="io-export-formats"
                    role="group"
                    aria-label={t('settingsIoFormatLabel')}
                  >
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
              )}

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

              {nativeTauri ? (
                <>
                  <div className="settings-sync-form">
                    <div className="settings-sync-field">
                      <label className="settings-sync-label" htmlFor="io-export-dest">
                        {t('settingsIoExportDestLabel')}
                      </label>
                      <div className="settings-sync-input-row">
                        <input
                          id="io-export-dest"
                          type="text"
                          className="b-field voice-meta"
                          data-testid="io-export-dest-input"
                          placeholder={t('settingsIoExportDestPlaceholder')}
                          value={exportDestPath}
                          onChange={(e) => {
                            setExportDestPath(e.target.value);
                            setExportError(null);
                          }}
                        />
                        {desktopNative ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<FolderOpen size={14} />}
                            data-testid="io-export-browse-btn"
                            onClick={() => void handleBrowseExportFolder()}
                          >
                            {t('settingsIoBrowseFolderBtn')}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  </div>

                  <div className="settings-sync-actions">
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      icon={<Download size={14} />}
                      loading={runningExport}
                      data-testid="io-export-run-btn"
                      onClick={() => void handleRunExport()}
                    >
                      {t('settingsIoExportRunBtn')}
                    </Button>
                  </div>

                  {exportError ? (
                    <div
                      className="io-result-banner io-result-banner--error"
                      data-testid="io-export-error"
                      role="alert"
                    >
                      <span>{exportError}</span>
                    </div>
                  ) : null}

                  {exportResult ? (
                    <div
                      className="io-result-banner io-result-banner--ok"
                      data-testid="io-export-result"
                      role="status"
                    >
                      <div className="io-result-banner__summary">
                        <Chip kind="done">
                          {t('settingsIoExportSummary', {
                            files: exportResult.filesWritten,
                            size: formatBytes(exportResult.totalBytes),
                          })}
                        </Chip>
                        <code className="inline-code io-result-path">{exportResult.outputPath}</code>
                        {desktopNative ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<ExternalLink size={14} />}
                            data-testid="io-export-open-btn"
                            onClick={() => void openExternalPath(exportResult.outputPath)}
                          >
                            {t('settingsIoExportOpenFolderBtn')}
                          </Button>
                        ) : null}
                      </div>
                      {exportResult.warnings.length > 0 ? (
                        <div className="io-warnings-box">
                          <div className="io-warnings-box__title">
                            {t('settingsIoImportWarningsTitle', {
                              count: exportResult.warnings.length,
                            })}
                          </div>
                          <ul className="io-warnings-list">
                            {exportResult.warnings.slice(0, 8).map((warn, idx) => (
                              <li key={`${idx}-${warn}`}>{warn}</li>
                            ))}
                          </ul>
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </>
              ) : (
                <>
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
                </>
              )}
            </div>

            <div className="sheet-divider" />

            {/* Wave 7B: Real Static Site Publishing Card */}
            <div className="io-card" data-testid="io-publish-card">
              <div className="io-card__header">
                <div className="settings-field-title io-card__title">
                  <Globe size={16} />
                  <span>{t('settingsIoPublishCardTitle')}</span>
                </div>
                <div className="settings-field-desc">{t('settingsIoPublishCardDesc')}</div>
              </div>

              {nativeTauri ? (
                <>
                  <div className="settings-sync-form">
                    <label className="settings-sync-field" htmlFor="io-publish-scope">
                      <span className="settings-sync-label">{t('settingsIoPublishScopeLabel')}</span>
                      <select
                        id="io-publish-scope"
                        className="b-field"
                        data-testid="io-publish-scope-select"
                        value={publishScope}
                        onChange={(e) => {
                          setPublishScope(e.target.value as PublishScopeKind);
                          setPublishPreviewResult(null);
                          setPublishError(null);
                        }}
                      >
                        <option value="vault">{t('settingsIoPublishScopeVault')}</option>
                        <option value="page">{t('settingsIoPublishScopePage')}</option>
                        <option value="tag">{t('settingsIoPublishScopeTag')}</option>
                      </select>
                    </label>

                    {publishScope === 'page' ? (
                      <label className="settings-sync-field" htmlFor="io-publish-page">
                        <span className="settings-sync-label">{t('settingsIoPublishPageLabel')}</span>
                        <select
                          id="io-publish-page"
                          className="b-field"
                          data-testid="io-publish-page-select"
                          value={publishPageId}
                          onChange={(e) => {
                            setPublishPageId(e.target.value);
                            setPublishPreviewResult(null);
                          }}
                        >
                          {allPages.map((p) => (
                            <option key={p.id} value={p.id}>
                              {p.title}
                            </option>
                          ))}
                        </select>
                      </label>
                    ) : null}

                    {publishScope === 'tag' ? (
                      <label className="settings-sync-field" htmlFor="io-publish-tag">
                        <span className="settings-sync-label">{t('settingsIoPublishTagLabel')}</span>
                        <input
                          id="io-publish-tag"
                          type="text"
                          list="io-publish-tags-datalist"
                          className="b-field"
                          data-testid="io-publish-tag-input"
                          placeholder={t('settingsIoPublishTagPlaceholder')}
                          value={publishTag}
                          onChange={(e) => {
                            setPublishTag(e.target.value);
                            setPublishPreviewResult(null);
                            setPublishError(null);
                          }}
                        />
                        <datalist id="io-publish-tags-datalist">
                          {tags.map((entry) => (
                            <option key={entry.name} value={entry.name} />
                          ))}
                        </datalist>
                      </label>
                    ) : null}

                    <label className="settings-sync-field" htmlFor="io-publish-title">
                      <span className="settings-sync-label">{t('settingsIoPublishTitleLabel')}</span>
                      <input
                        id="io-publish-title"
                        type="text"
                        className="b-field"
                        data-testid="io-publish-title-input"
                        placeholder={t('settingsIoPublishTitlePlaceholder')}
                        value={publishSiteTitle}
                        onChange={(e) => setPublishSiteTitle(e.target.value)}
                      />
                    </label>

                    <div className="io-toggle-row">
                      <div>
                        <div className="settings-field-title">
                          {t('settingsIoPublishIncludeAttachmentsLabel')}
                        </div>
                        <div className="settings-field-desc">
                          {t('settingsIoPublishIncludeAttachmentsDesc')}
                        </div>
                      </div>
                      <Button
                        type="button"
                        variant={publishIncludeAttachments ? 'primary' : 'secondary'}
                        size="sm"
                        aria-pressed={publishIncludeAttachments}
                        data-testid="io-publish-attachments-toggle"
                        onClick={() => {
                          setPublishIncludeAttachments((prev) => !prev);
                          setPublishPreviewResult(null);
                        }}
                      >
                        {publishIncludeAttachments ? 'ON' : 'OFF'}
                      </Button>
                    </div>

                    <div className="io-protect-box" data-testid="io-publish-protect-box">
                      <div className="io-toggle-row">
                        <div>
                          <div className="settings-field-title settings-sync-e2e__heading">
                            <Lock size={15} />
                            <span>{t('settingsIoPublishProtectTitle')}</span>
                          </div>
                          <div className="settings-field-desc">
                            {t('settingsIoPublishProtectDesc')}
                          </div>
                        </div>
                        <Button
                          type="button"
                          variant={publishProtect ? 'primary' : 'secondary'}
                          size="sm"
                          aria-pressed={publishProtect}
                          data-testid="io-publish-protect-toggle"
                          onClick={() => {
                            setPublishProtect((prev) => {
                              const next = !prev;
                              if (!next) {
                                setPublishPassword('');
                                setPublishPasswordHint('');
                              }
                              return next;
                            });
                            setPublishError(null);
                          }}
                        >
                          {publishProtect ? 'ON' : 'OFF'}
                        </Button>
                      </div>

                      {publishProtect ? (
                        <div className="settings-sync-form">
                          <label className="settings-sync-field" htmlFor="io-publish-password">
                            <span className="settings-sync-label">
                              {t('settingsIoPublishPasswordLabel')}
                            </span>
                            <input
                              id="io-publish-password"
                              type="password"
                              autoComplete="new-password"
                              className="b-field"
                              data-testid="io-publish-password-input"
                              placeholder={t('settingsIoPublishPasswordPlaceholder')}
                              value={publishPassword}
                              onChange={(e) => {
                                setPublishPassword(e.target.value);
                                setPublishError(null);
                              }}
                            />
                          </label>
                          <label className="settings-sync-field" htmlFor="io-publish-hint">
                            <span className="settings-sync-label">
                              {t('settingsIoPublishHintLabel')}
                            </span>
                            <input
                              id="io-publish-hint"
                              type="text"
                              className="b-field"
                              data-testid="io-publish-hint-input"
                              placeholder={t('settingsIoPublishHintPlaceholder')}
                              value={publishPasswordHint}
                              onChange={(e) => setPublishPasswordHint(e.target.value)}
                            />
                          </label>
                        </div>
                      ) : null}
                    </div>

                    <div className="settings-sync-field">
                      <label className="settings-sync-label" htmlFor="io-publish-dest">
                        {t('settingsIoPublishDestLabel')}
                      </label>
                      <div className="settings-sync-input-row">
                        <input
                          id="io-publish-dest"
                          type="text"
                          className="b-field voice-meta"
                          data-testid="io-publish-dest-input"
                          placeholder={t('settingsIoPublishDestPlaceholder')}
                          value={publishDestDir}
                          onChange={(e) => {
                            setPublishDestDir(e.target.value);
                            setPublishError(null);
                          }}
                        />
                        {desktopNative ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<FolderOpen size={14} />}
                            data-testid="io-publish-browse-btn"
                            onClick={() => void handleBrowsePublishFolder()}
                          >
                            {t('settingsIoBrowseFolderBtn')}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  </div>

                  <div className="settings-sync-actions">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<Eye size={14} />}
                      loading={previewingPublish}
                      disabled={publishingSite}
                      data-testid="io-publish-preview-btn"
                      onClick={() => void handlePreviewPublish()}
                    >
                      {t('settingsIoPublishPreviewBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      icon={<Globe size={14} />}
                      loading={publishingSite}
                      disabled={previewingPublish}
                      data-testid="io-publish-run-btn"
                      onClick={() => void handlePublishSite()}
                    >
                      {t('settingsIoPublishRunBtn')}
                    </Button>
                  </div>

                  {publishError ? (
                    <div
                      className="io-result-banner io-result-banner--error"
                      data-testid="io-publish-error"
                      role="alert"
                    >
                      <span>{publishError}</span>
                    </div>
                  ) : null}

                  {publishPreviewResult ? (
                    <div
                      className="io-plan-card io-publish-preview"
                      data-testid="io-publish-preview-result"
                      role="status"
                    >
                      <div className="io-plan-card__summary">
                        {t('settingsIoPublishPreviewSummary', {
                          pages: publishPreviewResult.pageCount,
                          assets: publishPreviewResult.assetCount,
                          size: formatBytes(publishPreviewResult.totalBytes),
                        })}
                      </div>
                      <div className="io-plan-card__meta">
                        <Chip kind={publishPreviewResult.excludedCount > 0 ? 'reminder' : 'done'}>
                          {t('settingsIoPublishExcludedChip', {
                            count: publishPreviewResult.excludedCount,
                          })}
                        </Chip>
                      </div>
                      {publishPreviewResult.samplePaths.length > 0 ? (
                        <div className="io-sample-paths">
                          <span className="settings-field-desc">
                            {t('settingsIoPublishSamplePathsTitle')}:
                          </span>
                          <div className="io-ext-chips">
                            {publishPreviewResult.samplePaths.slice(0, 8).map((samplePath) => (
                              <code key={samplePath} className="inline-code">
                                {samplePath}
                              </code>
                            ))}
                          </div>
                        </div>
                      ) : null}
                    </div>
                  ) : null}

                  {publishFolderResult ? (
                    <div
                      className="io-result-banner io-result-banner--ok"
                      data-testid="io-publish-result"
                      role="status"
                    >
                      <div className="io-result-banner__summary">
                        <Chip kind="done">
                          {t('settingsIoPublishResultSummary', {
                            files: publishFolderResult.filesWritten,
                            size: formatBytes(publishFolderResult.totalBytes),
                          })}
                        </Chip>
                        {publishFolderResult.protected ? (
                          <Chip kind="accent" icon={<ShieldCheck size={12} />}>
                            {t('settingsIoPublishProtectedBadge')}
                          </Chip>
                        ) : null}
                        {publishFolderResult.excludedCount > 0 ? (
                          <Chip kind="reminder">
                            {t('settingsIoPublishExcludedChip', {
                              count: publishFolderResult.excludedCount,
                            })}
                          </Chip>
                        ) : null}
                      </div>
                      <div className="io-result-banner__summary">
                        <code className="inline-code io-result-path">
                          {publishFolderResult.indexPath || publishFolderResult.outputPath}
                        </code>
                        {desktopNative ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<ExternalLink size={14} />}
                            data-testid="io-publish-open-btn"
                            onClick={() =>
                              void openExternalPath(
                                publishFolderResult.indexPath || publishFolderResult.outputPath,
                              )
                            }
                          >
                            {t('settingsIoPublishOpenSiteBtn')}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  ) : null}
                </>
              ) : (
                <div className="settings-field-desc" data-testid="io-publish-web-notice">
                  {t('settingsIoPublishWebOnlyNotice')}
                </div>
              )}
            </div>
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
                  {syncRecoveryKey ? (
                    <div
                      className="settings-sync-recovery"
                      data-testid="sync-recovery-key-callout"
                      role="status"
                    >
                      <div className="settings-field-title settings-sync-recovery__header">
                        <KeyRound size={15} />
                        <span>{t('settingsSyncRecoveryKeyTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsSyncRecoveryKeyDesc')}</div>
                      <code
                        className="inline-code settings-sync-recovery__code"
                        data-testid="sync-recovery-key-value"
                      >
                        {syncRecoveryKey}
                      </code>
                      <div className="settings-sync-recovery__actions">
                        <Button
                          type="button"
                          variant="primary"
                          size="sm"
                          icon={<Copy size={14} />}
                          data-testid="sync-recovery-key-copy-btn"
                          onClick={() => void handleCopyRecoveryKey()}
                        >
                          {t('settingsSyncRecoveryKeyCopy')}
                        </Button>
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          icon={<X size={14} />}
                          data-testid="sync-recovery-key-dismiss-btn"
                          onClick={() => dismissSyncRecoveryKey()}
                        >
                          {t('settingsSyncRecoveryKeyDismiss')}
                        </Button>
                      </div>
                    </div>
                  ) : null}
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
                  {syncRecoveryKey ? (
                    <div
                      className="settings-sync-recovery"
                      data-testid="sync-recovery-key-callout"
                      role="status"
                    >
                      <div className="settings-field-title settings-sync-recovery__header">
                        <KeyRound size={15} />
                        <span>{t('settingsSyncRecoveryKeyTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsSyncRecoveryKeyDesc')}</div>
                      <code
                        className="inline-code settings-sync-recovery__code"
                        data-testid="sync-recovery-key-value"
                      >
                        {syncRecoveryKey}
                      </code>
                      <div className="settings-sync-recovery__actions">
                        <Button
                          type="button"
                          variant="primary"
                          size="sm"
                          icon={<Copy size={14} />}
                          data-testid="sync-recovery-key-copy-btn"
                          onClick={() => void handleCopyRecoveryKey()}
                        >
                          {t('settingsSyncRecoveryKeyCopy')}
                        </Button>
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          icon={<X size={14} />}
                          data-testid="sync-recovery-key-dismiss-btn"
                          onClick={() => dismissSyncRecoveryKey()}
                        >
                          {t('settingsSyncRecoveryKeyDismiss')}
                        </Button>
                      </div>
                    </div>
                  ) : null}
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
