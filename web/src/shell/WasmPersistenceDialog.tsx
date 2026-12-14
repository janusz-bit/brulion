import { AppWindow, DatabaseZap, Download, ShieldAlert } from 'lucide-react';
import { useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { PersistenceBlock, WasmSnapshotPersistence } from '@/rpc';
import '@/styles/wasm-persistence.css';

export interface WasmPersistenceDialogProps {
  persistence: WasmSnapshotPersistence;
  block: PersistenceBlock;
}

type Action = 'download' | 'retry' | 'fresh' | 'takeover';

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function localIsoDate(now = new Date()): string {
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${now.getFullYear()}-${m}-${d}`;
}

/** Hands `text` to the browser as a file download. */
function downloadText(text: string, fileName: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  link.style.display = 'none';
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

/**
 * The dialog the browser build shows while this tab does not save the notebook. It cannot be
 * dismissed: every way out is one of its buttons, and until one is chosen the stored notebook is
 * left exactly as it is.
 *
 * - The storage could not be read, or the stored snapshot cannot be restored: download the stored
 *   notebook, retry, or start fresh (the stored snapshot is kept under a quarantine key first).
 * - Another tab saves the notebook: use it here (the other tab saves and pauses).
 * - A save was refused because another tab stored a newer notebook: download this tab's copy,
 *   load the newer one.
 */
export default function WasmPersistenceDialog({ persistence, block }: WasmPersistenceDialogProps) {
  const { t } = useI18n();
  const [busy, setBusy] = useState<Action | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const run = (action: Action, task: () => Promise<void>) => {
    if (busy) return;
    setBusy(action);
    setFailure(null);
    void task()
      .catch((err: unknown) => {
        setFailure(
          t(action === 'download' ? 'persistenceDownloadFailed' : 'persistenceActionFailed', {
            error: errorText(err),
          }),
        );
      })
      .finally(() => setBusy(null));
  };

  const downloadStored = () =>
    run('download', async () => {
      const stored = await persistence.storedSnapshot();
      if (stored === null || stored.length === 0) {
        setFailure(t('persistenceDownloadEmpty'));
        return;
      }
      downloadText(stored, `brulion-stored-notebook-${localIsoDate()}.json`);
    });
  const downloadCurrent = () =>
    run('download', async () => {
      const current = persistence.currentSnapshot();
      if (current === null) {
        setFailure(t('persistenceDownloadEmpty'));
        return;
      }
      downloadText(current, `brulion-snapshot-${localIsoDate()}.json`);
    });

  const recovery = block.kind === 'load_error' || block.kind === 'unrestorable';
  const title = t(
    block.kind === 'load_error'
      ? 'persistenceLoadErrorTitle'
      : block.kind === 'unrestorable'
        ? 'persistenceUnrestorableTitle'
        : block.kind === 'stale'
          ? 'persistenceStaleTitle'
          : 'persistenceOtherTabTitle',
  );
  const body = t(
    block.kind === 'load_error'
      ? 'persistenceLoadErrorBody'
      : block.kind === 'unrestorable'
        ? 'persistenceUnrestorableBody'
        : block.kind === 'stale'
          ? 'persistenceStaleBody'
          : 'persistenceOtherTabBody',
  );
  const hint = recovery
    ? t('persistenceStartFreshHint')
    : block.kind === 'other_tab'
      ? t('persistenceTakeOverHint')
      : null;
  const Icon = block.kind === 'load_error' ? DatabaseZap : recovery ? ShieldAlert : AppWindow;

  return (
    <Modal
      open
      role="alertdialog"
      ariaLabel={title}
      className="b-modal--persistence"
      onClose={() => {}}
      onEscape={() => true}
    >
      <div className="wp-dialog" data-testid="persistence-dialog" data-kind={block.kind}>
        <div
          className={`wp-dialog__icon${recovery ? ' wp-dialog__icon--warning' : ''}`}
          aria-hidden="true"
        >
          <Icon size={20} strokeWidth={1.75} />
        </div>
        <h2 className="wp-dialog__title">{title}</h2>
        <p className="wp-dialog__body">{body}</p>
        {block.error ? (
          <p className="wp-dialog__error" data-testid="persistence-error">
            <span className="wp-dialog__error-label">{t('persistenceErrorLabel')}</span>
            <code>{block.error}</code>
          </p>
        ) : null}
        {hint ? <p className="wp-dialog__hint">{hint}</p> : null}
        {failure ? (
          <p className="wp-dialog__failure" role="alert" data-testid="persistence-failure">
            {failure}
          </p>
        ) : null}
        <div className="wp-dialog__footer">
          {recovery ? (
            <>
              <Button
                className="wp-dialog__aside"
                icon={<Download size={16} aria-hidden="true" />}
                loading={busy === 'download'}
                disabled={busy !== null}
                onClick={downloadStored}
                data-testid="persistence-download"
              >
                {t('persistenceDownload')}
              </Button>
              <div className="wp-dialog__actions">
                <Button
                  loading={busy === 'fresh'}
                  disabled={busy !== null}
                  onClick={() => run('fresh', () => persistence.startFresh())}
                  data-testid="persistence-start-fresh"
                >
                  {t('persistenceStartFresh')}
                </Button>
                <Button
                  variant="primary"
                  autoFocus
                  loading={busy === 'retry'}
                  disabled={busy !== null}
                  onClick={() => run('retry', () => persistence.retry())}
                  data-testid="persistence-retry"
                >
                  {t('persistenceRetry')}
                </Button>
              </div>
            </>
          ) : (
            <>
              {block.kind === 'stale' ? (
                <Button
                  className="wp-dialog__aside"
                  icon={<Download size={16} aria-hidden="true" />}
                  loading={busy === 'download'}
                  disabled={busy !== null}
                  onClick={downloadCurrent}
                  data-testid="persistence-download-current"
                >
                  {t('persistenceDownloadCurrent')}
                </Button>
              ) : null}
              <div className="wp-dialog__actions">
                <Button
                  variant="primary"
                  autoFocus
                  loading={busy === 'takeover'}
                  disabled={busy !== null}
                  onClick={() => run('takeover', () => persistence.takeOver())}
                  data-testid="persistence-take-over"
                >
                  {t(block.kind === 'stale' ? 'persistenceStaleLoad' : 'persistenceTakeOver')}
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
