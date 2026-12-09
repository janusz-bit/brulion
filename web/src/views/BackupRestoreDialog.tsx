import { AlertTriangle, Archive, RotateCcw, ShieldCheck, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Modal, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { BackupEntry, BackupsRestoreResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export type BackupRestoreTarget =
  | { kind: 'entry'; entry: BackupEntry }
  | { kind: 'file'; filePath: string };

export interface BackupRestoreDialogProps {
  target: BackupRestoreTarget | null;
  onClose: () => void;
  onRestored?: (safetyBackupName?: string) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function BackupRestoreDialog({
  target,
  onClose,
  onRestored,
}: BackupRestoreDialogProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultName = useAppStore((s) => s.vaultName);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const loadBackups = useAppStore((s) => s.loadBackups);
  const pushToast = useAppStore((s) => s.pushToast);

  const [inspecting, setInspecting] = useState(false);
  const [preview, setPreview] = useState<BackupsRestoreResult | null>(null);
  const [inspectError, setInspectError] = useState<string | null>(null);
  const [foreignAck, setForeignAck] = useState(false);
  const [showFiles, setShowFiles] = useState(false);
  const [restoring, setRestoring] = useState(false);
  const [restoreError, setRestoreError] = useState<string | null>(null);

  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);
  const open = target !== null;

  useEffect(() => {
    if (!target || !client) {
      setPreview(null);
      setInspectError(null);
      setRestoreError(null);
      setForeignAck(false);
      setShowFiles(false);
      setRestoring(false);
      return;
    }

    let cancelled = false;
    setInspecting(true);
    setPreview(null);
    setInspectError(null);
    setRestoreError(null);
    setForeignAck(false);

    const runPreview = async () => {
      try {
        const res =
          target.kind === 'entry'
            ? await client.call('backups.restore', {
                backupName: target.entry.name,
                dryRun: true,
              })
            : await client.call('backups.restoreFromFile', {
                filePath: target.filePath,
                dryRun: true,
              });
        if (cancelled) return;
        if (!res.ok) {
          setInspectError(res.message || t('lifecycleRestoreInvalidArchive'));
        } else {
          setPreview(res);
        }
      } catch (err) {
        if (!cancelled) {
          setInspectError(String(err) || t('lifecycleRestoreInvalidArchive'));
        }
      } finally {
        if (!cancelled) {
          setInspecting(false);
          window.requestAnimationFrame(() => cancelBtnRef.current?.focus());
        }
      }
    };

    void runPreview();
    return () => {
      cancelled = true;
    };
  }, [target, client, t]);

  const archiveLabel =
    target?.kind === 'entry'
      ? target.entry.name
      : (target?.filePath.split(/[/\\]/).pop() ?? target?.filePath ?? '');

  const isForeign = Boolean(preview?.foreignVault);
  const addCount = preview?.addedFiles ?? 0;
  const overwriteCount = preview?.overwrittenFiles ?? preview?.restoredFiles ?? 0;
  const removeCount = preview?.trashedFiles ?? 0;
  const canConfirm = Boolean(preview && !inspectError && !restoring && (!isForeign || foreignAck));

  const handleConfirm = async () => {
    if (!target || !client || !canConfirm) return;
    setRestoring(true);
    setRestoreError(null);
    try {
      const res =
        target.kind === 'entry'
          ? await client.call('backups.restore', {
              backupName: target.entry.name,
              dryRun: false,
            })
          : await client.call('backups.restoreFromFile', {
              filePath: target.filePath,
              dryRun: false,
              allowForeignVault: foreignAck,
              createSafetyBackup: true,
            });
      if (!res.ok) {
        const baseMsg = t('lifecycleRestoreFailed', { message: res.message || 'Unknown error' });
        const safeNote = res.safetyBackupName
          ? ` ${t('lifecycleRestoreFailedSafe', { name: res.safetyBackupName })}`
          : '';
        setRestoreError(`${baseMsg}${safeNote}`);
        return;
      }
      await Promise.all([refreshCoreData(), loadBackups()]);
      pushToast({
        id: `bk-restored-${Date.now()}`,
        message: t('lifecycleRestoreDoneToast', { name: archiveLabel }),
        tone: 'success',
      });
      onRestored?.(res.safetyBackupName);
      onClose();
    } catch (err) {
      setRestoreError(t('lifecycleRestoreFailed', { message: String(err) }));
    } finally {
      setRestoring(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!restoring) onClose();
      }}
      ariaLabel={t('lifecycleRestoreTitle')}
      role="alertdialog"
    >
      <div
        className="backup-restore"
        data-testid="backup-restore-dialog"
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && canConfirm) {
            e.preventDefault();
            void handleConfirm();
          }
        }}
      >
        <header className="modal-header">
          <div className="modal-header__title-group">
            <RotateCcw size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('lifecycleRestoreTitle')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            disabled={restoring}
            onClick={onClose}
          />
        </header>

        {target ? (
          <div className="backup-restore__archive">
            <Archive size={18} aria-hidden="true" />
            <div>
              <div className="voice-meta" data-testid="backup-restore-archive-name">
                {archiveLabel}
              </div>
              <div className="voice-meta settings-field-desc" data-testid="backup-restore-archive-meta">
                {target.kind === 'entry'
                  ? t('lifecycleRestoreArchiveMeta', {
                      date: target.entry.createdAt,
                      size: formatBytes(target.entry.sizeBytes),
                      count: preview?.restoredFiles ?? 0,
                    })
                  : target.filePath}
              </div>
            </div>
          </div>
        ) : null}

        {inspecting ? (
          <div className="sync-progress" data-testid="backup-restore-inspecting">
            <div className="sync-progress__head">
              <Spinner size={14} />
              <span className="sync-progress__phase">{t('lifecycleRestoreInspecting')}</span>
            </div>
          </div>
        ) : inspectError || restoreError ? (
          <div className="git-wizard__error" role="alert" data-testid="backup-restore-error">
            <span>{restoreError ?? inspectError}</span>
          </div>
        ) : preview ? (
          <>
            {isForeign ? (
              <div
                className="backup-restore__foreign"
                role="alert"
                data-testid="backup-restore-foreign-warning"
              >
                <div className="sync-guard-banner__main">
                  <AlertTriangle size={16} aria-hidden="true" />
                  <strong>{t('lifecycleRestoreForeignTitle')}</strong>
                </div>
                <span>
                  {t('lifecycleRestoreForeignDetail', {
                    source: archiveLabel,
                    current: vaultName || 'Brulion',
                  })}
                </span>
                <label className="inspector-graph-check">
                  <input
                    type="checkbox"
                    checked={foreignAck}
                    data-testid="backup-restore-foreign-ack"
                    onChange={(e) => setForeignAck(e.target.checked)}
                  />
                  <span>{t('lifecycleRestoreForeignAck')}</span>
                </label>
              </div>
            ) : null}

            <div>
              <div className="settings-sync-schedule__row">
                <strong>{t('lifecycleRestoreChangesTitle')}</strong>
                <Button
                  variant="ghost"
                  size="sm"
                  aria-expanded={showFiles}
                  data-testid="backup-restore-files-toggle"
                  onClick={() => setShowFiles((v) => !v)}
                >
                  {showFiles ? t('lifecycleRestoreFilesHide') : t('lifecycleRestoreFilesShow')}
                </Button>
              </div>

              <dl className="backup-restore__counts">
                <dt className="backup-restore__sign--add">+</dt>
                <dd
                  className={`backup-restore__count ${addCount === 0 ? 'backup-restore__count--zero' : ''}`.trim()}
                  data-testid="backup-restore-count-add"
                >
                  {addCount}
                </dd>
                <dd>{t('lifecycleRestoreCountAdd')}</dd>

                <dt className="backup-restore__sign--overwrite">~</dt>
                <dd
                  className={`backup-restore__count ${overwriteCount === 0 ? 'backup-restore__count--zero' : ''}`.trim()}
                  data-testid="backup-restore-count-overwrite"
                >
                  {overwriteCount}
                </dd>
                <dd>{t('lifecycleRestoreCountOverwrite')}</dd>

                <dt className="backup-restore__sign--remove">−</dt>
                <dd
                  className={`backup-restore__count ${removeCount === 0 ? 'backup-restore__count--zero' : ''}`.trim()}
                  data-testid="backup-restore-count-remove"
                >
                  {removeCount}
                </dd>
                <dd>{t('lifecycleRestoreCountRemove')}</dd>
              </dl>

              {showFiles ? (
                <div className="backup-restore__files" data-testid="backup-restore-file-list">
                  <div>{preview.message}</div>
                </div>
              ) : null}
            </div>

            <div className="backup-restore__safety" data-testid="backup-restore-safety-note">
              <ShieldCheck size={16} className="backup-restore__safety-icon" aria-hidden="true" />
              <span>{t('lifecycleRestoreSafetyNote')}</span>
            </div>
          </>
        ) : null}

        {restoring ? (
          <div className="sync-progress" data-testid="backup-restore-progress">
            <div className="sync-progress__head">
              <Spinner size={14} />
              <span className="sync-progress__phase">{t('lifecycleRestorePhaseSafety')}</span>
            </div>
            <div className="sync-progress__track" role="progressbar">
              <div className="sync-progress__bar sync-progress__bar--indeterminate" />
            </div>
          </div>
        ) : null}

        <footer className="git-wizard__footer">
          {isForeign && !foreignAck ? (
            <span id="backup-restore-foreign-req" className="settings-field-desc">
              {t('lifecycleRestoreForeignRequired')}
            </span>
          ) : null}
          <span className="conflict-footer__spacer" aria-hidden="true" />
          <Button
            ref={cancelBtnRef}
            variant="secondary"
            size="sm"
            disabled={restoring}
            data-testid="backup-restore-cancel-btn"
            onClick={onClose}
          >
            {t('lifecycleRestoreCancel')}
          </Button>
          {!inspectError ? (
            <Button
              variant="primary"
              size="sm"
              disabled={restoring || inspecting}
              aria-disabled={!canConfirm ? 'true' : undefined}
              aria-describedby={isForeign && !foreignAck ? 'backup-restore-foreign-req' : undefined}
              data-testid="backup-restore-confirm-btn"
              onClick={() => void handleConfirm()}
            >
              {restoring ? <Spinner size={13} /> : null}
              <span>{t('lifecycleRestoreConfirm')}</span>
            </Button>
          ) : null}
        </footer>
      </div>
    </Modal>
  );
}
