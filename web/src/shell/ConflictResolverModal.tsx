import { CheckCircle2, FileWarning, GitCompare, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Badge, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ConflictResolutionChoice } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function ConflictResolverModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.conflictModalOpen);
  const setOpen = useAppStore((s) => s.setConflictModalOpen);
  const conflicts = useAppStore((s) => s.conflicts);
  const loadConflicts = useAppStore((s) => s.loadConflicts);
  const resolveConflict = useAppStore((s) => s.resolveConflict);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [resolving, setResolving] = useState(false);

  useEffect(() => {
    if (open) {
      void loadConflicts();
    }
  }, [open, loadConflicts]);

  const activeConflict = useMemo(() => {
    if (conflicts.length === 0) return null;
    return conflicts.find((c) => c.id === selectedId) ?? conflicts[0] ?? null;
  }, [conflicts, selectedId]);

  const diffLines = useMemo(() => {
    if (!activeConflict) return { local: [], remote: [] };
    const localRaw = activeConflict.localPreview.split('\n');
    const remoteRaw = activeConflict.remotePreview.split('\n');
    const remoteSet = new Set(remoteRaw);
    const localSet = new Set(localRaw);
    return {
      local: localRaw.map((text, idx) => ({
        key: `l-${idx}`,
        text,
        changed: !remoteSet.has(text),
      })),
      remote: remoteRaw.map((text, idx) => ({
        key: `r-${idx}`,
        text,
        changed: !localSet.has(text),
      })),
    };
  }, [activeConflict]);

  const handleResolve = async (choice: ConflictResolutionChoice) => {
    if (!activeConflict || resolving) return;
    setResolving(true);
    try {
      await resolveConflict(activeConflict.id, choice);
    } finally {
      setResolving(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('conflictsTitle')}
      className="b-modal--wide"
    >
      <div className="conflict-modal" data-testid="conflict-resolver-modal">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <GitCompare size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('conflictsTitle')}</h2>
            <Badge kind={conflicts.length > 0 ? 'danger' : 'success'}>
              {t('conflictsRemaining', { count: conflicts.length })}
            </Badge>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={() => setOpen(false)}
          />
        </header>

        {!activeConflict ? (
          <div className="conflict-empty" data-testid="conflicts-empty">
            <CheckCircle2 size={28} className="conflict-empty__icon" aria-hidden="true" />
            <p className="conflict-empty__text">{t('conflictsEmpty')}</p>
            <Button variant="secondary" size="sm" onClick={() => setOpen(false)}>
              {t('close')}
            </Button>
          </div>
        ) : (
          <>
            {conflicts.length > 1 ? (
              <div className="conflict-tabs" role="tablist" aria-label={t('conflictsTitle')}>
                {conflicts.map((entry) => {
                  const active = entry.id === activeConflict.id;
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      className={`conflict-tab ${active ? 'conflict-tab--active' : ''}`.trim()}
                      onClick={() => setSelectedId(entry.id)}
                    >
                      <FileWarning size={13} aria-hidden="true" />
                      <span className="voice-meta">{entry.path}</span>
                    </button>
                  );
                })}
              </div>
            ) : null}

            <div className="conflict-body">
              <div className="conflict-path-bar">
                <FileWarning size={15} className="conflict-path-bar__icon" aria-hidden="true" />
                <span className="voice-meta conflict-path-bar__path" data-testid="conflict-active-path">
                  {activeConflict.path}
                </span>
              </div>

              <div className="conflict-diff" data-testid="conflict-diff-view">
                <section className="conflict-pane" aria-label={t('conflictsLocalVersion')}>
                  <div className="conflict-pane__head">
                    <span className="conflict-pane__title">{t('conflictsLocalVersion')}</span>
                    <span className="voice-meta conflict-pane__time">
                      {activeConflict.localUpdatedAt}
                    </span>
                  </div>
                  <div className="conflict-pane__code">
                    {diffLines.local.map((line) => (
                      <div
                        key={line.key}
                        className={`conflict-line ${line.changed ? 'conflict-line--local' : ''}`.trim()}
                      >
                        <span className="conflict-line__marker voice-meta" aria-hidden="true">
                          {line.changed ? '+' : ' '}
                        </span>
                        <span className="conflict-line__text">{line.text}</span>
                      </div>
                    ))}
                  </div>
                </section>

                <section className="conflict-pane" aria-label={t('conflictsRemoteVersion')}>
                  <div className="conflict-pane__head">
                    <span className="conflict-pane__title">{t('conflictsRemoteVersion')}</span>
                    <span className="voice-meta conflict-pane__time">
                      {activeConflict.remoteUpdatedAt}
                    </span>
                  </div>
                  <div className="conflict-pane__code">
                    {diffLines.remote.map((line) => (
                      <div
                        key={line.key}
                        className={`conflict-line ${line.changed ? 'conflict-line--remote' : ''}`.trim()}
                      >
                        <span className="conflict-line__marker voice-meta" aria-hidden="true">
                          {line.changed ? '~' : ' '}
                        </span>
                        <span className="conflict-line__text">{line.text}</span>
                      </div>
                    ))}
                  </div>
                </section>
              </div>

              {activeConflict.basePreview ? (
                <details className="conflict-base">
                  <summary className="conflict-base__summary">{t('conflictsBaseVersion')}</summary>
                  <pre className="conflict-base__pre voice-meta">{activeConflict.basePreview}</pre>
                </details>
              ) : null}
            </div>

            <footer className="conflict-footer">
              <Button
                variant="primary"
                disabled={resolving}
                onClick={() => void handleResolve('local')}
              >
                {t('conflictsKeepLocal')}
              </Button>
              <Button
                variant="secondary"
                disabled={resolving}
                onClick={() => void handleResolve('remote')}
              >
                {t('conflictsKeepRemote')}
              </Button>
              <Button
                variant="secondary"
                disabled={resolving}
                onClick={() => void handleResolve('both')}
              >
                {t('conflictsKeepBoth')}
              </Button>
            </footer>
          </>
        )}
      </div>
    </Modal>
  );
}
