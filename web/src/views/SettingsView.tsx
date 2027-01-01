import {
  Archive,
  ArrowLeft,
  ArrowLeftRight,
  Bell,
  BookOpen,
  Check,
  ChevronRight,
  Clock,
  Code,
  Copy,
  Download,
  ExternalLink,
  Eye,
  FileCode2,
  FileUp,
  FolderGit2,
  FolderOpen,
  FolderPlus,
  GitBranch,
  GitCommitHorizontal,
  GitCompare,
  Globe,
  HardDriveDownload,
  Info,
  KeyRound,
  Keyboard,
  Lock,
  Monitor,
  Palette,
  PanelsTopLeft,
  PenLine,
  Pencil,
  Play,
  Plug,
  Plus,
  Puzzle,
  RefreshCw,
  RotateCcw,
  RotateCw,
  ScanText,
  Search,
  Send,
  Shield,
  ShieldCheck,
  Smartphone,
  Sparkles,
  Trash2,
  Upload,
  Webhook,
  Workflow,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type TouchEvent } from 'react';
import pkg from '../../package.json';
import { Badge, Button, Chip, EmptyState, Field, SegmentedControl } from '@/components';
import { SUPPORTED_LANGUAGES, type TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { useLatestWins } from '@/utils/latestWins';
import {
  cloudAirtableImport,
  cloudMsTodoImport,
  cloudOneNoteImport,
  cloudTodoistImport,
  DEFAULT_WEBHOOK_PORT,
  getAiConfig,
  getAndroidPermissions,
  getGlobalWasmBridge,
  getRemindersStatus,
  getStoredCloseToTray,
  getSyncConfig,
  githubGetConfig,
  githubLocalChanges,
  githubSaveConfig,
  githubSyncNow,
  githubTestConnection,
  ioAnalyzeCsvFile,
  ioRunExport,
  ioRunImport,
  isAndroidPlayBuild,
  isDesktopTauri,
  isTauriRuntime,
  isWasmRuntime,
  normalizeRpcError,
  openExternalPath,
  openExternalUrl,
  pickImportFile,
  pickVaultDirectory,
  publishPreview,
  publishRunTarget,
  publishToFolder,
  requestAndroidPermission,
  saveAiConfig,
  saveSyncConfig,
  scheduleCheckDue,
  scheduleDelete,
  scheduleList,
  scheduleRunNow,
  scheduleSave,
  setCloseToTray,
  syncthingGetConfig,
  syncthingSaveConfig,
  syncthingStatus,
  syncthingWriteStignore,
  testAiConnection,
  testSyncConnection,
  webhookDelete,
  webhookList,
  webhookSave,
  webhookSetListener,
  webhookTestTrigger,
  type AiProviderKind,
  type AiTestResult,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type AutomationTargetMode,
  type CsvFileAnalysisDto,
  type CsvImportOptionsDto,
  type ExportRunResult,
  type GitHostKind,
  type GitHubSyncMode,
  type GitHubSyncResult,
  type GitHubTestResult,
  type ImportRunResult,
  type IoMemoryFileDto,
  type OutlineStyle,
  type PublishFolderResult,
  type PublishPreviewResult,
  type PublishScopeKind,
  type PublishTargetDto,
  type PublishTargetRunResult,
  type RemindersStatusDto,
  type SaveAiConfigPayload,
  type SavedPublishTargetKind,
  type SaveGitHubConfigPayload,
  type SaveSyncConfigPayload,
  type SaveSyncthingConfigPayload,
  type ScheduleCadenceKind,
  type ScheduleRuleDto,
  type ScheduleRunResultDto,
  type SyncProviderKind,
  type SyncthingStatusDto,
  type SyncTestResult,
  type WebhookRuleDto,
  type WebhookTriggerResultDto,
} from '@/rpc';
import { useAppStore, type SettingsSectionId } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { PATH_INPUT_PROPS } from '@/utils/pathInputProps';
import { copySecret } from '@/shell/copySecret';
import { ObsidianSettingsPanels } from '@/shell/ObsidianSettingsPanels';
import { recordQaSettingsSection } from '@/shell/qaCoverage';
import { applyBorderlessSheetPreference } from '@/styles/theme';
import { BackupDownloadZipButton, BrowserSnapshotCard } from './BackupsView';
import { SettingsCalDavCard } from './SettingsCalDavCard';
import { SettingsAppearanceLook, SettingsResetLookRow } from './SettingsAppearanceLook';
import { SettingsEditorSection } from './SettingsEditorSection';
import { SettingsFlashcardsCard } from './SettingsFlashcardsCard';
import { SettingsLayoutSection } from './SettingsLayoutSection';
import { ExtensionSourceModal } from './SettingsM7Dialogs';
import { InlineConfirm, SettingsSwitchRow } from './SettingsM7Primitives';
import { SettingsMediaSection } from './SettingsMediaSection';
import { AcpDevicesPanel } from './AcpDevicesPanel';
import { AcpSharePanel } from './AcpSharePanel';
import { ScheduleLoopPill, SettingsAutomationM9b } from './SettingsAutomationM9b';
import { SettingsMcpSupervisorCard } from './SettingsMcpSupervisorCard';
import { AndroidPermissionRows, SettingsAndroidSection } from './SettingsAndroidSection';
import { SettingsAiLocalSection } from './SettingsAiLocalSection';
import { presetsForSettingsProvider } from './aiModels';
import { SettingsRemindersSection } from './SettingsRemindersSection';
import { SettingsSecurityPrivacy } from './SettingsSecurityPrivacy';
import { SettingsShortcutsSection } from './SettingsShortcutsSection';
import { SettingsSystemSection } from './SettingsSystemSection';
import { SettingsVaultStructure } from './SettingsVaultStructure';
import { GitHubCommitDialog } from './GitHubCommitDialog';
import { GitHubOpenDialog } from './GitHubOpenDialog';
import {
  CloudImportPanel,
  ImportCsvMappingPanel,
  ImportPreviewPanel,
  WasmImportDropzone,
  type CloudImportSelection,
} from './ImportWizardPanels';
import {
  DEFAULT_PAPER_OPTIONS,
  ExportProtectBox,
  PaperOptionsPanel,
  type PaperOptionsState,
} from './PaperOptionsPanel';
import { RemotePublishPanel } from './RemotePublishPanel';
import {
  CredentialStorageBadge,
  SyncGuardBanner,
  SyncHistoryList,
  SyncLiveProgress,
} from './SyncPanels';
import { WebClipperCard } from './WebClipperCard';
import '@/styles/views/SettingsView.css';

type SettingsSection = SettingsSectionId;
type SettingsStatusTone = 'accent' | 'success' | 'warning' | 'agent' | 'danger';

const IO_IMPORTER_DESC_KEYS: Record<string, TranslationKey> = {
  obsidian: 'ioImporterDescObsidian',
  logseq: 'ioImporterDescLogseq',
  notion: 'ioImporterDescNotion',
  evernote: 'ioImporterDescEvernote',
  keep: 'ioImporterDescKeep',
  onenote: 'ioImporterDescOnenote',
  applenotes: 'ioImporterDescApplenotes',
  mstodo: 'ioImporterDescMstodo',
  todoist: 'ioImporterDescTodoist',
  joplin: 'ioImporterDescJoplin',
  simplenote: 'ioImporterDescSimplenote',
  roam: 'ioImporterDescRoam',
  trilium: 'ioImporterDescTrilium',
  bear: 'ioImporterDescBear',
  airtable: 'ioImporterDescAirtable',
  markdown: 'ioImporterDescMarkdown',
  html: 'ioImporterDescHtml',
  csv: 'ioImporterDescCsv',
  ics: 'ioImporterDescIcs',
};

const IO_EXPORTER_DESC_KEYS: Record<string, TranslationKey> = {
  'markdown-zip': 'ioExporterDescMarkdownZip',
  'obsidian-zip': 'ioExporterDescObsidianZip',
  'logseq-zip': 'ioExporterDescLogseqZip',
  'html-site': 'ioExporterDescHtmlSite',
  'html-single': 'ioExporterDescHtmlSingle',
  pdf: 'ioExporterDescPdf',
  'paper-html': 'ioExporterDescPaperHtml',
  docx: 'ioExporterDescDocx',
  pandoc: 'ioExporterDescPandoc',
  json: 'ioExporterDescJson',
  ics: 'ioExporterDescIcs',
  opml: 'ioExporterDescOpml',
  'tasks-csv': 'ioExporterDescTasksCsv',
};

function normalizeSettingsSearch(input: string): string {
  return input
    .toLowerCase()
    .replaceAll('ł', 'l')
    .replaceAll('ß', 'ss')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

/** Inline error for a settings card whose saved configuration failed to load. */
function ConfigLoadErrorBanner({
  testId,
  message,
  retryLabel,
  onRetry,
}: {
  testId: string;
  message: string;
  retryLabel: string;
  onRetry: () => void;
}) {
  return (
    <div
      className="settings-sync-test-result settings-sync-test-result--error"
      data-testid={testId}
      role="alert"
    >
      <div className="settings-sync-test-result__text">
        <span>{message}</span>
      </div>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        icon={<RefreshCw size={14} />}
        onClick={onRetry}
      >
        {retryLabel}
      </Button>
    </div>
  );
}

export function SettingsView({ compact = false }: { compact?: boolean }) {
  const { t, tp, language } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const dark = useAppStore((s) => s.dark);
  const newLook = useAppStore((s) => s.newLook);
  const borderlessSheet = useAppStore((s) => s.borderlessSheet);
  const setBorderlessSheet = useAppStore((s) => s.setBorderlessSheet);
  const client = useAppStore((s) => s.client);
  const outlineStyle = useAppStore((s) => s.outlineStyle);
  const reduceMotion = useAppStore((s) => s.reduceMotion);
  const syncStatus = useAppStore((s) => s.syncStatus);
  const syncRecoveryKey = useAppStore((s) => s.syncRecoveryKey);
  const vaultName = useAppStore((s) => s.vaultName);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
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
  const cancelSync = useAppStore((s) => s.cancelSync);
  const syncProgress = useAppStore((s) => s.syncProgress);
  const syncPendingDeletions = useAppStore((s) => s.syncPendingDeletions);
  const setSyncDeletionGuardOpen = useAppStore((s) => s.setSyncDeletionGuardOpen);
  const syncHistory = useAppStore((s) => s.syncHistory);
  const loadSyncHistory = useAppStore((s) => s.loadSyncHistory);
  const clearSyncHistory = useAppStore((s) => s.clearSyncHistory);
  const syncKeychain = useAppStore((s) => s.syncKeychain);
  const loadSyncKeychainStatus = useAppStore((s) => s.loadSyncKeychainStatus);
  const dismissSyncRecoveryKey = useAppStore((s) => s.dismissSyncRecoveryKey);
  const conflicts = useAppStore((s) => s.conflicts);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const lockVault = useAppStore((s) => s.lockVault);
  const openVault = useAppStore((s) => s.openVault);
  const deleteVault = useAppStore((s) => s.deleteVault);
  const openDocsVault = useAppStore((s) => s.openDocsVault);
  const toggleDocsVault = useAppStore((s) => s.toggleDocsVault);
  const createBackup = useAppStore((s) => s.createBackup);
  const loadIoCapabilities = useAppStore((s) => s.loadIoCapabilities);
  const analyzeCsvMemory = useAppStore((s) => s.analyzeCsvMemory);
  const importMemoryFiles = useAppStore((s) => s.importMemoryFiles);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const previewExportPlan = useAppStore((s) => s.previewExportPlan);
  const pushToast = useAppStore((s) => s.pushToast);
  const setAiConfigStore = useAppStore((s) => s.setAiConfig);
  const setScheduledListStore = useAppStore((s) => s.setScheduledList);
  const setWebhookStateStore = useAppStore((s) => s.setWebhookState);
  const loadCaldavConfig = useAppStore((s) => s.loadCaldavConfig);
  const preferredSettingsSection = useAppStore((s) => s.preferredSettingsSection);
  const clearPreferredSettingsSection = useAppStore((s) => s.clearPreferredSettingsSection);
  const settingsMobileSection = useAppStore((s) => s.settingsMobileSection);
  const settingsSearchOpen = useAppStore((s) => s.settingsSearchOpen);
  const setSettingsMobileSection = useAppStore((s) => s.setSettingsMobileSection);
  const setSettingsSearchOpen = useAppStore((s) => s.setSettingsSearchOpen);
  const aiConfigStore = useAppStore((s) => s.aiConfig);
  const caldavConfigStore = useAppStore((s) => s.caldavConfig);
  const scheduledRulesStore = useAppStore((s) => s.scheduledRules);
  const webhookStateStore = useAppStore((s) => s.webhookState);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const settings = useAppStore((s) => s.settings);
  const calendarItems = useAppStore((s) => s.calendarItems);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const openExtensionApproval = useAppStore((s) => s.openExtensionApproval);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const refreshExtensions = useAppStore((s) => s.refreshExtensions);
  const hotkeys = useAppStore((s) => s.hotkeys);
  const navigate = useAppStore((s) => s.navigate);
  const setAppLockModalOpen = useAppStore((s) => s.setAppLockModalOpen);
  const setShortcutsOpen = useAppStore((s) => s.setShortcutsOpen);

  const desktopSettings = useAppStore((s) => s.desktopSettings);
  const loadDesktopSettings = useAppStore((s) => s.loadDesktopSettings);
  const saveDesktopSettings = useAppStore((s) => s.saveDesktopSettings);
  const [bloodPathDraft, setBloodPathDraft] = useState(
    () => desktopSettings?.bloodToolchainPath ?? '',
  );
  const [bloodPathSaving, setBloodPathSaving] = useState(false);

  const [extSourceModal, setExtSourceModal] = useState<{
    id: string;
    name: string;
    builtIn: boolean;
    customized: boolean;
    source: string;
  } | null>(null);
  const [extSourceError, setExtSourceError] = useState<string | null>(null);
  const [extSourceSaving, setExtSourceSaving] = useState(false);
  const [confirmRestoreExtId, setConfirmRestoreExtId] = useState<string | null>(null);

  useEffect(() => {
    setBloodPathDraft(desktopSettings?.bloodToolchainPath ?? '');
  }, [desktopSettings?.bloodToolchainPath]);

  const handleSaveBloodToolchainPath = useCallback(
    async (nextPath: string) => {
      setBloodPathSaving(true);
      try {
        const trimmed = nextPath.trim();
        await saveDesktopSettings({ bloodToolchainPath: trimmed });
        setBloodPathDraft(trimmed);
        pushToast({
          id: `blood-toolchain-saved-${Date.now()}`,
          message: t('settingsBloodToolchainSaved'),
          tone: 'success',
        });
      } catch (err) {
        pushToast({
          id: `blood-toolchain-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      } finally {
        setBloodPathSaving(false);
      }
    },
    [pushToast, saveDesktopSettings, t],
  );

  const handleOpenExtSource = useCallback(
    async (id: string, fallbackName: string, builtIn: boolean, customized: boolean) => {
      if (!client) return;
      setExtSourceError(null);
      try {
        const res = await client.call('extensions.getSource', { id });
        setExtSourceModal({
          id: res.id,
          name: res.name || fallbackName,
          builtIn: res.builtIn,
          customized: res.customized,
          source: res.source,
        });
      } catch (err) {
        setExtSourceModal({
          id,
          name: fallbackName,
          builtIn,
          customized,
          source: '',
        });
        setExtSourceError(normalizeRpcError(err).message);
      }
    },
    [client],
  );

  const handleSaveExtSource = useCallback(
    async (source: string): Promise<boolean> => {
      if (!client || !extSourceModal) return false;
      setExtSourceSaving(true);
      setExtSourceError(null);
      try {
        const res = await client.call('extensions.saveSource', {
          id: extSourceModal.id,
          source,
        });
        setExtSourceModal((prev) =>
          prev
            ? {
                ...prev,
                customized: res.customized,
                source: res.source,
              }
            : null,
        );
        await refreshExtensions();
        pushToast({
          id: `ext-saved-${Date.now()}`,
          message: t('extSetSourceSaved'),
          tone: 'success',
        });
        return true;
      } catch (err) {
        setExtSourceError(normalizeRpcError(err).message);
        return false;
      } finally {
        setExtSourceSaving(false);
      }
    },
    [client, extSourceModal, refreshExtensions, pushToast, t],
  );

  const handleRestoreBuiltInExtension = useCallback(
    async (id: string) => {
      if (!client) return;
      try {
        const res = await client.call('extensions.restoreBuiltIn', { id });
        await refreshExtensions();
        setConfirmRestoreExtId(null);
        setExtSourceModal((prev) =>
          prev && prev.id === id
            ? {
                ...prev,
                customized: res.customized,
                source: res.source,
              }
            : prev,
        );
        pushToast({
          id: `ext-restored-${Date.now()}`,
          message: t('extSetRestored'),
          tone: 'success',
        });
      } catch (err) {
        pushToast({
          id: `ext-restore-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      }
    },
    [client, refreshExtensions, pushToast, t],
  );

  const [section, setSection] = useState<SettingsSection>(
    () => preferredSettingsSection ?? settingsMobileSection ?? 'appearance',
  );
  const [searchQuery, setSearchQuery] = useState('');
  const [creatingBackup, setCreatingBackup] = useState(false);
  const wasmBackupDownload = Boolean(getGlobalWasmBridge()?.readBackupBytes);
  const [confirmDeleteVaultPath, setConfirmDeleteVaultPath] = useState<string | null>(null);
  const [deletingVault, setDeletingVault] = useState(false);
  const swipeStartRef = useRef<{ x: number; y: number } | null>(null);
  const settingsRootRef = useRef<HTMLDivElement | null>(null);
  const contentPaneRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const reportSettingsError = useCallback(
    (err: unknown, prefix = 'settings-action-err') => {
      pushToast({
        id: `${prefix}-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    },
    [pushToast],
  );

  useEffect(() => {
    applyBorderlessSheetPreference(borderlessSheet);
  }, [borderlessSheet]);

  const handleToggleBorderlessSheet = () => {
    setBorderlessSheet(!borderlessSheet);
  };

  const desktopNative = isDesktopTauri(platform);
  const nativeTauri = isTauriRuntime();
  const wasmParity = !nativeTauri && isWasmRuntime();
  const hasParity = nativeTauri || wasmParity;
  const isAndroid = platform === 'android';
  const isWeb = platform === 'web';
  const [closeToTray, setCloseToTrayState] = useState<boolean>(() => getStoredCloseToTray());
  const [remindersStatus, setRemindersStatus] = useState<RemindersStatusDto | null>(null);

  useEffect(() => {
    let active = true;
    void getRemindersStatus(settings, calendarItems).then((next) => {
      if (active) setRemindersStatus(next);
    });
    return () => {
      active = false;
    };
  }, [settings, calendarItems]);

  const handleDeleteRecentVault = async (path: string, name: string, deleteFiles: boolean) => {
    if (deletingVault) return;
    setDeletingVault(true);
    try {
      if (!(await deleteVault(path, deleteFiles))) return;
      setConfirmDeleteVaultPath(null);
      pushToast({
        id: `settings-vault-delete-${Date.now()}`,
        message: deleteFiles
          ? t('vaultSwitcherDeletedFilesToast', { name })
          : t('vaultSwitcherRemovedToast', { name }),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `settings-vault-delete-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setDeletingVault(false);
    }
  };

  // Native AI provider configuration state (Tauri runtime only)
  const [aiProvider, setAiProvider] = useState<AiProviderKind>('none');
  const [aiConfigLoaded, setAiConfigLoaded] = useState(false);
  const [aiModel, setAiModel] = useState('');
  const [aiBaseUrl, setAiBaseUrl] = useState('');
  const [aiApiKey, setAiApiKey] = useState('');
  const [aiHasApiKey, setAiHasApiKey] = useState(false);
  const [aiClearApiKey, setAiClearApiKey] = useState(false);
  const [aiSystemPrompt, setAiSystemPrompt] = useState('');
  const [aiLocalModelId, setAiLocalModelId] = useState('');
  const [aiLocalContextTokens, setAiLocalContextTokens] = useState(8192);
  const [aiLocalRuntimePath, setAiLocalRuntimePath] = useState('');
  const [testingAi, setTestingAi] = useState(false);
  const [savingAi, setSavingAi] = useState(false);
  const [aiTestResult, setAiTestResult] = useState<AiTestResult | null>(null);

  // Wave 11B: Scheduled AI Conversations state
  const [schedules, setSchedules] = useState<ScheduleRuleDto[]>([]);
  const [schedulesDueCount, setSchedulesDueCount] = useState(0);
  const [scheduleFormOpen, setScheduleFormOpen] = useState(false);
  const [editingScheduleId, setEditingScheduleId] = useState<string | null>(null);
  const [schedName, setSchedName] = useState('');
  const [schedPrompt, setSchedPrompt] = useState('');
  const [schedKind, setSchedKind] = useState<ScheduleCadenceKind>('daily');
  const [schedTime, setSchedTime] = useState('09:00');
  const [schedWeekday, setSchedWeekday] = useState(1);
  const [schedDayOfMonthDraft, setSchedDayOfMonthDraft] = useState('1');
  const [schedIntervalDraft, setSchedIntervalDraft] = useState('60');
  const [schedTargetMode, setSchedTargetMode] = useState<AutomationTargetMode>('journal');
  const [schedTargetPageTitle, setSchedTargetPageTitle] = useState('');
  const [schedEnabled, setSchedEnabled] = useState(true);
  const [savingSchedule, setSavingSchedule] = useState(false);
  const [runningScheduleId, setRunningScheduleId] = useState<string | null>(null);
  const [checkingDueSchedules, setCheckingDueSchedules] = useState(false);
  const [scheduleRunResult, setScheduleRunResult] = useState<ScheduleRunResultDto | null>(null);
  const [scheduleLoopMeta, setScheduleLoopMeta] = useState<{
    active: boolean;
    lastCheckedAt: string;
  }>({ active: nativeTauri, lastCheckedAt: '' });

  // Wave 11B: Webhook Automation state
  const [webhookHooks, setWebhookHooks] = useState<WebhookRuleDto[]>([]);
  const [webhookListenerRunning, setWebhookListenerRunning] = useState(false);
  const [webhookListenPort, setWebhookListenPort] = useState(String(DEFAULT_WEBHOOK_PORT));
  const [webhookBaseUrl, setWebhookBaseUrl] = useState(`http://127.0.0.1:${DEFAULT_WEBHOOK_PORT}`);
  const [togglingWebhookListener, setTogglingWebhookListener] = useState(false);
  const [whName, setWhName] = useState('');
  const [whPrompt, setWhPrompt] = useState('');
  const [whTargetMode, setWhTargetMode] = useState<AutomationTargetMode>('journal');
  const [whTargetPageTitle, setWhTargetPageTitle] = useState('');
  const [whMinIntervalDraft, setWhMinIntervalDraft] = useState('60');
  const [creatingWebhook, setCreatingWebhook] = useState(false);
  const [rotatingWebhookId, setRotatingWebhookId] = useState<string | null>(null);
  const [revealedWebhookUrl, setRevealedWebhookUrl] = useState<{
    name: string;
    endpointUrl: string;
  } | null>(null);
  const [testingWebhookId, setTestingWebhookId] = useState<string | null>(null);
  const [whTestPayload, setWhTestPayload] = useState('{"event":"ping","source":"brulion"}');
  const [whTestContentType, setWhTestContentType] = useState('application/json');
  const [sendingWebhookTest, setSendingWebhookTest] = useState(false);
  const [whTestResult, setWhTestResult] = useState<WebhookTriggerResultDto | null>(null);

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
  const [syncIntervalMinutes, setSyncIntervalMinutes] = useState<number>(0);
  const [savedSyncIntervalMinutes, setSavedSyncIntervalMinutes] = useState<number>(0);
  const [cancellingSync, setCancellingSync] = useState(false);
  const [testingSync, setTestingSync] = useState(false);
  const [savingSync, setSavingSync] = useState(false);
  const [syncTestResult, setSyncTestResult] = useState<SyncTestResult | null>(null);

  // Wave 11A: GitHub / GitLab / Codeberg (Forgejo) repository sync state
  const [ghHostKind, setGhHostKind] = useState<GitHostKind>('github');
  const [ghApiBaseUrl, setGhApiBaseUrl] = useState('');
  const [ghOwner, setGhOwner] = useState('');
  const [ghRepo, setGhRepo] = useState('');
  const [ghBranch, setGhBranch] = useState('main');
  const [ghSubdir, setGhSubdir] = useState('');
  const [ghToken, setGhToken] = useState('');
  const [ghHasToken, setGhHasToken] = useState(false);
  const [ghClearToken, setGhClearToken] = useState(false);
  const [ghLastSyncedAt, setGhLastSyncedAt] = useState('');
  const [ghLastCommitSha, setGhLastCommitSha] = useState('');
  const [ghLocalChangesCount, setGhLocalChangesCount] = useState<number>(0);
  const [ghOpenDialogOpen, setGhOpenDialogOpen] = useState(false);
  const [ghCommitDialogOpen, setGhCommitDialogOpen] = useState(false);
  const [savingGithub, setSavingGithub] = useState(false);
  const [testingGithub, setTestingGithub] = useState(false);
  const [syncingGithubMode, setSyncingGithubMode] = useState<GitHubSyncMode | null>(null);
  const [ghTestResult, setGhTestResult] = useState<GitHubTestResult | null>(null);
  const [ghSyncResult, setGhSyncResult] = useState<GitHubSyncResult | null>(null);

  // Wave 11A: Syncthing live status & .stignore helper state
  const [stApiUrl, setStApiUrl] = useState('http://127.0.0.1:8384');
  const [stApiKey, setStApiKey] = useState('');
  const [stHasApiKey, setStHasApiKey] = useState(false);
  const [stClearApiKey, setStClearApiKey] = useState(false);
  const [stFolderId, setStFolderId] = useState('');
  const [stHasStignore, setStHasStignore] = useState(false);
  const [savingSyncthing, setSavingSyncthing] = useState(false);
  const [checkingSyncthing, setCheckingSyncthing] = useState(false);
  const [writingStignore, setWritingStignore] = useState(false);
  const [stStatusResult, setStStatusResult] = useState<SyncthingStatusDto | null>(null);
  const [androidPermissions, setAndroidPermissions] = useState<AndroidPermissionsState>({
    allFiles: true,
    notifications: true,
    exactAlarms: true,
    fullScreenIntent: true,
  });
  const [androidPlayBuild, setAndroidPlayBuild] = useState(false);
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
    void isAndroidPlayBuild()
      .then((play) => {
        if (active) setAndroidPlayBuild(play);
      })
      .catch(() => {});
    const refresh = () => {
      void getAndroidPermissions()
        .then((next) => {
          if (active) {
            setAndroidPermissions(next);
          }
        })
        .catch(() => {});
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

  // Each config load carries a latest-wins ticket: a reply to a superseded request or one that
  // lands after the section was left (or the view unmounted) is dropped. A failed load leaves the
  // section's error set — and its Save blocked — until a later load succeeds, so the defaults
  // shown in its fields can never overwrite the real configuration.
  const syncConfigLoads = useLatestWins();
  const githubConfigLoads = useLatestWins();
  const githubLocalChangesLoads = useLatestWins();
  const syncthingConfigLoads = useLatestWins();
  const aiConfigLoads = useLatestWins();
  const navButtonRefs = useRef<Partial<Record<SettingsSection, HTMLButtonElement | null>>>({});
  const [navScrollSeq, setNavScrollSeq] = useState(0);
  const [syncConfigLoadError, setSyncConfigLoadError] = useState<string | null>(null);
  const [ghConfigLoadError, setGhConfigLoadError] = useState<string | null>(null);
  const [ghLocalChangesError, setGhLocalChangesError] = useState<string | null>(null);
  const [stConfigLoadError, setStConfigLoadError] = useState<string | null>(null);
  const [aiConfigLoadError, setAiConfigLoadError] = useState<string | null>(null);

  const loadSyncConfigState = useCallback(async () => {
    const ticket = syncConfigLoads.begin();
    try {
      const cfg = await getSyncConfig();
      if (!ticket.isCurrent()) return;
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
      setSyncIntervalMinutes(cfg.syncIntervalMinutes ?? 0);
      setSavedSyncIntervalMinutes(cfg.syncIntervalMinutes ?? 0);
      setSyncTestResult(null);
      setSyncConfigLoadError(null);
    } catch (err) {
      if (!ticket.isCurrent()) return;
      setSyncConfigLoadError(normalizeRpcError(err).message);
    }
  }, [syncConfigLoads]);

  const loadGithubLocalChangesState = useCallback(async () => {
    const ticket = githubLocalChangesLoads.begin();
    try {
      const res = await githubLocalChanges();
      if (!ticket.isCurrent()) return;
      setGhLocalChangesCount(res.changes.length);
      setGhLocalChangesError(null);
    } catch (err) {
      if (!ticket.isCurrent()) return;
      setGhLocalChangesError(normalizeRpcError(err).message);
    }
  }, [githubLocalChangesLoads]);

  const loadGithubConfigState = useCallback(async () => {
    const ticket = githubConfigLoads.begin();
    try {
      const cfg = await githubGetConfig();
      if (!ticket.isCurrent()) return;
      setGhHostKind(cfg.hostKind);
      setGhApiBaseUrl(cfg.apiBaseUrl);
      setGhOwner(cfg.owner);
      setGhRepo(cfg.repo);
      setGhBranch(cfg.branch || 'main');
      setGhSubdir(cfg.subdir);
      setGhHasToken(cfg.hasToken);
      setGhToken('');
      setGhClearToken(false);
      setGhLastSyncedAt(cfg.lastSyncedAt);
      setGhLastCommitSha(cfg.lastCommitSha);
      setGhTestResult(null);
      setGhSyncResult(null);
      setGhConfigLoadError(null);
      if (nativeTauri && cfg.owner && cfg.repo) {
        void loadGithubLocalChangesState();
      } else {
        githubLocalChangesLoads.invalidate();
        setGhLocalChangesCount(0);
        setGhLocalChangesError(null);
      }
    } catch (err) {
      if (!ticket.isCurrent()) return;
      setGhConfigLoadError(normalizeRpcError(err).message);
    }
  }, [githubConfigLoads, githubLocalChangesLoads, nativeTauri, loadGithubLocalChangesState]);

  const loadSyncthingConfigState = useCallback(async () => {
    const ticket = syncthingConfigLoads.begin();
    try {
      const cfg = await syncthingGetConfig();
      if (!ticket.isCurrent()) return;
      setStApiUrl(cfg.apiUrl || 'http://127.0.0.1:8384');
      setStFolderId(cfg.folderId);
      setStHasApiKey(cfg.hasApiKey);
      setStApiKey('');
      setStClearApiKey(false);
      setStHasStignore(cfg.hasStignore);
      setStStatusResult(null);
      setStConfigLoadError(null);
    } catch (err) {
      if (!ticket.isCurrent()) return;
      setStConfigLoadError(normalizeRpcError(err).message);
    }
  }, [syncthingConfigLoads]);

  const loadAiConfigState = useCallback(async () => {
    const ticket = aiConfigLoads.begin();
    try {
      const cfg = await getAiConfig();
      if (!ticket.isCurrent()) return;
      setAiProvider(cfg.provider);
      setAiConfigLoaded(true);
      setAiModel(cfg.model);
      setAiBaseUrl(cfg.baseUrl);
      setAiHasApiKey(cfg.hasApiKey);
      setAiApiKey('');
      setAiClearApiKey(false);
      setAiSystemPrompt(cfg.systemPrompt);
      setAiLocalModelId(cfg.localModelId ?? '');
      setAiLocalContextTokens(cfg.localContextTokens ?? 8192);
      setAiLocalRuntimePath(cfg.localRuntimePath ?? '');
      setAiTestResult(null);
      setAiConfigLoadError(null);
      setAiConfigStore(cfg);
    } catch (err) {
      if (!ticket.isCurrent()) return;
      setAiConfigLoadError(normalizeRpcError(err).message);
    }
  }, [aiConfigLoads, setAiConfigStore]);

  useEffect(() => {
    if (preferredSettingsSection) {
      setSearchQuery('');
      if (compact) {
        setSettingsSearchOpen(false);
        setSettingsMobileSection(preferredSettingsSection);
      }
      setSection(preferredSettingsSection);
      setNavScrollSeq((n) => n + 1);
      clearPreferredSettingsSection();
    }
  }, [
    preferredSettingsSection,
    compact,
    setSettingsMobileSection,
    setSettingsSearchOpen,
    clearPreferredSettingsSection,
  ]);

  useEffect(() => {
    if (compact && settingsMobileSection && settingsMobileSection !== section) {
      setSection(settingsMobileSection);
    }
  }, [compact, settingsMobileSection, section]);

  useEffect(() => {
    if (!compact) return;
    if (settingsSearchOpen) {
      searchInputRef.current?.focus();
    } else if (searchQuery.length > 0 && settingsMobileSection === null) {
      setSearchQuery('');
    }
  }, [compact, settingsSearchOpen, settingsMobileSection, searchQuery.length]);

  useAndroidBackHandler(
    compact && settingsMobileSection === null && (settingsSearchOpen || searchQuery.length > 0),
    BACK_PRIORITY.POPOVER,
    () => {
      setSearchQuery('');
      setSettingsSearchOpen(false);
    },
  );

  useAndroidBackHandler(
    compact && settingsMobileSection !== null,
    BACK_PRIORITY.BLOCK_ZOOM,
    () => {
      setSettingsMobileSection(null);
    },
  );

  const handleSelectSection = useCallback(
    (nextSection: SettingsSection) => {
      setSection(nextSection);
      if (compact) {
        if (settingsSearchOpen && searchQuery.trim().length === 0) {
          setSettingsSearchOpen(false);
        }
        setSettingsMobileSection(nextSection);
        const sheet = settingsRootRef.current?.closest('.shell-sheet');
        if (sheet) {
          sheet.scrollTop = 0;
        }
      }
    },
    [compact, searchQuery, settingsSearchOpen, setSettingsMobileSection, setSettingsSearchOpen],
  );

  const buildAiDraftPayload = (): SaveAiConfigPayload => ({
    provider: aiProvider,
    baseUrl: aiBaseUrl.trim(),
    model: aiModel.trim(),
    apiKey: aiApiKey.trim().length > 0 ? aiApiKey.trim() : null,
    clearApiKey: aiClearApiKey,
    systemPrompt: aiSystemPrompt.trim(),
    ...(aiProvider === 'local'
      ? {
          localModelId: aiLocalModelId.trim(),
          localContextTokens: aiLocalContextTokens,
          localRuntimePath: aiLocalRuntimePath.trim(),
        }
      : {}),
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
    } catch (err) {
      reportSettingsError(err, 'ai-test-err');
    } finally {
      setTestingAi(false);
    }
  };

  const handleSaveAiConfig = async () => {
    if (savingAi || aiConfigLoadError !== null || !aiConfigLoaded) return;
    setSavingAi(true);
    try {
      const saved = await saveAiConfig(buildAiDraftPayload());
      setAiProvider(saved.provider);
      setAiConfigLoaded(true);
      setAiConfigLoadError(null);
      setAiModel(saved.model);
      setAiBaseUrl(saved.baseUrl);
      setAiHasApiKey(saved.hasApiKey);
      setAiApiKey('');
      setAiClearApiKey(false);
      setAiSystemPrompt(saved.systemPrompt);
      setAiLocalModelId(saved.localModelId ?? '');
      setAiLocalContextTokens(saved.localContextTokens ?? 8192);
      setAiLocalRuntimePath(saved.localRuntimePath ?? '');
      setAiConfigStore(saved);
      const providerLabel = (() => {
        switch (saved.provider) {
          case 'local':
            return t('settingsAiProviderLocal');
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

  // Wave 11B handlers: Scheduled AI Conversations & Webhook Automation
  const refreshSchedulesList = useCallback(async () => {
    const list = await scheduleList();
    setSchedules(list.rules);
    setSchedulesDueCount(list.dueCount);
    setScheduledListStore(list);
    return list;
  }, [setScheduledListStore]);

  const refreshWebhooksList = useCallback(async () => {
    const wh = await webhookList();
    setWebhookHooks(wh.hooks);
    setWebhookListenerRunning(wh.listenerRunning);
    setWebhookListenPort(String(wh.listenPort));
    setWebhookBaseUrl(wh.baseUrl);
    setWebhookStateStore(wh);
    return wh;
  }, [setWebhookStateStore]);

  const clampScheduleDayOfMonth = (raw: string): number => {
    const parsed = Number.parseInt(raw.trim(), 10);
    if (!Number.isFinite(parsed)) return 1;
    return Math.min(31, Math.max(1, parsed));
  };

  const clampScheduleIntervalMinutes = (raw: string): number => {
    const parsed = Number.parseInt(raw.trim(), 10);
    if (!Number.isFinite(parsed)) return 15;
    return Math.min(44640, Math.max(15, parsed));
  };

  const clampWebhookMinInterval = (raw: string): number => {
    const parsed = Number.parseInt(raw.trim(), 10);
    if (!Number.isFinite(parsed)) return 60;
    return Math.max(60, parsed);
  };

  const resetScheduleForm = () => {
    setEditingScheduleId(null);
    setSchedName('');
    setSchedPrompt('');
    setSchedKind('daily');
    setSchedTime('09:00');
    setSchedWeekday(1);
    setSchedDayOfMonthDraft('1');
    setSchedIntervalDraft('60');
    setSchedTargetMode('journal');
    setSchedTargetPageTitle('');
    setSchedEnabled(true);
    setScheduleFormOpen(false);
  };

  const openNewScheduleForm = () => {
    setEditingScheduleId(null);
    setSchedName('');
    setSchedPrompt('');
    setSchedKind('daily');
    setSchedTime('09:00');
    setSchedWeekday(1);
    setSchedDayOfMonthDraft('1');
    setSchedIntervalDraft('60');
    setSchedTargetMode('journal');
    setSchedTargetPageTitle('');
    setSchedEnabled(true);
    setScheduleFormOpen(true);
  };

  const openEditScheduleForm = (rule: ScheduleRuleDto) => {
    setEditingScheduleId(rule.id);
    setSchedName(rule.name);
    setSchedPrompt(rule.prompt);
    setSchedKind(rule.kind);
    setSchedTime(
      `${String(rule.hour).padStart(2, '0')}:${String(rule.minute).padStart(2, '0')}`,
    );
    setSchedWeekday(rule.weekday);
    setSchedDayOfMonthDraft(String(rule.dayOfMonth));
    setSchedIntervalDraft(String(rule.intervalMinutes));
    setSchedTargetMode(rule.targetMode);
    setSchedTargetPageTitle(rule.targetPageTitle);
    setSchedEnabled(rule.enabled);
    setScheduleFormOpen(true);
  };

  const handleSaveSchedule = async () => {
    if (savingSchedule) return;
    const [rawH, rawM] = schedTime.split(':');
    const hour = Math.min(23, Math.max(0, Number.parseInt(rawH ?? '9', 10) || 0));
    const minute = Math.min(59, Math.max(0, Number.parseInt(rawM ?? '0', 10) || 0));
    const effectiveDayOfMonth = clampScheduleDayOfMonth(schedDayOfMonthDraft);
    const effectiveInterval = clampScheduleIntervalMinutes(schedIntervalDraft);
    setSchedDayOfMonthDraft(String(effectiveDayOfMonth));
    setSchedIntervalDraft(String(effectiveInterval));
    setSavingSchedule(true);
    try {
      await scheduleSave({
        ...(editingScheduleId ? { id: editingScheduleId } : {}),
        name: schedName.trim(),
        enabled: schedEnabled,
        prompt: schedPrompt.trim(),
        kind: schedKind,
        hour,
        minute,
        weekday: schedWeekday,
        dayOfMonth: effectiveDayOfMonth,
        intervalMinutes: effectiveInterval,
        targetMode: schedTargetMode,
        targetPageTitle: schedTargetPageTitle.trim(),
      });
      await refreshSchedulesList();
      resetScheduleForm();
      pushToast({
        id: `schedule-saved-${Date.now()}`,
        message: t('settingsSchedulesSavedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `schedule-save-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSavingSchedule(false);
    }
  };

  const handleToggleScheduleEnabled = async (rule: ScheduleRuleDto) => {
    try {
      await scheduleSave({
        id: rule.id,
        name: rule.name,
        enabled: !rule.enabled,
        prompt: rule.prompt,
        kind: rule.kind,
        hour: rule.hour,
        minute: rule.minute,
        weekday: rule.weekday,
        dayOfMonth: rule.dayOfMonth,
        intervalMinutes: rule.intervalMinutes,
        targetMode: rule.targetMode,
        targetPageTitle: rule.targetPageTitle,
      });
      await refreshSchedulesList();
    } catch (err) {
      pushToast({
        id: `schedule-toggle-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  const handleDeleteSchedule = async (id: string) => {
    try {
      await scheduleDelete(id);
      if (editingScheduleId === id) {
        resetScheduleForm();
      }
      await refreshSchedulesList();
      pushToast({
        id: `schedule-del-${Date.now()}`,
        message: t('settingsSchedulesDeletedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `schedule-del-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  const handleRunScheduleNow = async (id: string) => {
    if (runningScheduleId) return;
    setRunningScheduleId(id);
    setScheduleRunResult(null);
    try {
      const res = await scheduleRunNow(id);
      setScheduleRunResult(res);
      await refreshSchedulesList();
      if (res.ok) {
        await refreshCoreData();
      }
      pushToast({
        id: `schedule-run-${Date.now()}`,
        message: res.message,
        tone: res.ok ? 'success' : 'danger',
      });
    } catch (err) {
      reportSettingsError(err, 'schedule-run-err');
    } finally {
      setRunningScheduleId(null);
    }
  };

  const handleCheckDueSchedules = async () => {
    if (checkingDueSchedules) return;
    setCheckingDueSchedules(true);
    try {
      const res = await scheduleCheckDue();
      setSchedules(res.rules);
      setSchedulesDueCount(res.dueIds.length);
      setScheduledListStore({ rules: res.rules, dueCount: res.dueIds.length });
      pushToast({
        id: `schedule-due-${Date.now()}`,
        message:
          res.dueIds.length > 0
            ? tp('settingsSchedulesFoundDueToast', res.dueIds.length)
            : t('settingsSchedulesNoneDueToast'),
        tone: res.dueIds.length > 0 ? 'warning' : 'neutral',
      });
    } catch (err) {
      reportSettingsError(err, 'schedule-due-err');
    } finally {
      setCheckingDueSchedules(false);
    }
  };

  const handleToggleWebhookListener = async () => {
    if (togglingWebhookListener) return;
    const parsedPort = Number.parseInt(webhookListenPort, 10) || DEFAULT_WEBHOOK_PORT;
    const nextEnabled = !webhookListenerRunning;
    setTogglingWebhookListener(true);
    try {
      const updated = await webhookSetListener(nextEnabled, parsedPort);
      setWebhookHooks(updated.hooks);
      setWebhookListenerRunning(updated.listenerRunning);
      setWebhookListenPort(String(updated.listenPort));
      setWebhookBaseUrl(updated.baseUrl);
      setWebhookStateStore(updated);
      pushToast({
        id: `wh-listener-${Date.now()}`,
        message: updated.listenerRunning
          ? t('settingsWebhooksListenerStartedToast', { port: updated.listenPort })
          : t('settingsWebhooksListenerStoppedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `wh-listener-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setTogglingWebhookListener(false);
    }
  };

  const handleCreateWebhook = async () => {
    if (creatingWebhook) return;
    const effectiveMinInterval = clampWebhookMinInterval(whMinIntervalDraft);
    setWhMinIntervalDraft(String(effectiveMinInterval));
    setCreatingWebhook(true);
    try {
      const saved = await webhookSave({
        name: whName.trim(),
        enabled: true,
        prompt: whPrompt.trim(),
        targetMode: whTargetMode,
        targetPageTitle: whTargetPageTitle.trim(),
        minIntervalSeconds: effectiveMinInterval,
      });
      if (saved.endpointUrl) {
        setRevealedWebhookUrl({ name: saved.rule.name, endpointUrl: saved.endpointUrl });
      }
      setWhName('');
      setWhPrompt('');
      setWhTargetMode('journal');
      setWhTargetPageTitle('');
      setWhMinIntervalDraft('60');
      await refreshWebhooksList();
      pushToast({
        id: `wh-created-${Date.now()}`,
        message: t('settingsWebhooksCreatedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `wh-create-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setCreatingWebhook(false);
    }
  };

  const handleRotateWebhookToken = async (hook: WebhookRuleDto) => {
    if (rotatingWebhookId) return;
    setRotatingWebhookId(hook.id);
    try {
      const saved = await webhookSave({
        id: hook.id,
        name: hook.name,
        enabled: hook.enabled,
        prompt: hook.prompt,
        targetMode: hook.targetMode,
        targetPageTitle: hook.targetPageTitle,
        minIntervalSeconds: hook.minIntervalSeconds,
        rotateToken: true,
      });
      if (saved.endpointUrl) {
        setRevealedWebhookUrl({ name: saved.rule.name, endpointUrl: saved.endpointUrl });
      }
      await refreshWebhooksList();
      pushToast({
        id: `wh-rotated-${Date.now()}`,
        message: t('settingsWebhooksRotatedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `wh-rotate-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setRotatingWebhookId(null);
    }
  };

  const handleDeleteWebhook = async (id: string) => {
    try {
      await webhookDelete(id);
      if (testingWebhookId === id) {
        setTestingWebhookId(null);
        setWhTestResult(null);
      }
      await refreshWebhooksList();
      pushToast({
        id: `wh-del-${Date.now()}`,
        message: t('settingsWebhooksDeletedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `wh-del-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  const handleCopyWebhookUrl = async () => {
    if (!revealedWebhookUrl) return;
    try {
      // The address carries the hook's token.
      await copySecret(revealedWebhookUrl.endpointUrl);
      pushToast({
        id: `wh-copy-${Date.now()}`,
        message: t('settingsWebhooksUrlCopiedToast'),
        tone: 'success',
      });
    } catch {
      // Clipboard API may be unavailable; the URL remains selectable in the banner.
    }
  };

  const handleSendWebhookTest = async (id: string) => {
    if (sendingWebhookTest) return;
    setSendingWebhookTest(true);
    setWhTestResult(null);
    try {
      const res = await webhookTestTrigger(id, whTestPayload, whTestContentType);
      setWhTestResult(res);
      await refreshWebhooksList();
      if (res.ok) {
        await refreshCoreData();
      }
      pushToast({
        id: `wh-test-${Date.now()}`,
        message: res.message,
        tone: res.ok ? 'success' : 'danger',
      });
    } finally {
      setSendingWebhookTest(false);
    }
  };

  const formatScheduleCadenceLabel = (rule: ScheduleRuleDto): string => {
    const hhmm = `${String(rule.hour).padStart(2, '0')}:${String(rule.minute).padStart(2, '0')}`;
    const weekdayLabels = [
      t('settingsSchedulesWeekday1'),
      t('settingsSchedulesWeekday2'),
      t('settingsSchedulesWeekday3'),
      t('settingsSchedulesWeekday4'),
      t('settingsSchedulesWeekday5'),
      t('settingsSchedulesWeekday6'),
      t('settingsSchedulesWeekday7'),
    ];
    switch (rule.kind) {
      case 'daily':
        return `${t('settingsSchedulesCadenceDaily')} · ${hhmm}`;
      case 'weekly':
        return `${t('settingsSchedulesCadenceWeekly')} (${weekdayLabels[Math.max(0, Math.min(6, rule.weekday - 1))]}) · ${hhmm}`;
      case 'monthly':
        return `${t('settingsSchedulesCadenceMonthly')} (#${rule.dayOfMonth}) · ${hhmm}`;
      case 'interval':
        return `${t('settingsSchedulesCadenceInterval')} · ${rule.intervalMinutes} min`;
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
    syncIntervalMinutes,
  });

  const handleCopyRecoveryKey = async () => {
    if (!syncRecoveryKey) return;
    try {
      await copySecret(syncRecoveryKey);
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
    } catch (err) {
      reportSettingsError(err, 'sync-test-err');
    } finally {
      setTestingSync(false);
    }
  };

  const handleSaveSyncConfig = async (): Promise<boolean> => {
    // A failed load left defaults in the fields: never save them over the real config.
    if (savingSync || syncConfigLoadError !== null) return false;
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
      setSyncIntervalMinutes(saved.syncIntervalMinutes ?? 0);
      setSavedSyncIntervalMinutes(saved.syncIntervalMinutes ?? 0);
      void loadSyncKeychainStatus();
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
      return true;
    } catch (err) {
      pushToast({
        id: `sync-config-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
      return false;
    } finally {
      setSavingSync(false);
    }
  };

  // Wave 11A handlers: GitHub/GitLab/Codeberg
  const buildGithubDraftPayload = (): SaveGitHubConfigPayload => ({
    hostKind: ghHostKind,
    apiBaseUrl: ghHostKind === 'github' ? '' : ghApiBaseUrl.trim(),
    owner: ghOwner.trim(),
    repo: ghRepo.trim(),
    branch: ghBranch.trim() || 'main',
    subdir: ghSubdir.trim(),
    token: ghToken.trim().length > 0 ? ghToken.trim() : null,
    clearToken: ghClearToken,
  });

  const handleSaveGithubConfig = async () => {
    if (savingGithub || ghConfigLoadError !== null) return;
    setSavingGithub(true);
    try {
      const saved = await githubSaveConfig(buildGithubDraftPayload());
      setGhHostKind(saved.hostKind);
      setGhApiBaseUrl(saved.apiBaseUrl);
      setGhOwner(saved.owner);
      setGhRepo(saved.repo);
      setGhBranch(saved.branch || 'main');
      setGhSubdir(saved.subdir);
      setGhHasToken(saved.hasToken);
      setGhToken('');
      setGhClearToken(false);
      setGhLastSyncedAt(saved.lastSyncedAt);
      setGhLastCommitSha(saved.lastCommitSha);
      pushToast({
        id: `github-saved-${Date.now()}`,
        message: t('settingsGithubSavedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `github-save-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSavingGithub(false);
    }
  };

  const handleTestGithubConnection = async () => {
    if (testingGithub) return;
    setTestingGithub(true);
    setGhTestResult(null);
    setGhSyncResult(null);
    try {
      const res = await githubTestConnection(buildGithubDraftPayload());
      setGhTestResult(res);
      if (res.ok && res.defaultBranch && ghBranch.trim().length === 0) {
        setGhBranch(res.defaultBranch);
      }
    } finally {
      setTestingGithub(false);
    }
  };

  const handleGithubSync = async (mode: GitHubSyncMode) => {
    // Syncing saves the draft config first, so it is blocked like Save.
    if (syncingGithubMode || ghConfigLoadError !== null) return;
    setSyncingGithubMode(mode);
    setGhSyncResult(null);
    try {
      const saved = await githubSaveConfig(buildGithubDraftPayload());
      setGhHasToken(saved.hasToken);
      setGhToken('');
      setGhClearToken(false);
      const res = await githubSyncNow(mode);
      setGhSyncResult(res);
      if (res.ok) {
        const refreshed = await githubGetConfig();
        setGhLastSyncedAt(refreshed.lastSyncedAt);
        setGhLastCommitSha(refreshed.lastCommitSha || res.headSha);
        await refreshCoreData();
      }
      pushToast({
        id: `github-sync-${Date.now()}`,
        message:
          res.message ||
          (res.ok ? t('settingsGithubSyncOkBadge') : t('settingsGithubSyncErrorBadge')),
        tone: res.ok ? 'success' : 'danger',
      });
    } catch (err) {
      const message = normalizeRpcError(err).message;
      setGhSyncResult({
        ok: false,
        pulledFiles: 0,
        pushedFiles: 0,
        headSha: '',
        conflicts: [],
        message,
      });
      pushToast({
        id: `github-sync-err-${Date.now()}`,
        message,
        tone: 'danger',
      });
    } finally {
      setSyncingGithubMode(null);
    }
  };

  // Wave 11A handlers: CalDAV & ICS
  // Wave 11A handlers: Syncthing Helper
  const buildSyncthingDraftPayload = (): SaveSyncthingConfigPayload => ({
    apiUrl: stApiUrl.trim() || 'http://127.0.0.1:8384',
    apiKey: stApiKey.trim().length > 0 ? stApiKey.trim() : null,
    clearApiKey: stClearApiKey,
    folderId: stFolderId.trim(),
  });

  const handleSaveSyncthingConfig = async () => {
    if (savingSyncthing || stConfigLoadError !== null) return;
    setSavingSyncthing(true);
    try {
      const saved = await syncthingSaveConfig(buildSyncthingDraftPayload());
      setStApiUrl(saved.apiUrl);
      setStFolderId(saved.folderId);
      setStHasApiKey(saved.hasApiKey);
      setStApiKey('');
      setStClearApiKey(false);
      setStHasStignore(saved.hasStignore);
      pushToast({
        id: `syncthing-saved-${Date.now()}`,
        message: t('settingsSyncthingSavedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `syncthing-save-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSavingSyncthing(false);
    }
  };

  const handleCheckSyncthingStatus = async () => {
    if (checkingSyncthing) return;
    setCheckingSyncthing(true);
    setStStatusResult(null);
    try {
      const res = await syncthingStatus(buildSyncthingDraftPayload());
      setStStatusResult(res);
      if (res.ok && res.folderId && stFolderId.trim().length === 0) {
        setStFolderId(res.folderId);
      }
    } catch (err) {
      reportSettingsError(err, 'syncthing-status-err');
    } finally {
      setCheckingSyncthing(false);
    }
  };

  const handleWriteStignore = async (overwrite: boolean) => {
    if (writingStignore) return;
    setWritingStignore(true);
    try {
      const res = await syncthingWriteStignore(overwrite);
      setStHasStignore(res.written || res.alreadyExisted);
      pushToast({
        id: `syncthing-stignore-${Date.now()}`,
        message: res.written
          ? t('settingsSyncthingStignoreCreatedToast')
          : t('settingsSyncthingStignoreExistsToast'),
        tone: res.written ? 'success' : 'warning',
      });
    } catch (err) {
      pushToast({
        id: `syncthing-stignore-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setWritingStignore(false);
    }
  };

  const handleToggleCloseToTray = async () => {
    const prev = closeToTray;
    const next = !prev;
    setCloseToTrayState(next);
    try {
      await setCloseToTray(next);
    } catch (err) {
      setCloseToTrayState(prev);
      reportSettingsError(err, 'close-to-tray-err');
    }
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
    } catch (err) {
      reportSettingsError(err, 'android-perm-err');
    } finally {
      setRequestingPermission(null);
    }
  };

  // Interactive IO export planner & native Import / Export / Publish state
  const allPages = useMemo(() => tree?.folders.flatMap((f) => f.pages) ?? [], [tree]);
  const [exportFormat, setExportFormat] = useState<string>(
    () => ioFormats?.exportFormats[0]?.id ?? '',
  );
  const [exportScope, setExportScope] = useState<'vault' | 'page'>('vault');
  const [exportPageId, setExportPageId] = useState<string>(
    () => activePageId ?? allPages[0]?.id ?? '',
  );
  const [exportPlanError, setExportPlanError] = useState<string | null>(null);

  // Wave 7B + Milestone 4B: Import state (Files / Cloud / CSV / Dry-run / WASM)
  const [importMode, setImportMode] = useState<'files' | 'cloud'>('files');
  const [selectedImporterId, setSelectedImporterId] = useState<string>(
    () => ioCapabilities?.importers[0]?.id ?? ioFormats?.importFormats[0]?.id ?? '',
  );
  const [importSourcePath, setImportSourcePath] = useState<string>('');
  const [importTargetFolder, setImportTargetFolder] = useState<string>('Imported');
  const [wasmImportFiles, setWasmImportFiles] = useState<Array<IoMemoryFileDto & { size: number }>>(
    [],
  );
  const [cloudSelection, setCloudSelection] = useState<CloudImportSelection>({
    service: 'mstodo',
    msSessionId: null,
    msSignedIn: false,
    oneNoteNotebookIds: [],
    todoistToken: '',
    todoistVerified: false,
    airtableToken: '',
    airtableBaseId: '',
    airtableBaseName: '',
    airtableTableId: '',
  });
  const [csvOptions, setCsvOptions] = useState<CsvImportOptionsDto>({});
  const [csvAnalysis, setCsvAnalysis] = useState<CsvFileAnalysisDto | null>(null);
  const [csvAnalyzing, setCsvAnalyzing] = useState<boolean>(false);
  const [csvAnalysisError, setCsvAnalysisError] = useState<string | null>(null);
  const [csvMappingValid, setCsvMappingValid] = useState<boolean>(true);
  const [previewingImport, setPreviewingImport] = useState<boolean>(false);
  const [importPreview, setImportPreview] = useState<ImportRunResult | null>(null);
  const [runningImport, setRunningImport] = useState<boolean>(false);
  const [importResult, setImportResult] = useState<ImportRunResult | null>(null);
  const [importError, setImportError] = useState<string | null>(null);

  // Wave 7B + Milestone 4B: Native export state (Paper PDF + BRL1 single-HTML protect)
  const [selectedExporterId, setSelectedExporterId] = useState<string>(
    () => ioCapabilities?.exporters[0]?.id ?? ioFormats?.exportFormats[0]?.id ?? '',
  );
  const [exportDestPath, setExportDestPath] = useState<string>('');
  const [exportPaperOptions, setExportPaperOptions] = useState<PaperOptionsState>({
    ...DEFAULT_PAPER_OPTIONS,
  });
  const [exportProtect, setExportProtect] = useState<boolean>(false);
  const [exportPassword, setExportPassword] = useState<string>('');
  const [exportPasswordHint, setExportPasswordHint] = useState<string>('');
  const [exportPasswordTouched, setExportPasswordTouched] = useState<boolean>(false);
  const [runningExport, setRunningExport] = useState<boolean>(false);
  const [exportResult, setExportResult] = useState<ExportRunResult | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);

  // Wave 7B + Milestone 4B: Static site & remote publish state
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
  const [publishTargetKind, setPublishTargetKind] = useState<SavedPublishTargetKind>('local');
  const [selectedPublishTargetId, setSelectedPublishTargetId] = useState<string | null>(null);
  const [publishTargets, setPublishTargets] = useState<PublishTargetDto[]>([]);
  const [publishingTargetId, setPublishingTargetId] = useState<string | null>(null);
  const [previewingPublish, setPreviewingPublish] = useState<boolean>(false);
  const [publishingSite, setPublishingSite] = useState<boolean>(false);
  const [publishPreviewResult, setPublishPreviewResult] = useState<PublishPreviewResult | null>(
    null,
  );
  const [publishFolderResult, setPublishFolderResult] = useState<PublishFolderResult | null>(null);
  const [publishRemoteResult, setPublishRemoteResult] = useState<PublishTargetRunResult | null>(
    null,
  );
  const [copiedPublishUrl, setCopiedPublishUrl] = useState<boolean>(false);
  const [publishError, setPublishError] = useState<string | null>(null);
  const mountedRef = useRef<boolean>(true);
  const copiedPublishUrlTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copiedPublishUrlTimerRef.current !== null) {
        clearTimeout(copiedPublishUrlTimerRef.current);
        copiedPublishUrlTimerRef.current = null;
      }
    };
  }, []);

  const prevVaultPathRef = useRef<string>(vaultPath);
  useEffect(() => {
    if (prevVaultPathRef.current !== vaultPath) {
      prevVaultPathRef.current = vaultPath;
      const fallbackPageId = activePageId ?? allPages[0]?.id ?? '';
      setExportPageId(fallbackPageId);
      setPublishPageId(fallbackPageId);
      setPublishSiteTitle(vaultName || 'Brulion');
      setExportResult(null);
      setExportError(null);
      setPublishPreviewResult(null);
      setPublishFolderResult(null);
      setPublishRemoteResult(null);
      setPublishError(null);
    }
  }, [vaultPath, vaultName, activePageId, allPages]);

  useEffect(() => {
    const fallbackPageId = activePageId ?? allPages[0]?.id ?? '';
    const hasExportPage = exportPageId && allPages.some((p) => p.id === exportPageId);
    if ((!exportPageId || (allPages.length > 0 && !hasExportPage)) && fallbackPageId) {
      setExportPageId(fallbackPageId);
    }
    const hasPublishPage = publishPageId && allPages.some((p) => p.id === publishPageId);
    if ((!publishPageId || (allPages.length > 0 && !hasPublishPage)) && fallbackPageId) {
      setPublishPageId(fallbackPageId);
    }
  }, [activePageId, allPages, exportPageId, publishPageId]);

  useEffect(() => {
    const importers =
      ioCapabilities?.importers.length
        ? ioCapabilities.importers
        : (ioFormats?.importFormats ?? []);
    if (importers.length > 0 && !importers.some((imp) => imp.id === selectedImporterId)) {
      setSelectedImporterId(importers[0]!.id);
    }
    const exporters =
      ioCapabilities?.exporters.length
        ? ioCapabilities.exporters
        : (ioFormats?.exportFormats ?? []);
    if (exporters.length > 0 && !exporters.some((exp) => exp.id === selectedExporterId)) {
      setSelectedExporterId(exporters[0]!.id);
    }
    const exportFormats = ioFormats?.exportFormats ?? [];
    if (exportFormats.length > 0 && !exportFormats.some((fmt) => fmt.id === exportFormat)) {
      setExportFormat(exportFormats[0]!.id);
    }
  }, [ioCapabilities, ioFormats, selectedImporterId, selectedExporterId, exportFormat]);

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

  const hasCustomCsvOptions = useMemo(() => {
    if (selectedImporterId !== 'csv') return false;
    return Boolean(
      csvOptions.mode ||
        csvOptions.separator ||
        csvOptions.encoding ||
        csvOptions.header !== undefined ||
        csvOptions.titleColumn ||
        csvOptions.titleTemplate ||
        csvOptions.bodyColumn ||
        csvOptions.folderTemplate ||
        csvOptions.base ||
        (csvOptions.columns && Object.keys(csvOptions.columns).length > 0),
    );
  }, [selectedImporterId, csvOptions]);

  const cloudReady = useMemo(() => {
    if (!nativeTauri) return false;
    switch (cloudSelection.service) {
      case 'mstodo':
        return cloudSelection.msSignedIn && Boolean(cloudSelection.msSessionId);
      case 'onenote':
        return (
          cloudSelection.msSignedIn &&
          Boolean(cloudSelection.msSessionId) &&
          cloudSelection.oneNoteNotebookIds.length > 0
        );
      case 'todoist':
        return cloudSelection.todoistToken.trim().length > 0;
      case 'airtable':
        return (
          cloudSelection.airtableToken.trim().length > 0 &&
          cloudSelection.airtableBaseId.trim().length > 0
        );
    }
  }, [nativeTauri, cloudSelection]);

  const executeImport = async (dryRun: boolean) => {
    if (runningImport || previewingImport) return;
    if (importMode === 'files' && selectedImporterId === 'csv' && !csvMappingValid) {
      return;
    }

    const targetFolder = importTargetFolder.trim();
    if (importMode === 'files' && nativeTauri && !importSourcePath.trim()) {
      setImportError(t('settingsIoPathRequired'));
      return;
    }
    if (importMode === 'files' && !nativeTauri && wasmImportFiles.length === 0) {
      setImportError(t('settingsIoPathRequired'));
      return;
    }
    if (importMode === 'cloud' && !cloudReady) {
      return;
    }

    if (dryRun) {
      setPreviewingImport(true);
    } else {
      setRunningImport(true);
    }
    setImportError(null);
    if (!dryRun) {
      setImportResult(null);
    }

    try {
      let result: ImportRunResult;
      if (importMode === 'cloud') {
        if (cloudSelection.service === 'mstodo') {
          result = await cloudMsTodoImport({
            sessionId: cloudSelection.msSessionId ?? '',
            targetFolder,
            dryRun,
          });
        } else if (cloudSelection.service === 'onenote') {
          result = await cloudOneNoteImport({
            sessionId: cloudSelection.msSessionId ?? '',
            notebookIds: cloudSelection.oneNoteNotebookIds,
            targetFolder,
            dryRun,
          });
        } else if (cloudSelection.service === 'todoist') {
          result = await cloudTodoistImport({
            token: cloudSelection.todoistToken.trim(),
            targetFolder,
            dryRun,
          });
        } else {
          result = await cloudAirtableImport({
            token: cloudSelection.airtableToken.trim(),
            baseId: cloudSelection.airtableBaseId,
            baseName: cloudSelection.airtableBaseName || undefined,
            tableIds: cloudSelection.airtableTableId ? [cloudSelection.airtableTableId] : undefined,
            targetFolder,
            dryRun,
          });
        }
      } else if (nativeTauri) {
        const req: {
          importerId: string;
          sourcePath: string;
          targetFolder: string;
          dryRun?: boolean;
          csvOptions?: CsvImportOptionsDto;
        } = {
          importerId: selectedImporterId,
          sourcePath: importSourcePath.trim(),
          targetFolder,
        };
        if (dryRun) {
          req.dryRun = true;
        }
        if (hasCustomCsvOptions) {
          req.csvOptions = csvOptions;
        }
        result = await ioRunImport(req);
      } else {
        const memRes = await importMemoryFiles({
          importerId: selectedImporterId,
          files: wasmImportFiles.map(({ path, contentBase64 }) => ({ path, contentBase64 })),
          targetFolder,
          dryRun,
          ...(hasCustomCsvOptions ? { csvOptions } : {}),
        });
        if (!memRes) {
          throw new Error('Brulion client is not initialized.');
        }
        result = memRes;
      }

      if (dryRun) {
        setImportPreview(result);
      } else {
        setImportPreview(null);
        setImportResult(result);
        // The notes and the list of attachments anew: a bare `![[zdjęcie ż.png]]` of an imported
        // note is placed (and drawn) by that list.
        await Promise.all([refreshCoreData(), loadAttachments().catch(() => {})]);
        pushToast({
          id: `io-import-ok-${Date.now()}`,
          message: t('settingsIoImportSuccessToast', {
            pages: tp('countPages', result.importedPages),
            assets: tp('countAssets', result.importedAssets),
          }),
          tone: 'success',
        });
      }
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      setImportError(msg);
      pushToast({
        id: `io-import-err-${Date.now()}`,
        message: msg,
        tone: 'danger',
      });
    } finally {
      setPreviewingImport(false);
      setRunningImport(false);
    }
  };

  const handleRunImport = async () => executeImport(false);
  const handlePreviewImport = async () => executeImport(true);

  const handleBrowseExportFolder = async () => {
    try {
      const picked = await pickVaultDirectory({
        defaultPath: exportDestPath.trim() || vaultPath || undefined,
        title: t('settingsIoExportDestLabel'),
      });
      if (picked) {
        setExportDestPath(picked);
        setExportError(null);
      }
    } catch (err) {
      reportSettingsError(err, 'io-export-browse-err');
    }
  };

  const handleRunExport = async () => {
    if (runningExport) return;
    const destinationPath = exportDestPath.trim();
    if (desktopNative && !destinationPath) {
      setExportError(t('settingsIoPathRequired'));
      return;
    }
    const isHtmlSingle = selectedExporterId === 'html-single';
    const isPaperFormat = selectedExporterId === 'pdf' || selectedExporterId === 'paper-html';
    if (isHtmlSingle && exportProtect && exportPassword.length === 0) {
      setExportPasswordTouched(true);
      setExportError(t('settingsIoPublishPasswordRequired'));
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
        ...(isPaperFormat
          ? {
              paperSize: exportPaperOptions.paperSize,
              marginMm: exportPaperOptions.marginMm,
              includeToc: exportPaperOptions.includeToc,
              pageNumbers: exportPaperOptions.pageNumbers,
            }
          : {}),
        ...(isHtmlSingle && exportProtect
          ? {
              password: exportPassword,
              passwordHint:
                exportPasswordHint.trim().length > 0 ? exportPasswordHint.trim() : undefined,
            }
          : {}),
      });
      setExportResult(result);
      pushToast({
        id: `io-export-ok-${Date.now()}`,
        message: tp('settingsIoExportSuccessToast', result.filesWritten),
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
    try {
      const picked = await pickVaultDirectory({
        defaultPath: publishDestDir.trim() || vaultPath || undefined,
        title: t('settingsIoPublishDestLabel'),
      });
      if (picked) {
        setPublishDestDir(picked);
        setPublishError(null);
      }
    } catch (err) {
      reportSettingsError(err, 'io-publish-browse-err');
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

  const handlePublishSavedTarget = async (target: PublishTargetDto) => {
    if (publishingSite || publishingTargetId) return;
    if (publishProtect && publishPassword.length === 0) {
      setPublishError(t('settingsIoPublishPasswordRequired'));
      return;
    }
    setPublishingSite(true);
    setPublishingTargetId(target.id);
    setPublishError(null);
    setPublishFolderResult(null);
    setPublishRemoteResult(null);
    try {
      const effectivePageId = publishPageId || activePageId || allPages[0]?.id || '';
      const result = await publishRunTarget({
        targetId: target.id,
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
      if (!result.ok) {
        const msg = result.error || t('settingsIoPublishFailed');
        setPublishError(msg);
        pushToast({
          id: `io-publish-err-${Date.now()}`,
          message: msg,
          tone: 'danger',
        });
      } else {
        setPublishRemoteResult(result);
        pushToast({
          id: `io-publish-ok-${Date.now()}`,
          message: tp('settingsIoPublishSuccessToast', result.filesWritten),
          tone: 'success',
        });
      }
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
      setPublishingTargetId(null);
    }
  };

  const handlePublishSite = async () => {
    if (publishingSite) return;
    if (publishTargetKind !== 'local') {
      const target = selectedPublishTargetId
        ? publishTargets.find((item) => item.id === selectedPublishTargetId)
        : undefined;
      if (!target) {
        setPublishError(t('settingsIoPublishTargetRequired'));
        return;
      }
      await handlePublishSavedTarget(target);
      return;
    }
    const destinationDir = publishDestDir.trim();
    if (desktopNative && !destinationDir) {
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
    setPublishRemoteResult(null);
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
        message: tp('settingsIoPublishSuccessToast', result.filesWritten),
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
    } catch (err) {
      reportSettingsError(err, 'backup-create-err');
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
        return tp('syncConflict', syncStatus.conflictCount);
      case 'offline':
        return t('syncOffline');
      case 'local':
        return t('syncLocal');
    }
  })();

  const savedAiProvider: AiProviderKind = aiConfigStore.provider;
  const aiStatusPill = (() => {
    switch (savedAiProvider) {
      case 'local':
        return t('settingsAiProviderLocal');
      case 'anthropic':
        return 'Claude';
      case 'openai':
        return 'OpenAI';
      case 'none':
        return t('settingsStatusOff');
    }
  })();

  const localizedSyncStatusProvider = (() => {
    const raw = syncStatus.provider.trim();
    const lower = raw.toLowerCase();
    if (!raw || lower === 'local') return t('settingsSyncProviderLocal');
    if (lower === 'folder') return t('settingsSyncProviderFolder');
    if (lower === 'nextcloud') return t('settingsSyncProviderNextcloud');
    if (lower === 'webdav') return t('settingsSyncProviderWebdav');
    return raw;
  })();

  const syncProviderPill = (() => {
    if (syncE2eEnabled) return t('settingsStatusE2e');
    switch (syncProvider) {
      case 'nextcloud':
        return t('settingsSyncProviderNextcloud');
      case 'webdav':
        return t('settingsSyncProviderWebdav');
      case 'folder':
        return t('settingsSyncProviderFolder');
      case 'local':
        return localizedSyncStatusProvider;
    }
  })();

  const effectiveSchedules = schedules.length > 0 ? schedules : scheduledRulesStore;
  const effectiveWebhooks = webhookHooks.length > 0 ? webhookHooks : webhookStateStore.hooks;
  const activeAutomationCount =
    effectiveSchedules.filter((rule) => rule.enabled).length +
    effectiveWebhooks.filter((hook) => hook.enabled).length;

  const hasCaldavConfigured =
    caldavConfigStore.enabled ||
    Boolean(caldavConfigStore.serverUrl.trim() || caldavConfigStore.calendarUrl.trim()) ||
    (caldavConfigStore.extraAccounts ?? []).some(
      (acct) => acct.enabled || Boolean(acct.serverUrl.trim() || acct.calendarUrl.trim()),
    );

  const activeIntegrationsCount =
    (ghOwner.trim() && ghRepo.trim() ? 1 : 0) +
    (hasCaldavConfigured ? 1 : 0) +
    (stFolderId.trim() || stHasApiKey ? 1 : 0);

  const pinActive = Boolean(lockStatus.pinConfigured);
  const canLockNow = Boolean(lockStatus.pinConfigured || lockStatus.encryptedVault);
  const enabledExtensionsCount = extensions.filter((ext) => ext.enabled).length;
  const androidRelevantPermissions = androidPlayBuild
    ? [
        androidPermissions.notifications,
        androidPermissions.exactAlarms,
        androidPermissions.fullScreenIntent,
      ]
    : [
        androidPermissions.allFiles,
        androidPermissions.notifications,
        androidPermissions.exactAlarms,
        androidPermissions.fullScreenIntent,
      ];
  const androidGrantedCount = androidRelevantPermissions.filter(Boolean).length;
  const androidPermTotal = androidRelevantPermissions.length;
  // The Android section is about the Android app (permissions, widgets, background services):
  // a narrow browser window is not an Android device.
  const showAndroidSection = isAndroid;

  const navIconSize = compact ? 20 : 18;

  interface SettingsNavItem {
    id: SettingsSection;
    label: string;
    subtitle?: string;
    icon: React.ReactNode;
    statusPill?: string;
    statusTone?: SettingsStatusTone;
  }

  interface SettingsNavGroup {
    id: 'connections' | 'core' | 'integrations' | 'about';
    label: string;
    hideLabel?: boolean;
    items: SettingsNavItem[];
  }

  const navGroups: SettingsNavGroup[] = [
    {
      id: 'connections',
      label: t('settingsGroupConnections'),
      items: [
        {
          id: 'vault',
          label: t('settingsSectionVault'),
          subtitle: vaultName,
          icon: <FolderOpen size={navIconSize} strokeWidth={1.8} />,
          statusPill: recentVaults.length > 1 ? String(recentVaults.length) : undefined,
        },
        {
          id: 'sync',
          label: t('settingsSectionSync'),
          icon: <RefreshCw size={navIconSize} strokeWidth={1.8} />,
          statusPill: syncProviderPill,
          statusTone: syncE2eEnabled
            ? 'success'
            : syncStatus.state === 'conflict'
              ? 'warning'
              : undefined,
        },
        {
          id: 'reminders',
          label: t('settingsSectionReminders'),
          icon: <Bell size={navIconSize} strokeWidth={1.8} />,
          ...(() => {
            const enabled = settings?.remindersEnabled ?? remindersStatus?.remindersEnabled ?? true;
            if (!enabled) {
              return { statusPill: t('settingsStatusOff'), statusTone: undefined };
            }
            const androidBlocked =
              isAndroid &&
              (!androidPermissions.notifications ||
                !androidPermissions.exactAlarms ||
                !androidPermissions.fullScreenIntent);
            if (androidBlocked || (remindersStatus !== null && !remindersStatus.canShow)) {
              return {
                statusPill: t('settingsRemindersStateBlocked'),
                statusTone: 'danger' as SettingsStatusTone,
              };
            }
            const missedLen = remindersStatus?.missed.length ?? 0;
            if (missedLen > 0) {
              return {
                statusPill: t('settingsRemindersMissedPill', { count: missedLen }),
                statusTone: 'danger' as SettingsStatusTone,
              };
            }
            if ((remindersStatus?.ringingCount ?? 0) > 0) {
              return {
                statusPill: t('settingsRemindersStateRinging'),
                statusTone: 'warning' as SettingsStatusTone,
              };
            }
            if (upcomingReminder) {
              return {
                statusPill: upcomingReminder.time,
                statusTone: 'warning' as SettingsStatusTone,
              };
            }
            const firstUpcoming = remindersStatus?.upcoming[0];
            if (firstUpcoming) {
              const now = new Date();
              const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
              return {
                statusPill: firstUpcoming.date === today ? firstUpcoming.time : firstUpcoming.date,
                statusTone: 'warning' as SettingsStatusTone,
              };
            }
            return { statusPill: undefined, statusTone: undefined };
          })(),
        },
      ],
    },
    {
      id: 'core',
      label: t('settingsGroupCore'),
      hideLabel: true,
      items: [
        {
          id: 'appearance',
          label: t('settingsSectionAppearance'),
          icon: <Palette size={navIconSize} strokeWidth={1.8} />,
          statusPill: dark ? 'Nocny 2' : 'Papier 2',
          statusTone: 'accent',
        },
        {
          id: 'editor',
          label: t('settingsSectionEditor'),
          icon: <PenLine size={navIconSize} strokeWidth={1.8} />,
          statusPill: `${settings?.editorFontSize ?? 16}px`,
        },
        {
          id: 'layout',
          label: t('settingsSectionLayout'),
          icon: <PanelsTopLeft size={navIconSize} strokeWidth={1.8} />,
        },
        {
          id: 'shortcuts',
          label: t('settingsSectionShortcuts'),
          icon: <Keyboard size={navIconSize} strokeWidth={1.8} />,
          statusPill: hotkeys.length > 0 ? String(hotkeys.length) : undefined,
        },
        {
          id: 'language',
          label: t('settingsSectionLanguage'),
          icon: <Globe size={navIconSize} strokeWidth={1.8} />,
          statusPill: language.toUpperCase(),
        },
        {
          id: 'security',
          label: t('settingsSectionSecurity'),
          icon: <Shield size={navIconSize} strokeWidth={1.8} />,
          statusPill: pinActive ? t('settingsStatusPin') : t('settingsStatusOff'),
          statusTone: pinActive ? 'success' : undefined,
        },
        {
          id: 'backups',
          label: t('settingsSectionBackups'),
          icon: <Archive size={navIconSize} strokeWidth={1.8} />,
          statusPill:
            backupsInfo && backupsInfo.backups.length > 0
              ? String(backupsInfo.backups.length)
              : undefined,
        },
        ...(showAndroidSection
          ? [
              {
                id: 'android' as const,
                label: t('settingsSectionAndroid'),
                icon: <Smartphone size={navIconSize} strokeWidth={1.8} />,
                statusPill: `${androidGrantedCount}/${androidPermTotal}`,
                statusTone: (androidGrantedCount === androidPermTotal
                  ? 'success'
                  : 'warning') as SettingsStatusTone,
              },
            ]
          : []),
        {
          id: 'system',
          label: t('settingsSectionSystem'),
          subtitle: t('settingsSystemSubtitle'),
          icon: <Monitor size={navIconSize} strokeWidth={1.8} />,
        },
      ],
    },
    {
      id: 'integrations',
      label: t('settingsGroupIntegrationsTools'),
      items: [
        {
          id: 'ai',
          label: t('settingsSectionAi'),
          icon: <Sparkles size={navIconSize} strokeWidth={1.8} />,
          statusPill: aiStatusPill,
          statusTone: savedAiProvider !== 'none' ? 'agent' : undefined,
        },
        {
          id: 'media',
          label: t('settingsSectionMedia'),
          icon: <ScanText size={navIconSize} strokeWidth={1.8} />,
        },
        {
          id: 'automation',
          label: t('settingsSectionAutomation'),
          icon: <Workflow size={navIconSize} strokeWidth={1.8} />,
          statusPill: activeAutomationCount > 0 ? String(activeAutomationCount) : undefined,
          statusTone: activeAutomationCount > 0 ? 'agent' : undefined,
        },
        {
          id: 'integrations',
          label: t('settingsSectionIntegrations'),
          icon: <Plug size={navIconSize} strokeWidth={1.8} />,
          statusPill: activeIntegrationsCount > 0 ? String(activeIntegrationsCount) : undefined,
          statusTone: activeIntegrationsCount > 0 ? 'success' : undefined,
        },
        {
          id: 'io',
          label: t('settingsSectionIo'),
          icon: <ArrowLeftRight size={navIconSize} strokeWidth={1.8} />,
        },
        {
          id: 'publish',
          label: t('settingsSectionPublish'),
          icon: <Upload size={navIconSize} strokeWidth={1.8} />,
          statusPill: publishProtect ? 'AES' : undefined,
          statusTone: publishProtect ? 'success' : undefined,
        },
        {
          id: 'extensions',
          label: t('settingsSectionExtensions'),
          icon: <Puzzle size={navIconSize} strokeWidth={1.8} />,
          statusPill:
            extensions.length > 0 ? `${enabledExtensionsCount}/${extensions.length}` : undefined,
        },
      ],
    },
    {
      id: 'about',
      label: t('settingsSectionAbout'),
      hideLabel: true,
      items: [
        {
          id: 'about',
          label: t('settingsSectionAbout'),
          icon: <Info size={navIconSize} strokeWidth={1.8} />,
          statusPill: `v${pkg.version}`,
        },
      ],
    },
  ];

  interface SearchableSettingEntry {
    id: string;
    section: SettingsSection;
    title: string;
    description: string;
    keywords: string;
  }

  const searchableSettings = useMemo<SearchableSettingEntry[]>(
    () => [
      {
        id: 'appearance-theme',
        section: 'appearance',
        title: t('settingsTheme'),
        description: t('settingsThemeDesc'),
        keywords:
          'appearance theme dark light system nocny papier wyglad motyw ciemny jasny aussehen dunkel hell',
      },
      {
        id: 'appearance-mode',
        section: 'appearance',
        title: t('lookModeSystem'),
        description: t('settingsThemeDesc'),
        keywords: 'theme mode system light dark follow os wyglad tryb motyw modus',
      },
      {
        id: 'appearance-surface',
        section: 'appearance',
        title: `${t('lookLightSurface')} · ${t('lookDarkSurface')}`,
        description: t('lookModeDesc'),
        keywords:
          'surface palette papier2 paper white nocny2 graphite ink black slate paleta powierzchnia oberflache',
      },
      {
        id: 'appearance-accent',
        section: 'appearance',
        title: t('settingsAccent'),
        description: t('settingsAccentDesc'),
        keywords: 'accent color coral custom hex contrast wcag akcent kolor farbe akzent wyglad appearance',
      },
      {
        id: 'appearance-scale',
        section: 'appearance',
        title: t('lookScaleTitle'),
        description: t('lookScaleDesc'),
        keywords: 'interface scale zoom size 85 100 125 skala interfejsu powiekszenie oberflachengrosse',
      },
      {
        id: 'appearance-density',
        section: 'appearance',
        title: t('lookDensityTitle'),
        description: t('lookDensityDesc'),
        keywords: 'density compact comfortable spacious gestosc zwartosc dichte',
      },
      {
        id: 'appearance-fonts',
        section: 'appearance',
        title: t('lookFontsTitle'),
        description: `${t('lookFontUi')} · ${t('lookFontReading')} · ${t('lookFontMono')}`,
        keywords: 'font typeface ui reading mono czcionka kroj schriftart inter jetbrains',
      },
      {
        id: 'editor-writing',
        section: 'editor',
        title: t('editorSetWritingTitle'),
        description: `${t('editorSetFont')} · ${t('editorSetFontSize')} · ${t('editorSetLineSpacing')} · ${t('editorSetWidth')}`,
        keywords:
          'editor writing font size line height width narrow wide full edytor pisanie czcionka rozmiar szerokosc interlinia schriftgrosse zeilenhohe',
      },
      {
        id: 'editor-media',
        section: 'editor',
        title: t('editorSetMediaTitle'),
        description: `${t('editorSetPictureFrames')} · ${t('editorSetWebPicturesDesc')} · ${t('editorSetAutoLoadXEmbeds')} · ${t('editorSetAutoLoadYouTubeEmbeds')} · ${t('editorSetAutoLoadMediaEmbeds')} · ${t('editorSetAutoLoadSocialEmbeds')} · ${t('editorSetAutoLoadLinkPreviews')} · ${t('editorSetAutoSaveLinksOffline')}`,
        keywords:
          'editor images compress jpg webp quality max width media zdjecia kompresja bilder embed x twitter youtube vimeo spotify soundcloud loom bluesky reddit codepen figma audio podcast video social developer auto-load autoload opengraph oembed link preview card bookmark podglad linku vorschau platform.twitter.com youtube-nocookie.com player.vimeo.com open.spotify.com w.soundcloud.com loom.com embed.bsky.app embed.reddit.com codepen.io embed.figma.com osadzone wpisy filmy automatycznie eingebettete beitrage videos automatisch',
      },
      {
        id: 'editor-gym-photo-cache',
        section: 'editor',
        title: t('editorSetGymPhotoCacheTitle'),
        description: t('editorSetGymPhotoCacheDesc'),
        keywords:
          'gym exercise photo cache offline clear silownia cwiczenia zdjecia pamiec podreczna wyczysc training ubungen fotos cache leeren',
      },
      {
        id: 'editor-spellcheck',
        section: 'editor',
        title: t('editorSetSpellTitle'),
        description: `${t('editorSetSpellLangs')} · ${t('editorSetDictTitle')}`,
        keywords:
          'spellcheck spelling dictionary grammar korektor pisowni slownik rechtschreibprufung worterbuch',
      },
      {
        id: 'layout-general',
        section: 'layout',
        title: t('layoutSetGeneralTitle'),
        description: `${t('layoutSetTabBar')} · ${t('layoutSetRailExpands')}`,
        keywords: 'layout tab bar rail expand sidebar uklad pasek kart pasek boczny kartenleiste',
      },
      {
        id: 'layout-rail',
        section: 'layout',
        title: t('layoutSetRailTitle'),
        description: t('layoutSetIntro'),
        keywords: 'layout rail reorder desktop icons navigation pasek boczny kolejnosc seitenleiste',
      },
      {
        id: 'layout-panel',
        section: 'layout',
        title: t('layoutSetPanelTitle'),
        description: `${t('layoutSetPanelPages')} · ${t('layoutSetPanelFavorites')} · ${t('layoutSetPanelRecent')}`,
        keywords: 'layout side panel favorites recent pages panel boczny ulubione ostatnie seitenpanel',
      },
      {
        id: 'layout-bottom',
        section: 'layout',
        title: t('layoutSetBottomTitle'),
        description: t('layoutSetIntro'),
        keywords: 'layout mobile bottom bar tabs dolny pasek zakladki untere leiste',
      },
      {
        id: 'layout-more',
        section: 'layout',
        title: t('layoutSetMoreTitle'),
        description: t('layoutSetIntro'),
        keywords: 'layout more sheet overflow menu drawer arkusz wiecej mehr',
      },
      {
        id: 'shortcuts-list',
        section: 'shortcuts',
        title: t('settingsSectionShortcuts'),
        description: t('keysVimNote'),
        keywords:
          'shortcuts hotkeys keybindings vim modal navigation skroty klawiszowe tastenkurzel kurzel',
      },
      {
        id: 'media-ocr',
        section: 'media',
        title: t('mediaSetOcrTitle'),
        description: t('mediaSetOcrToggleDesc'),
        keywords: 'ocr tesseract document indexing pdf docx epub pptx odt xlsx rozpoznawanie tekstu',
      },
      {
        id: 'media-semantic',
        section: 'media',
        title: t('mediaSetSemanticTitle'),
        description: t('mediaSetAutoReindexDesc'),
        keywords: 'semantic search embeddings minilm neural wyszukiwanie semantyczne semantische suche',
      },
      {
        id: 'media-whisper',
        section: 'media',
        title: t('mediaSetWhisperTitle'),
        description: t('mediaSetWhisperAuto'),
        keywords: 'whisper voice transcription dictation audio speech transkrypcja dyktowanie sprache',
      },
      {
        id: 'appearance-outline',
        section: 'appearance',
        title: t('settingsOutlineStyle'),
        description: t('settingsOutlineStyleDesc'),
        keywords: 'outline dots lines kropki linie konspekt gliederung wyglad appearance',
      },
      {
        id: 'appearance-borderless',
        section: 'appearance',
        title: t('settingsBorderlessSheetTitle'),
        description: t('settingsBorderlessSheetDesc'),
        keywords:
          'borderless sheet margin lines clean kartka ramki margines linie randlos blatt wyglad appearance',
      },
      {
        id: 'appearance-motion',
        section: 'appearance',
        title: t('settingsReduceMotion'),
        description: t('settingsReduceMotionDesc'),
        keywords: 'reduce motion animations ruch animacje bewegung wyglad appearance',
      },
      {
        id: 'appearance-newlook',
        section: 'appearance',
        title: t('settingsNewLook'),
        description: t('settingsNewLookDesc'),
        keywords: 'new look nowy wyglad neues aussehen nocny papier',
      },
      {
        id: 'appearance-obsidian',
        section: 'appearance',
        title: `${t('snippetsTitle')} · ${t('hotkeysTitle')} · ${t('workspacesTitle')}`,
        description: t('snippetsSubtitle'),
        keywords:
          'css snippets hotkeys shortcuts workspaces readable line length strict line breaks font scale custom fonts obsidian',
      },
      {
        id: 'language-ui',
        section: 'language',
        title: t('settingsLanguageTitle'),
        description: t('settingsLanguageDesc'),
        keywords: 'language jezyk sprache polski english deutsch locale i18n',
      },
      {
        id: 'vault-notebook',
        section: 'vault',
        title: t('settingsSectionVault'),
        description: t('vaultSwitcherManageBtn'),
        keywords:
          'vault notebook brulion notizbuch folder recent tray zasobnik add create delete remove dodaj usun loschen docs documentation dokumentacja',
      },
      {
        id: 'vault-structure',
        section: 'vault',
        title: t('vaultCfgFoldersTitle'),
        description: `${t('vaultCfgPeriodicTitle')} · ${t('vaultCfgDefaultsTitle')}`,
        keywords:
          'vault structure folders journals assets daily weekly monthly format note mode outliner markdown symlink struktura foldery okresowe',
      },
      {
        id: 'sync-remote',
        section: 'sync',
        title: t('settingsSyncConfigTitle'),
        description: t('settingsSyncConfigDesc'),
        keywords:
          'sync synchronizacja synchronisation nextcloud webdav folder conflict konflikt cloud',
      },
      {
        id: 'sync-e2e',
        section: 'sync',
        title: t('settingsSyncE2eTitle'),
        description: t('settingsSyncE2eDesc'),
        keywords:
          'e2e encryption szyfrowanie verschlusselung zero-knowledge passphrase recovery key sync',
      },
      {
        id: 'ai-provider',
        section: 'ai',
        title: t('settingsAiConfigTitle'),
        description: t('settingsAiDesc'),
        keywords:
          'ai assistant asystent ki claude anthropic openai ollama openrouter llm api key model',
      },
      {
        id: 'ai-local',
        section: 'ai',
        title: `${t('settingsAiProviderLocal')} · ${t('aiLocalCatalogTitle')}`,
        description: t('aiLocalIntro'),
        keywords:
          'local ai gguf llama llama.cpp llama-server offline on-device model projector mmproj lokalne lokalny lokal',
      },
      {
        id: 'ai-acp-devices',
        section: 'ai',
        title: t('acpConnectComputerTitle'),
        description: t('acpConnectComputerSubtitle'),
        keywords:
          'connect computer laptop desktop pair pairing code qr remote device acp android polacz komputer parowanie kod verbinden rechner',
      },
      {
        id: 'ai-acp-share',
        section: 'ai',
        title: t('acpShareTitle'),
        description: t('acpShareDesc'),
        keywords:
          'acp share tailscale tailnet pairing pair qr remote device agent udostepnianie parowanie teilen kopplung',
      },
      {
        id: 'ai-mcp-server',
        section: 'ai',
        title: t('mcpRemoteCardTitle'),
        description: t('mcpRemoteCardDesc'),
        keywords:
          'mcp model context protocol remote server http claude.ai chatgpt tools serwer zdalny',
      },
      {
        id: 'security-pin',
        section: 'security',
        title: t('settingsSecurityTitle'),
        description: pinActive ? t('settingsSecurityPinActive') : t('settingsSecurityPinInactive'),
        keywords:
          'security pin lock passphrase password bezpieczenstwo blokada szyfrowanie encryption sicherheit sperre verschlusselung',
      },
      {
        id: 'security-privacy',
        section: 'security',
        title: t('privacyCardTitle'),
        description: `${t('privacyBiometric')} · ${t('privacyEncTimeout')} · ${t('privacyPolicyRow')}`,
        keywords:
          'privacy biometric fingerprint flag_secure screenshot background lock keyring timeout policy prywatnosc biometria odcisk ekranu datenschutz',
      },
      {
        id: 'reminders-enabled',
        section: 'reminders',
        title: t('settingsRemindersEnabledTitle'),
        description: t('settingsRemindersEnabledDesc'),
        keywords:
          'reminders alarm notifications przypomnienia alarmy powiadomienia erinnerungen wecker benachrichtigungen on off',
      },
      {
        id: 'reminders-delivery',
        section: 'reminders',
        title: t('settingsRemindersDeliveryTitle'),
        description: t('settingsRemindersDesc'),
        keywords: 'status permission uprawnienia berechtigung dbus toast tray blocked delivery',
      },
      {
        id: 'reminders-missed',
        section: 'reminders',
        title: t('settingsRemindersMissedGroup'),
        description: t('settingsRemindersNotifyMissedDesc'),
        keywords: 'missed pominiete przegapione verpasst dismiss clear',
      },
      {
        id: 'reminders-snooze',
        section: 'reminders',
        title: t('settingsRemindersSnoozeTitle'),
        description: t('settingsRemindersSnoozeDesc'),
        keywords: 'snooze drzemka odloz schlummern minutes',
      },
      {
        id: 'reminders-alarm-ring',
        section: 'reminders',
        title: t('settingsRemindersAlarmRingTitle'),
        description: t('settingsRemindersAlarmRingDesc'),
        keywords: 'ring duration dzwonienie klingeln dauer alarm',
      },
      {
        id: 'reminders-notify-missed',
        section: 'reminders',
        title: t('settingsRemindersNotifyMissedTitle'),
        description: t('settingsRemindersNotifyMissedDesc'),
        keywords: 'missed startup po powrocie pominiete verpasst',
      },
      {
        id: 'reminders-background-check',
        section: 'reminders',
        title: t('settingsRemindersBgCheckTitle'),
        description: t('settingsRemindersBgCheckDesc'),
        keywords: 'background interval tlo hintergrund sprawdzanie battery',
      },
      {
        id: 'reminders-sound',
        section: 'reminders',
        title: t('settingsRemindersSoundReminderTitle'),
        description: t('settingsRemindersSoundsGroup'),
        keywords: 'sound dzwiek ton klang vibrate wibracje silent cichy bell',
      },
      {
        id: 'reminders-alarm-sound',
        section: 'reminders',
        title: t('settingsRemindersSoundAlarmTitle'),
        description: t('settingsRemindersSoundsGroup'),
        keywords: 'alarm sound dzwiek alarmu weckton looping',
      },
      ...(isAndroid
        ? [
            {
              id: 'reminders-battery-optimization',
              section: 'reminders' as SettingsSection,
              title: t('settingsRemindersBatteryTitle'),
              description: t('settingsRemindersBatteryOptimizedDesc'),
              keywords:
                'battery bateria akku optimisation optimization doze late delay opoznione przypomnienia',
            },
            {
              id: 'reminders-channels',
              section: 'reminders' as SettingsSection,
              title: t('settingsRemindersChannelsTitle'),
              description: t('settingsRemindersChannelReminders'),
              keywords: 'channel kanal kanale android notification channels',
            },
          ]
        : []),
      {
        id: 'reminders-test',
        section: 'reminders',
        title: t('settingsRemindersTestTitle'),
        description: t('settingsRemindersTestDesc'),
        keywords: 'test notification testowe powiadomienie probe alarm',
      },
      {
        id: 'reminders-upcoming',
        section: 'reminders',
        title: t('settingsRemindersUpcomingGroup'),
        description: t('settingsRemindersDesc'),
        keywords: 'upcoming nadchodzace calendar tasks kalendarz zadania anstehend',
      },
      {
        id: 'backups-snapshots',
        section: 'backups',
        title: t('settingsSectionBackups'),
        description: t('settingsBackupsDesc'),
        keywords: 'backups archive kopie zapasowe sicherungen snapshot tar restore',
      },
      {
        id: 'system-start-at-login',
        section: 'system',
        title: t('settingsSystemStartAtLoginTitle'),
        description: t('settingsSystemStartAtLoginDesc'),
        keywords: 'autostart login boot startup uruchamiaj logowanie anmeldung system app',
      },
      {
        id: 'system-close-to-tray',
        section: 'system',
        title: t('settingsCloseToTrayTitle'),
        description: t('settingsCloseToTrayDesc'),
        keywords: 'tray close zasobnik zamknij background tlo',
      },
      {
        id: 'system-tray-action',
        section: 'system',
        title: t('settingsSystemTrayActionTitle'),
        description: t('settingsSystemTrayActionDesc'),
        keywords: 'tray click icon calendar capture zasobnik ikona',
      },
      {
        id: 'system-capture-shortcut',
        section: 'system',
        title: t('settingsSystemShortcutTitle'),
        description: t('settingsSystemShortcutDesc'),
        keywords: 'global shortcut hotkey quick capture skrot szybka notatka kurzel',
      },
      {
        id: 'system-remote-control',
        section: 'system',
        title: t('settingsSystemRemoteTitle'),
        description: t('settingsSystemRemoteDesc'),
        keywords: 'cli ipc socket pipe remote control zdalne sterowanie fernsteuerung',
      },
      {
        id: 'system-auto-update',
        section: 'system',
        title: t('settingsSystemAutoUpdateTitle'),
        description: t('settingsSystemAutoUpdateDesc'),
        keywords: 'update updates github release aktualizacja aktualizacje',
      },
      {
        id: 'system-update-status',
        section: 'system',
        title: t('settingsSystemUpdateStatusTitle'),
        description: t('settingsSystemCheckNow'),
        keywords: 'update check version release najnowsze wydanie sprawdz',
      },
      {
        id: 'system-detailed-logging',
        section: 'system',
        title: t('settingsSystemDetailedLogTitle'),
        description: t('settingsSystemDetailedLogDesc'),
        keywords: 'detailed logging debug diagnostics logowanie diagnostyka',
      },
      {
        id: 'system-logs',
        section: 'system',
        title: t('settingsSystemLogsTitle'),
        description: t('settingsSystemOpenLogs'),
        keywords: 'event log logs diagnostics dziennik zdarzen protokoll',
      },
      {
        id: 'system-rerun-intro',
        section: 'system',
        title: t('settingsSystemIntroTitle'),
        description: t('settingsSystemIntroDesc'),
        keywords: 'welcome wizard onboarding intro kreator powitalny assistent',
      },
      {
        id: 'system-legal',
        section: 'system',
        title: t('settingsSystemLegalTitle'),
        description: `${t('settingsSystemLicense')} · ${t('settingsSystemSource')}`,
        keywords: 'license mit source github licencja kod zrodlowy lizenz',
      },
      ...(!isTauriRuntime() && isWasmRuntime()
        ? [
            {
              id: 'system-pwa-state',
              section: 'system' as const,
              title: t('pwaSetStateTitle'),
              description: t('pwaSetInstallGroup'),
              keywords: 'pwa browser wasm offline cache install przegladarka pamiec offline',
            },
            {
              id: 'system-pwa-install',
              section: 'system' as const,
              title: t('pwaSetInstallTitle'),
              description: t('pwaSetInstallDesc'),
              keywords: 'pwa install app standalone home screen zainstaluj aplikacje',
            },
            {
              id: 'system-pwa-update',
              section: 'system' as const,
              title: t('pwaSetUpdateTitle'),
              description: t('pwaSetUpdateDesc'),
              keywords: 'pwa update service worker reload aktualizacja',
            },
            {
              id: 'system-pwa-cache',
              section: 'system' as const,
              title: t('pwaSetCacheTitle'),
              description: t('pwaSetCacheDesc'),
              keywords: 'pwa offline cache service worker refresh pamiec offline',
            },
            {
              id: 'system-pwa-notifications',
              section: 'system' as const,
              title: t('pwaSetNotifTitle'),
              description: t('pwaSetNotifDescDefault'),
              keywords: 'pwa web notifications permission browser powiadomienia benachrichtigungen',
            },
            {
              id: 'system-pwa-notify-test',
              section: 'system' as const,
              title: t('pwaSetNotifTestTitle'),
              description: t('pwaSetNotifTestDesc'),
              keywords: 'pwa test notification powiadomienie testowe',
            },
            {
              id: 'system-pwa-caps',
              section: 'system' as const,
              title: t('pwaSetCapsGroup'),
              description: t('pwaCorsSummary'),
              keywords: 'pwa cors webdav ollama capabilities browser matrix',
            },
          ]
        : []),
      {
        id: 'about-info',
        section: 'about',
        title: t('settingsSectionAbout'),
        description: t('settingsAboutDocsDesc'),
        keywords:
          'about version shortcuts docs documentation guide help o aplikacji wersja skroty dokumentacja pomoc przewodnik uber tastenkurzel dokumentation hilfe',
      },
      {
        id: 'integrations-github',
        section: 'integrations',
        title: t('settingsGithubCardTitle'),
        description: t('settingsGithubCardDesc'),
        keywords:
          'github gitlab codeberg forgejo git repository sync integrations integracje integrationen',
      },
      {
        id: 'integrations-caldav',
        section: 'integrations',
        title: t('settingsCaldavCardTitle'),
        description: t('settingsCaldavCardDesc'),
        keywords:
          'caldav ics calendar tasks kalendarz zadania kalender aufgaben integrations integracje',
      },
      {
        id: 'integrations-syncthing',
        section: 'integrations',
        title: t('settingsSyncthingCardTitle'),
        description: t('settingsSyncthingCardDesc'),
        keywords: 'syncthing stignore p2p sync integrations integracje',
      },
      {
        id: 'integrations-web-clipper',
        section: 'integrations',
        title: t('settingsClipperTitle'),
        description: t('settingsClipperDesc'),
        keywords:
          'web clipper browser extension chrome firefox edge brave native messaging wycinek',
      },
      {
        id: 'automation-schedules',
        section: 'automation',
        title: t('settingsSchedulesCardTitle'),
        description: t('settingsSchedulesCardDesc'),
        keywords:
          'automation schedule cron daily weekly harmonogram automatyzacja zeitplan automatisierung ai',
      },
      {
        id: 'automation-webhooks',
        section: 'automation',
        title: t('settingsWebhooksCardTitle'),
        description: t('settingsWebhooksCardDesc'),
        keywords: 'webhook webhooks http loopback trigger port automation automatyzacja automatisierung',
      },
      {
        id: 'automation-vault-rules',
        section: 'automation',
        title: t('vaultRuleCardTitle'),
        description: t('vaultRuleCardDesc'),
        keywords:
          'vault rules reguly notatnika regeln trigger action tag task automation automatyzacja automatisierung',
      },
      {
        id: 'automation-uri-links',
        section: 'automation',
        title: t('uriLinkCardTitle'),
        description: t('uriLinkCardDesc'),
        keywords:
          'uri deep link brulion:// tasker shortcut automation key builder linki automatyzacja automatisierung',
      },
      {
        id: 'automation-chat-hooks',
        section: 'automation',
        title: t('chatHooksCardTitle'),
        description: t('chatHooksCardDesc'),
        keywords:
          'chat hooks server coding agents claude code codex tailnet token port hooki czatu automation automatyzacja',
      },
      {
        id: 'io-import-export',
        section: 'io',
        title: t('settingsSectionIo'),
        description: t('settingsIoImportCardDesc'),
        keywords:
          'import export eksport obsidian logseq notion evernote markdown pdf docx zip json csv opml',
      },
      {
        id: 'publish-site',
        section: 'publish',
        title: t('settingsIoPublishCardTitle'),
        description: t('settingsIoPublishCardDesc'),
        keywords:
          'publish static site garden html publikacja veroffentlichen aes password szyfrowanie encryption',
      },
      {
        id: 'extensions-list',
        section: 'extensions',
        title: t('settingsSectionExtensions'),
        description: t('settingsExtensionsDesc'),
        keywords: 'extensions plugins scripts luau source restore rozszerzenia erweiterungen',
      },
      {
        id: 'extensions-flashcards',
        section: 'extensions',
        title: t('fcSetTitle'),
        description: `${t('fcSetGroupStudy')} · ${t('fcSetGroupScheduling')}`,
        keywords: 'flashcards fsrs srs spaced repetition retention leech buries fiszki powtorki karteikarten',
      },
      ...(showAndroidSection
        ? [
            {
              id: 'android-perms',
              section: 'android' as const,
              title: t('androidSetCardPermsTitle'),
              description: t('androidSetCardPermsDesc'),
              keywords: 'android permissions saf storage folder uprawnienia berechtigungen alarms notifications',
            },
            {
              id: 'android-widgets',
              section: 'android' as const,
              title: t('androidSetCardWidgetsTitle'),
              description: t('androidSetCardWidgetsDesc'),
              keywords: 'android widgets tasks calendar notes inbox widzet widżety startbildschirm',
            },
            {
              id: 'android-capture',
              section: 'android' as const,
              title: t('androidSetCardCaptureTitle'),
              description: t('androidSetCardCaptureDesc'),
              keywords: 'android share tasker deep link tiles shortcuts udostepnianie kafelki skroty teilen',
            },
            {
              id: 'android-background',
              section: 'android' as const,
              title: t('androidSetCardBackgroundTitle'),
              description: t('androidSetCardBackgroundDesc'),
              keywords: 'android background job agent service uslugi w tle hintergrunddienst',
            },
            {
              id: 'android-helpers',
              section: 'android' as const,
              title: t('androidSetCardHelpersTitle'),
              description: t('androidSetCardHelpersDesc'),
              keywords: 'android ringtone dzwonek spellcheck print pdf camera open with klingelton',
            },
          ]
        : []),
    ],
    [t, pinActive, showAndroidSection],
  );

  const normalizedQuery = normalizeSettingsSearch(searchQuery.trim());
  const queryTokens = normalizedQuery ? normalizedQuery.split(/\s+/).filter(Boolean) : [];

  const matchingSettingEntries = useMemo(() => {
    if (queryTokens.length === 0) return [];
    return searchableSettings.filter((entry) => {
      const hay = normalizeSettingsSearch(`${entry.title} ${entry.description} ${entry.keywords}`);
      return queryTokens.every((tok) => hay.includes(tok));
    });
  }, [queryTokens, searchableSettings]);

  const matchingSectionIds = useMemo(() => {
    if (queryTokens.length === 0) return null;
    const set = new Set<SettingsSection>();
    for (const entry of matchingSettingEntries) {
      set.add(entry.section);
    }
    for (const group of navGroups) {
      for (const item of group.items) {
        const hay = normalizeSettingsSearch(
          `${item.label} ${item.subtitle ?? ''} ${item.statusPill ?? ''} ${group.label}`,
        );
        if (queryTokens.every((tok) => hay.includes(tok))) {
          set.add(item.id);
        }
      }
    }
    return set;
  }, [queryTokens, matchingSettingEntries, navGroups]);

  const matchingEntryIds = useMemo(
    () => new Set(matchingSettingEntries.map((entry) => entry.id)),
    [matchingSettingEntries],
  );

  const filteredNavGroups = useMemo(() => {
    if (!matchingSectionIds) return navGroups;
    return navGroups
      .map((group) => ({
        ...group,
        items: group.items.filter((item) => matchingSectionIds.has(item.id)),
      }))
      .filter((group) => group.items.length > 0);
  }, [navGroups, matchingSectionIds]);

  const visibleSectionIds = useMemo(
    () => filteredNavGroups.flatMap((group) => group.items.map((item) => item.id)),
    [filteredNavGroups],
  );

  const effectiveSection: SettingsSection =
    visibleSectionIds.length > 0 && !visibleSectionIds.includes(section)
      ? visibleSectionIds[0]!
      : section;

  useEffect(() => {
    if (!compact || settingsMobileSection !== null) {
      recordQaSettingsSection(effectiveSection);
    }
  }, [compact, settingsMobileSection, effectiveSection]);

  const prevScrolledSectionRef = useRef<SettingsSection>(effectiveSection);
  const prevNavScrollSeqRef = useRef<number>(navScrollSeq);
  useEffect(() => {
    const sectionChanged = prevScrolledSectionRef.current !== effectiveSection;
    const explicitJump = prevNavScrollSeqRef.current !== navScrollSeq;
    prevScrolledSectionRef.current = effectiveSection;
    prevNavScrollSeqRef.current = navScrollSeq;
    if (compact || (!sectionChanged && !explicitJump)) return;
    navButtonRefs.current[effectiveSection]?.scrollIntoView?.({ block: 'nearest' });
  }, [effectiveSection, compact, navScrollSeq]);

  useEffect(() => {
    if (!hasParity || (effectiveSection !== 'sync' && effectiveSection !== 'integrations')) return;
    if (effectiveSection === 'sync') {
      void loadSyncConfigState();
      if (nativeTauri) {
        void loadSyncHistory();
        void loadSyncKeychainStatus();
      }
    }
    void loadGithubConfigState();
    void loadCaldavConfig();
    if (nativeTauri) {
      void loadSyncthingConfigState();
    }
    return () => {
      // Invalidate whatever is still in flight.
      syncConfigLoads.invalidate();
      githubConfigLoads.invalidate();
      githubLocalChangesLoads.invalidate();
      syncthingConfigLoads.invalidate();
    };
  }, [
    hasParity,
    nativeTauri,
    effectiveSection,
    loadCaldavConfig,
    loadSyncHistory,
    loadSyncKeychainStatus,
    loadSyncConfigState,
    loadGithubConfigState,
    loadSyncthingConfigState,
    syncConfigLoads,
    githubConfigLoads,
    githubLocalChangesLoads,
    syncthingConfigLoads,
  ]);

  useEffect(() => {
    if (!hasParity || (effectiveSection !== 'ai' && effectiveSection !== 'automation')) return;
    let active = true;
    if (effectiveSection === 'ai') {
      void loadAiConfigState();
    }
    if (nativeTauri && effectiveSection === 'automation') {
      void scheduleList()
        .then((list) => {
          if (!active) return;
          setSchedules(list.rules);
          setSchedulesDueCount(list.dueCount);
          setScheduledListStore(list);
        })
        .catch(() => {});
      void webhookList()
        .then((wh) => {
          if (!active) return;
          setWebhookHooks(wh.hooks);
          setWebhookListenerRunning(wh.listenerRunning);
          setWebhookListenPort(String(wh.listenPort));
          setWebhookBaseUrl(wh.baseUrl);
          setWebhookStateStore(wh);
        })
        .catch(() => {});
    }
    return () => {
      active = false;
      aiConfigLoads.invalidate();
    };
  }, [
    hasParity,
    nativeTauri,
    effectiveSection,
    loadAiConfigState,
    aiConfigLoads,
    setScheduledListStore,
    setWebhookStateStore,
  ]);

  useEffect(() => {
    if (hasParity && (effectiveSection === 'io' || effectiveSection === 'publish')) {
      void loadIoCapabilities();
      if (nativeTauri) {
        void loadSyncKeychainStatus();
      }
    }
  }, [hasParity, nativeTauri, effectiveSection, loadIoCapabilities, loadSyncKeychainStatus]);

  const csvAutoAnalyzeActive =
    effectiveSection === 'io' && importMode === 'files' && selectedImporterId === 'csv';
  const csvSourcePath = csvAutoAnalyzeActive ? importSourcePath.trim() : '';
  const csvWasmFiles = csvAutoAnalyzeActive ? wasmImportFiles : null;
  const csvStateDirtyRef = useRef(false);

  // Debounced CSV auto-analysis for both native Tauri files and WASM memory files.
  // Only depend on `importSourcePath` while the CSV importer is active and skip redundant null
  // resets so rapid typing of long paths never triggers React 19's nested-update limit (error 185).
  useEffect(() => {
    const clearCsvStateIfDirty = () => {
      if (!csvStateDirtyRef.current) return;
      csvStateDirtyRef.current = false;
      setCsvAnalysis(null);
      setCsvAnalysisError(null);
      setCsvAnalyzing(false);
    };

    if (!csvAutoAnalyzeActive) {
      clearCsvStateIfDirty();
      return;
    }

    if (nativeTauri && !csvSourcePath) {
      clearCsvStateIfDirty();
      return;
    }
    if (!nativeTauri && (!csvWasmFiles || csvWasmFiles.length === 0)) {
      clearCsvStateIfDirty();
      return;
    }

    let cancelled = false;
    const timer = window.setTimeout(() => {
      csvStateDirtyRef.current = true;
      setCsvAnalyzing(true);
      setCsvAnalysisError(null);
      const parseOpts: CsvImportOptionsDto | undefined =
        csvOptions.separator !== undefined ||
        csvOptions.encoding !== undefined ||
        csvOptions.header !== undefined
          ? {
              separator: csvOptions.separator,
              encoding: csvOptions.encoding,
              header: csvOptions.header,
            }
          : undefined;

      const req = nativeTauri
        ? ioAnalyzeCsvFile({ sourcePath: csvSourcePath, options: parseOpts })
        : analyzeCsvMemory({
            files: (csvWasmFiles ?? []).map(({ path, contentBase64 }) => ({ path, contentBase64 })),
            options: parseOpts,
          });

      void req
        .then((res) => {
          if (cancelled) return;
          const first = res?.files?.[0] ?? null;
          setCsvAnalysis(first);
          setCsvAnalysisError(null);
        })
        .catch((err) => {
          if (cancelled) return;
          setCsvAnalysis(null);
          setCsvAnalysisError(normalizeRpcError(err).message);
        })
        .finally(() => {
          if (!cancelled) setCsvAnalyzing(false);
        });
    }, 250);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    csvAutoAnalyzeActive,
    nativeTauri,
    csvSourcePath,
    csvWasmFiles,
    csvOptions.separator,
    csvOptions.encoding,
    csvOptions.header,
    analyzeCsvMemory,
  ]);

  useEffect(() => {
    if (effectiveSection !== 'io') return;
    const validFormats = ioFormats?.exportFormats ?? [];
    if (!exportFormat || !validFormats.some((fmt) => fmt.id === exportFormat)) {
      return;
    }
    const resolvedPageId = exportScope === 'page' ? exportPageId || allPages[0]?.id : undefined;
    if (exportScope === 'page' && !resolvedPageId) {
      return;
    }
    let cancelled = false;
    void previewExportPlan({
      format: exportFormat,
      scope: exportScope,
      pageId: resolvedPageId,
    })
      .then(() => {
        if (!cancelled) {
          setExportPlanError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setExportPlanError(normalizeRpcError(err).message);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [
    effectiveSection,
    ioFormats,
    exportFormat,
    exportScope,
    exportPageId,
    allPages,
    previewExportPlan,
  ]);

  useEffect(() => {
    if (contentPaneRef.current) {
      contentPaneRef.current.scrollTop = 0;
    }
    const sheet = settingsRootRef.current?.closest('.shell-sheet');
    if (sheet) {
      sheet.scrollTop = 0;
    }
  }, [effectiveSection]);

  const isSearching = queryTokens.length > 0;
  const activeSectionMatches = matchingSettingEntries.filter(
    (entry) => entry.section === effectiveSection,
  );
  const shouldShowRow = (entryId: string): boolean => {
    if (!isSearching || activeSectionMatches.length === 0) return true;
    return matchingEntryIds.has(entryId);
  };
  const isRowHighlighted = (entryId: string): boolean =>
    isSearching && matchingEntryIds.has(entryId);

  const sectionLabelById = useMemo(() => {
    const map = new Map<SettingsSection, string>();
    for (const group of navGroups) {
      for (const item of group.items) {
        map.set(item.id, item.label);
      }
    }
    return map;
  }, [navGroups]);

  const handleContentTouchStart = (event: TouchEvent<HTMLDivElement>) => {
    const isNarrow = compact || (typeof window !== 'undefined' && window.innerWidth < 768);
    if (!isNarrow) return;
    const target = event.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT')
    ) {
      swipeStartRef.current = null;
      return;
    }
    const touch = event.touches[0];
    if (!touch || touch.clientX < 48) {
      swipeStartRef.current = null;
      return;
    }
    swipeStartRef.current = { x: touch.clientX, y: touch.clientY };
  };

  const handleContentTouchEnd = (event: TouchEvent<HTMLDivElement>) => {
    const start = swipeStartRef.current;
    swipeStartRef.current = null;
    if (!start) return;
    const touch = event.changedTouches[0];
    if (!touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (Math.abs(dx) < 56 || Math.abs(dx) < Math.abs(dy) * 1.3) return;
    const currentIdx = visibleSectionIds.indexOf(effectiveSection);
    if (currentIdx < 0) return;
    const nextIdx = dx < 0 ? currentIdx + 1 : currentIdx - 1;
    const nextSection = visibleSectionIds[nextIdx];
    if (nextSection) {
      handleSelectSection(nextSection);
    }
  };

  const isMobileDetail = compact && settingsMobileSection !== null;
  const showNav = !compact || !isMobileDetail;
  const showContentPane = !compact || isMobileDetail;
  const showSearchField = !compact || settingsSearchOpen || searchQuery.length > 0;

  return (
    <div
      ref={settingsRootRef}
      className={`settings-layout ${compact ? 'settings-layout--mobile' : ''} ${isMobileDetail ? 'settings-layout--mobile-detail' : ''}`.trim()}
      data-testid="settings-view"
    >
      {showNav ? (
        <nav className="settings-nav" aria-label={t('navSettings')}>
          {showSearchField ? (
            <div className="settings-search-wrap">
              <span className="settings-search-wrap__icon" aria-hidden="true">
                <Search size={15} />
              </span>
              <input
                ref={searchInputRef}
                type="search"
                className="b-field b-field--page settings-search-input"
                data-testid="settings-search-input"
                placeholder={t('settingsSearchPlaceholder')}
                aria-label={t('settingsSearchPlaceholder')}
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
              />
              {searchQuery.length > 0 ? (
                <button
                  type="button"
                  className="settings-search-clear"
                  data-testid="settings-search-clear"
                  aria-label={t('settingsSearchClear')}
                  onClick={() => setSearchQuery('')}
                >
                  <X size={14} />
                </button>
              ) : null}
            </div>
          ) : null}

          {compact && isSearching && matchingSettingEntries.length > 0 ? (
            <div className="settings-search-matches" data-testid="settings-search-matches">
              <div className="settings-search-matches__header">
                {t('settingsSearchMatchesTitle', { count: matchingSettingEntries.length })}
              </div>
              {matchingSettingEntries.map((entry) => (
                <button
                  key={entry.id}
                  type="button"
                  className={`settings-search-match-item ${effectiveSection === entry.section ? 'settings-search-match-item--active' : ''}`.trim()}
                  data-testid={`settings-search-match-${entry.id}`}
                  onClick={() => handleSelectSection(entry.section)}
                >
                  <span className="settings-search-match-item__text">
                    <span className="settings-search-match-item__title">{entry.title}</span>
                    <span className="settings-search-match-item__desc">{entry.description}</span>
                  </span>
                  <span className="settings-nav__trailing">
                    <span className="settings-status-pill">
                      {sectionLabelById.get(entry.section) ?? entry.section}
                    </span>
                    <ChevronRight size={15} className="settings-nav__chevron" aria-hidden="true" />
                  </span>
                </button>
              ))}
            </div>
          ) : null}

          {filteredNavGroups.length === 0 ? (
            <div className="settings-nav-empty" data-testid="settings-search-empty">
              {t('settingsSearchEmpty', { query: searchQuery.trim() })}
            </div>
          ) : (
            <div className="settings-nav-groups-scroll">
              {filteredNavGroups.map((group) => (
                <section
                  key={group.id}
                  className={`settings-nav-group ${group.hideLabel ? 'settings-nav-group--unheaded' : ''}`.trim()}
                  aria-label={group.label}
                  data-testid={`settings-group-${group.id}`}
                >
                  {!group.hideLabel ? (
                    <div className="settings-nav-group__label">{group.label}</div>
                  ) : null}
                  <div className="settings-nav-group__items">
                    {group.items.map((item) => {
                      const isActive = !compact && effectiveSection === item.id;
                      return (
                        <button
                          key={item.id}
                          ref={(el) => {
                            navButtonRefs.current[item.id] = el;
                          }}
                          type="button"
                          className={`settings-nav-btn ${item.subtitle ? 'settings-nav-btn--with-subtitle' : ''} ${isActive ? 'settings-nav-btn--active sheet-row--active' : ''}`.trim()}
                          aria-label={item.label}
                          aria-current={isActive ? 'true' : undefined}
                          title={
                            item.statusPill
                              ? `${item.label} — ${item.statusPill}`
                              : item.subtitle
                                ? `${item.label} — ${item.subtitle}`
                                : item.label
                          }
                          data-testid={`settings-nav-${item.id}`}
                          onClick={() => handleSelectSection(item.id)}
                        >
                          <span className="settings-nav__item">
                            <span className="settings-nav__icon" aria-hidden="true">
                              {item.icon}
                            </span>
                            <span className="settings-nav__text">
                              <span className="settings-nav__label">{item.label}</span>
                              {item.subtitle ? (
                                <span className="settings-nav__subtitle">{item.subtitle}</span>
                              ) : null}
                            </span>
                          </span>
                          <span className="settings-nav__trailing" aria-hidden="true">
                            {item.statusPill ? (
                              <span
                                className={`settings-status-pill ${item.statusTone ? `settings-status-pill--${item.statusTone}` : ''}`.trim()}
                                data-testid={`settings-status-pill-${item.id}`}
                              >
                                {item.statusPill}
                              </span>
                            ) : null}
                            <ChevronRight
                              size={16}
                              strokeWidth={1.9}
                              className="settings-nav__chevron"
                            />
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </section>
              ))}
            </div>
          )}
        </nav>
      ) : null}

      {showContentPane ? (
        <div
          ref={contentPaneRef}
          className="settings-content-pane"
          data-testid="settings-content-pane"
          onTouchStart={handleContentTouchStart}
          onTouchEnd={handleContentTouchEnd}
        >
          {!compact && isSearching && matchingSettingEntries.length > 0 ? (
            <div className="settings-search-matches" data-testid="settings-search-matches">
              <div className="settings-search-matches__header">
                {t('settingsSearchMatchesTitle', { count: matchingSettingEntries.length })}
              </div>
              {matchingSettingEntries.map((entry) => (
                <button
                  key={entry.id}
                  type="button"
                  className={`settings-search-match-item ${effectiveSection === entry.section ? 'settings-search-match-item--active' : ''}`.trim()}
                  data-testid={`settings-search-match-${entry.id}`}
                  onClick={() => handleSelectSection(entry.section)}
                >
                  <span className="settings-search-match-item__text">
                    <span className="settings-search-match-item__title">{entry.title}</span>
                    <span className="settings-search-match-item__desc">{entry.description}</span>
                  </span>
                  <span className="settings-status-pill">
                    {sectionLabelById.get(entry.section) ?? entry.section}
                  </span>
                </button>
              ))}
            </div>
          ) : null}

        {visibleSectionIds.length === 0 ? (
          <EmptyState message={t('settingsSearchEmpty', { query: searchQuery.trim() })} />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'appearance' ? (
          <div className="sheet-list" data-testid="settings-appearance-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionAppearance')}
            </h1>

            <SettingsAppearanceLook
              shouldShowRow={(_sec, rowId) => shouldShowRow(rowId)}
              isRowHighlighted={(_sec, rowId) => isRowHighlighted(rowId)}
            />

            {shouldShowRow('appearance-outline') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row ${isRowHighlighted('appearance-outline') ? 'settings-row--search-match' : ''}`.trim()}
                >
                  <div>
                    <div className="settings-field-title">{t('settingsOutlineStyle')}</div>
                    <div className="settings-field-desc">{t('settingsOutlineStyleDesc')}</div>
                  </div>
                  <SegmentedControl<OutlineStyle>
                    ariaLabel={t('settingsOutlineStyle')}
                    value={outlineStyle}
                    onChange={(value) =>
                      void setAppearance({ outlineStyle: value }).catch((err) =>
                        reportSettingsError(err, 'appearance-err'),
                      )
                    }
                    options={[
                      { value: 'dots', label: t('settingsOutlineDots') },
                      { value: 'lines', label: t('settingsOutlineLines') },
                    ]}
                  />
                </div>
              </>
            ) : null}

            {shouldShowRow('appearance-borderless') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row ${isRowHighlighted('appearance-borderless') ? 'settings-row--search-match' : ''}`.trim()}
                  data-testid="settings-borderless-sheet-row"
                >
                  <div>
                    <div className="settings-field-title">{t('settingsBorderlessSheetTitle')}</div>
                    <div className="settings-field-desc">{t('settingsBorderlessSheetDesc')}</div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={borderlessSheet}
                    aria-label={t('settingsBorderlessSheetTitle')}
                    className={`b-switch ${borderlessSheet ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-borderless-sheet-toggle"
                    onClick={handleToggleBorderlessSheet}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
              </>
            ) : null}

            {shouldShowRow('appearance-motion') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row ${isRowHighlighted('appearance-motion') ? 'settings-row--search-match' : ''}`.trim()}
                >
                  <div>
                    <div className="settings-field-title">{t('settingsReduceMotion')}</div>
                    <div className="settings-field-desc">{t('settingsReduceMotionDesc')}</div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={reduceMotion}
                    aria-label={t('settingsReduceMotion')}
                    className={`b-switch ${reduceMotion ? 'b-switch--on' : ''}`.trim()}
                    onClick={() =>
                      void setAppearance({ reduceMotion: !reduceMotion }).catch((err) =>
                        reportSettingsError(err, 'appearance-err'),
                      )
                    }
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
              </>
            ) : null}

            {shouldShowRow('appearance-newlook') ? (
              <div
                className={`sheet-row ${isRowHighlighted('appearance-newlook') ? 'settings-row--search-match' : ''}`.trim()}
              >
                <div>
                  <div className="settings-field-title">{t('settingsNewLook')}</div>
                  <div className="settings-field-desc">{t('settingsNewLookDesc')}</div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={newLook}
                  aria-label={t('settingsNewLook')}
                  className={`b-switch ${newLook ? 'b-switch--on' : ''}`.trim()}
                  onClick={() =>
                    void setAppearance({ newLook: !newLook }).catch((err) =>
                      reportSettingsError(err, 'appearance-err'),
                    )
                  }
                >
                  <span className="b-switch__track" aria-hidden="true">
                    <span className="b-switch__thumb" />
                  </span>
                </button>
              </div>
            ) : null}

            {shouldShowRow('appearance-obsidian') ? <ObsidianSettingsPanels /> : null}

            <div className="sheet-divider" />
            <SettingsResetLookRow />
          </div>
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'editor' ? (
          <SettingsEditorSection
            isRowHighlighted={(_sec, rowId) => isRowHighlighted(rowId)}
          />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'layout' ? (
          <SettingsLayoutSection
            isRowHighlighted={(_sec, rowId) => isRowHighlighted(rowId)}
          />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'shortcuts' ? (
          <SettingsShortcutsSection />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'media' ? (
          <SettingsMediaSection
            isRowHighlighted={(_sec, rowId) => isRowHighlighted(rowId)}
          />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'language' ? (
          <div className="sheet-list">
            <h1 className="view-title settings-section-title">
              {t('settingsLanguageTitle')}
            </h1>
            <p className="settings-intro">{t('settingsLanguageDesc')}</p>
            {SUPPORTED_LANGUAGES.map((lang) => {
              const isSelected = language === lang.code;
              return (
                <button
                  key={lang.code}
                  type="button"
                  className={`sheet-row sheet-row--interactive ${isSelected ? 'sheet-row--active' : ''}`.trim()}
                  data-testid={`settings-lang-${lang.code}`}
                  data-selected={isSelected ? 'true' : undefined}
                  aria-pressed={isSelected}
                  onClick={() =>
                    void updateSettings({ language: lang.code }).catch((err) =>
                      reportSettingsError(err, 'language-err'),
                    )
                  }
                >
                  <span style={{ fontWeight: isSelected ? 600 : undefined }}>{lang.nativeLabel}</span>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <span className="voice-meta settings-code-meta">
                      {lang.code.toUpperCase()}
                    </span>
                    {isSelected ? (
                      <Check
                        size={16}
                        aria-hidden="true"
                        data-testid={`settings-lang-check-${lang.code}`}
                      />
                    ) : null}
                  </span>
                </button>
              );
            })}
          </div>
        ) : null}

        {visibleSectionIds.length > 0 &&
        (effectiveSection === 'sync' || effectiveSection === 'integrations') ? (
          <div
            className="sheet-list"
            data-testid={
              effectiveSection === 'integrations'
                ? 'settings-integrations-section'
                : 'settings-sync-section'
            }
          >
            <h1 className="view-title settings-section-title">
              {effectiveSection === 'integrations'
                ? t('settingsSectionIntegrations')
                : t('settingsSectionSync')}
            </h1>
            {effectiveSection === 'integrations' ? (
              <p className="settings-intro">{t('settingsIntegrationsDesc')}</p>
            ) : (
              <div className="sheet-row settings-row--stack-mobile">
                <div>
                  <div className="settings-field-title">{t('settingsSyncStatusTitle')}</div>
                  <div className="settings-sync-meta">
                    <span
                      className={`status-dot ${syncStatus.state === 'conflict' ? 'status-dot--conflict' : syncStatus.state === 'offline' ? 'status-dot--offline' : ''}`.trim()}
                      aria-hidden="true"
                    />
                    <span>{syncStateLabel}</span>
                    <span>·</span>
                    <span>{localizedSyncStatusProvider}</span>
                    <span>·</span>
                    <span>
                      {t('settingsLastSync', { time: syncStatus.lastSyncedAt.trim() || '—' })}
                    </span>
                  </div>
                </div>
                {/* Coral is for work waiting (DESIGN.md "Buttons"): a notebook that stays on
                    this device has nothing to send. */}
                <Button
                  variant={syncStatus.state === 'local' ? 'secondary' : 'primary'}
                  loading={syncStatus.state === 'syncing'}
                  icon={<RefreshCw size={15} />}
                  onClick={() => void triggerSync()}
                >
                  {t('settingsSyncNow')}
                </Button>
              </div>
            )}

            {effectiveSection === 'integrations' && !hasParity ? (
              <div className="settings-sync-config" data-testid="settings-integrations-web-notice">
                <div className="settings-field-desc">{t('settingsIntegrationsWebNotice')}</div>
              </div>
            ) : null}

            {hasParity ? (
              <>
                {effectiveSection === 'sync' ? (
                  <>
                    <div className="sheet-divider" />
                    <div className="settings-sync-config" data-testid="settings-sync-config">
                  <div className="settings-sync-config__header">
                    <div className="settings-field-title">{t('settingsSyncConfigTitle')}</div>
                    <div className="settings-field-desc">{t('settingsSyncConfigDesc')}</div>
                  </div>

                  {syncConfigLoadError !== null ? (
                    <ConfigLoadErrorBanner
                      testId="sync-config-load-error"
                      message={t('settingsConfigLoadError', { detail: syncConfigLoadError })}
                      retryLabel={t('commonRetry')}
                      onRetry={() => void loadSyncConfigState()}
                    />
                  ) : null}

                  <SyncGuardBanner
                    count={syncPendingDeletions.length}
                    onReview={() => setSyncDeletionGuardOpen(true)}
                  />

                  {syncProgress?.running ? (
                    <SyncLiveProgress
                      progress={syncProgress}
                      cancelling={cancellingSync}
                      onCancel={() => {
                        setCancellingSync(true);
                        void cancelSync()
                          .catch((err) => reportSettingsError(err, 'sync-cancel-err'))
                          .finally(() => setCancellingSync(false));
                      }}
                    />
                  ) : null}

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
                        <button
                          type="button"
                          role="switch"
                          aria-checked={syncE2eEnabled}
                          aria-label={t('settingsSyncE2eTitle')}
                          className={`b-switch ${syncE2eEnabled ? 'b-switch--on' : ''}`.trim()}
                          data-testid="sync-e2e-toggle"
                          onClick={() => {
                            setSyncE2eEnabled((prev) => !prev);
                            setSyncTestResult(null);
                          }}
                        >
                          <span className="b-switch__track" aria-hidden="true">
                            <span className="b-switch__thumb" />
                          </span>
                        </button>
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

                  <div className="settings-sync-schedule">
                    <div className="settings-sync-schedule__row">
                      <span className="settings-sync-schedule__title">
                        <span>{t('settingsSyncIntervalLabel')}</span>
                        {syncIntervalMinutes !== savedSyncIntervalMinutes ? (
                          <span
                            className="settings-sync-dirty-dot"
                            title={t('settingsSyncUnsavedDot')}
                            aria-label={t('settingsSyncUnsavedDot')}
                          />
                        ) : null}
                      </span>
                      <SegmentedControl<'0' | '5' | '15' | '30' | '60'>
                        data-testid="sync-interval-select"
                        testIdPrefix="sync-interval-option"
                        ariaLabel={t('settingsSyncIntervalLabel')}
                        block={compact}
                        value={
                          ([0, 5, 15, 30, 60].includes(syncIntervalMinutes)
                            ? String(syncIntervalMinutes)
                            : '15') as '0' | '5' | '15' | '30' | '60'
                        }
                        onChange={(v) => setSyncIntervalMinutes(Number(v))}
                        options={[
                          { value: '0', label: t('settingsSyncIntervalOff') },
                          { value: '5', label: t('settingsSyncIntervalMinutes', { count: 5 }) },
                          { value: '15', label: t('settingsSyncIntervalMinutes', { count: 15 }) },
                          { value: '30', label: t('settingsSyncIntervalMinutes', { count: 30 }) },
                          { value: '60', label: t('settingsSyncIntervalMinutes', { count: 60 }) },
                        ]}
                      />
                    </div>
                    <span className="settings-field-desc">
                      {syncIntervalMinutes > 0 ? (
                        <>
                          {t('settingsSyncIntervalDesc')}{' '}
                          <span className="voice-meta" data-testid="sync-next-run">
                            {t('settingsSyncNextRun', {
                              time: new Date(
                                Date.now() + syncIntervalMinutes * 60_000,
                              ).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }),
                            })}
                          </span>
                        </>
                      ) : (
                        t('settingsSyncIntervalOffHint')
                      )}
                    </span>

                    <div className="settings-sync-keychain-row">
                      <div className="settings-sync-schedule__row">
                        <span className="settings-sync-label">
                          {t('settingsSyncKeychainLabel')}
                        </span>
                        <CredentialStorageBadge
                          keychain={syncKeychain}
                          hasSecret={
                            (syncHasPassword && !syncClearPassword) ||
                            (syncHasE2ePassphrase && !syncClearE2ePassphrase)
                          }
                          testId="sync-keychain-badge"
                          showDescription
                          onMigrate={async () => {
                            const ok = await handleSaveSyncConfig();
                            if (ok) {
                              pushToast({
                                id: `keychain-mig-${Date.now()}`,
                                message: t('settingsSyncKeychainMigratedToast'),
                                tone: 'success',
                              });
                            }
                          }}
                        />
                      </div>
                    </div>
                  </div>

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
                      // One coral button on the view: saving the first configuration, then
                      // "Sync now" above once there is somewhere to sync with.
                      variant={syncStatus.state === 'local' ? 'primary' : 'secondary'}
                      size="sm"
                      data-testid="sync-save-btn"
                      loading={savingSync}
                      disabled={testingSync || syncConfigLoadError !== null}
                      title={
                        syncConfigLoadError !== null ? t('settingsConfigLoadSaveBlocked') : undefined
                      }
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

                  <SyncHistoryList
                    runs={syncHistory}
                    onClear={() => {
                      void Promise.resolve(clearSyncHistory()).catch((err) =>
                        reportSettingsError(err, 'sync-history-clear-err'),
                      );
                    }}
                    onOpenConflicts={() => setConflictModalOpen(true)}
                    onOpenGuard={() => setSyncDeletionGuardOpen(true)}
                  />
                    </div>
                  </>
                ) : null}

                {/* Wave 11A: Git Repository Sync (GitHub / GitLab / Codeberg) */}
                {effectiveSection === 'sync' ? <div className="sheet-divider" /> : null}
                <section className="integration-subcard" data-testid="settings-github-card">
                  <div className="integration-subcard__header">
                    <div>
                      <div className="settings-field-title integration-subcard__heading">
                        <GitBranch size={15} style={{ flexShrink: 0 }} aria-hidden="true" />
                        <span>{t('settingsGithubCardTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsGithubCardDesc')}</div>
                    </div>
                    {ghHasToken && !ghClearToken ? (
                      <Chip kind="done" className="voice-meta">
                        {t('settingsGithubTokenSavedBadge')}
                      </Chip>
                    ) : null}
                  </div>

                  {ghConfigLoadError !== null ? (
                    <ConfigLoadErrorBanner
                      testId="github-config-load-error"
                      message={t('settingsConfigLoadError', { detail: ghConfigLoadError })}
                      retryLabel={t('commonRetry')}
                      onRetry={() => void loadGithubConfigState()}
                    />
                  ) : null}
                  {ghConfigLoadError === null && ghLocalChangesError !== null ? (
                    <ConfigLoadErrorBanner
                      testId="github-local-changes-error"
                      message={t('settingsGithubLocalChangesLoadError', {
                        detail: ghLocalChangesError,
                      })}
                      retryLabel={t('commonRetry')}
                      onRetry={() => void loadGithubLocalChangesState()}
                    />
                  ) : null}

                  <div className="settings-sync-provider-row">
                    <SegmentedControl<GitHostKind>
                      ariaLabel={t('settingsGithubHostLabel')}
                      value={ghHostKind}
                      onChange={(next) => {
                        setGhHostKind(next);
                        setGhTestResult(null);
                      }}
                      block={compact}
                      options={[
                        { value: 'github', label: t('settingsGithubHostGithub') },
                        { value: 'gitlab', label: t('settingsGithubHostGitlab') },
                        { value: 'forgejo', label: t('settingsGithubHostForgejo') },
                      ]}
                    />
                  </div>

                  <div className="settings-sync-form">
                    {ghHostKind !== 'github' ? (
                      <label className="settings-sync-field" htmlFor="github-api-base">
                        <span className="settings-sync-label">
                          {t('settingsGithubApiBaseLabel')}
                        </span>
                        <input
                          id="github-api-base"
                          type="url"
                          className="b-field"
                          data-testid="github-api-base-input"
                          placeholder={
                            ghHostKind === 'gitlab'
                              ? t('settingsGithubApiBasePlaceholderGitlab')
                              : t('settingsGithubApiBasePlaceholderForgejo')
                          }
                          value={ghApiBaseUrl}
                          onChange={(e) => {
                            setGhApiBaseUrl(e.target.value);
                            setGhTestResult(null);
                          }}
                        />
                      </label>
                    ) : null}

                    <div className="integration-grid-2">
                      <label className="settings-sync-field" htmlFor="github-owner">
                        <span className="settings-sync-label">{t('settingsGithubOwnerLabel')}</span>
                        <input
                          id="github-owner"
                          type="text"
                          className="b-field"
                          data-testid="github-owner-input"
                          placeholder={t('settingsGithubOwnerPlaceholder')}
                          value={ghOwner}
                          onChange={(e) => {
                            setGhOwner(e.target.value);
                            setGhTestResult(null);
                          }}
                        />
                      </label>
                      <label className="settings-sync-field" htmlFor="github-repo">
                        <span className="settings-sync-label">{t('settingsGithubRepoLabel')}</span>
                        <input
                          id="github-repo"
                          type="text"
                          className="b-field"
                          data-testid="github-repo-input"
                          placeholder={t('settingsGithubRepoPlaceholder')}
                          value={ghRepo}
                          onChange={(e) => {
                            setGhRepo(e.target.value);
                            setGhTestResult(null);
                          }}
                        />
                      </label>
                    </div>

                    <div className="integration-grid-2">
                      <label className="settings-sync-field" htmlFor="github-branch">
                        <span className="settings-sync-label">
                          {t('settingsGithubBranchLabel')}
                        </span>
                        <input
                          id="github-branch"
                          type="text"
                          className="b-field voice-meta"
                          data-testid="github-branch-input"
                          placeholder={t('settingsGithubBranchPlaceholder')}
                          value={ghBranch}
                          onChange={(e) => {
                            setGhBranch(e.target.value);
                            setGhTestResult(null);
                          }}
                        />
                      </label>
                      <label className="settings-sync-field" htmlFor="github-subdir">
                        <span className="settings-sync-label">
                          {t('settingsGithubSubdirLabel')}
                        </span>
                        <input
                          id="github-subdir"
                          type="text"
                          className="b-field voice-meta"
                          data-testid="github-subdir-input"
                          placeholder={t('settingsGithubSubdirPlaceholder')}
                          value={ghSubdir}
                          onChange={(e) => {
                            setGhSubdir(e.target.value);
                            setGhTestResult(null);
                          }}
                        />
                      </label>
                    </div>

                    <div className="settings-sync-field">
                      <label className="settings-sync-label" htmlFor="github-token">
                        {t('settingsGithubTokenLabel')}
                      </label>
                      <div className="settings-sync-input-row">
                        <input
                          id="github-token"
                          type="password"
                          autoComplete="new-password"
                          className="b-field"
                          data-testid="github-token-input"
                          placeholder={
                            ghHasToken && !ghClearToken
                              ? t('settingsGithubTokenSavedPlaceholder')
                              : t('settingsGithubTokenPlaceholder')
                          }
                          value={ghToken}
                          onChange={(e) => {
                            setGhToken(e.target.value);
                            if (e.target.value.length > 0) {
                              setGhClearToken(false);
                            }
                            setGhTestResult(null);
                          }}
                        />
                        {ghHasToken && !ghClearToken ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-testid="github-clear-token-btn"
                            onClick={() => {
                              setGhClearToken(true);
                              setGhToken('');
                              setGhTestResult(null);
                            }}
                          >
                            {t('settingsGithubClearToken')}
                          </Button>
                        ) : null}
                        <CredentialStorageBadge
                          keychain={syncKeychain}
                          hasSecret={ghHasToken && !ghClearToken}
                          testId="github-keychain-badge"
                        />
                      </div>
                    </div>
                  </div>

                  {ghLastSyncedAt || ghLastCommitSha ? (
                    <div className="integration-meta-row voice-meta">
                      {ghLastSyncedAt ? (
                        <span>{t('settingsGithubLastSyncMeta', { time: ghLastSyncedAt })}</span>
                      ) : null}
                      {ghLastCommitSha ? (
                        <span>
                          {t('settingsGithubHeadMeta', { sha: ghLastCommitSha.slice(0, 8) })}
                        </span>
                      ) : null}
                    </div>
                  ) : null}

                  <div className="settings-sync-actions">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="github-test-btn"
                      loading={testingGithub}
                      disabled={savingGithub || syncingGithubMode !== null}
                      onClick={() => void handleTestGithubConnection()}
                    >
                      {t('settingsGithubTestBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="github-pull-btn"
                      icon={<Download size={14} />}
                      loading={syncingGithubMode === 'pull'}
                      disabled={
                        savingGithub ||
                        testingGithub ||
                        syncingGithubMode !== null ||
                        ghConfigLoadError !== null
                      }
                      title={ghConfigLoadError !== null ? t('settingsConfigLoadSaveBlocked') : undefined}
                      onClick={() => void handleGithubSync('pull')}
                    >
                      {t('settingsGithubPullBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      data-testid="github-sync-btn"
                      icon={<Upload size={14} />}
                      loading={syncingGithubMode === 'sync'}
                      disabled={
                        savingGithub ||
                        testingGithub ||
                        syncingGithubMode !== null ||
                        ghConfigLoadError !== null
                      }
                      title={ghConfigLoadError !== null ? t('settingsConfigLoadSaveBlocked') : undefined}
                      onClick={() => void handleGithubSync('sync')}
                    >
                      {t('settingsGithubSyncBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="github-save-btn"
                      loading={savingGithub}
                      disabled={
                        testingGithub || syncingGithubMode !== null || ghConfigLoadError !== null
                      }
                      title={ghConfigLoadError !== null ? t('settingsConfigLoadSaveBlocked') : undefined}
                      onClick={() => void handleSaveGithubConfig()}
                    >
                      {t('settingsGithubSaveBtn')}
                    </Button>
                  </div>

                  <div className="sheet-divider" />
                  <div className="github-wizard-actions">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<FolderGit2 size={14} />}
                      data-testid="github-open-dialog-btn"
                      onClick={() => setGhOpenDialogOpen(true)}
                    >
                      {t('settingsGithubOpenBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<GitCommitHorizontal size={14} />}
                      disabled={!ghOwner.trim() || !ghRepo.trim()}
                      title={
                        !ghOwner.trim() || !ghRepo.trim()
                          ? t('settingsGithubCommitNeedsConfig')
                          : undefined
                      }
                      data-testid="github-commit-dialog-btn"
                      onClick={() => setGhCommitDialogOpen(true)}
                    >
                      <span>{t('settingsGithubCommitBtn')}</span>
                      {ghLocalChangesCount > 0 ? (
                        <Badge kind="neutral" data-testid="github-local-changes-count">
                          {ghLocalChangesCount}
                        </Badge>
                      ) : null}
                    </Button>
                  </div>

                  <GitHubOpenDialog
                    open={ghOpenDialogOpen}
                    onClose={() => setGhOpenDialogOpen(false)}
                    onCloned={() => {
                      void loadGithubConfigState();
                    }}
                  />

                  <GitHubCommitDialog
                    open={ghCommitDialogOpen}
                    config={{
                      hostKind: ghHostKind,
                      apiBaseUrl: ghApiBaseUrl,
                      owner: ghOwner,
                      repo: ghRepo,
                      branch: ghBranch || 'main',
                      subdir: ghSubdir,
                      hasToken: ghHasToken,
                      autoPullOnOpen: false,
                      commitAuthorName: '',
                      commitAuthorEmail: '',
                      lastSyncedAt: ghLastSyncedAt,
                      lastCommitSha: ghLastCommitSha,
                    }}
                    onClose={() => setGhCommitDialogOpen(false)}
                    onCommitted={() => {
                      setGhLocalChangesCount(0);
                      void githubGetConfig()
                        .then((cfg) => {
                          setGhLastSyncedAt(cfg.lastSyncedAt);
                          setGhLastCommitSha(cfg.lastCommitSha);
                        })
                        .catch((err) => reportSettingsError(err, 'github-refresh-err'));
                    }}
                  />

                  {ghTestResult ? (
                    <div
                      className={`settings-sync-test-result ${ghTestResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                      data-testid="github-status-banner"
                      role="status"
                    >
                      <Chip kind={ghTestResult.ok ? 'done' : 'overdue'}>
                        {ghTestResult.ok ? t('settingsSyncTestOk') : t('settingsSyncTestFailed')}
                      </Chip>
                      <div className="settings-sync-test-result__text">
                        <span>{ghTestResult.message}</span>
                      </div>
                    </div>
                  ) : null}

                  {ghSyncResult ? (
                    <div
                      className={`settings-sync-test-result ${ghSyncResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                      data-testid="github-sync-banner"
                      role="status"
                    >
                      <Chip kind={ghSyncResult.ok ? 'done' : 'overdue'}>
                        {ghSyncResult.ok
                          ? t('settingsGithubSyncOkBadge')
                          : t('settingsGithubSyncErrorBadge')}
                      </Chip>
                      <div className="settings-sync-test-result__text">
                        <span>{ghSyncResult.message}</span>
                        {ghSyncResult.headSha ? (
                          <code className="inline-code voice-meta">
                            {ghSyncResult.headSha.slice(0, 8)}
                          </code>
                        ) : null}
                      </div>
                    </div>
                  ) : null}
                </section>

                {/* Wave 11A: CalDAV & External Calendars / Tasks (multi-account) */}
                <SettingsCalDavCard />

                {/* Wave 11A: Syncthing Helper & Web Clipper (native desktop/mobile only) */}
                {nativeTauri ? (
                  <>
                <section className="integration-subcard" data-testid="settings-syncthing-card">
                  <div className="integration-subcard__header">
                    <div>
                      <div className="settings-field-title integration-subcard__heading">
                        <FileCode2 size={15} />
                        <span>{t('settingsSyncthingCardTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsSyncthingCardDesc')}</div>
                    </div>
                    {stHasStignore ? (
                      <Chip kind="done" className="voice-meta">
                        {t('settingsSyncthingStignorePresentBadge')}
                      </Chip>
                    ) : null}
                  </div>

                  {stConfigLoadError !== null ? (
                    <ConfigLoadErrorBanner
                      testId="syncthing-config-load-error"
                      message={t('settingsConfigLoadError', { detail: stConfigLoadError })}
                      retryLabel={t('commonRetry')}
                      onRetry={() => void loadSyncthingConfigState()}
                    />
                  ) : null}

                  <div className="settings-sync-form">
                    <div className="integration-grid-2">
                      <label className="settings-sync-field" htmlFor="syncthing-api-url">
                        <span className="settings-sync-label">
                          {t('settingsSyncthingApiUrlLabel')}
                        </span>
                        <input
                          id="syncthing-api-url"
                          type="url"
                          className="b-field voice-meta"
                          data-testid="syncthing-api-url-input"
                          placeholder={t('settingsSyncthingApiUrlPlaceholder')}
                          value={stApiUrl}
                          onChange={(e) => {
                            setStApiUrl(e.target.value);
                            setStStatusResult(null);
                          }}
                        />
                      </label>

                      <label className="settings-sync-field" htmlFor="syncthing-folder-id">
                        <span className="settings-sync-label">
                          {t('settingsSyncthingFolderIdLabel')}
                        </span>
                        <input
                          id="syncthing-folder-id"
                          type="text"
                          className="b-field voice-meta"
                          data-testid="syncthing-folder-id-input"
                          placeholder={t('settingsSyncthingFolderIdPlaceholder')}
                          value={stFolderId}
                          onChange={(e) => {
                            setStFolderId(e.target.value);
                            setStStatusResult(null);
                          }}
                        />
                      </label>
                    </div>

                    <div className="settings-sync-field">
                      <label className="settings-sync-label" htmlFor="syncthing-api-key">
                        {t('settingsSyncthingApiKeyLabel')}
                      </label>
                      <div className="settings-sync-input-row">
                        <input
                          id="syncthing-api-key"
                          type="password"
                          autoComplete="new-password"
                          className="b-field"
                          data-testid="syncthing-api-key-input"
                          placeholder={
                            stHasApiKey && !stClearApiKey
                              ? t('settingsSyncthingApiKeySavedPlaceholder')
                              : t('settingsSyncthingApiKeyPlaceholder')
                          }
                          value={stApiKey}
                          onChange={(e) => {
                            setStApiKey(e.target.value);
                            if (e.target.value.length > 0) {
                              setStClearApiKey(false);
                            }
                            setStStatusResult(null);
                          }}
                        />
                        {stHasApiKey && !stClearApiKey ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-testid="syncthing-clear-key-btn"
                            onClick={() => {
                              setStClearApiKey(true);
                              setStApiKey('');
                              setStStatusResult(null);
                            }}
                          >
                            {t('settingsGithubClearToken')}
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
                      data-testid="syncthing-check-btn"
                      icon={<RefreshCw size={14} />}
                      loading={checkingSyncthing}
                      disabled={savingSyncthing || writingStignore}
                      onClick={() => void handleCheckSyncthingStatus()}
                    >
                      {t('settingsSyncthingCheckBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="syncthing-stignore-btn"
                      loading={writingStignore}
                      disabled={savingSyncthing || checkingSyncthing}
                      onClick={() => void handleWriteStignore(stHasStignore)}
                    >
                      {stHasStignore
                        ? t('settingsSyncthingOverwriteStignoreBtn')
                        : t('settingsSyncthingWriteStignoreBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="syncthing-save-btn"
                      loading={savingSyncthing}
                      disabled={checkingSyncthing || writingStignore || stConfigLoadError !== null}
                      title={
                        stConfigLoadError !== null ? t('settingsConfigLoadSaveBlocked') : undefined
                      }
                      onClick={() => void handleSaveSyncthingConfig()}
                    >
                      {t('settingsSyncthingSaveBtn')}
                    </Button>
                  </div>

                  {stStatusResult ? (
                    <div
                      className={`settings-sync-test-result ${stStatusResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                      data-testid="syncthing-status-banner"
                      role="status"
                    >
                      <Chip kind={stStatusResult.ok ? 'done' : 'overdue'}>
                        {stStatusResult.state}
                      </Chip>
                      <div className="settings-sync-test-result__text">
                        <span>
                          {stStatusResult.ok
                            ? t('settingsSyncthingStatusSummary', {
                                state: stStatusResult.state,
                                completion: stStatusResult.completionPercent.toFixed(1),
                                peers: stStatusResult.connectedDevices,
                              })
                            : stStatusResult.message}
                        </span>
                        {stStatusResult.ok && stStatusResult.globalFiles > 0 ? (
                          <span className="voice-meta">
                            {t('settingsSyncthingFilesMeta', {
                              global: stStatusResult.globalFiles,
                              need: stStatusResult.needFiles,
                            })}
                          </span>
                        ) : null}
                      </div>
                    </div>
                  ) : null}
                </section>

                {/* Milestone 4B: Web Clipper native messaging host setup */}
                <WebClipperCard />
                  </>
                ) : null}
              </>
            ) : null}

            {effectiveSection === 'sync' ? (
              <>
                <div className="sheet-divider" />

                <div className="sheet-row">
                  <span className="settings-field-desc">{t('settingsSyncProvider')}</span>
                  <span className="voice-meta">{localizedSyncStatusProvider}</span>
                </div>
                <div className="sheet-row settings-row--stack-mobile">
                  <span className="settings-field-desc">{t('settingsSyncStatusTitle')}</span>
                  {(() => {
                    const effectiveConflictCount = Math.max(
                      syncStatus.conflictCount,
                      conflicts.length,
                    );
                    return (
                      <div className="settings-conflicts-actions">
                        <Chip
                          kind={effectiveConflictCount > 0 ? 'overdue' : 'done'}
                          data-testid="settings-sync-conflicts-chip"
                        >
                          <span className="voice-meta">
                            {tp('settingsSyncConflicts', effectiveConflictCount)}
                          </span>
                        </Chip>
                        <Button
                          variant="secondary"
                          size="sm"
                          data-testid="settings-open-conflicts-btn"
                          icon={<GitCompare size={14} />}
                          onClick={() => setConflictModalOpen(true)}
                        >
                          {t('conflictsOpenResolver')}
                          {effectiveConflictCount > 0 ? ` (${effectiveConflictCount})` : ''}
                        </Button>
                      </div>
                    );
                  })()}
                </div>
              </>
            ) : null}
          </div>
        ) : null}

        {visibleSectionIds.length > 0 &&
        (effectiveSection === 'ai' || effectiveSection === 'automation') ? (
          <div
            className="sheet-list"
            data-testid={
              effectiveSection === 'automation'
                ? 'settings-automation-section'
                : 'settings-ai-section'
            }
          >
            <h1 className="view-title settings-section-title">
              {effectiveSection === 'automation'
                ? t('settingsSectionAutomation')
                : t('settingsSectionAi')}
            </h1>
            <p className="settings-intro">
              {effectiveSection === 'automation'
                ? t('settingsAutomationDesc')
                : t('settingsAiDesc')}
            </p>

            {effectiveSection === 'ai' ? (
              hasParity ? (
                <div className="settings-sync-config" data-testid="settings-ai-config">
                <div className="settings-sync-config__header">
                  <div className="settings-field-title">{t('settingsAiConfigTitle')}</div>
                  <div className="settings-field-desc">{t('settingsAiConfigDesc')}</div>
                </div>

                {aiConfigLoadError !== null ? (
                  <ConfigLoadErrorBanner
                    testId="ai-config-load-error"
                    message={t('settingsConfigLoadError', { detail: aiConfigLoadError })}
                    retryLabel={t('commonRetry')}
                    onRetry={() => void loadAiConfigState()}
                  />
                ) : null}

                <div className="settings-sync-provider-row ai-provider-seg">
                  <SegmentedControl<AiProviderKind>
                    ariaLabel={t('settingsAiProviderLabel')}
                    testIdPrefix="settings-ai-provider"
                    value={aiProvider}
                    onChange={handleAiProviderChange}
                    block={compact}
                    options={[
                      { value: 'none', label: t('settingsAiProviderOff') },
                      { value: 'local', label: t('settingsAiProviderLocal') },
                      { value: 'anthropic', label: t('settingsAiProviderAnthropicShort') },
                      { value: 'openai', label: t('settingsAiProviderOpenaiShort') },
                    ]}
                  />
                </div>

                {aiProvider === 'local' ? (
                  <SettingsAiLocalSection
                    activeModelId={aiLocalModelId}
                    contextTokens={aiLocalContextTokens}
                    runtimePath={aiLocalRuntimePath}
                    onSelectModel={(modelId) => {
                      setAiLocalModelId(modelId);
                      setAiTestResult(null);
                    }}
                    onChangeContextTokens={(tokens) => {
                      setAiLocalContextTokens(tokens);
                      setAiTestResult(null);
                    }}
                    onChangeRuntimePath={(path) => {
                      setAiLocalRuntimePath(path);
                      setAiTestResult(null);
                    }}
                    onSwitchProvider={(nextProvider) => {
                      setAiProvider(nextProvider);
                      setAiTestResult(null);
                    }}
                    onConnectComputer={() => {
                      const card = document.getElementById('settings-acp-devices');
                      card?.scrollIntoView({ behavior: 'smooth', block: 'start' });
                      const input = card?.querySelector<HTMLInputElement>(
                        '[data-testid="acp-offer-input"]',
                      );
                      input?.focus();
                    }}
                  />
                ) : null}

                {aiProvider === 'anthropic' || aiProvider === 'openai' ? (
                  <div className="settings-sync-form">
                    <div className="settings-sync-field">
                      <label className="settings-sync-label" htmlFor="ai-model">
                        {t('settingsAiModelLabel')}
                      </label>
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
                      <div
                        className="ai-model-presets"
                        data-testid="ai-model-presets"
                        role="group"
                        aria-label={t('settingsAiModelPresetsAria')}
                      >
                        {presetsForSettingsProvider(aiProvider).map((preset) => {
                          const active =
                            aiModel.trim().toLowerCase() === preset.modelId.toLowerCase();
                          return (
                            <button
                              key={preset.modelId}
                              type="button"
                              className={`ai-model-preset ${active ? 'ai-model-preset--active' : ''}`.trim()}
                              data-testid={`ai-model-preset-${preset.modelId}`}
                              aria-pressed={active}
                              onClick={() => {
                                setAiModel(preset.modelId);
                                setAiTestResult(null);
                              }}
                            >
                              <span className="ai-model-preset__label">{preset.label}</span>
                              {preset.modelId.toLowerCase() !== preset.label.toLowerCase() ? (
                                <code className="ai-model-preset__id">{preset.modelId}</code>
                              ) : null}
                            </button>
                          );
                        })}
                      </div>
                    </div>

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
                    disabled={testingAi || aiConfigLoadError !== null || !aiConfigLoaded}
                    title={
                      aiConfigLoadError !== null || !aiConfigLoaded
                        ? t('settingsConfigLoadSaveBlocked')
                        : undefined
                    }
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
              )
            ) : null}

            {effectiveSection === 'ai' ? (
              <AcpDevicesPanel variant="settings" id="settings-acp-devices" />
            ) : null}
            {effectiveSection === 'ai' ? <AcpSharePanel /> : null}
            {effectiveSection === 'ai' ? (
              <SettingsMcpSupervisorCard nativeTauri={nativeTauri} />
            ) : null}

            {effectiveSection === 'automation' && !hasParity ? (
              <div className="settings-sync-config" data-testid="settings-automation-web-notice">
                <div className="settings-field-desc">{t('settingsAutomationWebNotice')}</div>
              </div>
            ) : null}

            {effectiveSection === 'automation' && nativeTauri ? (
              <div className="automation-section-stack">
                {/* Wave 11B: Scheduled AI Conversations Card */}
                <section className="integration-subcard" data-testid="settings-schedules-card">
                  <div className="integration-subcard__header">
                    <div>
                      <div className="settings-field-title integration-subcard__heading">
                        <Clock size={15} />
                        <span>{t('settingsSchedulesCardTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsSchedulesCardDesc')}</div>
                    </div>
                    <div className="automation-item__actions">
                      <ScheduleLoopPill
                        active={scheduleLoopMeta.active}
                        lastCheckedAt={scheduleLoopMeta.lastCheckedAt}
                      />
                      {schedulesDueCount > 0 ? (
                        <span data-testid="schedules-due-badge">
                          <Chip kind="reminder">
                            {t('settingsSchedulesDueBadge', { count: schedulesDueCount })}
                          </Chip>
                        </span>
                      ) : null}
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        icon={<RefreshCw size={13} />}
                        loading={checkingDueSchedules}
                        data-testid="schedule-check-due-btn"
                        onClick={() => void handleCheckDueSchedules()}
                      >
                        {t('settingsSchedulesCheckDueBtn')}
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        icon={<Plus size={13} />}
                        data-testid="schedule-add-btn"
                        onClick={openNewScheduleForm}
                      >
                        {t('settingsSchedulesAddBtn')}
                      </Button>
                    </div>
                  </div>

                  {scheduleFormOpen ? (
                    <div className="automation-form-panel" data-testid="schedule-form">
                      <label className="settings-sync-field" htmlFor="schedule-name-input">
                        <span className="settings-sync-label">{t('settingsSchedulesNameLabel')}</span>
                        <input
                          id="schedule-name-input"
                          type="text"
                          className="b-field"
                          data-testid="schedule-name-input"
                          placeholder={t('settingsSchedulesNamePlaceholder')}
                          value={schedName}
                          onChange={(e) => setSchedName(e.target.value)}
                        />
                      </label>

                      <label className="settings-sync-field" htmlFor="schedule-prompt-input">
                        <span className="settings-sync-label">
                          {t('settingsSchedulesPromptLabel')}
                        </span>
                        <textarea
                          id="schedule-prompt-input"
                          rows={3}
                          className="b-field settings-ai-textarea"
                          data-testid="schedule-prompt-input"
                          placeholder={t('settingsSchedulesPromptPlaceholder')}
                          value={schedPrompt}
                          onChange={(e) => setSchedPrompt(e.target.value)}
                        />
                      </label>

                      <div className="integration-grid-2">
                        <label className="settings-sync-field" htmlFor="schedule-kind-select">
                          <span className="settings-sync-label">
                            {t('settingsSchedulesCadenceLabel')}
                          </span>
                          <select
                            id="schedule-kind-select"
                            className="b-field"
                            data-testid="schedule-kind-select"
                            value={schedKind}
                            onChange={(e) => setSchedKind(e.target.value as ScheduleCadenceKind)}
                          >
                            <option value="daily">{t('settingsSchedulesCadenceDaily')}</option>
                            <option value="weekly">{t('settingsSchedulesCadenceWeekly')}</option>
                            <option value="monthly">{t('settingsSchedulesCadenceMonthly')}</option>
                            <option value="interval">
                              {t('settingsSchedulesCadenceInterval')}
                            </option>
                          </select>
                        </label>

                        {schedKind === 'interval' ? (
                          <label className="settings-sync-field" htmlFor="schedule-interval-input">
                            <span className="settings-sync-label">
                              {t('settingsSchedulesIntervalMinutesLabel')}
                            </span>
                            <input
                              id="schedule-interval-input"
                              type="number"
                              min={15}
                              max={44640}
                              className="b-field"
                              data-testid="schedule-interval-input"
                              value={schedIntervalDraft}
                              onChange={(e) => setSchedIntervalDraft(e.target.value)}
                              onBlur={() => {
                                const clamped = clampScheduleIntervalMinutes(schedIntervalDraft);
                                setSchedIntervalDraft(String(clamped));
                              }}
                            />
                          </label>
                        ) : (
                          <label className="settings-sync-field" htmlFor="schedule-time-input">
                            <span className="settings-sync-label">
                              {t('settingsSchedulesTimeLabel')}
                            </span>
                            <input
                              id="schedule-time-input"
                              type="time"
                              className="b-field"
                              data-testid="schedule-time-input"
                              value={schedTime}
                              onChange={(e) => setSchedTime(e.target.value)}
                            />
                          </label>
                        )}
                      </div>

                      {schedKind === 'weekly' ? (
                        <label className="settings-sync-field" htmlFor="schedule-weekday-select">
                          <span className="settings-sync-label">
                            {t('settingsSchedulesWeekdayLabel')}
                          </span>
                          <select
                            id="schedule-weekday-select"
                            className="b-field"
                            data-testid="schedule-weekday-select"
                            value={schedWeekday}
                            onChange={(e) =>
                              setSchedWeekday(Number.parseInt(e.target.value, 10) || 1)
                            }
                          >
                            <option value={1}>{t('settingsSchedulesWeekday1')}</option>
                            <option value={2}>{t('settingsSchedulesWeekday2')}</option>
                            <option value={3}>{t('settingsSchedulesWeekday3')}</option>
                            <option value={4}>{t('settingsSchedulesWeekday4')}</option>
                            <option value={5}>{t('settingsSchedulesWeekday5')}</option>
                            <option value={6}>{t('settingsSchedulesWeekday6')}</option>
                            <option value={7}>{t('settingsSchedulesWeekday7')}</option>
                          </select>
                        </label>
                      ) : null}

                      {schedKind === 'monthly' ? (
                        <label className="settings-sync-field" htmlFor="schedule-monthday-input">
                          <span className="settings-sync-label">
                            {t('settingsSchedulesDayOfMonthLabel')}
                          </span>
                          <input
                            id="schedule-monthday-input"
                            type="number"
                            min={1}
                            max={31}
                            className="b-field"
                            data-testid="schedule-monthday-input"
                            value={schedDayOfMonthDraft}
                            onChange={(e) => setSchedDayOfMonthDraft(e.target.value)}
                            onBlur={() => {
                              const clamped = clampScheduleDayOfMonth(schedDayOfMonthDraft);
                              setSchedDayOfMonthDraft(String(clamped));
                            }}
                          />
                        </label>
                      ) : null}

                      <div className="settings-sync-field">
                        <span className="settings-sync-label">
                          {t('settingsSchedulesTargetLabel')}
                        </span>
                        <SegmentedControl<AutomationTargetMode>
                          ariaLabel={t('settingsSchedulesTargetLabel')}
                          value={schedTargetMode}
                          onChange={setSchedTargetMode}
                          options={[
                            { value: 'journal', label: t('settingsSchedulesTargetJournal') },
                            { value: 'page', label: t('settingsSchedulesTargetPage') },
                          ]}
                        />
                      </div>

                      {schedTargetMode === 'page' ? (
                        <label className="settings-sync-field" htmlFor="schedule-target-page-input">
                          <span className="settings-sync-label">
                            {t('settingsSchedulesTargetPage')}
                          </span>
                          <input
                            id="schedule-target-page-input"
                            type="text"
                            className="b-field"
                            data-testid="schedule-target-page-input"
                            placeholder={t('settingsSchedulesTargetPagePlaceholder')}
                            value={schedTargetPageTitle}
                            onChange={(e) => setSchedTargetPageTitle(e.target.value)}
                          />
                        </label>
                      ) : null}

                      <div className="settings-sync-actions">
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          data-testid="schedule-cancel-btn"
                          onClick={resetScheduleForm}
                        >
                          {t('settingsSchedulesCancelBtn')}
                        </Button>
                        <Button
                          type="button"
                          variant="primary"
                          size="sm"
                          loading={savingSchedule}
                          disabled={!schedName.trim() || !schedPrompt.trim()}
                          data-testid="schedule-save-btn"
                          onClick={() => void handleSaveSchedule()}
                        >
                          {t('settingsSchedulesSaveBtn')}
                        </Button>
                      </div>
                    </div>
                  ) : null}

                  {schedules.length > 0 ? (
                    <div className="automation-list" data-testid="schedule-list">
                      {schedules.map((rule) => (
                        <div
                          key={rule.id}
                          className="automation-item"
                          data-testid={`schedule-row-${rule.id}`}
                        >
                          <div className="automation-item__top">
                            <div className="automation-item__title-wrap">
                              <input
                                type="checkbox"
                                checked={rule.enabled}
                                aria-label={`${t('settingsSchedulesEnabledLabel')}: ${rule.name}`}
                                data-testid={`schedule-toggle-${rule.id}`}
                                onChange={() => void handleToggleScheduleEnabled(rule)}
                              />
                              <strong className="settings-field-title">{rule.name}</strong>
                              <Chip kind="neutral">{formatScheduleCadenceLabel(rule)}</Chip>
                              <Chip kind="neutral">
                                {rule.targetMode === 'page' && rule.targetPageTitle
                                  ? rule.targetPageTitle
                                  : t('settingsSchedulesTargetJournal')}
                              </Chip>
                              {rule.isDue ? (
                                <Chip kind="reminder">
                                  {t('settingsSchedulesDueBadge', { count: 1 })}
                                </Chip>
                              ) : null}
                            </div>
                            <div className="automation-item__actions">
                              <Button
                                type="button"
                                variant="secondary"
                                size="sm"
                                icon={<Play size={12} />}
                                loading={runningScheduleId === rule.id}
                                disabled={Boolean(runningScheduleId)}
                                data-testid={`schedule-run-${rule.id}`}
                                onClick={() => void handleRunScheduleNow(rule.id)}
                              >
                                {t('settingsSchedulesRunNowBtn')}
                              </Button>
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                icon={<Pencil size={12} />}
                                data-testid={`schedule-edit-${rule.id}`}
                                onClick={() => openEditScheduleForm(rule)}
                              >
                                {t('settingsSchedulesEditBtn')}
                              </Button>
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                icon={<Trash2 size={12} />}
                                data-testid={`schedule-delete-${rule.id}`}
                                onClick={() => void handleDeleteSchedule(rule.id)}
                              >
                                {t('settingsSchedulesDeleteBtn')}
                              </Button>
                            </div>
                          </div>
                          <div className="automation-item__prompt">{rule.prompt}</div>
                          <div className="automation-item__meta voice-meta">
                            {rule.nextRunAt ? (
                              <span>
                                {t('settingsSchedulesNextRunMeta', { time: rule.nextRunAt })}
                              </span>
                            ) : null}
                            {rule.lastRunAt ? (
                              <span>
                                {t('settingsSchedulesLastRunMeta', { time: rule.lastRunAt })}
                              </span>
                            ) : null}
                            {rule.lastStatus === 'ok' ? (
                              <Chip kind="done">{t('settingsSchedulesRunOkBadge')}</Chip>
                            ) : null}
                            {rule.lastStatus === 'error' ? (
                              <Chip kind="overdue">
                                {rule.lastError || t('settingsSchedulesRunErrorBadge')}
                              </Chip>
                            ) : null}
                          </div>
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div className="settings-field-desc" data-testid="schedules-empty">
                      {t('settingsSchedulesEmpty')}
                    </div>
                  )}

                  {scheduleRunResult ? (
                    <div
                      className={`settings-sync-test-result ${scheduleRunResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                      data-testid="schedule-run-result"
                      role="status"
                    >
                      <Chip kind={scheduleRunResult.ok ? 'done' : 'overdue'}>
                        {scheduleRunResult.ok
                          ? t('settingsSchedulesRunOkBadge')
                          : t('settingsSchedulesRunErrorBadge')}
                      </Chip>
                      <div className="settings-sync-test-result__text">
                        <span>{scheduleRunResult.message}</span>
                        {scheduleRunResult.outputPagePath ? (
                          <code className="inline-code settings-sync-resolved-url">
                            {scheduleRunResult.outputPagePath}
                          </code>
                        ) : null}
                        {scheduleRunResult.replyPreview ? (
                          <span className="voice-meta">{scheduleRunResult.replyPreview}</span>
                        ) : null}
                      </div>
                    </div>
                  ) : null}
                </section>

                {/* Wave 11B: Webhook Automation Card */}
                <section className="integration-subcard" data-testid="settings-webhooks-card">
                  <div className="integration-subcard__header">
                    <div>
                      <div className="settings-field-title integration-subcard__heading">
                        <Webhook size={15} />
                        <span>{t('settingsWebhooksCardTitle')}</span>
                      </div>
                      <div className="settings-field-desc">{t('settingsWebhooksCardDesc')}</div>
                    </div>
                    <span data-testid="webhook-listener-badge">
                      <Chip kind={webhookListenerRunning ? 'done' : 'neutral'}>
                        {webhookListenerRunning
                          ? t('settingsWebhooksListenerRunningBadge')
                          : t('settingsWebhooksListenerStoppedBadge')}
                      </Chip>
                    </span>
                  </div>

                  <div className="automation-listener-bar">
                    <div className="automation-listener-bar__port">
                      <label className="settings-sync-label" htmlFor="webhook-port-input">
                        {t('settingsWebhooksPortLabel')}
                      </label>
                      <input
                        id="webhook-port-input"
                        type="number"
                        min={1024}
                        max={65535}
                        className="b-field voice-meta"
                        data-testid="webhook-port-input"
                        value={webhookListenPort}
                        onChange={(e) => setWebhookListenPort(e.target.value)}
                      />
                      <span className="settings-field-desc">
                        <span className="voice-meta">{webhookBaseUrl}</span> ·{' '}
                        {t('settingsWebhooksLoopbackHint')}
                      </span>
                    </div>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      loading={togglingWebhookListener}
                      data-testid="webhook-listener-toggle-btn"
                      onClick={() => void handleToggleWebhookListener()}
                    >
                      {webhookListenerRunning
                        ? t('settingsWebhooksStopListenerBtn')
                        : t('settingsWebhooksStartListenerBtn')}
                    </Button>
                  </div>

                  {revealedWebhookUrl ? (
                    <div
                      className="automation-secret-banner"
                      data-testid="webhook-created-banner"
                      role="status"
                    >
                      <div className="automation-secret-banner__row">
                        <strong className="settings-field-title">
                          {t('settingsWebhooksCreatedTitle')} — {revealedWebhookUrl.name}
                        </strong>
                        <div className="automation-item__actions">
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<Copy size={12} />}
                            data-testid="webhook-copy-url-btn"
                            onClick={() => void handleCopyWebhookUrl()}
                          >
                            {t('settingsWebhooksCopyUrlBtn')}
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<X size={12} />}
                            data-testid="webhook-dismiss-url-btn"
                            onClick={() => setRevealedWebhookUrl(null)}
                          >
                            {t('settingsWebhooksDismissBtn')}
                          </Button>
                        </div>
                      </div>
                      <code className="automation-endpoint-code" data-testid="webhook-created-url">
                        {revealedWebhookUrl.endpointUrl}
                      </code>
                      <span className="settings-field-desc">{t('settingsWebhooksCreatedHint')}</span>
                    </div>
                  ) : null}

                  {webhookHooks.length > 0 ? (
                    <div className="automation-list" data-testid="webhook-list">
                      {webhookHooks.map((hook) => (
                        <div
                          key={hook.id}
                          className="automation-item"
                          data-testid={`webhook-row-${hook.id}`}
                        >
                          <div className="automation-item__top">
                            <div className="automation-item__title-wrap">
                              <strong className="settings-field-title">{hook.name}</strong>
                              <Chip kind="neutral">
                                {hook.targetMode === 'page' && hook.targetPageTitle
                                  ? hook.targetPageTitle
                                  : t('settingsSchedulesTargetJournal')}
                              </Chip>
                              <Chip kind="neutral">
                                <span className="voice-meta">{hook.minIntervalSeconds}s</span>
                              </Chip>
                            </div>
                            <div className="automation-item__actions">
                              <Button
                                type="button"
                                variant="secondary"
                                size="sm"
                                icon={<Send size={12} />}
                                data-testid={`webhook-test-toggle-${hook.id}`}
                                onClick={() => {
                                  setTestingWebhookId((prev) =>
                                    prev === hook.id ? null : hook.id,
                                  );
                                  setWhTestResult(null);
                                }}
                              >
                                {t('settingsWebhooksTestPayloadBtn')}
                              </Button>
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                icon={<RotateCw size={12} />}
                                loading={rotatingWebhookId === hook.id}
                                data-testid={`webhook-rotate-${hook.id}`}
                                onClick={() => void handleRotateWebhookToken(hook)}
                              >
                                {t('settingsWebhooksRotateTokenBtn')}
                              </Button>
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                icon={<Trash2 size={12} />}
                                data-testid={`webhook-delete-${hook.id}`}
                                onClick={() => void handleDeleteWebhook(hook.id)}
                              >
                                {t('settingsWebhooksDeleteBtn')}
                              </Button>
                            </div>
                          </div>
                          <code
                            className="automation-endpoint-code"
                            data-testid={`webhook-endpoint-preview-${hook.id}`}
                          >
                            {hook.endpointPreview}
                          </code>
                          {hook.prompt ? (
                            <div className="automation-item__prompt">{hook.prompt}</div>
                          ) : null}
                          <div className="automation-item__meta voice-meta">
                            <span>
                              {t('settingsWebhooksTriggersMeta', { count: hook.triggerCount })}
                            </span>
                            {hook.lastTriggeredAt ? (
                              <span>
                                {t('settingsWebhooksLastTriggeredMeta', {
                                  time: hook.lastTriggeredAt,
                                })}
                              </span>
                            ) : null}
                          </div>

                          {testingWebhookId === hook.id ? (
                            <div className="automation-test-panel" data-testid="webhook-test-panel">
                              <label
                                className="settings-sync-field"
                                htmlFor={`webhook-test-payload-${hook.id}`}
                              >
                                <span className="settings-sync-label">
                                  {t('settingsWebhooksTestPayloadLabel')}
                                </span>
                                <textarea
                                  id={`webhook-test-payload-${hook.id}`}
                                  rows={3}
                                  className="b-field integration-textarea"
                                  data-testid="webhook-test-payload-input"
                                  value={whTestPayload}
                                  onChange={(e) => setWhTestPayload(e.target.value)}
                                />
                              </label>
                              <label
                                className="settings-sync-field"
                                htmlFor={`webhook-test-ct-${hook.id}`}
                              >
                                <span className="settings-sync-label">
                                  {t('settingsWebhooksTestContentTypeLabel')}
                                </span>
                                <select
                                  id={`webhook-test-ct-${hook.id}`}
                                  className="b-field"
                                  data-testid="webhook-test-content-type-select"
                                  value={whTestContentType}
                                  onChange={(e) => setWhTestContentType(e.target.value)}
                                >
                                  <option value="application/json">application/json</option>
                                  <option value="text/plain">text/plain</option>
                                  <option value="application/x-www-form-urlencoded">
                                    application/x-www-form-urlencoded
                                  </option>
                                </select>
                              </label>
                              <div className="settings-sync-actions">
                                <Button
                                  type="button"
                                  variant="secondary"
                                  size="sm"
                                  onClick={() => {
                                    setTestingWebhookId(null);
                                    setWhTestResult(null);
                                  }}
                                >
                                  {t('settingsWebhooksTestCloseBtn')}
                                </Button>
                                <Button
                                  type="button"
                                  variant="primary"
                                  size="sm"
                                  icon={<Send size={12} />}
                                  loading={sendingWebhookTest}
                                  data-testid="webhook-test-send-btn"
                                  onClick={() => void handleSendWebhookTest(hook.id)}
                                >
                                  {t('settingsWebhooksTestSendBtn')}
                                </Button>
                              </div>
                              {whTestResult ? (
                                <div
                                  className={`settings-sync-test-result ${whTestResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`.trim()}
                                  data-testid="webhook-test-result"
                                  role="status"
                                >
                                  <Chip kind={whTestResult.ok ? 'done' : 'overdue'}>
                                    {t(
                                      whTestResult.ok
                                        ? 'settingsWebhooksTestOkBadge'
                                        : 'settingsWebhooksTestErrorBadge',
                                      { code: whTestResult.statusCode },
                                    )}
                                  </Chip>
                                  <div className="settings-sync-test-result__text">
                                    <span>{whTestResult.message}</span>
                                    {whTestResult.outputPagePath ? (
                                      <code className="inline-code settings-sync-resolved-url">
                                        {whTestResult.outputPagePath}
                                      </code>
                                    ) : null}
                                  </div>
                                </div>
                              ) : null}
                            </div>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div className="settings-field-desc" data-testid="webhooks-empty">
                      {t('settingsWebhooksEmpty')}
                    </div>
                  )}

                  <div className="automation-form-panel" data-testid="webhook-form">
                    <div className="integration-grid-2">
                      <label className="settings-sync-field" htmlFor="webhook-name-input">
                        <span className="settings-sync-label">
                          {t('settingsWebhooksNameLabel')}
                        </span>
                        <input
                          id="webhook-name-input"
                          type="text"
                          className="b-field"
                          data-testid="webhook-name-input"
                          placeholder={t('settingsWebhooksNamePlaceholder')}
                          value={whName}
                          onChange={(e) => setWhName(e.target.value)}
                        />
                      </label>

                      <label className="settings-sync-field" htmlFor="webhook-interval-input">
                        <span className="settings-sync-label">
                          {t('settingsWebhooksMinIntervalLabel')}
                        </span>
                        <input
                          id="webhook-interval-input"
                          type="number"
                          min={60}
                          className="b-field"
                          data-testid="webhook-interval-input"
                          value={whMinIntervalDraft}
                          onChange={(e) => setWhMinIntervalDraft(e.target.value)}
                          onBlur={() => {
                            const clamped = clampWebhookMinInterval(whMinIntervalDraft);
                            setWhMinIntervalDraft(String(clamped));
                          }}
                        />
                      </label>
                    </div>

                    <label className="settings-sync-field" htmlFor="webhook-prompt-input">
                      <span className="settings-sync-label">
                        {t('settingsWebhooksPromptLabel')}
                      </span>
                      <textarea
                        id="webhook-prompt-input"
                        rows={2}
                        className="b-field settings-ai-textarea"
                        data-testid="webhook-prompt-input"
                        placeholder={t('settingsWebhooksPromptPlaceholder')}
                        value={whPrompt}
                        onChange={(e) => setWhPrompt(e.target.value)}
                      />
                    </label>

                    <div className="settings-sync-field">
                      <span className="settings-sync-label">
                        {t('settingsSchedulesTargetLabel')}
                      </span>
                      <SegmentedControl<AutomationTargetMode>
                        ariaLabel={t('settingsSchedulesTargetLabel')}
                        value={whTargetMode}
                        onChange={setWhTargetMode}
                        options={[
                          { value: 'journal', label: t('settingsSchedulesTargetJournal') },
                          { value: 'page', label: t('settingsSchedulesTargetPage') },
                        ]}
                      />
                    </div>

                    {whTargetMode === 'page' ? (
                      <label className="settings-sync-field" htmlFor="webhook-target-page-input">
                        <span className="settings-sync-label">
                          {t('settingsSchedulesTargetPage')}
                        </span>
                        <input
                          id="webhook-target-page-input"
                          type="text"
                          className="b-field"
                          data-testid="webhook-target-page-input"
                          placeholder={t('settingsSchedulesTargetPagePlaceholder')}
                          value={whTargetPageTitle}
                          onChange={(e) => setWhTargetPageTitle(e.target.value)}
                        />
                      </label>
                    ) : null}

                    <div className="settings-sync-actions">
                      <Button
                        type="button"
                        variant="primary"
                        size="sm"
                        icon={<Plus size={13} />}
                        loading={creatingWebhook}
                        disabled={!whName.trim()}
                        data-testid="webhook-create-btn"
                        onClick={() => void handleCreateWebhook()}
                      >
                        {t('settingsWebhooksCreateBtn')}
                      </Button>
                    </div>
                  </div>
                </section>
              </div>
            ) : null}

            {effectiveSection === 'automation' ? (
              <SettingsAutomationM9b
                nativeTauri={nativeTauri}
                onScheduleLoopMeta={setScheduleLoopMeta}
              />
            ) : null}
          </div>
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'backups' ? (
          <div className="sheet-list" data-testid="settings-backups-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionBackups')}
            </h1>
            <p className="settings-intro">{t('settingsBackupsDesc')}</p>

            <div className="sheet-row settings-row--stack-mobile">
              <div>
                <div className="settings-field-title">{t('settingsBackupsFolder')}</div>
                <div className="voice-meta settings-code-meta">
                  {backupsInfo?.folder ?? '—'}
                </div>
                {backupsInfo ? (
                  <div className="settings-field-desc">
                    {tp('settingsBackupsKeep', backupsInfo.keep)}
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
                      {wasmBackupDownload ? <th aria-label={t('backupDownloadZip')} /> : null}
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
                        {wasmBackupDownload ? (
                          <td>
                            <BackupDownloadZipButton name={entry.name} />
                          </td>
                        ) : null}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              <EmptyState message={t('settingsBackupsEmpty')} />
            )}

            <BrowserSnapshotCard />
          </div>
        ) : null}

        {visibleSectionIds.length > 0 &&
        (effectiveSection === 'io' || effectiveSection === 'publish') ? (
          <div
            className="sheet-list"
            data-testid={
              effectiveSection === 'publish' ? 'settings-publish-section' : 'settings-io-section'
            }
          >
            <h1 className="view-title settings-section-title">
              {effectiveSection === 'publish'
                ? t('settingsSectionPublish')
                : t('settingsSectionIo')}
            </h1>

            {effectiveSection === 'io' ? (
              <>
                {!hasParity ? (
              <div className="io-web-notice" data-testid="io-web-only-notice">
                <div className="settings-field-desc">{t('settingsIoWebOnlyNotice')}</div>
              </div>
            ) : null}

            {/* Wave 7B + Milestone 4B: Unified Import Card (Native + Cloud + CSV + Dry-run + WASM) */}
            <div className="io-card" data-testid="io-import-card">
              <div className="io-card__header">
                <div className="settings-field-title io-card__title">
                  <Upload size={16} />
                  <span>{t('settingsIoImportCardTitle')}</span>
                </div>
                <div className="settings-field-desc">{t('settingsIoImportCardDesc')}</div>
              </div>

              <div className="settings-sync-form">
                <div className="io-option-row">
                  <SegmentedControl<'files' | 'cloud'>
                    ariaLabel={t('settingsIoImportCardTitle')}
                    data-testid="io-import-mode"
                    testIdPrefix="io-import-mode"
                    value={importMode}
                    onChange={(nextMode) => {
                      setImportMode(nextMode);
                      setImportPreview(null);
                      setImportResult(null);
                      setImportError(null);
                    }}
                    options={[
                      { value: 'files', label: t('settingsIoImportModeFiles') },
                      { value: 'cloud', label: t('settingsIoImportModeCloud') },
                    ]}
                  />
                </div>

                {importMode === 'files' ? (
                  <>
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
                          setImportPreview(null);
                          setImportError(null);
                          setCsvOptions({});
                          setCsvAnalysis(null);
                          setCsvAnalysisError(null);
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
                        <span className="settings-field-desc" data-testid="io-importer-desc">
                          {IO_IMPORTER_DESC_KEYS[selectedImporter.id]
                            ? t(IO_IMPORTER_DESC_KEYS[selectedImporter.id]!)
                            : selectedImporter.description}
                        </span>
                        <div className="io-ext-chips">
                          {selectedImporter.extensions.map((ext) => (
                            <Chip key={ext} kind="neutral">
                              <span className="voice-meta">{ext}</span>
                            </Chip>
                          ))}
                        </div>
                      </div>
                    ) : null}

                    {nativeTauri ? (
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
                            {...PATH_INPUT_PROPS}
                            placeholder={t('settingsIoImportSourcePlaceholder')}
                            value={importSourcePath}
                            onChange={(e) => {
                              setImportSourcePath(e.target.value);
                              setImportPreview(null);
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
                    ) : (
                      <WasmImportDropzone
                        extensions={
                          (ioFormats?.importFormats ?? []).find(
                            (fmt) => fmt.id === selectedImporterId,
                          )?.extensions ?? []
                        }
                        files={wasmImportFiles}
                        onChange={(nextFiles) => {
                          setWasmImportFiles(nextFiles);
                          setImportPreview(null);
                          setImportError(null);
                        }}
                        disabled={runningImport || previewingImport}
                      />
                    )}

                    {selectedImporterId === 'csv' &&
                    (csvAnalyzing || csvAnalysis || csvAnalysisError) ? (
                      <ImportCsvMappingPanel
                        analysis={csvAnalysis}
                        analyzing={csvAnalyzing}
                        error={csvAnalysisError}
                        options={csvOptions}
                        onChange={(nextOpts) => {
                          setCsvOptions(nextOpts);
                          setImportPreview(null);
                        }}
                        onValidationChange={setCsvMappingValid}
                      />
                    ) : null}
                  </>
                ) : (
                  <CloudImportPanel
                    value={cloudSelection}
                    onChange={(nextSel) => {
                      setCloudSelection(nextSel);
                      setImportPreview(null);
                      setImportError(null);
                    }}
                    nativeTauri={nativeTauri}
                    disabled={runningImport || previewingImport}
                  />
                )}

                <label className="settings-sync-field" htmlFor="io-import-target">
                  <span className="settings-sync-label">{t('settingsIoImportTargetLabel')}</span>
                  <input
                    id="io-import-target"
                    type="text"
                    className="b-field"
                    data-testid="io-import-target-input"
                    {...PATH_INPUT_PROPS}
                    placeholder={t('settingsIoImportTargetPlaceholder')}
                    value={importTargetFolder}
                    onChange={(e) => {
                      setImportTargetFolder(e.target.value);
                      setImportPreview(null);
                    }}
                  />
                </label>
              </div>

              <div className="settings-sync-actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<Eye size={14} />}
                  loading={previewingImport}
                  disabled={
                    runningImport ||
                    (importMode === 'files' && selectedImporterId === 'csv' && !csvMappingValid) ||
                    (importMode === 'cloud' && !cloudReady)
                  }
                  data-testid="io-import-preview-btn"
                  onClick={() => void handlePreviewImport()}
                >
                  {t('settingsIoImportPreviewBtn')}
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  size="sm"
                  icon={<Upload size={14} />}
                  loading={runningImport}
                  disabled={
                    previewingImport ||
                    (importMode === 'files' && selectedImporterId === 'csv' && !csvMappingValid) ||
                    (importMode === 'cloud' && !cloudReady)
                  }
                  data-testid="io-import-run-btn"
                  onClick={() => void handleRunImport()}
                >
                  {t('settingsIoImportRunBtn')}
                </Button>
              </div>

              {importPreview ? (
                <ImportPreviewPanel
                  preview={importPreview}
                  committing={runningImport}
                  onConfirm={() => void handleRunImport()}
                  onCancel={() => setImportPreview(null)}
                />
              ) : null}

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
                        pages: tp('countPages', importResult.importedPages),
                        assets: tp('countAssets', importResult.importedAssets),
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

            <div className="sheet-divider" />

            {/* Export Card (native disk export on Tauri + non-destructive export plan preview everywhere) */}
            <div className="io-card" data-testid="io-export-card">
              <div className="io-card__header">
                <div className="settings-field-title io-card__title">
                  <Download size={16} />
                  <span>
                    {hasParity ? t('settingsIoExportCardTitle') : t('settingsIoExportTitle')}
                  </span>
                </div>
                {hasParity ? (
                  <div className="settings-field-desc">{t('settingsIoExportCardDesc')}</div>
                ) : null}
              </div>

              {hasParity ? (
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
                      <span className="settings-field-desc" data-testid="io-exporter-desc">
                        {IO_EXPORTER_DESC_KEYS[selectedExporter.id]
                          ? t(IO_EXPORTER_DESC_KEYS[selectedExporter.id]!)
                          : selectedExporter.description}
                      </span>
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

              <div className="sheet-row settings-row--stack-mobile">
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
                <div className="sheet-row settings-row--stack-mobile">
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

              {hasParity ? (
                <>
                  {selectedExporterId === 'pdf' || selectedExporterId === 'paper-html' ? (
                    <PaperOptionsPanel
                      value={exportPaperOptions}
                      onChange={setExportPaperOptions}
                      testIdPrefix="io-export-paper"
                      disabled={runningExport}
                    />
                  ) : null}

                  {selectedExporterId === 'html-single' ? (
                    <ExportProtectBox
                      enabled={exportProtect}
                      password={exportPassword}
                      hint={exportPasswordHint}
                      showPasswordError={
                        exportPasswordTouched && exportProtect && exportPassword.length === 0
                      }
                      disabled={runningExport}
                      testIdPrefix="io-export"
                      onToggle={(next) => {
                        setExportProtect(next);
                        if (!next) {
                          setExportPassword('');
                          setExportPasswordHint('');
                          setExportPasswordTouched(false);
                        }
                        setExportError(null);
                      }}
                      onPasswordChange={(next) => {
                        setExportPassword(next);
                        setExportError(null);
                      }}
                      onHintChange={setExportPasswordHint}
                      onPasswordBlur={() => setExportPasswordTouched(true)}
                    />
                  ) : null}

                  {nativeTauri ? (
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
                            {...PATH_INPUT_PROPS}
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
                  ) : null}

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
                          {tp('settingsIoExportSummary', exportResult.filesWritten, {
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
                      disabled={
                        !exportFormat ||
                        !(ioFormats?.exportFormats ?? []).some((fmt) => fmt.id === exportFormat)
                      }
                      onClick={() => {
                        const validFormats = ioFormats?.exportFormats ?? [];
                        if (!exportFormat || !validFormats.some((fmt) => fmt.id === exportFormat)) {
                          return;
                        }
                        const resolvedPageId =
                          exportScope === 'page' ? exportPageId || allPages[0]?.id : undefined;
                        if (exportScope === 'page' && !resolvedPageId) {
                          return;
                        }
                        setExportPlanError(null);
                        void previewExportPlan({
                          format: exportFormat,
                          scope: exportScope,
                          pageId: resolvedPageId,
                        }).catch((err) => {
                          setExportPlanError(normalizeRpcError(err).message);
                        });
                      }}
                    >
                      {t('settingsIoPreviewBtn')}
                    </Button>
                  </div>

                  {exportPlanError ? (
                    <div
                      className="io-result-banner io-result-banner--error"
                      data-testid="io-export-plan-error"
                      role="alert"
                    >
                      <span>{exportPlanError}</span>
                    </div>
                  ) : null}

                  {ioExportPlan ? (
                    <div className="io-plan-card" data-testid="io-export-plan-preview">
                      <div className="io-plan-card__summary">{ioExportPlan.summary}</div>
                      <div className="io-plan-card__meta">
                        <Chip kind="neutral">
                          <span className="voice-meta">
                            {tp('settingsIoPlanFiles', ioExportPlan.fileCount)}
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
              </>
            ) : null}

            {/* Wave 7B: Real Static Site Publishing Card */}
            <div className="io-card" data-testid="io-publish-card">
              <div className="io-card__header">
                <div className="settings-field-title io-card__title">
                  <Globe size={16} />
                  <span>{t('settingsIoPublishCardTitle')}</span>
                </div>
                <div className="settings-field-desc">{t('settingsIoPublishCardDesc')}</div>
              </div>

              {hasParity ? (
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
                            <option key={entry.name} value={entry.name}>
                              {entry.name}
                            </option>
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
                      <button
                        type="button"
                        role="switch"
                        aria-checked={publishIncludeAttachments}
                        aria-label={t('settingsIoPublishIncludeAttachmentsLabel')}
                        className={`b-switch ${publishIncludeAttachments ? 'b-switch--on' : ''}`.trim()}
                        data-testid="io-publish-attachments-toggle"
                        onClick={() => {
                          setPublishIncludeAttachments((prev) => !prev);
                          setPublishPreviewResult(null);
                        }}
                      >
                        <span className="b-switch__track" aria-hidden="true">
                          <span className="b-switch__thumb" />
                        </span>
                      </button>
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
                        <button
                          type="button"
                          role="switch"
                          aria-checked={publishProtect}
                          aria-label={t('settingsIoPublishProtectTitle')}
                          className={`b-switch ${publishProtect ? 'b-switch--on' : ''}`.trim()}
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
                          <span className="b-switch__track" aria-hidden="true">
                            <span className="b-switch__thumb" />
                          </span>
                        </button>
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

                    {nativeTauri ? (
                      <RemotePublishPanel
                        nativeTauri={nativeTauri}
                        desktopNative={desktopNative}
                        keychain={syncKeychain}
                        targetKind={publishTargetKind}
                        onTargetKindChange={(kind) => {
                          setPublishTargetKind(kind);
                          setPublishError(null);
                        }}
                        localDestDir={publishDestDir}
                        onLocalDestDirChange={(dir) => {
                          setPublishDestDir(dir);
                          setPublishError(null);
                        }}
                        onBrowseLocalFolder={() => void handleBrowsePublishFolder()}
                        selectedTargetId={selectedPublishTargetId}
                        onSelectTargetId={setSelectedPublishTargetId}
                        publishingTargetId={publishingTargetId}
                        onPublishSavedTarget={handlePublishSavedTarget}
                        onTargetsUpdated={setPublishTargets}
                      />
                    ) : null}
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
                      disabled={
                        previewingPublish ||
                        (publishTargetKind !== 'local' && !selectedPublishTargetId)
                      }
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
                          pages: tp('countPages', publishPreviewResult.pageCount),
                          assets: tp('countAssets', publishPreviewResult.assetCount),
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

                  {publishRemoteResult ? (
                    <div
                      className="io-result-banner io-result-banner--ok"
                      data-testid="io-publish-remote-result"
                      role="status"
                    >
                      <div className="io-result-banner__summary">
                        <Chip kind="done">
                          {tp('settingsIoPublishRemoteResultSummary', publishRemoteResult.filesWritten, {
                            uploaded: publishRemoteResult.uploaded + publishRemoteResult.updated,
                          })}
                        </Chip>
                        {publishRemoteResult.protected ? (
                          <Chip kind="accent" icon={<ShieldCheck size={12} />}>
                            {t('settingsIoPublishProtectedBadge')}
                          </Chip>
                        ) : null}
                        {publishRemoteResult.excludedCount > 0 ? (
                          <Chip kind="reminder">
                            {t('settingsIoPublishExcludedChip', {
                              count: publishRemoteResult.excludedCount,
                            })}
                          </Chip>
                        ) : null}
                      </div>
                      {publishRemoteResult.url ? (
                        <div className="io-result-banner__summary">
                          <code className="inline-code io-result-path">
                            {publishRemoteResult.url}
                          </code>
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={copiedPublishUrl ? <Check size={14} /> : <Copy size={14} />}
                            data-testid="io-publish-copy-url-btn"
                            onClick={() => {
                              void navigator.clipboard
                                ?.writeText(publishRemoteResult.shareUrl || publishRemoteResult.url)
                                .then(() => {
                                  if (!mountedRef.current) return;
                                  setCopiedPublishUrl(true);
                                  if (copiedPublishUrlTimerRef.current !== null) {
                                    clearTimeout(copiedPublishUrlTimerRef.current);
                                  }
                                  copiedPublishUrlTimerRef.current = setTimeout(() => {
                                    copiedPublishUrlTimerRef.current = null;
                                    if (mountedRef.current) setCopiedPublishUrl(false);
                                  }, 1800);
                                })
                                .catch(() => {});
                            }}
                          >
                            {copiedPublishUrl ? t('settingsIoOauthCopied') : t('settingsIoOauthCopyBtn')}
                          </Button>
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            icon={<ExternalLink size={14} />}
                            data-testid="io-publish-open-url-btn"
                            onClick={() =>
                              void openExternalUrl(
                                publishRemoteResult.shareUrl || publishRemoteResult.url,
                              )
                            }
                          >
                            {t('settingsIoPublishOpenSiteBtn')}
                          </Button>
                        </div>
                      ) : null}
                      {publishRemoteResult.shareUrl ? (
                        <div className="io-result-banner__summary">
                          <span className="settings-field-desc">
                            {t('settingsIoPublishShareLink')}:
                          </span>
                          <code
                            className="inline-code io-result-path"
                            data-testid="io-publish-share-url"
                          >
                            {publishRemoteResult.shareUrl}
                          </code>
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
                          {tp('settingsIoPublishResultSummary', publishFolderResult.filesWritten, {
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

        {visibleSectionIds.length > 0 && effectiveSection === 'vault' ? (
          <div className="sheet-list" data-testid="settings-vault-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionVault')}
            </h1>
            <div className="sheet-row settings-row--stack-mobile" data-testid="settings-vault-current-row">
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
            <div
              className="sheet-row settings-row--stack-mobile"
              data-testid="settings-vault-docs-row"
            >
              <div>
                <div className="settings-field-title">{t('vaultSwitcherDocsTitle')}</div>
                <div className="settings-field-desc">{t('vaultSwitcherDocsDesc')}</div>
              </div>
              <Button
                type="button"
                variant={isDocsVault ? 'primary' : 'secondary'}
                size="sm"
                data-testid="settings-vault-docs-btn"
                icon={isDocsVault ? <ArrowLeft size={14} /> : <BookOpen size={14} />}
                onClick={() =>
                  void (isDocsVault ? toggleDocsVault() : openDocsVault()).catch((err) =>
                    reportSettingsError(err, 'docs-vault-err'),
                  )
                }
              >
                {isDocsVault ? t('vaultSwitcherDocsBackBtn') : t('settingsAboutDocsBtn')}
              </Button>
            </div>
            <div className="sheet-divider" />
            <div className="sheet-row settings-row--stack-mobile">
              <div>
                <div className="settings-field-title">{t('settingsSecurityTitle')}</div>
                <div className="settings-sync-meta">
                  {lockStatus.encryptedVault ? (
                    <Chip kind="accent" icon={<ShieldCheck size={12} />}>
                      {t('lockEncryptedBadge')}
                    </Chip>
                  ) : null}
                  <span className="settings-field-desc">
                    {pinActive
                      ? t('settingsSecurityDesc', { minutes: lockStatus.autoLockMinutes })
                      : t('settingsSecurityPinInactive')}
                  </span>
                </div>
              </div>
              <Button
                variant="secondary"
                size="sm"
                data-testid="settings-lock-btn"
                icon={<Lock size={14} />}
                disabled={!canLockNow}
                title={canLockNow ? undefined : t('lockNowNeedsPinHint')}
                onClick={() =>
                  void lockVault().catch((err) => reportSettingsError(err, 'lock-vault-err'))
                }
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
                  <button
                    type="button"
                    role="switch"
                    aria-checked={closeToTray}
                    aria-label={t('settingsCloseToTrayTitle')}
                    className={`b-switch ${closeToTray ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-close-to-tray-toggle"
                    onClick={() => void handleToggleCloseToTray()}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
              </>
            ) : null}
            {isAndroid ? (
              <>
                <div className="sheet-divider" />
                <AndroidPermissionRows
                  permissions={androidPermissions}
                  playBuild={androidPlayBuild}
                  requestingPermission={requestingPermission}
                  heading={t('settingsAndroidPermissionsHeading')}
                  onRequest={(kind) => void handleRequestAndroidPermission(kind)}
                />
              </>
            ) : null}
            <div className="sheet-divider" />
            <div className="vault-modal__section-header">
              <div className="shell-tree__section-title">{t('settingsRecentVaults')}</div>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="settings-vault-add-btn"
                icon={<FolderPlus size={14} />}
                onClick={() => setVaultSwitcherOpen(true)}
              >
                {t('settingsVaultAddBtn')}
              </Button>
            </div>
            {recentVaults.length === 0 ? (
              <div className="vault-list__empty">{t('vaultSwitcherEmpty')}</div>
            ) : (
              recentVaults.map((vault) => {
                const isActive = !isDocsVault && vault.path === vaultPath;
                const confirming = confirmDeleteVaultPath === vault.path;
                return (
                  <div key={vault.path} className="settings-vault-item">
                    <div className="sheet-row settings-row--stack-mobile">
                      <div>
                        <div className="vault-row__name-line">
                          <span className="settings-field-title">{vault.name}</span>
                          {isActive ? (
                            <Chip kind="accent">{t('vaultSwitcherActive')}</Chip>
                          ) : null}
                        </div>
                        <div className="voice-meta settings-code-meta">{vault.path}</div>
                      </div>
                      <div className="settings-vault-actions">
                        {!isActive ? (
                          <Button
                            variant="secondary"
                            size="sm"
                            disabled={deletingVault}
                            onClick={() =>
                              void openVault(vault.path).catch((err) =>
                                reportSettingsError(err, 'open-vault-err'),
                              )
                            }
                          >
                            {t('settingsOpenVault')}
                          </Button>
                        ) : null}
                        <Button
                          type="button"
                          variant="icon"
                          size="sm"
                          data-testid={`settings-vault-delete-btn-${vault.path}`}
                          aria-label={t('vaultSwitcherDeleteAria', { name: vault.name })}
                          title={t('vaultSwitcherDeleteAria', { name: vault.name })}
                          aria-expanded={confirming}
                          disabled={deletingVault}
                          icon={<Trash2 size={14} />}
                          onClick={() =>
                            setConfirmDeleteVaultPath((prev) =>
                              prev === vault.path ? null : vault.path,
                            )
                          }
                        />
                      </div>
                    </div>
                    {confirming ? (
                      <div
                        role="presentation"
                        onKeyDown={(e) => {
                          if (e.key === 'Escape') {
                            e.preventDefault();
                            e.stopPropagation();
                            setConfirmDeleteVaultPath(null);
                          }
                        }}
                      >
                        <div
                          className="vault-delete-confirm"
                          data-testid="settings-vault-delete-confirm"
                          role="group"
                          aria-label={t('vaultSwitcherDeleteConfirmTitle', { name: vault.name })}
                        >
                        <div className="vault-delete-confirm__title">
                          {t('vaultSwitcherDeleteConfirmTitle', { name: vault.name })}
                        </div>
                        <p className="vault-delete-confirm__desc">
                          {isWeb
                            ? t('vaultSwitcherDeleteWebConfirmDesc')
                            : t('vaultSwitcherDeleteConfirmDesc')}
                        </p>
                        <div className="vault-delete-confirm__actions">
                          {!isWeb ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              data-testid="settings-vault-remove-from-list-btn"
                              disabled={deletingVault}
                              onClick={() =>
                                void handleDeleteRecentVault(vault.path, vault.name, false)
                              }
                            >
                              {t('vaultSwitcherRemoveFromListBtn')}
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            variant="danger"
                            size="sm"
                            data-testid="settings-vault-delete-files-btn"
                            loading={deletingVault}
                            disabled={deletingVault}
                            icon={<Trash2 size={14} />}
                            onClick={() =>
                              void handleDeleteRecentVault(vault.path, vault.name, true)
                            }
                          >
                            {isWeb
                              ? t('vaultSwitcherDeleteWebBtn')
                              : t('vaultSwitcherDeleteFilesBtn')}
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            disabled={deletingVault}
                            onClick={() => setConfirmDeleteVaultPath(null)}
                          >
                            {t('cancel')}
                          </Button>
                        </div>
                        </div>
                      </div>
                    ) : null}
                  </div>
                );
              })
            )}
            <div className="sheet-divider" />
            <SettingsVaultStructure highlighted={isRowHighlighted('vault-structure')} />
          </div>
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'security' ? (
          <div className="sheet-list" data-testid="settings-security-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionSecurity')}
            </h1>
            <div
              className={`sheet-row settings-row--stack-mobile ${isRowHighlighted('security-pin') ? 'settings-row--search-match' : ''}`.trim()}
              data-testid="settings-security-pin-row"
            >
              <div>
                <div className="settings-field-title">{t('settingsSecurityTitle')}</div>
                <div className="settings-sync-meta">
                  <Chip kind={pinActive ? 'done' : 'neutral'}>
                    {pinActive ? t('settingsSecurityPinActive') : t('settingsSecurityPinInactive')}
                  </Chip>
                  {lockStatus.encryptedVault ? (
                    <Chip kind="accent" icon={<ShieldCheck size={12} />}>
                      {t('lockEncryptedBadge')}
                    </Chip>
                  ) : null}
                  {pinActive ? (
                    <span className="settings-field-desc">
                      {t('settingsSecurityDesc', { minutes: lockStatus.autoLockMinutes })}
                    </span>
                  ) : null}
                </div>
              </div>
              <div className="settings-conflicts-actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<KeyRound size={14} />}
                  data-testid="settings-security-configure-btn"
                  onClick={() => setAppLockModalOpen(true)}
                >
                  {t('settingsSecurityConfigureBtn')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<Lock size={14} />}
                  data-testid="settings-security-lock-now-btn"
                  disabled={!canLockNow}
                  title={canLockNow ? undefined : t('lockNowNeedsPinHint')}
                  onClick={() =>
                    void lockVault().catch((err) => reportSettingsError(err, 'lock-vault-err'))
                  }
                >
                  {t('lockNowButton')}
                </Button>
              </div>
            </div>
            <div className="sheet-divider" />
            <div className="sheet-row">
              <div>
                <div className="settings-field-title">{t('settingsSecurityE2eRowTitle')}</div>
                <div className="settings-field-desc">{t('settingsSecurityE2eRowDesc')}</div>
              </div>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                onClick={() => handleSelectSection('sync')}
              >
                {t('settingsOpenSectionBtn')}
              </Button>
            </div>
            <div className="sheet-divider" />
            <SettingsSecurityPrivacy highlighted={isRowHighlighted('security-privacy')} />
          </div>
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'reminders' ? (
          <SettingsRemindersSection
            settings={settings}
            upcomingReminder={upcomingReminder}
            calendarItems={calendarItems}
            compact={compact}
            isAndroid={isAndroid}
            androidPermissions={androidPermissions}
            requestingPermission={requestingPermission}
            onRequestAndroidPermission={handleRequestAndroidPermission}
            onUpdateSettings={updateSettings}
            onOpenNote={(pageId) => void navigate({ destination: 'page', pageId })}
            onOpenCalendar={() => void navigate({ destination: 'calendar' })}
            onOpenTasks={() => void navigate({ destination: 'tasks' })}
            onShowToast={(message, tone = 'neutral') =>
              pushToast({
                id: `settings-reminders-toast-${Date.now()}`,
                message,
                tone,
              })
            }
            shouldShowRow={shouldShowRow}
            isRowHighlighted={isRowHighlighted}
            status={remindersStatus}
            onStatusChange={setRemindersStatus}
          />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'system' ? (
          <SettingsSystemSection
            desktopNative={desktopNative}
            closeToTray={closeToTray}
            onToggleCloseToTray={handleToggleCloseToTray}
            shouldShowRow={shouldShowRow}
            isRowHighlighted={isRowHighlighted}
          />
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'about' ? (
          <div className="sheet-list" data-testid="settings-about-section">
            <h1 className="view-title settings-section-title">{t('settingsSectionAbout')}</h1>
            <div className="sheet-row">
              <span className="settings-field-title">{t('appName')}</span>
              <span className="voice-meta" data-testid="settings-about-version">v{pkg.version}</span>
            </div>
            <div className="sheet-divider" />
            <div className="sheet-row">
              <span className="settings-field-desc">{t('settingsAboutPlatform')}</span>
              <span>{platform}</span>
            </div>
            <div className="sheet-row">
              <span className="settings-field-desc">{t('settingsAboutTheme')}</span>
              <span>
                {dark ? t('settingsThemeDark') : t('settingsThemeLight')}
              </span>
            </div>
            <div className="sheet-divider" />
            <div
              className="sheet-row settings-row--stack-mobile"
              data-testid="settings-about-docs-row"
            >
              <div>
                <div className="settings-field-title">{t('vaultSwitcherDocsTitle')}</div>
                <div className="settings-field-desc">{t('settingsAboutDocsDesc')}</div>
              </div>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="settings-about-docs-btn"
                icon={isDocsVault ? <ArrowLeft size={14} /> : <BookOpen size={14} />}
                onClick={() =>
                  void (isDocsVault ? toggleDocsVault() : openDocsVault()).catch((err) =>
                    reportSettingsError(err, 'docs-vault-err'),
                  )
                }
              >
                {isDocsVault ? t('vaultSwitcherDocsBackBtn') : t('settingsAboutDocsBtn')}
              </Button>
            </div>
            <div className="sheet-divider" />
            <div className="sheet-row settings-row--stack-mobile">
              <span className="settings-field-title">{t('settingsAboutShortcutsBtn')}</span>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                onClick={() => setShortcutsOpen(true)}
              >
                {t('settingsAboutShortcutsBtn')}
              </Button>
            </div>
          </div>
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'extensions' ? (
          <div className="sheet-list" data-testid="settings-extensions-section">
            <h1 className="view-title settings-section-title">
              {t('settingsSectionExtensions')}
            </h1>
            <p className="settings-intro">{t('settingsExtensionsDesc')}</p>

            <SettingsSwitchRow
              title={t('extSetNotifications')}
              description={t('extSetNotificationsDesc')}
              checked={settings?.extensionNotifications ?? true}
              testId="settings-ext-notifications-toggle"
              onChange={(next) =>
                void updateSettings({ extensionNotifications: next }).catch((err) =>
                  reportSettingsError(err, 'ext-notif-err'),
                )
              }
            />
            {desktopNative ? (
              <>
                <div className="sheet-divider" />
                <div
                  className="sheet-row settings-row--stack-mobile"
                  data-testid="settings-blood-toolchain-row"
                >
                  <Field
                    label={t('settingsBloodToolchainTitle')}
                    hint={t('settingsBloodToolchainDesc')}
                    className="sp-ext__body"
                  >
                    {(control) => (
                      <input
                        {...control}
                        type="text"
                        value={bloodPathDraft}
                        placeholder={t('settingsBloodToolchainPlaceholder')}
                        data-testid="settings-blood-toolchain-input"
                        onFocus={() => {
                          if (!desktopSettings) void loadDesktopSettings();
                        }}
                        onChange={(e) => setBloodPathDraft(e.target.value)}
                      />
                    )}
                  </Field>
                  <div className="sp-ext__actions">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      loading={bloodPathSaving}
                      data-testid="settings-blood-toolchain-save"
                      onClick={() => void handleSaveBloodToolchainPath(bloodPathDraft)}
                    >
                      {t('settingsBloodToolchainSave')}
                    </Button>
                    {bloodPathDraft.trim().length > 0 ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        disabled={bloodPathSaving}
                        data-testid="settings-blood-toolchain-clear"
                        onClick={() => void handleSaveBloodToolchainPath('')}
                      >
                        {t('settingsBloodToolchainClear')}
                      </Button>
                    ) : null}
                  </div>
                </div>
              </>
            ) : null}
            <div className="sheet-divider" />

            {extensions.map((ext) => {
              const confirmingRestore = confirmRestoreExtId === ext.id;
              return (
                <div
                  key={ext.id}
                  className="sheet-row sp-row sp-ext"
                  data-testid={`settings-ext-row-${ext.id}`}
                >
                  <div className="sp-ext__body">
                    <div className="sp-ext__head">
                      <span className="settings-field-title">{ext.name}</span>
                      {ext.builtIn ? (
                        <Chip kind="neutral">{t('extSetBuiltIn')}</Chip>
                      ) : null}
                      {ext.builtIn && ext.customized ? (
                        <Chip kind="accent">{t('extSetModified')}</Chip>
                      ) : null}
                    </div>
                    <div className="settings-field-desc">{ext.description}</div>
                  </div>
                  <div className="sp-ext__actions">
                    {confirmingRestore ? (
                      <InlineConfirm
                        prompt={t('extSetRestoreConfirm', { name: ext.name })}
                        confirmLabel={t('extSetRestore')}
                        testId={`settings-ext-restore-confirm-${ext.id}`}
                        onConfirm={() => void handleRestoreBuiltInExtension(ext.id)}
                        onCancel={() => setConfirmRestoreExtId(null)}
                      />
                    ) : (
                      <>
                        {!ext.builtIn ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<Code size={14} />}
                            data-testid={`settings-ext-edit-${ext.id}`}
                            onClick={() =>
                              void handleOpenExtSource(
                                ext.id,
                                ext.name,
                                ext.builtIn,
                                Boolean(ext.customized),
                              )
                            }
                          >
                            {t('extSetEditSource')}
                          </Button>
                        ) : null}
                        {ext.builtIn && ext.customized ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<RotateCcw size={14} />}
                            data-testid={`settings-ext-restore-${ext.id}`}
                            onClick={() => setConfirmRestoreExtId(ext.id)}
                          >
                            {t('extSetRestore')}
                          </Button>
                        ) : null}
                      </>
                    )}
                    <button
                      type="button"
                      role="switch"
                      aria-checked={ext.enabled}
                      aria-label={t('extSetEnable', { name: ext.name })}
                      className={`b-switch ${ext.enabled ? 'b-switch--on' : ''}`.trim()}
                      data-testid={`settings-ext-toggle-${ext.id}`}
                      onClick={() => {
                        if (!ext.enabled && restrictedMode && !ext.builtIn && !ext.trusted) {
                          openExtensionApproval(ext.id);
                          return;
                        }
                        void toggleExtension(ext.id, !ext.enabled).catch((err) =>
                          reportSettingsError(err, 'ext-toggle-err'),
                        );
                      }}
                    >
                      <span className="b-switch__track" aria-hidden="true">
                        <span className="b-switch__thumb" />
                      </span>
                    </button>
                  </div>
                </div>
              );
            })}

            <div className="sheet-divider" />
            <div className="sheet-row">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<Puzzle size={14} />}
                onClick={() => void navigate({ destination: 'extensions' })}
              >
                {t('settingsExtensionsOpenFull')}
              </Button>
            </div>

            <div className="sheet-divider" />
            <SettingsFlashcardsCard highlighted={isRowHighlighted('extensions-flashcards')} />

            <ExtensionSourceModal
              open={extSourceModal !== null}
              extensionId={extSourceModal?.id ?? ''}
              name={extSourceModal?.name ?? ''}
              builtIn={extSourceModal?.builtIn ?? false}
              customized={extSourceModal?.customized ?? false}
              initialSource={extSourceModal?.source ?? ''}
              error={extSourceError}
              saving={extSourceSaving}
              onSave={handleSaveExtSource}
              onRestore={async () => {
                if (extSourceModal) {
                  await handleRestoreBuiltInExtension(extSourceModal.id);
                }
              }}
              onClose={() => setExtSourceModal(null)}
            />
          </div>
        ) : null}

        {visibleSectionIds.length > 0 && effectiveSection === 'android' ? (
          <SettingsAndroidSection
            isAndroid={isAndroid}
            permissions={androidPermissions}
            requestingPermission={requestingPermission}
            onRequestPermission={handleRequestAndroidPermission}
            onRefreshPermissions={refreshAndroidPermissions}
          />
        ) : null}
        </div>
      ) : null}
    </div>
  );
}
