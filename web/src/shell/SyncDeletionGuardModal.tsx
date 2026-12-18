import { CloudOff, MonitorDown, ShieldAlert, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

type DirectionFilter = 'all' | 'local' | 'remote';

const ARM_DELAY_MS = 1500;
const MAX_VISIBLE_ROWS = 300;

export function SyncDeletionGuardModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.syncDeletionGuardOpen);
  const pendingDeletions = useAppStore((s) => s.syncPendingDeletions);
  const totalPages = useAppStore((s) => s.tree?.totalPages ?? 0);
  const setOpen = useAppStore((s) => s.setSyncDeletionGuardOpen);
  const resolveGuard = useAppStore((s) => s.resolveSyncDeletionGuard);

  const [filterText, setFilterText] = useState('');
  const [direction, setDirection] = useState<DirectionFilter>('all');
  const [confirmStep, setConfirmStep] = useState(false);
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);

  const keepBtnRef = useRef<HTMLButtonElement | null>(null);
  const backBtnRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (!open) {
      setConfirmStep(false);
      setArmed(false);
      setFilterText('');
      setDirection('all');
      return;
    }
    const raf = window.requestAnimationFrame(() => {
      keepBtnRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open]);

  useEffect(() => {
    if (!confirmStep) {
      setArmed(false);
      return;
    }
    backBtnRef.current?.focus();
    const timer = window.setTimeout(() => {
      setArmed(true);
    }, ARM_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [confirmStep]);

  const counts = useMemo(() => {
    let local = 0;
    let remote = 0;
    for (const item of pendingDeletions) {
      if (item.direction === 'remote') remote += 1;
      else local += 1;
    }
    return { local, remote, total: pendingDeletions.length };
  }, [pendingDeletions]);

  const filtered = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    return pendingDeletions.filter((item) => {
      if (direction !== 'all' && item.direction !== direction) return false;
      if (q && !item.path.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [pendingDeletions, filterText, direction]);

  const visibleItems = useMemo(() => filtered.slice(0, MAX_VISIBLE_ROWS), [filtered]);
  const denominator = Math.max(totalPages, counts.total, 1);
  const percent = Math.min(100, Math.round((counts.total / denominator) * 100));

  const handleClose = () => {
    if (busy) return;
    setOpen(false);
  };

  const handleAction = async (decision: 'allow' | 'keep' | 'cancel') => {
    if (busy) return;
    setBusy(true);
    try {
      await resolveGuard(decision);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={handleClose}
      ariaLabel={t('settingsSyncGuardTitle')}
      role="alertdialog"
      className="b-modal--wide sync-guard"
    >
      <div className="sync-guard" data-testid="sync-deletion-guard-modal">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <ShieldAlert size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('settingsSyncGuardTitle')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            disabled={busy}
            onClick={handleClose}
          />
        </header>

        <div className="sync-guard__body">
          <div className="sync-guard__summary">
            <p className="sync-guard__summary-text">
              <strong>
                {t('settingsSyncGuardSummary', {
                  count: counts.total,
                  total: denominator,
                  percent,
                })}
              </strong>{' '}
              {t('settingsSyncGuardNothingDeleted')}
            </p>
            <div className="sync-guard__stats">
              <div className="sync-guard__stat" data-testid="sync-guard-count-local">
                <span className="sync-guard__stat-value">{counts.local}</span>
                <span className="sync-guard__stat-label">{t('settingsSyncGuardCountLocal')}</span>
              </div>
              <div className="sync-guard__stat" data-testid="sync-guard-count-remote">
                <span className="sync-guard__stat-value">{counts.remote}</span>
                <span className="sync-guard__stat-label">{t('settingsSyncGuardCountRemote')}</span>
              </div>
            </div>
          </div>

          <div className="sync-guard__filters">
            <input
              type="search"
              className="b-field"
              data-testid="sync-guard-filter-input"
              value={filterText}
              onChange={(e) => setFilterText(e.target.value)}
              placeholder={t('settingsSyncGuardFilterPlaceholder')}
              aria-label={t('settingsSyncGuardFilterPlaceholder')}
            />
            <SegmentedControl<DirectionFilter>
              data-testid="sync-guard-direction-filter"
              ariaLabel={t('settingsSyncGuardFilterAll')}
              value={direction}
              onChange={setDirection}
              options={[
                { value: 'all', label: t('settingsSyncGuardFilterAll') },
                { value: 'local', label: t('settingsSyncGuardFilterLocal') },
                { value: 'remote', label: t('settingsSyncGuardFilterRemote') },
              ]}
            />
          </div>

          <div className="sync-guard__list" role="list" data-testid="sync-guard-file-list">
            {visibleItems.length === 0 ? (
              <div className="sync-guard__row">
                <span className="settings-field-desc">{t('settingsSyncGuardNoMatch')}</span>
              </div>
            ) : (
              visibleItems.map((item) => (
                <div
                  key={`${item.direction}:${item.path}`}
                  role="listitem"
                  className="sync-guard__row"
                >
                  <span
                    className={`sync-guard__dir sync-guard__dir--${item.direction}`}
                  >
                    {item.direction === 'remote' ? (
                      <CloudOff size={13} aria-hidden="true" />
                    ) : (
                      <MonitorDown size={13} aria-hidden="true" />
                    )}
                    <span>
                      {item.direction === 'remote'
                        ? t('settingsSyncGuardDirRemote')
                        : t('settingsSyncGuardDirLocal')}
                    </span>
                  </span>
                  <span className="voice-meta sync-guard__path" title={item.path}>
                    {item.path}
                  </span>
                </div>
              ))
            )}
          </div>

          <div className="voice-meta" data-testid="sync-guard-shown-count">
            {t('settingsSyncGuardShown', {
              shown: visibleItems.length,
              total: filtered.length,
            })}
          </div>
        </div>

        <footer className="sync-guard__footer-wrap">
          {confirmStep ? (
            <div
              className="sync-guard__confirm"
              role="alert"
              data-testid="sync-guard-confirm-row"
            >
              <span>{t('settingsSyncGuardConfirmText', { count: counts.total })}</span>
              <div className="sync-guard__confirm-actions">
                <Button
                  ref={backBtnRef}
                  variant="secondary"
                  size="sm"
                  disabled={busy}
                  data-testid="sync-guard-allow-back-btn"
                  onClick={() => setConfirmStep(false)}
                >
                  {t('settingsSyncGuardConfirmBack')}
                </Button>
                <Button
                  variant="danger"
                  size="sm"
                  className="b-btn--danger-solid"
                  disabled={busy || !armed}
                  data-armed={armed ? 'true' : 'false'}
                  data-testid="sync-guard-allow-confirm-btn"
                  onClick={() => void handleAction('allow')}
                >
                  {t('settingsSyncGuardConfirmYes', { count: counts.total })}
                </Button>
              </div>
            </div>
          ) : (
            <>
              <div className="sync-guard__footer">
                <Button
                  variant="danger"
                  size="sm"
                  disabled={busy}
                  data-testid="sync-guard-allow-btn"
                  onClick={() => setConfirmStep(true)}
                >
                  {t('settingsSyncGuardAllow')}
                </Button>
                <span className="sync-guard__footer-spacer" aria-hidden="true" />
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busy}
                  data-testid="sync-guard-cancel-btn"
                  onClick={() => void handleAction('cancel')}
                >
                  {t('settingsSyncGuardCancel')}
                </Button>
                <Button
                  ref={keepBtnRef}
                  variant="primary"
                  size="sm"
                  disabled={busy}
                  data-testid="sync-guard-keep-btn"
                  onClick={() => void handleAction('keep')}
                >
                  {t('settingsSyncGuardKeep')}
                </Button>
              </div>
              <span className="settings-field-desc">{t('settingsSyncGuardKeepHint')}</span>
            </>
          )}
        </footer>
      </div>
    </Modal>
  );
}
