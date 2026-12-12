import { History, RotateCcw, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge, Button, EmptyState, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export interface PageHistoryModalProps {
  open: boolean;
  pageId: string;
  pageTitle: string;
  onClose: () => void;
}

function formatSnapshotTime(timestampMs: number, language: string): string {
  try {
    const locale = language === 'en' ? 'en-US' : language === 'de' ? 'de-DE' : 'pl-PL';
    return new Intl.DateTimeFormat(locale, {
      dateStyle: 'medium',
      timeStyle: 'short',
    }).format(new Date(timestampMs));
  } catch {
    return new Date(timestampMs).toISOString();
  }
}

export function PageHistoryModal({
  open,
  pageId,
  pageTitle,
  onClose,
}: PageHistoryModalProps) {
  const { t } = useI18n();
  const language = useAppStore((s) => s.language);
  const entries = useAppStore((s) => s.pageHistory);
  const activeRead = useAppStore((s) => s.activeHistoryRead);
  const loadPageHistory = useAppStore((s) => s.loadPageHistory);
  const readPageHistorySnapshot = useAppStore((s) => s.readPageHistorySnapshot);
  const restorePageHistorySnapshot = useAppStore((s) => s.restorePageHistorySnapshot);
  const clearActiveHistoryRead = useAppStore((s) => s.clearActiveHistoryRead);
  const pushToast = useAppStore((s) => s.pushToast);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [restoring, setRestoring] = useState(false);

  useEffect(() => {
    if (!open) {
      clearActiveHistoryRead();
      setSelectedId(null);
      return;
    }
    void loadPageHistory(pageId).catch((err) => {
      pushToast({
        id: `history-load-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
  }, [open, pageId, loadPageHistory, clearActiveHistoryRead, pushToast]);

  useEffect(() => {
    if (activeRead?.snapshotId) {
      setSelectedId(activeRead.snapshotId);
    } else if (entries[0]) {
      setSelectedId(entries[0].id);
    }
  }, [activeRead?.snapshotId, entries]);

  const reasonLabel = (reason: string) => {
    if (reason === 'edit' || reason === 'user') return t('lifecycleHistoryReasonEdit');
    if (reason === 'restore') return t('lifecycleHistoryReasonRestore');
    return reason;
  };

  const handleSelect = (snapshotId: string) => {
    setSelectedId(snapshotId);
    void readPageHistorySnapshot(pageId, snapshotId).catch((err) => {
      pushToast({
        id: `history-read-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
  };

  const handleRestore = async () => {
    if (!selectedId) return;
    setRestoring(true);
    try {
      await restorePageHistorySnapshot(pageId, selectedId);
      onClose();
    } catch (err) {
      pushToast({
        id: `history-restore-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setRestoring(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('lifecycleHistoryTitle')}
      className="lifecycle-modal lifecycle-modal--wide"
    >
      <div className="lifecycle-modal__header" data-testid="page-history-modal">
        <div className="lifecycle-modal__heading">
          <History size={18} aria-hidden="true" />
          <h2>
            {t('lifecycleHistoryTitle')} — {pageTitle}
          </h2>
        </div>
        <Button
          variant="icon"
          aria-label={t('close')}
          onClick={onClose}
          icon={<X size={16} />}
        />
      </div>

      <div className="lifecycle-modal__body">
        {entries.length === 0 ? (
          <EmptyState message={t('lifecycleHistoryEmpty')} />
        ) : (
          <div className="history-layout">
            <aside className="history-list" aria-label={t('lifecycleHistorySnapshotsLabel', { count: entries.length })}>
              <div className="history-list__head voice-meta">
                {t('lifecycleHistorySnapshotsLabel', { count: entries.length })}
              </div>
              {entries.map((entry) => {
                const isSelected = selectedId === entry.id;
                return (
                  <button
                    key={entry.id}
                    type="button"
                    className={`history-entry ${isSelected ? 'history-entry--active' : ''}`.trim()}
                    data-testid={`history-entry-${entry.id}`}
                    onClick={() => handleSelect(entry.id)}
                  >
                    <span className="history-entry__time voice-meta">
                      {formatSnapshotTime(entry.timestampMs, language)}
                    </span>
                    <span className="history-entry__meta">
                      <Badge kind="neutral">{reasonLabel(entry.reason)}</Badge>
                      <span className="voice-meta">{entry.sizeBytes} B</span>
                    </span>
                  </button>
                );
              })}
            </aside>

            <div className="history-diff-pane">
              <div className="history-diff-pane__bar">
                <span className="voice-meta">{t('lifecycleHistoryDiffLabel')}</span>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={!selectedId || restoring}
                  icon={<RotateCcw size={14} />}
                  data-testid="history-restore-btn"
                  onClick={() => void handleRestore()}
                >
                  {t('lifecycleHistoryRestoreButton')}
                </Button>
              </div>

              {activeRead ? (
                activeRead.diffLines.every((line) => line.kind === 'context') ? (
                  <EmptyState message={t('lifecycleHistoryNoDiff')} />
                ) : (
                  <div className="history-diff" data-testid="history-diff-lines">
                    {activeRead.diffLines.map((line, idx) => (
                      <div
                        key={`${idx}-${line.kind}-${line.oldLine ?? 'x'}-${line.newLine ?? 'y'}`}
                        className={`history-diff__line history-diff__line--${line.kind}`}
                      >
                        <span className="history-diff__num voice-meta">
                          {line.oldLine ?? ''}
                        </span>
                        <span className="history-diff__num voice-meta">
                          {line.newLine ?? ''}
                        </span>
                        <span className="history-diff__sign voice-meta" aria-hidden="true">
                          {line.kind === 'added' ? '+' : line.kind === 'removed' ? '−' : ' '}
                        </span>
                        <span className="history-diff__text">{line.text || '\u00A0'}</span>
                      </div>
                    ))}
                  </div>
                )
              ) : null}
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}
