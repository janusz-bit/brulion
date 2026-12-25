import {
  Archive,
  ArchiveRestore,
  BarChart3,
  CheckCircle2,
  Download,
  FileText,
  FolderOpen,
  Minus,
  Paperclip,
  Plus,
  RefreshCw,
  RotateCcw,
  Share2,
  Shield,
  Sparkles,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge, Button, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { CleanupItemDto, CleanupScanResult, CleanupUnreadDto, CleanupUnreadReason } from '@/rpc';
import { useViewport } from '@/shell/useViewport';
import {
  backupRevealFile,
  getGlobalWasmBridge,
  isAndroidTauri,
  isTauriRuntime,
  listQuarantinedSnapshots,
  pickImportFile,
  persistSnapshotNow,
  pickVaultDirectory,
  readQuarantinedSnapshot,
  removeQuarantinedSnapshot,
  type BackupEntry,
  type BackupIntervalKind,
  type QuarantinedSnapshot,
  type QuarantineListing,
  type WasmBridge,
} from '@/rpc';
import { useAppStore, type MaintenanceTab } from '@/store/appStore';
import { InlineConfirm } from './SettingsM7Primitives';
import { BackupRestoreDialog, type BackupRestoreTarget } from './BackupRestoreDialog';

export interface BackupsViewProps {
  initialTab?: MaintenanceTab;
  embedded?: boolean;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

/** Hands `data` to the browser as a file download. */
export function downloadBrowserFile(data: BlobPart, fileName: string, mime: string): void {
  const url = URL.createObjectURL(new Blob([data], { type: mime }));
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  link.style.display = 'none';
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

function localIsoDate(now = new Date()): string {
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${now.getFullYear()}-${m}-${d}`;
}

function readFileText(file: File): Promise<string> {
  if (typeof file.text === 'function') return file.text();
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ''));
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.readAsText(file);
  });
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/**
 * Replaces the browser's notebook with the snapshot `text` and saves it for the next reload. When
 * `text` is no snapshot, or the shell rejects it, the notebook stays as it was and this rejects.
 * A notebook put in place, the new one or the old one again, is locked when it has a PIN: the page
 * starts anew each time, or it would go on showing a notebook whose shell answers nothing.
 */
async function importBrowserSnapshot(
  bridge: WasmBridge,
  text: string,
  invalidMessage: string,
  bootstrap: () => Promise<unknown>,
): Promise<void> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error(invalidMessage);
  }
  if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new Error(invalidMessage);
  }
  if (!bridge.importSnapshot || !bridge.exportSnapshot) {
    throw new Error(invalidMessage);
  }
  // Kept to put the vault back if the shell rejects the file half-way.
  const previous = bridge.exportSnapshot();
  const revision = bridge.persistenceRevision?.();
  try {
    bridge.importSnapshot(text);
  } catch (err) {
    // The shell reads the whole file before it changes anything: mostly there is nothing to undo.
    const untouched = revision !== undefined && bridge.persistenceRevision?.() === revision;
    if (!untouched) {
      try {
        bridge.importSnapshot(previous);
      } catch {
        // The shell refused its own snapshot; nothing more to restore.
      }
      await bootstrap();
    }
    throw err;
  }
  try {
    await persistSnapshotNow(text);
  } finally {
    await bootstrap();
  }
}

/**
 * Browser WASM only: downloads one backup archive out of the in-memory vault. Renders nothing
 * where the bridge cannot read backup bytes (Tauri, mock, an older WASM bundle).
 */
export function BackupDownloadZipButton({ name, iconOnly = false }: { name: string; iconOnly?: boolean }) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const bridge = getGlobalWasmBridge();
  if (!bridge?.readBackupBytes) return null;

  const handleDownload = () => {
    try {
      const bytes = bridge.readBackupBytes!(name);
      // Copy out of WASM memory: the view may be detached when the heap grows.
      downloadBrowserFile(new Uint8Array(bytes), name, 'application/zip');
    } catch (err) {
      pushToast({
        id: `backup-download-err-${Date.now()}`,
        message: t('backupDownloadFailed', { error: errorText(err) }),
        tone: 'danger',
      });
    }
  };

  return iconOnly ? (
    <Button
      variant="icon"
      size="sm"
      aria-label={t('backupDownloadZip')}
      title={t('backupDownloadZip')}
      icon={<Download size={14} />}
      data-testid={`backup-download-${name}`}
      onClick={handleDownload}
    />
  ) : (
    <Button
      variant="secondary"
      size="sm"
      icon={<Download size={13} />}
      data-testid={`backup-download-${name}`}
      onClick={handleDownload}
    >
      {t('backupDownloadZip')}
    </Button>
  );
}

/**
 * Browser WASM only: export the whole browser vault as a snapshot JSON file, or replace it
 * with one. Renders nothing without a snapshot-capable bridge.
 */
export function BrowserSnapshotCard() {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [importing, setImporting] = useState(false);
  const bridge = getGlobalWasmBridge();
  if (!bridge?.exportSnapshot) return null;

  const handleExport = () => {
    try {
      const json = bridge.exportSnapshot!();
      const fileName = `brulion-snapshot-${localIsoDate()}.json`;
      downloadBrowserFile(json, fileName, 'application/json');
      pushToast({
        id: `snapshot-export-${Date.now()}`,
        message: t('snapshotExportDone', { name: fileName }),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `snapshot-export-err-${Date.now()}`,
        message: t('snapshotExportFailed', { error: errorText(err) }),
        tone: 'danger',
      });
    }
  };

  const handleImportFile = async (file: File) => {
    setImporting(true);
    try {
      const text = await readFileText(file);
      await importBrowserSnapshot(bridge, text, t('snapshotImportInvalid'), bootstrap);
      pushToast({
        id: `snapshot-import-${Date.now()}`,
        message: t('snapshotImportDone', { name: file.name }),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `snapshot-import-err-${Date.now()}`,
        message: t('snapshotImportFailed', { error: errorText(err) }),
        tone: 'danger',
      });
    } finally {
      setImporting(false);
    }
  };

  return (
    <>
      <div className="format-converter-card" data-testid="settings-browser-snapshot-card">
        <div className="format-converter-card__head">
          <strong>{t('snapshotCardTitle')}</strong>
          <span className="settings-field-desc">{t('snapshotCardDesc')}</span>
        </div>
        <div className="format-converter-card__actions">
          <Button
            variant="secondary"
            size="sm"
            icon={<Download size={14} />}
            data-testid="settings-snapshot-export-btn"
            onClick={handleExport}
          >
            {t('snapshotExportBtn')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            loading={importing}
            disabled={!bridge.importSnapshot}
            icon={<Upload size={14} />}
            data-testid="settings-snapshot-import-btn"
            onClick={() => inputRef.current?.click()}
          >
            {t('snapshotImportBtn')}
          </Button>
          <input
            ref={inputRef}
            type="file"
            accept="application/json,.json"
            hidden
            data-testid="settings-snapshot-import-input"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = '';
              if (file) void handleImportFile(file);
            }}
          />
        </div>
        <span className="settings-field-desc">{t('snapshotImportWarning')}</span>
      </div>
      <BrowserQuarantinedSnapshots />
    </>
  );
}

type QuarantineAction = 'restore' | 'delete';

function quarantineRowId(snapshot: QuarantinedSnapshot): string {
  return `${snapshot.store}:${snapshot.key}`;
}

/** `brulion-stored-notebook-<the time it was set aside>.json`, with no character a file name refuses. */
function quarantineFileName(snapshot: QuarantinedSnapshot): string {
  const stamp =
    snapshot.quarantinedAt !== null
      ? new Date(snapshot.quarantinedAt).toISOString().replace(/[:.]/g, '-')
      : localIsoDate();
  return `brulion-stored-notebook-${stamp}.json`;
}

/**
 * Browser WASM only: the notebooks "Start fresh" set aside in the browser's storage
 * (`SnapshotStorage.quarantine`), each with its date and size, a download, a restore through the
 * snapshot import and a delete. Renders nothing without a snapshot-capable bridge, and nothing
 * while no notebook is set aside.
 */
export function BrowserQuarantinedSnapshots() {
  const { t, language } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const [listing, setListing] = useState<QuarantineListing | null>(null);
  const [pending, setPending] = useState<{
    action: QuarantineAction;
    snapshot: QuarantinedSnapshot;
  } | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);
  const mountedRef = useRef(true);
  // At phone width the actions are icons, so the date beside them is never cut short.
  const compact = useViewport().mode === 'phone';
  const bridge = getGlobalWasmBridge();
  const available = Boolean(bridge?.exportSnapshot);

  const refresh = useCallback(async () => {
    let next: QuarantineListing;
    try {
      next = await listQuarantinedSnapshots();
    } catch (err) {
      next = { snapshots: [], error: errorText(err) };
    }
    if (mountedRef.current) setListing(next);
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    if (available) void refresh();
    return () => {
      mountedRef.current = false;
    };
  }, [available, refresh]);

  useEffect(() => {
    if (pending) cancelBtnRef.current?.focus();
  }, [pending]);

  if (!bridge?.exportSnapshot || !listing) return null;
  if (listing.snapshots.length === 0 && listing.error === null) return null;

  const dateOf = (snapshot: QuarantinedSnapshot): string =>
    snapshot.quarantinedAt !== null
      ? new Date(snapshot.quarantinedAt).toLocaleString(language, {
          dateStyle: 'medium',
          timeStyle: 'short',
        })
      : t('quarantineUnknownDate');

  const toast = (message: string, tone: 'success' | 'danger') => {
    pushToast({ id: `quarantine-${tone}-${Date.now()}`, message, tone });
  };

  const handleDownload = async (snapshot: QuarantinedSnapshot) => {
    setBusyId(quarantineRowId(snapshot));
    try {
      const text = await readQuarantinedSnapshot(snapshot);
      if (text === null) {
        toast(t('quarantineGone'), 'danger');
        await refresh();
        return;
      }
      downloadBrowserFile(text, quarantineFileName(snapshot), 'application/json');
    } catch (err) {
      toast(t('quarantineDownloadFailed', { error: errorText(err) }), 'danger');
    } finally {
      if (mountedRef.current) setBusyId(null);
    }
  };

  const handleConfirm = async () => {
    if (!pending || busyId !== null) return;
    const { action, snapshot } = pending;
    const date = dateOf(snapshot);
    setBusyId(quarantineRowId(snapshot));
    try {
      if (action === 'delete') {
        await removeQuarantinedSnapshot(snapshot);
        toast(t('quarantineDeleteDone', { date }), 'success');
      } else {
        const text = await readQuarantinedSnapshot(snapshot);
        if (text === null) {
          toast(t('quarantineGone'), 'danger');
        } else {
          // The copy itself is kept: only "Delete" removes a notebook from the storage.
          await importBrowserSnapshot(bridge, text, t('snapshotImportInvalid'), bootstrap);
          toast(t('quarantineRestoreDone', { date }), 'success');
        }
      }
    } catch (err) {
      toast(
        t(action === 'delete' ? 'quarantineDeleteFailed' : 'quarantineRestoreFailed', {
          error: errorText(err),
        }),
        'danger',
      );
    } finally {
      if (mountedRef.current) {
        setBusyId(null);
        setPending(null);
      }
      await refresh();
    }
  };

  const busy = busyId !== null;
  const closeConfirm = () => {
    if (!busy) setPending(null);
  };
  const confirmTitle = pending
    ? t(pending.action === 'delete' ? 'quarantineDeleteTitle' : 'quarantineRestoreTitle')
    : '';

  return (
    <>
      <div className="format-converter-card" data-testid="quarantined-snapshots">
        <div className="format-converter-card__head">
          <strong>{t('quarantineTitle')}</strong>
          <span className="settings-field-desc">{t('quarantineDesc')}</span>
        </div>
        {listing.error !== null ? (
          <span className="b-field-error" role="alert" data-testid="quarantined-snapshots-error">
            {t('quarantineListError', { error: listing.error })}
          </span>
        ) : null}
        {listing.snapshots.length > 0 ? (
          <div className="sheet-list">
            {listing.snapshots.map((snapshot) => {
              const id = quarantineRowId(snapshot);
              const date = dateOf(snapshot);
              return (
                <div
                  key={id}
                  className="sheet-row lifecycle-row"
                  data-testid="quarantined-snapshot-row"
                  data-key={snapshot.key}
                  data-store={snapshot.store}
                >
                  <div className="lifecycle-row__main">
                    <div className="lifecycle-row__title" data-testid="quarantined-snapshot-date">
                      {date}
                    </div>
                    <div className="lifecycle-row__meta voice-meta">
                      <span data-testid="quarantined-snapshot-size">
                        {formatBytes(snapshot.sizeBytes)}
                      </span>
                    </div>
                  </div>
                  <div className="lifecycle-row__actions">
                    <Button
                      variant={compact ? 'icon' : 'secondary'}
                      size="sm"
                      disabled={busy}
                      loading={busyId === id && pending === null}
                      aria-label={`${t('quarantineDownload')}: ${date}`}
                      title={compact ? t('quarantineDownload') : undefined}
                      icon={<Download size={compact ? 14 : 13} />}
                      data-testid="quarantined-snapshot-download"
                      onClick={() => void handleDownload(snapshot)}
                    >
                      {compact ? null : t('quarantineDownload')}
                    </Button>
                    <Button
                      variant={compact ? 'icon' : 'secondary'}
                      size="sm"
                      disabled={busy}
                      aria-label={`${t('quarantineRestore')}: ${date}`}
                      title={compact ? t('quarantineRestore') : undefined}
                      icon={<RotateCcw size={compact ? 14 : 13} />}
                      data-testid="quarantined-snapshot-restore"
                      onClick={() => setPending({ action: 'restore', snapshot })}
                    >
                      {compact ? null : t('quarantineRestore')}
                    </Button>
                    <Button
                      variant="icon"
                      size="sm"
                      className="lifecycle-row__action--danger"
                      disabled={busy}
                      aria-label={`${t('quarantineDelete')}: ${date}`}
                      title={t('quarantineDelete')}
                      icon={<Trash2 size={14} />}
                      data-testid="quarantined-snapshot-delete"
                      onClick={() => setPending({ action: 'delete', snapshot })}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        ) : null}
      </div>

      <Modal
        open={pending !== null}
        onClose={closeConfirm}
        ariaLabel={confirmTitle}
        role="alertdialog"
      >
        {pending ? (
          <div
            className="backup-restore"
            data-testid="quarantined-snapshot-confirm"
            data-action={pending.action}
          >
            <header className="modal-header">
              <div className="modal-header__title-group">
                {pending.action === 'delete' ? (
                  <Trash2 size={18} className="modal-header__icon" aria-hidden="true" />
                ) : (
                  <RotateCcw size={18} className="modal-header__icon" aria-hidden="true" />
                )}
                <h2 className="modal-header__title">{confirmTitle}</h2>
              </div>
              <Button
                variant="icon"
                aria-label={t('close')}
                icon={<X size={16} />}
                disabled={busy}
                onClick={closeConfirm}
              />
            </header>
            <div data-testid="quarantined-snapshot-confirm-body">
              {t(pending.action === 'delete' ? 'quarantineDeleteBody' : 'quarantineRestoreBody', {
                date: dateOf(pending.snapshot),
                size: formatBytes(pending.snapshot.sizeBytes),
              })}
            </div>
            <footer className="git-wizard__footer">
              <span className="conflict-footer__spacer" aria-hidden="true" />
              <Button
                ref={cancelBtnRef}
                variant="secondary"
                size="sm"
                disabled={busy}
                data-testid="quarantined-snapshot-confirm-cancel"
                onClick={closeConfirm}
              >
                {t('cancel')}
              </Button>
              <Button
                variant={pending.action === 'delete' ? 'danger' : 'primary'}
                size="sm"
                loading={busy}
                data-testid="quarantined-snapshot-confirm-ok"
                onClick={() => void handleConfirm()}
              >
                {t(
                  pending.action === 'delete'
                    ? 'quarantineDeleteConfirm'
                    : 'quarantineRestoreConfirm',
                )}
              </Button>
            </footer>
          </div>
        ) : null}
      </Modal>
    </>
  );
}

const NO_CLEANUP_ITEMS: CleanupItemDto[] = [];

/** How many of the files that could not be read are named. */
const UNREAD_SHOWN = 20;

const UNREAD_REASONS = {
  damaged: 'lifecycleCleanupReasonDamaged',
  cutShort: 'lifecycleCleanupReasonCutShort',
  tooLarge: 'lifecycleCleanupReasonTooLarge',
  notUtf8: 'lifecycleCleanupReasonNotUtf8',
  unreadable: 'lifecycleCleanupReasonUnreadable',
} as const satisfies Record<CleanupUnreadReason, string>;

function UnreadFiles({ files }: { files: CleanupUnreadDto[] }) {
  const { t, tp } = useI18n();
  if (files.length === 0) return null;
  return (
    <ul>
      {files.slice(0, UNREAD_SHOWN).map((file) => (
        <li key={file.path}>
          <span className="lifecycle-unread__path">
            {file.path || t('lifecycleCleanupNotebookFolder')}
          </span>
          {' · '}
          {t(UNREAD_REASONS[file.reason])}
        </li>
      ))}
      {files.length > UNREAD_SHOWN ? (
        <li>{tp('lifecycleCleanupUnreadMore', files.length - UNREAD_SHOWN)}</li>
      ) : null}
    </ul>
  );
}

/**
 * Why the clean-up may offer less than there is: locked notes, files it could not read. The
 * sentences stand in live regions that are always there, so a scan that finds something is read out.
 */
function CleanupUnread({ scan }: { scan: CleanupScanResult | null }) {
  const { tp } = useI18n();
  const lockedNotes = scan?.lockedNotes ?? 0;
  const inPart = scan?.unread.filter((file) => file.namesUnknown) ?? [];
  const others = scan?.unread.filter((file) => !file.namesUnknown) ?? [];
  return (
    <div className="lifecycle-unread" data-testid="cleanup-unread">
      <div role="status">
        {lockedNotes > 0 ? <p>{tp('lifecycleCleanupLocked', lockedNotes)}</p> : null}
        {inPart.length > 0 ? (
          <p>{tp('lifecycleCleanupUnreadPart', inPart.length)}</p>
        ) : null}
      </div>
      <UnreadFiles files={inPart} />
      <div role="status">
        {others.length > 0 ? <p>{tp('lifecycleCleanupUnread', others.length)}</p> : null}
      </div>
      <UnreadFiles files={others} />
    </div>
  );
}

export function BackupsView({ initialTab, embedded = false }: BackupsViewProps) {
  const { t, tp } = useI18n();
  const client = useAppStore((s) => s.client);
  const platform = useAppStore((s) => s.platform);
  const storeTab = useAppStore((s) => s.maintenanceModalTab);
  const backupsInfo = useAppStore((s) => s.backupsInfo);
  const trashItems = useAppStore((s) => s.trashItems);
  const cleanupScan = useAppStore((s) => s.cleanupScan);
  const cleanupItems = cleanupScan?.items ?? NO_CLEANUP_ITEMS;
  const vaultStats = useAppStore((s) => s.vaultStats);
  const activePageId = useAppStore((s) => s.activePageId);

  const loadBackups = useAppStore((s) => s.loadBackups);
  const createBackup = useAppStore((s) => s.createBackup);
  const saveBackupsConfig = useAppStore((s) => s.saveBackupsConfig);
  const deleteBackup = useAppStore((s) => s.deleteBackup);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const loadTrash = useAppStore((s) => s.loadTrash);
  const restoreTrashItem = useAppStore((s) => s.restoreTrashItem);
  const deleteTrashPermanent = useAppStore((s) => s.deleteTrashPermanent);
  const emptyTrash = useAppStore((s) => s.emptyTrash);
  const loadCleanupScan = useAppStore((s) => s.loadCleanupScan);
  const trashCleanupItems = useAppStore((s) => s.trashCleanupItems);
  const loadStatsSummary = useAppStore((s) => s.loadStatsSummary);
  const setAppLockModalOpen = useAppStore((s) => s.setAppLockModalOpen);

  const [activeTab, setActiveTab] = useState<MaintenanceTab>(initialTab ?? storeTab);
  const [selectedPaths, setSelectedPaths] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [normalizeYaml, setNormalizeYaml] = useState(true);
  const [linksToWiki, setLinksToWiki] = useState(false);
  const [wikiToMd, setWikiToMd] = useState(false);
  const [convertFeedback, setConvertFeedback] = useState<string | null>(null);

  // Schedule & Retention panel state
  const [keepDraft, setKeepDraft] = useState('14');
  const [keepRangeError, setKeepRangeError] = useState(false);
  const [folderDraft, setFolderDraft] = useState('');
  const [scheduleSavedVisible, setScheduleSavedVisible] = useState(false);
  const [confirmDeleteName, setConfirmDeleteName] = useState<string | null>(null);
  const [restoreTarget, setRestoreTarget] = useState<BackupRestoreTarget | null>(null);

  const savedTimerRef = useRef<number | null>(null);
  const folderDebounceRef = useRef<number | null>(null);
  // Edit tracking for the folder and keep fields: while a field is focused, has an unsaved edit
  // or has a save in flight, updates of `backupsInfo` (stale prefix saves, background
  // `loadBackups()` / `createBackup()`) must not overwrite what the user typed.
  const pendingFolderRef = useRef<string | null>(null);
  const folderFocusedRef = useRef(false);
  const folderInFlightRef = useRef(0);
  const keepDirtyRef = useRef(false);
  const keepDraftRef = useRef('');
  const keepFocusedRef = useRef(false);
  const keepInFlightRef = useRef(0);
  const deleteRevertTimerRef = useRef<number | null>(null);
  const deleteCancelBtnRef = useRef<HTMLButtonElement | null>(null);

  const native = isTauriRuntime();
  const isAndroid = isAndroidTauri(platform);

  useEffect(() => {
    if (initialTab) {
      setActiveTab(initialTab);
    }
  }, [initialTab]);

  useEffect(() => {
    if (embedded) {
      setActiveTab(storeTab);
    }
  }, [embedded, storeTab]);

  /** The question before a move while something that may use the files could not be read. */
  const [confirmTrash, setConfirmTrash] = useState(false);
  const [scanning, setScanning] = useState(false);
  const runCleanupScan = useCallback(async () => {
    setScanning(true);
    setConfirmTrash(false);
    try {
      await loadCleanupScan();
    } catch (err) {
      pushToast({ id: `cleanup-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setScanning(false);
    }
  }, [loadCleanupScan, pushToast]);

  useEffect(() => {
    if (activeTab === 'backups') {
      void loadBackups();
    } else if (activeTab === 'trash') {
      void loadTrash();
    } else if (activeTab === 'cleanup') {
      void runCleanupScan();
    } else if (activeTab === 'stats') {
      void loadStatsSummary(activePageId ?? undefined);
    }
  }, [activeTab, activePageId, loadBackups, loadTrash, runCleanupScan, loadStatsSummary]);

  useEffect(() => {
    if (!backupsInfo) return;
    if (!keepFocusedRef.current && !keepDirtyRef.current && keepInFlightRef.current === 0) {
      setKeepDraft(String(backupsInfo.keep));
    }
    if (
      !folderFocusedRef.current &&
      pendingFolderRef.current === null &&
      folderInFlightRef.current === 0
    ) {
      setFolderDraft(backupsInfo.folder);
    }
  }, [backupsInfo]);

  useEffect(() => {
    const valid = new Set(cleanupItems.map((item) => item.path));
    setSelectedPaths((prev) => prev.filter((path) => valid.has(path)));
  }, [cleanupItems]);

  useEffect(() => {
    if (!confirmDeleteName) return;
    deleteCancelBtnRef.current?.focus();
    const timer = window.setTimeout(() => {
      setConfirmDeleteName(null);
    }, 6000);
    deleteRevertTimerRef.current = timer;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        setConfirmDeleteName(null);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('keydown', onKey);
    };
  }, [confirmDeleteName]);

  useEffect(() => {
    return () => {
      if (savedTimerRef.current !== null) window.clearTimeout(savedTimerRef.current);
      if (folderDebounceRef.current !== null) window.clearTimeout(folderDebounceRef.current);
      if (deleteRevertTimerRef.current !== null) window.clearTimeout(deleteRevertTimerRef.current);
      // Flush edits the user made but that were not saved yet instead of dropping them.
      const patch: Parameters<typeof saveBackupsConfig>[0] = {};
      if (pendingFolderRef.current !== null) patch.folder = pendingFolderRef.current;
      if (keepDirtyRef.current) {
        const parsed = Number.parseInt(keepDraftRef.current, 10);
        if (Number.isFinite(parsed) && parsed >= 1 && parsed <= 100) patch.keep = parsed;
      }
      pendingFolderRef.current = null;
      keepDirtyRef.current = false;
      if (Object.keys(patch).length > 0) {
        const state = useAppStore.getState();
        state.saveBackupsConfig(patch).catch((err: unknown) => {
          state.pushToast({ id: `bk-cfg-err-${Date.now()}`, message: String(err), tone: 'danger' });
        });
      }
    };
  }, []);

  const flashScheduleSaved = () => {
    setScheduleSavedVisible(true);
    if (savedTimerRef.current !== null) window.clearTimeout(savedTimerRef.current);
    savedTimerRef.current = window.setTimeout(() => setScheduleSavedVisible(false), 2000);
  };

  const applySchedulePatch = async (patch: Parameters<typeof saveBackupsConfig>[0]) => {
    const touchesFolder = patch.folder !== undefined;
    const touchesKeep = patch.keep !== undefined;
    if (touchesFolder) folderInFlightRef.current += 1;
    if (touchesKeep) keepInFlightRef.current += 1;
    try {
      await saveBackupsConfig(patch);
      flashScheduleSaved();
    } catch (err) {
      pushToast({ id: `bk-cfg-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      // Responses that arrived while this save was in flight were skipped by the sync effect;
      // once the field is idle again, show what the configuration now holds.
      const info = useAppStore.getState().backupsInfo;
      if (touchesFolder) {
        folderInFlightRef.current -= 1;
        if (
          info &&
          folderInFlightRef.current === 0 &&
          pendingFolderRef.current === null &&
          !folderFocusedRef.current
        ) {
          setFolderDraft(info.folder);
        }
      }
      if (touchesKeep) {
        keepInFlightRef.current -= 1;
        if (
          info &&
          keepInFlightRef.current === 0 &&
          !keepDirtyRef.current &&
          !keepFocusedRef.current
        ) {
          setKeepDraft(String(info.keep));
        }
      }
    }
  };

  const cancelPendingFolderSave = () => {
    if (folderDebounceRef.current !== null) {
      window.clearTimeout(folderDebounceRef.current);
      folderDebounceRef.current = null;
    }
    pendingFolderRef.current = null;
  };

  const handleTogglePath = (path: string) => {
    setSelectedPaths((prev) =>
      prev.includes(path) ? prev.filter((p) => p !== path) : [...prev, path],
    );
  };

  // (Another choice is asked about by itself.)
  const hasSelection = selectedPaths.length > 0;
  useEffect(() => {
    if (confirmTrash && !hasSelection) setConfirmTrash(false);
  }, [confirmTrash, hasSelection]);

  const handleTrashSelected = async (evenIfUncertain: boolean) => {
    setConfirmTrash(false);
    if (selectedPaths.length === 0) return;
    setBusy(true);
    try {
      let isDone = await trashCleanupItems(selectedPaths, evenIfUncertain);
      // (The list was read again since. It may know by now what the move did not: nothing is left to
      // ask about, and what is still on it is moved.)
      const { cleanupScan: scan } = useAppStore.getState();
      if (!isDone && scan && !scan.uncertain) {
        const listed = new Set(scan.items.map((item) => item.path));
        isDone = await trashCleanupItems(
          selectedPaths.filter((path) => listed.has(path)),
          evenIfUncertain,
        );
      }
      if (isDone) setSelectedPaths([]);
      else setConfirmTrash(true);
    } catch (err) {
      pushToast({ id: `cleanup-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setBusy(false);
    }
  };

  const handleCreateBackup = async () => {
    setBusy(true);
    try {
      await createBackup();
    } catch (err) {
      pushToast({ id: `bk-create-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreFromFileClick = async () => {
    try {
      const picked = await pickImportFile({
        title: t('lifecycleBackupsRestoreFile'),
        extensions: ['zip'],
        filterName: 'Brulion Backup (.zip)',
      });
      if (picked) {
        setRestoreTarget({ kind: 'file', filePath: picked });
      }
    } catch (err) {
      pushToast({ id: `bk-pick-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleDeleteBackup = async (name: string) => {
    setBusy(true);
    try {
      await deleteBackup(name);
      setConfirmDeleteName(null);
    } catch (err) {
      pushToast({ id: `bk-del-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setBusy(false);
    }
  };

  const handleKeepCommit = (raw: string) => {
    const parsed = Number.parseInt(raw, 10);
    if (!Number.isFinite(parsed) || parsed < 1 || parsed > 100) {
      const clamped = Number.isFinite(parsed) ? Math.min(100, Math.max(1, parsed)) : backupsInfo?.keep ?? 14;
      keepDirtyRef.current = false;
      setKeepRangeError(true);
      setKeepDraft(String(clamped));
      void applySchedulePatch({ keep: clamped });
      return;
    }
    keepDirtyRef.current = false;
    setKeepRangeError(false);
    setKeepDraft(String(parsed));
    void applySchedulePatch({ keep: parsed });
  };

  const handleStepKeep = (delta: number) => {
    const current = backupsInfo?.keep ?? 14;
    const next = Math.min(100, Math.max(1, current + delta));
    keepDirtyRef.current = false;
    setKeepRangeError(false);
    setKeepDraft(String(next));
    void applySchedulePatch({ keep: next });
  };

  const handleBrowseFolder = async () => {
    try {
      const picked = await pickVaultDirectory({
        defaultPath: folderDraft.trim() || undefined,
        title: t('settingsBackupsFolder'),
      });
      if (picked) {
        cancelPendingFolderSave();
        setFolderDraft(picked);
        void applySchedulePatch({ folder: picked });
      }
    } catch (err) {
      pushToast({ id: `bk-folder-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleFormatConvert = async (dryRun: boolean) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.call('format.convert', {
        normalizeYamlProperties: normalizeYaml,
        linksToWikilinks: linksToWiki,
        wikilinksToMarkdown: wikiToMd,
        dryRun,
      });
      setConvertFeedback(
        `${dryRun ? 'Preview' : 'Applied'}: ${res.modifiedPages} pages (${res.changes} changes)`,
      );
      if (!dryRun && res.modifiedPages > 0) {
        await refreshCoreData();
        pushToast({
          id: `fmt-conv-${Date.now()}`,
          message: `${t('formatConverterTitle')}: ${res.modifiedPages}`,
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({ id: `fmt-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setBusy(false);
    }
  };

  const backupOriginLabel = (entry: BackupEntry) => {
    const lower = entry.name.toLowerCase();
    if (lower.includes('pre-restore') || lower.includes('safety')) {
      return t('lifecycleBackupsOriginPreRestore');
    }
    if (lower.includes('auto')) {
      return t('lifecycleBackupsOriginAuto');
    }
    return t('lifecycleBackupsOriginManual');
  };

  const autoEnabled = Boolean(backupsInfo?.enabled);
  const currentInterval: BackupIntervalKind = autoEnabled
    ? (backupsInfo?.interval ?? 'daily')
    : 'off';
  const skipIfUnchanged = backupsInfo?.skipIfUnchanged !== false;
  const keepCount = backupsInfo?.keep ?? 14;
  const backupList = backupsInfo?.backups ?? [];
  const excessCount = Math.max(0, backupList.length - keepCount);

  const totalTasks = (vaultStats?.totalTasksOpen ?? 0) + (vaultStats?.totalTasksDone ?? 0);
  const taskCompletionPct =
    totalTasks > 0 ? Math.round(((vaultStats?.totalTasksDone ?? 0) / totalTasks) * 100) : 0;

  return (
    <div
      className={`lifecycle-hub ${embedded ? 'lifecycle-hub--embedded' : 'view-container'}`.trim()}
      data-testid="backups-view"
    >
      {!embedded ? (
        <div className="view-header">
          <h1 className="view-title">{t('lifecycleMaintenanceTitle')}</h1>
        </div>
      ) : null}

      <div className="lifecycle-hub__tabs">
        <SegmentedControl
          ariaLabel={t('lifecycleMaintenanceTitle')}
          value={activeTab}
          onChange={setActiveTab}
          options={[
            { value: 'backups', label: t('lifecycleMaintenanceTabBackups') },
            { value: 'trash', label: t('lifecycleMaintenanceTabTrash') },
            { value: 'cleanup', label: t('lifecycleMaintenanceTabCleanup') },
            { value: 'stats', label: t('lifecycleMaintenanceTabStats') },
          ]}
        />
        <Button
          variant="secondary"
          size="sm"
          icon={<Shield size={14} />}
          data-testid="maintenance-applock-btn"
          onClick={() => setAppLockModalOpen(true)}
        >
          {t('appLockTitle')}
        </Button>
      </div>

      {activeTab === 'backups' ? (
        <section className="lifecycle-panel" data-testid="maintenance-tab-backups">
          <div className="lifecycle-panel__bar">
            <span className="voice-meta lifecycle-panel__hint">
              {backupsInfo
                ? t('lifecycleBackupsFolderLabel', {
                    folder: backupsInfo.folder,
                    keep: backupsInfo.keep,
                  })
                : ''}
            </span>
            <div className="lifecycle-panel__actions">
              <Button
                variant="secondary"
                size="sm"
                disabled={busy}
                icon={<ArchiveRestore size={14} />}
                data-testid="backups-restore-file-btn"
                onClick={() => void handleRestoreFromFileClick()}
              >
                {t('lifecycleBackupsRestoreFile')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={busy}
                icon={<Archive size={14} />}
                data-testid="backups-create-btn"
                onClick={() => void handleCreateBackup()}
              >
                {t('lifecycleBackupsCreateNow')}
              </Button>
            </div>
          </div>

          {backupsInfo ? (
            <section
              className="integration-subcard backup-schedule"
              data-testid="backups-schedule-panel"
            >
              <div className="backup-schedule__head">
                <strong>{t('lifecycleBackupsScheduleTitle')}</strong>
                {scheduleSavedVisible ? (
                  <span
                    className="voice-meta"
                    role="status"
                    data-testid="backups-schedule-saved"
                  >
                    {t('lifecycleBackupsScheduleSaved')}
                  </span>
                ) : null}
              </div>

              <div className="backup-schedule__row backup-schedule__row--inline">
                <div className="backup-schedule__label">
                  <label htmlFor="bk-auto-toggle">{t('lifecycleBackupsAutoLabel')}</label>
                  <span className="settings-field-desc">{t('lifecycleBackupsAutoDesc')}</span>
                </div>
                <input
                  id="bk-auto-toggle"
                  type="checkbox"
                  role="switch"
                  aria-checked={autoEnabled}
                  aria-label={t('lifecycleBackupsAutoLabel')}
                  className="b-switch"
                  data-testid="backups-auto-toggle"
                  checked={autoEnabled}
                  onChange={(e) => {
                    const checked = e.target.checked;
                    void applySchedulePatch({
                      enabled: checked,
                      interval: checked
                        ? currentInterval === 'off'
                          ? 'daily'
                          : currentInterval
                        : 'off',
                    });
                  }}
                />
              </div>

              <div
                className="backup-schedule__row"
                aria-disabled={!autoEnabled ? 'true' : undefined}
              >
                <div className="backup-schedule__label">
                  <span>{t('lifecycleBackupsFrequencyLabel')}</span>
                </div>
                <SegmentedControl<BackupIntervalKind>
                  data-testid="backups-frequency-select"
                  ariaLabel={t('lifecycleBackupsFrequencyLabel')}
                  value={currentInterval}
                  onChange={(next) => {
                    void applySchedulePatch({
                      enabled: next !== 'off',
                      interval: next,
                    });
                  }}
                  options={[
                    { value: 'off', label: t('lifecycleBackupsFrequencyOff') },
                    { value: 'daily', label: t('lifecycleBackupsFrequencyDaily') },
                    { value: 'weekly', label: t('lifecycleBackupsFrequencyWeekly') },
                  ]}
                />
              </div>

              <div
                className="backup-schedule__row backup-schedule__row--inline"
                aria-disabled={!autoEnabled ? 'true' : undefined}
              >
                <div className="backup-schedule__label">
                  <label htmlFor="bk-skip-toggle">{t('lifecycleBackupsSkipUnchangedLabel')}</label>
                  <span className="settings-field-desc">
                    {t('lifecycleBackupsSkipUnchangedDesc')}
                  </span>
                </div>
                <input
                  id="bk-skip-toggle"
                  type="checkbox"
                  role="switch"
                  aria-checked={skipIfUnchanged}
                  aria-label={t('lifecycleBackupsSkipUnchangedLabel')}
                  className="b-switch"
                  data-testid="backups-skip-unchanged-toggle"
                  checked={skipIfUnchanged}
                  onChange={(e) => void applySchedulePatch({ skipIfUnchanged: e.target.checked })}
                />
              </div>

              <div className="backup-schedule__row backup-schedule__row--inline">
                <div className="backup-schedule__label">
                  <label htmlFor="bk-keep-input">{t('lifecycleBackupsKeepLabel')}</label>
                  <span className="settings-field-desc">{t('lifecycleBackupsKeepDesc')}</span>
                  {keepRangeError ? (
                    <span className="b-field-error">{t('lifecycleBackupsKeepRange')}</span>
                  ) : null}
                  {excessCount > 0 ? (
                    <span className="backup-schedule__warning" data-testid="backups-keep-warning">
                      {tp('lifecycleBackupsKeepWarning', excessCount)}
                    </span>
                  ) : null}
                </div>
                <div className="b-stepper">
                  <button
                    type="button"
                    className="b-stepper__btn"
                    aria-label={t('lifecycleBackupsKeepDec')}
                    disabled={keepCount <= 1}
                    data-testid="backups-keep-dec-btn"
                    onClick={() => handleStepKeep(-1)}
                  >
                    <Minus size={14} aria-hidden="true" />
                  </button>
                  <input
                    id="bk-keep-input"
                    type="number"
                    inputMode="numeric"
                    min={1}
                    max={100}
                    className="b-stepper__input"
                    data-testid="backups-keep-input"
                    value={keepDraft}
                    onChange={(e) => {
                      keepDirtyRef.current = true;
                      keepDraftRef.current = e.target.value;
                      setKeepDraft(e.target.value);
                    }}
                    onFocus={() => {
                      keepFocusedRef.current = true;
                    }}
                    onBlur={(e) => {
                      keepFocusedRef.current = false;
                      handleKeepCommit(e.target.value);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'PageUp') {
                        e.preventDefault();
                        handleStepKeep(10);
                      } else if (e.key === 'PageDown') {
                        e.preventDefault();
                        handleStepKeep(-10);
                      } else if (e.key === 'Home') {
                        e.preventDefault();
                        handleKeepCommit('1');
                      } else if (e.key === 'End') {
                        e.preventDefault();
                        handleKeepCommit('100');
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="b-stepper__btn"
                    aria-label={t('lifecycleBackupsKeepInc')}
                    disabled={keepCount >= 100}
                    data-testid="backups-keep-inc-btn"
                    onClick={() => handleStepKeep(1)}
                  >
                    <Plus size={14} aria-hidden="true" />
                  </button>
                </div>
              </div>

              {platform !== 'web' || native ? (
                <div className="backup-schedule__row">
                  <div className="backup-schedule__label">
                    <label htmlFor="bk-folder-input">{t('settingsBackupsFolder')}</label>
                  </div>
                  <div className="backup-schedule__folder">
                    <input
                      id="bk-folder-input"
                      type="text"
                      autoCapitalize="none"
                      spellCheck={false}
                      className="b-field voice-meta"
                      data-testid="backups-folder-input"
                      value={folderDraft}
                      onFocus={() => {
                        folderFocusedRef.current = true;
                      }}
                      onBlur={() => {
                        folderFocusedRef.current = false;
                      }}
                      onChange={(e) => {
                        const val = e.target.value;
                        setFolderDraft(val);
                        cancelPendingFolderSave();
                        pendingFolderRef.current = val;
                        folderDebounceRef.current = window.setTimeout(() => {
                          folderDebounceRef.current = null;
                          pendingFolderRef.current = null;
                          void applySchedulePatch({ folder: val });
                        }, 400);
                      }}
                    />
                    {native ? (
                      <Button
                        variant="secondary"
                        size="sm"
                        data-testid="backups-folder-browse-btn"
                        onClick={() => void handleBrowseFolder()}
                      >
                        {t('lifecycleBackupsFolderBrowse')}
                      </Button>
                    ) : null}
                    <Button
                      variant="ghost"
                      size="sm"
                      data-testid="backups-folder-reset-btn"
                      onClick={() => {
                        cancelPendingFolderSave();
                        setFolderDraft('');
                        void applySchedulePatch({ folder: '' });
                      }}
                    >
                      {t('lifecycleBackupsFolderReset')}
                    </Button>
                  </div>
                </div>
              ) : null}

              <div className="voice-meta backup-schedule__next" data-testid="backups-schedule-next">
                {autoEnabled && currentInterval !== 'off'
                  ? t('lifecycleBackupsScheduleNext', {
                      next:
                        currentInterval === 'weekly'
                          ? t('lifecycleBackupsFrequencyWeekly')
                          : t('lifecycleBackupsFrequencyDaily'),
                      last: backupsInfo.lastBackupAt ?? '—',
                    })
                  : t('lifecycleBackupsScheduleOff')}
              </div>
            </section>
          ) : null}

          {!backupsInfo || backupsInfo.backups.length === 0 ? (
            <EmptyState message={t('lifecycleBackupsEmpty')} />
          ) : (
            <div className="sheet-list">
              {backupsInfo.backups.map((entry) => {
                const confirmingDelete = confirmDeleteName === entry.name;
                const revealLabel = isAndroid
                  ? t('lifecycleBackupsShare')
                  : native
                    ? t('lifecycleBackupsReveal')
                    : t('lifecycleBackupsDownload');
                const revealIcon = isAndroid ? (
                  <Share2 size={14} />
                ) : native ? (
                  <FolderOpen size={14} />
                ) : (
                  <Download size={14} />
                );
                return (
                  // oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- the Delete key asks to remove the focused backup, as its button does; the row is a single tab stop with its own keys (WAI-ARIA APG)
                  <div
                    key={entry.name}
                    className="sheet-row lifecycle-row"
                    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
                    tabIndex={0}
                    onKeyDown={(e) => {
                      if (e.key === 'Delete' && !confirmingDelete) {
                        e.preventDefault();
                        setConfirmDeleteName(entry.name);
                      }
                    }}
                  >
                    <div className="lifecycle-row__main">
                      <div className="lifecycle-row__title">{entry.name}</div>
                      <div className="lifecycle-row__meta voice-meta">
                        <span>{entry.createdAt}</span>
                        <span>·</span>
                        <span>{formatBytes(entry.sizeBytes)}</span>
                      </div>
                    </div>
                    <div className="lifecycle-row__actions">
                      <Badge kind={entry.complete ? 'success' : 'warning'}>
                        {entry.complete
                          ? t('lifecycleBackupsComplete')
                          : t('lifecycleBackupsIncomplete')}
                      </Badge>
                      <Badge kind="neutral">{backupOriginLabel(entry)}</Badge>
                      {confirmingDelete ? (
                        <div
                          className="lifecycle-row__confirm"
                          data-testid={`backup-delete-confirm-row-${entry.name}`}
                        >
                          <span>{t('lifecycleBackupsDeleteConfirmText')}</span>
                          <Button
                            variant="danger"
                            size="sm"
                            disabled={busy}
                            data-testid={`backup-delete-confirm-${entry.name}`}
                            onClick={() => void handleDeleteBackup(entry.name)}
                          >
                            {t('lifecycleBackupsDeleteConfirm')}
                          </Button>
                          <Button
                            ref={deleteCancelBtnRef}
                            variant="ghost"
                            size="sm"
                            disabled={busy}
                            data-testid={`backup-delete-cancel-${entry.name}`}
                            onClick={() => setConfirmDeleteName(null)}
                          >
                            {t('lifecycleBackupsDeleteCancel')}
                          </Button>
                        </div>
                      ) : (
                        <>
                          <Button
                            variant="secondary"
                            size="sm"
                            disabled={busy || !entry.complete}
                            title={!entry.complete ? t('lifecycleBackupsIncompleteHint') : undefined}
                            icon={<RotateCcw size={13} />}
                            data-testid={`backup-restore-${entry.name}`}
                            onClick={() => setRestoreTarget({ kind: 'entry', entry })}
                          >
                            {t('backupRestoreBtn')}
                          </Button>
                          {native ? (
                            <Button
                              variant="icon"
                              size="sm"
                              aria-label={revealLabel}
                              title={revealLabel}
                              icon={revealIcon}
                              data-testid={`backup-reveal-${entry.name}`}
                              onClick={() => {
                                void backupRevealFile(entry.name).catch((err) => {
                                  pushToast({
                                    id: `bk-reveal-err-${Date.now()}`,
                                    message: String(err),
                                    tone: 'danger',
                                  });
                                });
                              }}
                            />
                          ) : null}
                          <BackupDownloadZipButton name={entry.name} iconOnly />
                          <Button
                            variant="icon"
                            size="sm"
                            className="lifecycle-row__action--danger"
                            aria-label={t('lifecycleBackupsDelete')}
                            title={t('lifecycleBackupsDelete')}
                            icon={<Trash2 size={14} />}
                            data-testid={`backup-delete-${entry.name}`}
                            onClick={() => setConfirmDeleteName(entry.name)}
                          />
                        </>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          <BrowserSnapshotCard />

          <div className="format-converter-card" data-testid="format-converter-card">
            <div className="format-converter-card__head">
              <strong>{t('formatConverterTitle')}</strong>
              <span className="settings-field-desc">{t('formatConverterDesc')}</span>
            </div>
            <div className="format-converter-card__checks">
              <label className="inspector-graph-check">
                <input
                  type="checkbox"
                  checked={normalizeYaml}
                  onChange={(e) => setNormalizeYaml(e.target.checked)}
                />
                <span>YAML: tag → tags, alias → aliases, cssclass → cssclasses</span>
              </label>
              <label className="inspector-graph-check">
                <input
                  type="checkbox"
                  checked={linksToWiki}
                  onChange={(e) => {
                    setLinksToWiki(e.target.checked);
                    if (e.target.checked) setWikiToMd(false);
                  }}
                />
                <span>Markdown [text](note.md) → [[note|text]]</span>
              </label>
              <label className="inspector-graph-check">
                <input
                  type="checkbox"
                  checked={wikiToMd}
                  onChange={(e) => {
                    setWikiToMd(e.target.checked);
                    if (e.target.checked) setLinksToWiki(false);
                  }}
                />
                <span>Wikilinks [[note]] → [note](note.md)</span>
              </label>
            </div>
            <div className="format-converter-card__actions">
              <Button
                variant="secondary"
                size="sm"
                disabled={busy || (!normalizeYaml && !linksToWiki && !wikiToMd)}
                onClick={() => void handleFormatConvert(true)}
              >
                {t('backupDryRunLabel')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={busy || (!normalizeYaml && !linksToWiki && !wikiToMd)}
                data-testid="format-converter-run-btn"
                onClick={() => void handleFormatConvert(false)}
              >
                {t('formatConverterRunBtn')}
              </Button>
              {convertFeedback ? (
                <span className="voice-meta" data-testid="format-converter-feedback">
                  {convertFeedback}
                </span>
              ) : null}
            </div>
          </div>

          <BackupRestoreDialog
            target={restoreTarget}
            onClose={() => setRestoreTarget(null)}
          />
        </section>
      ) : null}

      {activeTab === 'trash' ? (
        <section className="lifecycle-panel" data-testid="maintenance-tab-trash">
          <div className="lifecycle-panel__bar">
            <Badge>{trashItems.length}</Badge>
            <div className="lifecycle-panel__actions">
              <Button
                variant="ghost"
                size="sm"
                icon={<RefreshCw size={14} />}
                onClick={() => {
                  void loadTrash().catch((err) => {
                    pushToast({ id: `trash-load-err-${Date.now()}`, message: String(err), tone: 'danger' });
                  });
                }}
              >
                {t('retry')}
              </Button>
              <Button
                variant="danger"
                size="sm"
                disabled={trashItems.length === 0}
                icon={<Trash2 size={14} />}
                data-testid="trash-empty-btn"
                onClick={() => {
                  void emptyTrash().catch((err) => {
                    pushToast({ id: `trash-empty-err-${Date.now()}`, message: String(err), tone: 'danger' });
                  });
                }}
              >
                {t('lifecycleTrashEmptyButton')}
              </Button>
            </div>
          </div>

          {trashItems.length === 0 ? (
            <EmptyState message={t('lifecycleTrashEmptyState')} />
          ) : (
            <div className="sheet-list" data-testid="trash-items-list">
              {trashItems.map((item) => (
                <div key={item.trashPath} className="sheet-row lifecycle-row">
                  <div className="lifecycle-row__main">
                    <div className="lifecycle-row__title">{item.title}</div>
                    <div className="lifecycle-row__meta voice-meta">
                      <span>{item.originalPath}</span>
                      <span>·</span>
                      <span>{t('lifecycleTrashDeletedAt', { date: item.deletedAt })}</span>
                      <span>·</span>
                      <span>{formatBytes(item.sizeBytes)}</span>
                    </div>
                  </div>
                  <div className="lifecycle-row__actions">
                    <Button
                      variant="secondary"
                      size="sm"
                      icon={<RotateCcw size={13} />}
                      data-testid={`trash-restore-${item.originalPath}`}
                      onClick={() => {
                        void restoreTrashItem(item.trashPath).catch((err) => {
                          pushToast({ id: `trash-restore-err-${Date.now()}`, message: String(err), tone: 'danger' });
                        });
                      }}
                    >
                      {t('lifecycleTrashRestore')}
                    </Button>
                    <Button
                      variant="danger"
                      size="sm"
                      icon={<Trash2 size={13} />}
                      data-testid={`trash-delete-${item.originalPath}`}
                      onClick={() => {
                        void deleteTrashPermanent(item.trashPath).catch((err) => {
                          pushToast({ id: `trash-del-err-${Date.now()}`, message: String(err), tone: 'danger' });
                        });
                      }}
                    >
                      {t('lifecycleTrashDeletePermanent')}
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>
      ) : null}

      {activeTab === 'cleanup' ? (
        <section className="lifecycle-panel" data-testid="maintenance-tab-cleanup">
          <div className="lifecycle-panel__bar">
            <span className="voice-meta lifecycle-panel__hint">
              {tp('lifecycleCleanupSummary', cleanupItems.length, { size: formatBytes(cleanupScan?.totalBytes ?? 0) })}
            </span>
            <div className="lifecycle-panel__actions">
              <Button
                variant="secondary"
                size="sm"
                icon={<Sparkles size={14} />}
                data-testid="cleanup-scan-btn"
                disabled={scanning}
                onClick={() => void runCleanupScan()}
              >
                {t('lifecycleCleanupScanButton')}
              </Button>
              {cleanupItems.length > 0 ? (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    setSelectedPaths(
                      selectedPaths.length === cleanupItems.length
                        ? []
                        : cleanupItems.map((item) => item.path),
                    )
                  }
                >
                  {selectedPaths.length === cleanupItems.length
                    ? t('lifecycleCleanupClearSelection')
                    : t('lifecycleCleanupSelectAll')}
                </Button>
              ) : null}
              <Button
                variant="danger"
                size="sm"
                disabled={busy || selectedPaths.length === 0}
                icon={<Trash2 size={14} />}
                data-testid="cleanup-trash-selected-btn"
                onClick={() =>
                  cleanupScan?.uncertain ? setConfirmTrash(true) : void handleTrashSelected(false)
                }
              >
                {t('lifecycleCleanupTrashSelected', { count: selectedPaths.length })}
              </Button>
            </div>
          </div>

          <CleanupUnread scan={cleanupScan} />

          {confirmTrash && selectedPaths.length > 0 ? (
            <InlineConfirm
              prompt={tp('lifecycleCleanupConfirm', selectedPaths.length)}
              confirmLabel={t('lifecycleCleanupTrashSelected', { count: selectedPaths.length })}
              onConfirm={() => void handleTrashSelected(true)}
              onCancel={() => setConfirmTrash(false)}
              busy={busy}
              testId="cleanup-trash-confirm"
              confirmTestId="cleanup-trash-confirm-btn"
            />
          ) : null}

          {cleanupItems.length === 0 ? (
            // (Nothing is said to be unused before a scan has answered, nor while some is held back.)
            cleanupScan === null ? (
              scanning ? <Spinner label={t('loading')} /> : null
            ) : cleanupScan.withheld > 0 ? null : (
              <EmptyState message={t('lifecycleCleanupEmpty')} />
            )
          ) : (
            <div className="sheet-list" data-testid="cleanup-items-list">
              {cleanupItems.map((item) => {
                const checked = selectedPaths.includes(item.path);
                return (
                  <label key={item.path} className="sheet-row lifecycle-row lifecycle-row--check">
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => handleTogglePath(item.path)}
                    />
                    <span className="lifecycle-row__icon" aria-hidden="true">
                      {item.kind === 'attachment' ? <Paperclip size={15} /> : <FileText size={15} />}
                    </span>
                    <div className="lifecycle-row__main">
                      <div className="lifecycle-row__title">{item.title}</div>
                      <div className="lifecycle-row__meta voice-meta">
                        <span>{item.path}</span>
                        <span>·</span>
                        <span>{formatBytes(item.sizeBytes)}</span>
                      </div>
                    </div>
                    <Badge kind={item.kind === 'attachment' ? 'accent' : 'neutral'}>
                      {item.kind === 'attachment'
                        ? t('lifecycleCleanupKindAttachment')
                        : t('lifecycleCleanupKindOrphanPage')}
                    </Badge>
                  </label>
                );
              })}
            </div>
          )}
        </section>
      ) : null}

      {activeTab === 'stats' ? (
        <section className="lifecycle-panel" data-testid="maintenance-tab-stats">
          <div className="lifecycle-panel__bar">
            <span className="lifecycle-panel__title">
              <BarChart3 size={16} aria-hidden="true" />
              <span>{t('lifecycleStatsVaultTitle')}</span>
            </span>
            <Button
              variant="ghost"
              size="sm"
              icon={<RefreshCw size={14} />}
              onClick={() => void loadStatsSummary(activePageId ?? undefined)}
            >
              {t('retry')}
            </Button>
          </div>

          {vaultStats ? (
            <div className="stats-dashboard" data-testid="vault-stats-dashboard">
              <div className="stats-card">
                <span className="stats-card__label">{t('lifecycleStatsTotalPages')}</span>
                <strong className="stats-card__value voice-meta">{vaultStats.totalPages}</strong>
                <span className="stats-card__sub voice-meta">
                  {t('lifecycleStatsJournalDays')}: {vaultStats.totalJournalDays}
                </span>
              </div>
              <div className="stats-card">
                <span className="stats-card__label">{t('lifecycleStatsTotalWords')}</span>
                <strong className="stats-card__value voice-meta">{vaultStats.totalWords}</strong>
                <span className="stats-card__sub voice-meta">
                  {t('lifecycleStatsCharsLabel')}: {vaultStats.totalCharsNoSpaces}
                </span>
              </div>
              <div className="stats-card">
                <span className="stats-card__label">{t('lifecycleStatsReadingTime')}</span>
                <strong className="stats-card__value voice-meta">
                  {t('lifecycleStatsReadingMinutesValue', {
                    minutes: vaultStats.totalReadingMinutes,
                  })}
                </strong>
                <span className="stats-card__sub voice-meta">
                  {t('lifecycleStatsTagsAttachments')}: {vaultStats.totalTags} /{' '}
                  {vaultStats.totalAttachments}
                </span>
              </div>
              <div className="stats-card">
                <span className="stats-card__label">{t('lifecycleStatsJournalStreak')}</span>
                <strong className="stats-card__value voice-meta">
                  {tp('lifecycleStatsJournalStreakValue', vaultStats.currentJournalStreakDays, {
                    longest: vaultStats.longestJournalStreakDays,
                  })}
                </strong>
                <span className="stats-card__sub voice-meta">
                  <CheckCircle2 size={12} aria-hidden="true" />{' '}
                  {t('lifecycleStatsTasksProgress')}:{' '}
                  {t('lifecycleStatsTasksRatio', {
                    done: vaultStats.totalTasksDone,
                    total: totalTasks,
                  })}
                </span>
                <div className="stats-progress" aria-hidden="true">
                  <div
                    className="stats-progress__fill"
                    style={{ width: `${taskCompletionPct}%` }}
                  />
                </div>
              </div>
            </div>
          ) : null}
        </section>
      ) : null}
    </div>
  );
}
