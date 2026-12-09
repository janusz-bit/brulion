import {
  Archive,
  BarChart3,
  CheckCircle2,
  FileText,
  Paperclip,
  RefreshCw,
  RotateCcw,
  Shield,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge, Button, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore, type MaintenanceTab } from '@/store/appStore';

export interface BackupsViewProps {
  initialTab?: MaintenanceTab;
  embedded?: boolean;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function BackupsView({ initialTab, embedded = false }: BackupsViewProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const storeTab = useAppStore((s) => s.maintenanceModalTab);
  const backupsInfo = useAppStore((s) => s.backupsInfo);
  const trashItems = useAppStore((s) => s.trashItems);
  const cleanupItems = useAppStore((s) => s.cleanupItems);
  const cleanupTotalBytes = useAppStore((s) => s.cleanupTotalBytes);
  const vaultStats = useAppStore((s) => s.vaultStats);
  const activePageId = useAppStore((s) => s.activePageId);

  const loadBackups = useAppStore((s) => s.loadBackups);
  const createBackup = useAppStore((s) => s.createBackup);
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

  useEffect(() => {
    if (activeTab === 'backups') {
      void loadBackups();
    } else if (activeTab === 'trash') {
      void loadTrash();
    } else if (activeTab === 'cleanup') {
      void loadCleanupScan();
    } else if (activeTab === 'stats') {
      void loadStatsSummary(activePageId ?? undefined);
    }
  }, [activeTab, activePageId, loadBackups, loadTrash, loadCleanupScan, loadStatsSummary]);

  useEffect(() => {
    const valid = new Set(cleanupItems.map((item) => item.path));
    setSelectedPaths((prev) => prev.filter((path) => valid.has(path)));
  }, [cleanupItems]);

  const handleTogglePath = (path: string) => {
    setSelectedPaths((prev) =>
      prev.includes(path) ? prev.filter((p) => p !== path) : [...prev, path],
    );
  };

  const handleTrashSelected = async () => {
    if (selectedPaths.length === 0) return;
    setBusy(true);
    try {
      await trashCleanupItems(selectedPaths);
      setSelectedPaths([]);
    } finally {
      setBusy(false);
    }
  };

  const handleCreateBackup = async () => {
    setBusy(true);
    try {
      await createBackup();
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreBackup = async (backupName: string) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.call('backups.restore', { backupName, dryRun: false });
      if (res.ok) {
        pushToast({ id: `bk-rest-${Date.now()}`, message: res.message, tone: 'success' });
        await refreshCoreData();
      } else {
        pushToast({ id: `bk-rest-err-${Date.now()}`, message: res.message, tone: 'danger' });
      }
    } catch (err) {
      pushToast({ id: `bk-rest-ex-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setBusy(false);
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

          {!backupsInfo || backupsInfo.backups.length === 0 ? (
            <EmptyState message={t('lifecycleBackupsEmpty')} />
          ) : (
            <div className="sheet-list">
              {backupsInfo.backups.map((entry) => (
                <div key={entry.name} className="sheet-row lifecycle-row">
                  <div className="lifecycle-row__main">
                    <div className="lifecycle-row__title">{entry.name}</div>
                    <div className="lifecycle-row__meta voice-meta">
                      <span>{entry.createdAt}</span>
                      <span>·</span>
                      <span>{formatBytes(entry.sizeBytes)}</span>
                    </div>
                  </div>
                  <div className="lifecycle-row__actions">
                    <Badge kind={entry.complete ? 'success' : 'danger'}>
                      {entry.complete ? t('lifecycleBackupsComplete') : t('lifecycleBackupsIncomplete')}
                    </Badge>
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={busy}
                      icon={<RotateCcw size={13} />}
                      data-testid={`backup-restore-${entry.name}`}
                      onClick={() => void handleRestoreBackup(entry.name)}
                    >
                      {t('backupRestoreBtn')}
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}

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
                Dry run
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
                onClick={() => void loadTrash()}
              >
                {t('retry')}
              </Button>
              <Button
                variant="danger"
                size="sm"
                disabled={trashItems.length === 0}
                icon={<Trash2 size={14} />}
                data-testid="trash-empty-btn"
                onClick={() => void emptyTrash()}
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
                      onClick={() => void restoreTrashItem(item.trashPath)}
                    >
                      {t('lifecycleTrashRestore')}
                    </Button>
                    <Button
                      variant="danger"
                      size="sm"
                      icon={<Trash2 size={13} />}
                      data-testid={`trash-delete-${item.originalPath}`}
                      onClick={() => void deleteTrashPermanent(item.trashPath)}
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
              {t('lifecycleCleanupSummary', {
                count: cleanupItems.length,
                size: formatBytes(cleanupTotalBytes),
              })}
            </span>
            <div className="lifecycle-panel__actions">
              <Button
                variant="secondary"
                size="sm"
                icon={<Sparkles size={14} />}
                data-testid="cleanup-scan-btn"
                onClick={() => void loadCleanupScan()}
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
                onClick={() => void handleTrashSelected()}
              >
                {t('lifecycleCleanupTrashSelected', { count: selectedPaths.length })}
              </Button>
            </div>
          </div>

          {cleanupItems.length === 0 ? (
            <EmptyState message={t('lifecycleCleanupEmpty')} />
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
                  {t('lifecycleStatsJournalStreakValue', {
                    current: vaultStats.currentJournalStreakDays,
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
