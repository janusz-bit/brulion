import { useEffect, useState, type FormEvent } from 'react';
import { Badge, BrulionIcon, Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { MarginTick } from '@/rpc';
import { BlockOutliner } from '@/shell/BlockOutliner';
import { foldText } from '@/shell/fuzzy';
import { useAppStore } from '@/store/appStore';

export interface JournalViewProps {
  compact?: boolean;
  focusMode?: boolean;
}

export function JournalView({ compact = false, focusMode = false }: JournalViewProps) {
  const { t } = useI18n();
  const days = useAppStore((s) => s.journalDays);
  const totalDaysWithNotes = useAppStore((s) => s.totalDaysWithNotes);
  const todaySummary = useAppStore((s) => s.todaySummary);
  const taskCounts = useAppStore((s) => s.taskCounts);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const waitingAgentsCount = useAppStore((s) => s.waitingAgentsCount);
  const runningAgentsCount = useAppStore((s) => s.runningAgentsCount);
  const habits = useAppStore((s) => s.habits);
  const habitsToday = useAppStore((s) => s.habitsToday);
  const periodicNotes = useAppStore((s) => s.periodicNotes);
  const tree = useAppStore((s) => s.tree);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const toggleHabit = useAppStore((s) => s.toggleHabit);
  const loadPeriodicNotes = useAppStore((s) => s.loadPeriodicNotes);
  const openPeriodicNote = useAppStore((s) => s.openPeriodicNote);

  const [captureText, setCaptureText] = useState('');
  const [briefCollapsed, setBriefCollapsed] = useState(false);

  useEffect(() => {
    if (!periodicNotes) {
      void loadPeriodicNotes();
    }
  }, [periodicNotes, loadPeriodicNotes]);

  const handleCapture = async (event: FormEvent) => {
    event.preventDefault();
    if (!captureText.trim()) return;
    await captureToToday(captureText);
    setCaptureText('');
  };

  const openLinkedTitle = (title: string, originHeading: string, originPageId: string) => {
    const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
    const target = allPages.find((p) => foldText(p.title) === foldText(title));
    if (target) {
      void openPage(target.id, {
        title: originHeading,
        target: { destination: 'journal', pageId: originPageId },
        fromLink: true,
      });
    }
  };

  const handleTickClick = (tick: MarginTick) => {
    if (tick.kind === 'overdue') {
      void navigate({ destination: 'tasks' });
    } else if (tick.kind === 'reminder') {
      void navigate({ destination: 'calendar' });
    } else if (tick.kind === 'agent') {
      void navigate({ destination: 'agents', threadId: tick.targetId });
    }
  };

  const overdueCount = Math.max(todaySummary?.overdueCount ?? 0, taskCounts.overdue);
  const nextAlarm = todaySummary?.nextAlarm ?? upcomingReminder;
  const activeWaitingAgents = Math.max(
    todaySummary?.waitingAgentsCount ?? 0,
    waitingAgentsCount,
  );
  const hasAgentActivity = activeWaitingAgents > 0 || runningAgentsCount > 0;
  const showDailyBrief =
    todaySummary !== null ||
    overdueCount > 0 ||
    nextAlarm !== null ||
    hasAgentActivity ||
    habits.length > 0;

  const canvasClass = [
    'note-canvas',
    compact ? 'note-canvas--mobile' : '',
    focusMode ? 'note-canvas--focus' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={canvasClass} data-testid="journal-view">
      <form className="quick-capture" onSubmit={(e) => void handleCapture(e)}>
        <input
          type="text"
          className="b-field"
          placeholder={t('quickCapturePlaceholder')}
          aria-label={t('quickCapturePlaceholder')}
          value={captureText}
          onChange={(e) => setCaptureText(e.target.value)}
        />
        <Button type="submit" variant="primary" icon={<BrulionIcon name="plus" size={16} />}>
          {t('quickCaptureButton')}
        </Button>
      </form>

      {periodicNotes ? (
        <section
          className="periodic-strip"
          data-testid="periodic-notes-strip"
          aria-label={t('lifecyclePeriodicTitle')}
        >
          <div className="periodic-strip__cards">
            <button
              type="button"
              className="periodic-card"
              data-testid="periodic-open-weekly-btn"
              onClick={() => void openPeriodicNote('weekly')}
            >
              <span className="periodic-card__head">
                <BrulionIcon name="calendar" size={15} />
                <strong>{t('lifecyclePeriodicThisWeek')}</strong>
                <Badge kind={periodicNotes.currentWeekly.exists ? 'success' : 'neutral'}>
                  {periodicNotes.currentWeekly.exists
                    ? t('lifecyclePeriodicOpenAction')
                    : t('lifecyclePeriodicCreateAction')}
                </Badge>
              </span>
              <span className="periodic-card__label voice-meta">
                {periodicNotes.currentWeekly.label}
              </span>
            </button>

            <button
              type="button"
              className="periodic-card"
              data-testid="periodic-open-monthly-btn"
              onClick={() => void openPeriodicNote('monthly')}
            >
              <span className="periodic-card__head">
                <BrulionIcon name="calendar-days" size={15} />
                <strong>{t('lifecyclePeriodicThisMonth')}</strong>
                <Badge kind={periodicNotes.currentMonthly.exists ? 'success' : 'neutral'}>
                  {periodicNotes.currentMonthly.exists
                    ? t('lifecyclePeriodicOpenAction')
                    : t('lifecyclePeriodicCreateAction')}
                </Badge>
              </span>
              <span className="periodic-card__label voice-meta">
                {periodicNotes.currentMonthly.label}
              </span>
            </button>
          </div>

          {periodicNotes.weekly.length > 0 || periodicNotes.monthly.length > 0 ? (
            <div className="periodic-strip__existing" data-testid="periodic-existing-list">
              {periodicNotes.weekly.slice(0, 4).map((note) => (
                <Chip
                  key={note.path}
                  onClick={() =>
                    note.pageId
                      ? void openPage(note.pageId, {
                          title: t('navJournal'),
                          target: { destination: 'journal' },
                        })
                      : void openPeriodicNote('weekly', note.date)
                  }
                >
                  {note.label}
                </Chip>
              ))}
              {periodicNotes.monthly.slice(0, 4).map((note) => (
                <Chip
                  key={note.path}
                  onClick={() =>
                    note.pageId
                      ? void openPage(note.pageId, {
                          title: t('navJournal'),
                          target: { destination: 'journal' },
                        })
                      : void openPeriodicNote('monthly', note.date)
                  }
                >
                  {note.label}
                </Chip>
              ))}
            </div>
          ) : null}
        </section>
      ) : null}

      {days.map((day) => (
        <section key={day.date} className="journal-day" aria-label={day.heading}>
          <div className="journal-day__head">
            <h1 className={`day-heading ${day.isToday ? '' : 'day-heading--older'}`.trim()}>
              {day.heading}
            </h1>

            {day.isToday && showDailyBrief ? (
              <div
                className={`daily-brief today-strip ${briefCollapsed ? 'daily-brief--collapsed' : ''}`.trim()}
                data-testid="today-summary-strip"
              >
                <button
                  type="button"
                  className="daily-brief__toggle"
                  data-testid="daily-brief-toggle"
                  aria-expanded={!briefCollapsed}
                  aria-label={t('dailyBriefToggleAria')}
                  onClick={() => setBriefCollapsed((prev) => !prev)}
                >
                  <BrulionIcon
                    name={briefCollapsed ? 'chevron-right-bold' : 'chevron-down'}
                    size={13}
                  />
                  <span className="today-badge">{t('todayLabel')}</span>
                </button>

                {!briefCollapsed ? (
                  <div className="daily-brief__items" data-testid="daily-brief-items">
                    {overdueCount > 0 ? (
                      <button
                        type="button"
                        className="daily-brief__pill daily-brief__pill--overdue"
                        data-testid="daily-brief-overdue"
                        onClick={() => void navigate({ destination: 'tasks' })}
                      >
                        <BrulionIcon name="circle-alert" size={14} />
                        <span className="voice-meta">
                          {t('todayOverdueSummary', { count: overdueCount })}
                        </span>
                      </button>
                    ) : null}

                    {nextAlarm ? (
                      <button
                        type="button"
                        className="daily-brief__pill daily-brief__pill--reminder"
                        data-testid="daily-brief-reminder"
                        onClick={() => void navigate({ destination: 'calendar' })}
                      >
                        <BrulionIcon name="alarm-clock" size={14} />
                        <span className="voice-meta">{nextAlarm.time}</span>
                        <span>{nextAlarm.title}</span>
                      </button>
                    ) : null}

                    {hasAgentActivity ? (
                      <button
                        type="button"
                        className="daily-brief__pill daily-brief__pill--agent"
                        data-testid="daily-brief-agent"
                        onClick={() => void navigate({ destination: 'agents' })}
                      >
                        <BrulionIcon name="sparkles" size={14} />
                        <span>
                          {activeWaitingAgents > 0
                            ? t('todayAgentsWaiting', { count: activeWaitingAgents })
                            : t('statusAgentRunning', { count: runningAgentsCount })}
                        </span>
                      </button>
                    ) : null}

                    {habits.length > 0 ? (
                      <>
                        {overdueCount > 0 || nextAlarm !== null || hasAgentActivity ? (
                          <span className="daily-brief__divider" aria-hidden="true" />
                        ) : null}
                        {habits.map((habit) => (
                          <button
                            key={habit.id}
                            type="button"
                            className={`daily-brief__habit ${habit.completedToday ? 'daily-brief__habit--done' : ''}`.trim()}
                            data-testid={`daily-brief-habit-${habit.id}`}
                            aria-pressed={habit.completedToday}
                            onClick={() => void toggleHabit(habit.id, habitsToday)}
                          >
                            <BrulionIcon
                              name={habit.completedToday ? 'check' : 'flame'}
                              size={13}
                            />
                            <span>{habit.name}</span>
                          </button>
                        ))}
                      </>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>

          <BlockOutliner
            pageId={day.pageId}
            pageTitle={day.heading}
            blocks={day.blocks}
            onOpenLink={(title) => openLinkedTitle(title, day.heading, day.pageId)}
            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
            onClickTick={handleTickClick}
          />
        </section>
      ))}

      <div className="journal-footer-row">
        <Button
          variant="secondary"
          size="sm"
          icon={<BrulionIcon name="calendar-days" size={14} />}
          onClick={() => void navigate({ destination: 'calendar' })}
        >
          {t('goToDay')}
        </Button>
        <span className="voice-meta journal-footer-row__meta">
          {t('daysWithNotes', { count: totalDaysWithNotes })}
        </span>
      </div>
    </div>
  );
}
