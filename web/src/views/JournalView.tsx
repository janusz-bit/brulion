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

function splitDayHeading(heading: string): { weekday: string; dateText: string } {
  const commaIdx = heading.indexOf(', ');
  if (commaIdx <= 0) {
    return { weekday: '', dateText: heading };
  }
  return {
    weekday: heading.slice(0, commaIdx).trim(),
    dateText: heading.slice(commaIdx + 2).trim(),
  };
}

function isYesterdayIso(dayDate: string, todayDate: string | undefined): boolean {
  if (!todayDate) return false;
  const dayMs = Date.parse(`${dayDate}T00:00:00Z`);
  const todayMs = Date.parse(`${todayDate}T00:00:00Z`);
  if (!Number.isFinite(dayMs) || !Number.isFinite(todayMs)) return false;
  return Math.round((todayMs - dayMs) / 86_400_000) === 1;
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
  // On phone (compact), keep the Daily Brief collapsed by default so journal notes start above the fold (v0.38.3).
  const [briefCollapsed, setBriefCollapsed] = useState(() => compact);

  useEffect(() => {
    setBriefCollapsed(compact);
  }, [compact]);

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
  const hasDailyBriefItems =
    overdueCount > 0 || nextAlarm !== null || hasAgentActivity || habits.length > 0;
  const showDailyBrief = todaySummary !== null || hasDailyBriefItems;

  const todayIso = days.find((d) => d.isToday)?.date;
  const completedHabitsCount = habits.filter((h) => h.completedToday).length;
  const daysWithNotesLabel =
    totalDaysWithNotes === 1
      ? t('daysWithNotesOne')
      : t('daysWithNotes', { count: totalDaysWithNotes });

  const canvasClass = [
    'note-canvas',
    compact ? 'note-canvas--mobile' : '',
    focusMode ? 'note-canvas--focus' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={canvasClass} data-testid="journal-view">
      {compact ? (
        <div className="journal-mobile-meta" data-testid="journal-mobile-meta">
          <span className="journal-mobile-meta__count">{daysWithNotesLabel}</span>
          <button
            type="button"
            className="journal-mobile-meta__jump"
            onClick={() => void navigate({ destination: 'calendar' })}
          >
            <BrulionIcon name="calendar-days" size={14} />
            <span>{t('goToDay')}</span>
          </button>
        </div>
      ) : null}

      <form
        className={`quick-capture ${compact ? 'quick-capture--compact' : ''}`.trim()}
        onSubmit={(e) => void handleCapture(e)}
      >
        <input
          type="text"
          className="b-field"
          placeholder={compact ? t('mobileQuickCaptureHint') : t('quickCapturePlaceholder')}
          aria-label={t('quickCapturePlaceholder')}
          value={captureText}
          onChange={(e) => setCaptureText(e.target.value)}
        />
        {compact ? (
          <button
            type="submit"
            className="quick-capture__icon-submit"
            aria-label={t('quickCaptureButton')}
            title={t('quickCaptureButton')}
          >
            <BrulionIcon name="plus" size={17} />
          </button>
        ) : (
          <Button type="submit" variant="primary" icon={<BrulionIcon name="plus" size={16} />}>
            {t('quickCaptureButton')}
          </Button>
        )}
      </form>

      {periodicNotes ? (
        compact ? (
          <section
            className="periodic-strip periodic-strip--compact"
            data-testid="periodic-notes-strip"
            aria-label={t('lifecyclePeriodicTitle')}
          >
            <div className="periodic-strip__chips" data-testid="periodic-existing-list">
              <button
                type="button"
                className="periodic-chip"
                data-testid="periodic-open-weekly-btn"
                onClick={() => void openPeriodicNote('weekly')}
              >
                <BrulionIcon name="calendar" size={13} />
                <span>{t('lifecyclePeriodicThisWeek')}</span>
              </button>
              <button
                type="button"
                className="periodic-chip"
                data-testid="periodic-open-monthly-btn"
                onClick={() => void openPeriodicNote('monthly')}
              >
                <BrulionIcon name="calendar-days" size={13} />
                <span>{t('lifecyclePeriodicThisMonth')}</span>
              </button>
              {periodicNotes.weekly.slice(0, 2).map((note) => (
                <button
                  key={note.path}
                  type="button"
                  className="periodic-chip"
                  onClick={() =>
                    note.pageId
                      ? void openPage(note.pageId, {
                          title: t('navJournal'),
                          target: { destination: 'journal' },
                        })
                      : void openPeriodicNote('weekly', note.date)
                  }
                >
                  <span>{note.label}</span>
                </button>
              ))}
              {periodicNotes.monthly.slice(0, 2).map((note) => (
                <button
                  key={note.path}
                  type="button"
                  className="periodic-chip"
                  onClick={() =>
                    note.pageId
                      ? void openPage(note.pageId, {
                          title: t('navJournal'),
                          target: { destination: 'journal' },
                        })
                      : void openPeriodicNote('monthly', note.date)
                  }
                >
                  <span>{note.label}</span>
                </button>
              ))}
            </div>
          </section>
        ) : (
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
        )
      ) : null}

      {days.map((day) => {
        const { weekday, dateText } = splitDayHeading(day.heading);
        const isYesterday = !day.isToday && isYesterdayIso(day.date, todayIso);
        const relative = day.isToday
          ? t('todayLabel')
          : isYesterday
            ? t('yesterdayLabel')
            : '';
        const eyebrow = [relative, weekday].filter(Boolean).join(' · ');

        return (
          <section key={day.date} className="journal-day" aria-label={day.heading}>
            <div className="journal-day__head">
              {compact ? (
                <div className="journal-day__mobile-row">
                  <div className="journal-day__mobile-titles">
                    {eyebrow ? (
                      <div
                        className={`journal-day__eyebrow ${day.isToday ? 'journal-day__eyebrow--today' : ''}`.trim()}
                      >
                        {eyebrow}
                      </div>
                    ) : null}
                    <h1 className={`day-heading ${day.isToday ? '' : 'day-heading--older'}`.trim()}>
                      {dateText}
                    </h1>
                  </div>
                  <button
                    type="button"
                    className="journal-day__open-btn"
                    aria-label={t('openAsPage')}
                    title={t('openAsPage')}
                    onClick={() =>
                      void openPage(day.pageId, {
                        title: t('navJournal'),
                        target: { destination: 'journal' },
                      })
                    }
                  >
                    <BrulionIcon name="external-link" size={16} />
                  </button>
                </div>
              ) : (
                <h1 className={`day-heading ${day.isToday ? '' : 'day-heading--older'}`.trim()}>
                  {day.heading}
                </h1>
              )}

              {day.isToday && showDailyBrief ? (
                <div
                  className={`daily-brief today-strip ${briefCollapsed || !hasDailyBriefItems ? 'daily-brief--collapsed' : ''}`.trim()}
                  data-testid="today-summary-strip"
                >
                  <button
                    type="button"
                    className="daily-brief__toggle"
                    data-testid="daily-brief-toggle"
                    aria-expanded={!briefCollapsed && hasDailyBriefItems}
                    aria-label={t('dailyBriefToggleAria')}
                    onClick={() => {
                      if (hasDailyBriefItems) {
                        setBriefCollapsed((prev) => !prev);
                      }
                    }}
                  >
                    {hasDailyBriefItems ? (
                      <BrulionIcon
                        name={briefCollapsed ? 'chevron-right-bold' : 'chevron-down'}
                        size={13}
                      />
                    ) : null}
                    <span className="today-badge">{t('todayLabel')}</span>
                    {briefCollapsed && hasDailyBriefItems ? (
                      <span className="daily-brief__compact-summary voice-meta">
                        {overdueCount > 0 ? (
                          <span className="daily-brief__mini daily-brief__mini--overdue">
                            {overdueCount}
                          </span>
                        ) : null}
                        {nextAlarm ? (
                          <span className="daily-brief__mini daily-brief__mini--reminder">
                            <BrulionIcon name="alarm-clock" size={12} />
                            {nextAlarm.time}
                          </span>
                        ) : null}
                        {hasAgentActivity ? (
                          <span className="daily-brief__mini daily-brief__mini--agent">
                            <BrulionIcon name="sparkles" size={12} />
                            {activeWaitingAgents || runningAgentsCount}
                          </span>
                        ) : null}
                        {habits.length > 0 ? (
                          <span className="daily-brief__mini">
                            <BrulionIcon name="flame" size={12} />
                            {completedHabitsCount}/{habits.length}
                          </span>
                        ) : null}
                      </span>
                    ) : null}
                  </button>

                  {!briefCollapsed && hasDailyBriefItems ? (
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
        );
      })}

      {!compact ? (
        <div className="journal-footer-row">
          <Button
            variant="secondary"
            size="sm"
            icon={<BrulionIcon name="calendar-days" size={14} />}
            onClick={() => void navigate({ destination: 'calendar' })}
          >
            {t('goToDay')}
          </Button>
          <span className="voice-meta journal-footer-row__meta">{daysWithNotesLabel}</span>
        </div>
      ) : null}
    </div>
  );
}
