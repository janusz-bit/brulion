import { X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { TasksTimeGroup, TasksTimeRange, TasksTimeSummaryResult } from '@/rpc';

export interface TasksTimeDialogProps {
  open: boolean;
  onClose: () => void;
  onFetchSummary: (
    range: TasksTimeRange,
    group: TasksTimeGroup,
  ) => Promise<TasksTimeSummaryResult | null>;
  onOpenTaskPage: (pageId: string) => void;
}

export function TasksTimeDialog({
  open,
  onClose,
  onFetchSummary,
  onOpenTaskPage,
}: TasksTimeDialogProps) {
  const { t } = useI18n();
  const [range, setRange] = useState<TasksTimeRange>('week');
  const [group, setGroup] = useState<TasksTimeGroup>('day');
  const [summary, setSummary] = useState<TasksTimeSummaryResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [fetchError, setFetchError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let active = true;
    setLoading(true);
    setFetchError(null);
    void onFetchSummary(range, group)
      .then((res) => {
        if (active) setSummary(res);
      })
      .catch((err) => {
        if (active) {
          setSummary(null);
          setFetchError(err instanceof Error ? err.message : String(err));
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [open, range, group, onFetchSummary]);

  const maxSeconds = summary?.rows.reduce((max, r) => Math.max(max, r.seconds), 0) ?? 0;

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('tasksTimeTitle')} className="b-modal--tasks-time">
      <div className="tasks-dialog" data-testid="tasks-time-dialog">
        <div className="suite-modal__header">
          <h2 className="suite-modal__title">{t('tasksTimeTitle')}</h2>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </div>

        <div className="suite-modal__body">
          <div className="tasks-time__controls">
            <SegmentedControl<TasksTimeRange>
              role="radiogroup"
              ariaLabel={t('tasksTimeTitle')}
              value={range}
              onChange={setRange}
              block
              testIdPrefix="tasks-time-range"
              options={[
                { value: 'today', label: t('tasksTimeRangeToday') },
                { value: 'week', label: t('tasksTimeRangeWeek') },
                { value: 'month', label: t('tasksTimeRangeMonth') },
                { value: 'all', label: t('tasksTimeRangeAll') },
              ]}
            />
            <SegmentedControl<TasksTimeGroup>
              role="radiogroup"
              ariaLabel={t('tasksFilterGroupBy')}
              value={group}
              onChange={setGroup}
              block
              testIdPrefix="tasks-time-group"
              options={[
                { value: 'day', label: t('tasksTimeGroupDays') },
                { value: 'page', label: t('tasksTimeGroupPages') },
                { value: 'tag', label: t('tasksTimeGroupTags') },
                { value: 'task', label: t('tasksTimeGroupTasks') },
              ]}
            />
          </div>

          <div className="tasks-time__total">
            <span className="suite-form__label">{t('tasksTimeTotal')}</span>
            <span className="suite-kpi__value voice-meta" data-testid="tasks-time-total">
              {summary?.totalLabel ?? t('tasksTimeZero')}
            </span>
          </div>

          {loading ? (
            <div className="shell-lazy-fallback">
              <Spinner size={18} label={t('loading')} />
            </div>
          ) : fetchError ? (
            <p className="suite-form__error" role="alert">
              {fetchError}
            </p>
          ) : !summary || summary.rows.length === 0 ? (
            <p className="suite-form__hint" data-testid="tasks-time-empty">
              {t('tasksTimeEmpty')}
            </p>
          ) : (
            <div className="tasks-time__list">
              {summary.rows.map((row) => {
                const pct =
                  summary.totalSeconds > 0
                    ? Math.round((row.seconds / summary.totalSeconds) * 100)
                    : 0;
                const widthPct = maxSeconds > 0 ? Math.round((row.seconds / maxSeconds) * 100) : 0;
                const isTaskLink = group === 'task' && Boolean(row.path);

                if (isTaskLink && row.path) {
                  const targetPath = row.path;
                  return (
                    <button
                      key={row.key}
                      type="button"
                      role="link"
                      className="tasks-time__row tasks-time__row--link"
                      data-testid={`tasks-time-row-${row.key}`}
                      aria-label={t('tasksTimeOpenTaskAria', { task: row.label })}
                      onClick={() => {
                        onOpenTaskPage(targetPath);
                        onClose();
                      }}
                    >
                      <div className="tasks-time__row-main">
                        <span className="tasks-time__row-label">{row.label}</span>
                        <div className="suite-meter" aria-hidden="true">
                          <div className="suite-meter__fill" style={{ width: `${widthPct}%` }} />
                        </div>
                      </div>
                      <div className="tasks-time__row-meta voice-meta">
                        <span>{row.duration}</span>
                        <span className="suite-form__hint">{pct}%</span>
                      </div>
                    </button>
                  );
                }

                return (
                  <div
                    key={row.key}
                    className="tasks-time__row"
                    data-testid={`tasks-time-row-${row.key}`}
                  >
                    <div className="tasks-time__row-main">
                      <span className="tasks-time__row-label">{row.label || '—'}</span>
                      <div className="suite-meter" aria-hidden="true">
                        <div className="suite-meter__fill" style={{ width: `${widthPct}%` }} />
                      </div>
                    </div>
                    <div className="tasks-time__row-meta voice-meta">
                      <span>{row.duration}</span>
                      <span className="suite-form__hint">{pct}%</span>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="suite-modal__footer">
          <Button variant="ghost" size="sm" data-testid="tasks-time-close" onClick={onClose}>
            {t('close')}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
