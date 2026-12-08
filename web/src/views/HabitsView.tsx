import { Check, Flame, Plus } from 'lucide-react';
import { useMemo } from 'react';
import { Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

function dateForDayIndex(todayIso: string, index: number, totalDays: number): string {
  const baseMs = Date.parse(`${todayIso}T00:00:00Z`);
  if (Number.isNaN(baseMs)) return todayIso;
  const offset = totalDays - 1 - index;
  const d = new Date(baseMs - offset * 86_400_000);
  return d.toISOString().slice(0, 10);
}

export function HabitsView() {
  const { t } = useI18n();
  const habits = useAppStore((s) => s.habits);
  const today = useAppStore((s) => s.habitsToday);
  const toggleHabit = useAppStore((s) => s.toggleHabit);
  const navigate = useAppStore((s) => s.navigate);

  const stats = useMemo(() => {
    const doneToday = habits.filter((h) => h.completedToday).length;
    const bestStreak = habits.reduce((max, h) => Math.max(max, h.streak), 0);
    const weeklyPct =
      habits.length === 0
        ? 0
        : Math.round(
            (habits.reduce((acc, h) => {
              const last7 = h.last14Days.slice(-7).filter(Boolean).length;
              return acc + Math.min(1, last7 / Math.max(1, h.targetPerWeek));
            }, 0) /
              habits.length) *
              100,
          );
    return { doneToday, bestStreak, weeklyPct };
  }, [habits]);

  return (
    <div className="view-container view-container--wide" data-testid="habits-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navHabits')}</h1>
          <p className="view-subtitle">{t('habitsSubtitle')}</p>
        </div>
        <div className="habits-header-meta">
          <span className="voice-meta view-count-summary">{today}</span>
          <Chip kind={stats.doneToday === habits.length && habits.length > 0 ? 'done' : 'accent'}>
            <span className="voice-meta" data-testid="habits-today-summary">
              {t('habitsCompletedSummary', { done: stats.doneToday, total: habits.length })}
            </span>
          </Chip>
        </div>
      </header>

      <div className="habits-kpi-strip" data-testid="habits-kpi-strip">
        <div className="habits-kpi">
          <span className="habits-kpi__label">{t('habitsStatToday')}</span>
          <span className="habits-kpi__value voice-meta">
            {stats.doneToday}/{habits.length}
          </span>
        </div>
        <div className="habits-kpi">
          <span className="habits-kpi__label">{t('habitsStatBestStreak')}</span>
          <span className="habits-kpi__value voice-meta">
            {t('habitsStreakDays', { count: stats.bestStreak })}
          </span>
        </div>
        <div className="habits-kpi">
          <span className="habits-kpi__label">{t('habitsStatWeeklyAvg')}</span>
          <span className="habits-kpi__value voice-meta">{stats.weeklyPct}%</span>
        </div>
      </div>

      {habits.length === 0 ? (
        <div className="habits-empty-wrap" data-testid="habits-empty-state">
          <EmptyState message={t('habitsEmpty')} />
          <Button
            type="button"
            variant="primary"
            size="sm"
            data-testid="habits-empty-add-btn"
            icon={<Plus size={15} />}
            onClick={() => void navigate({ destination: 'journal' })}
          >
            {t('habitsAddFirstBtn')}
          </Button>
        </div>
      ) : (
        <div className="habits-table" data-testid="habits-list" role="region" aria-label={t('navHabits')}>
          <div className="habits-table__head" aria-hidden="true">
            <span>{t('habitsColHabit')}</span>
            <span>{t('habitsColHeatmap')}</span>
            <span>{t('habitsColWeekly')}</span>
            <span>{t('habitsColStreak')}</span>
          </div>

          {habits.map((habit, index) => {
            const last7Done = habit.last14Days.slice(-7).filter(Boolean).length;
            const weeklyRatio = Math.min(100, Math.round((last7Done / Math.max(1, habit.targetPerWeek)) * 100));

            return (
              <div key={habit.id} data-habit-id={habit.id}>
                {index > 0 ? <div className="sheet-divider" /> : null}
                <div className="habit-row">
                  <div className="habit-row__name-cell">
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={habit.completedToday}
                      aria-label={habit.name}
                      className="task-check-btn"
                      onClick={() => void toggleHabit(habit.id)}
                    >
                      <span
                        className={`task-box ${habit.completedToday ? 'task-box--done' : ''}`.trim()}
                      >
                        {habit.completedToday ? <Check size={12} strokeWidth={2.5} /> : null}
                      </span>
                    </button>
                    <button
                      type="button"
                      className={`habit-row__title ${habit.completedToday ? 'habit-row__title--done' : ''}`.trim()}
                      onClick={() => void toggleHabit(habit.id)}
                    >
                      {habit.name}
                    </button>
                  </div>

                  <div
                    className="habit-heatmap"
                    data-testid={`habit-heatmap-${habit.id}`}
                    role="group"
                    aria-label={`${habit.name} — ${t('habitsColHeatmap')}`}
                  >
                    {habit.last14Days.map((done, dayIdx) => {
                      const iso = dateForDayIndex(today, dayIdx, habit.last14Days.length);
                      const isToday = dayIdx === habit.last14Days.length - 1;
                      const label = t('habitsToggleDayAria', {
                        name: habit.name,
                        date: iso,
                        status: done ? t('habitsStatusDone') : t('habitsStatusMissed'),
                      });
                      return (
                        <button
                          key={iso}
                          type="button"
                          className={`habit-heatmap__dot ${
                            done
                              ? isToday
                                ? 'habit-heatmap__dot--today'
                                : 'habit-heatmap__dot--done'
                              : isToday
                                ? 'habit-heatmap__dot--today-empty'
                                : ''
                          }`.trim()}
                          title={label}
                          aria-label={label}
                          aria-pressed={done}
                          onClick={() => void toggleHabit(habit.id, iso)}
                        />
                      );
                    })}
                  </div>

                  <div className="habit-row__weekly">
                    <div className="habit-weekly-bar" aria-hidden="true">
                      <div
                        className={`habit-weekly-bar__fill ${last7Done >= habit.targetPerWeek ? 'habit-weekly-bar__fill--met' : ''}`.trim()}
                        style={{ width: `${weeklyRatio}%` }}
                      />
                    </div>
                    <span className="voice-meta habit-row__weekly-text">
                      {t('habitsWeeklyProgress', { done: last7Done, target: habit.targetPerWeek })}
                    </span>
                  </div>

                  <div className="habit-row__streak">
                    <Chip
                      kind={habit.completedToday && habit.streak > 0 ? 'accent' : 'neutral'}
                      icon={<Flame size={12} />}
                    >
                      <span className="voice-meta" data-testid={`habit-streak-${habit.id}`}>
                        {t('habitsStreakDays', { count: habit.streak })}
                      </span>
                    </Chip>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
