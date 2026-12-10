import {
  Bell,
  Calendar,
  ChevronDown,
  ChevronRight,
  Clock,
  X,
} from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, BrulionIcon, Button, Chip, Modal } from '@/components';
import { pluralizePolish } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type { MarginTick, UiLanguage } from '@/rpc';
import { BlockOutliner } from '@/shell/BlockOutliner';
import { foldText } from '@/shell/fuzzy';
import { markdownToPreviewText } from '@/shell/plainText';
import { useAppStore } from '@/store/appStore';
import { useJournalRichBlocks } from './journalRichBlocks';

/** Plural category of `count` for the UI language (Polish has a separate "few" form). */
function pluralSuffix(language: UiLanguage, count: number): 'One' | 'Few' | 'Many' {
  if (language !== 'pl') return Math.abs(Math.trunc(count)) === 1 ? 'One' : 'Many';
  const form = pluralizePolish(count, 'One', 'Few', 'Many');
  return form === 'One' ? 'One' : form === 'Few' ? 'Few' : 'Many';
}

function shiftIsoDate(baseIso: string, daysDelta: number): string {
  const d = new Date(`${baseIso}T12:00:00Z`);
  if (!Number.isFinite(d.getTime())) return baseIso;
  d.setUTCDate(d.getUTCDate() + daysDelta);
  return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}-${String(d.getUTCDate()).padStart(2, '0')}`;
}

function shiftIsoMonths(baseIso: string, monthsDelta: number): string {
  const d = new Date(`${baseIso}T12:00:00Z`);
  if (!Number.isFinite(d.getTime())) return baseIso;
  d.setUTCMonth(d.getUTCMonth() + monthsDelta);
  return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}-${String(d.getUTCDate()).padStart(2, '0')}`;
}

function shiftIsoYears(baseIso: string, yearsDelta: number): string {
  const d = new Date(`${baseIso}T12:00:00Z`);
  if (!Number.isFinite(d.getTime())) return baseIso;
  d.setUTCFullYear(d.getUTCFullYear() + yearsDelta);
  return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}-${String(d.getUTCDate()).padStart(2, '0')}`;
}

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
  const vaultPath = useAppStore((s) => s.vaultPath);
  const language = useAppStore((s) => s.language);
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
  const journalDayContext = useAppStore((s) => s.journalDayContext);
  const tree = useAppStore((s) => s.tree);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const navigate = useAppStore((s) => s.navigate);
  const toggleHabit = useAppStore((s) => s.toggleHabit);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const loadPeriodicNotes = useAppStore((s) => s.loadPeriodicNotes);
  const openPeriodicNote = useAppStore((s) => s.openPeriodicNote);
  const loadJournalDayContext = useAppStore((s) => s.loadJournalDayContext);
  const parseNaturalDate = useAppStore((s) => s.parseNaturalDate);
  const chatSidePaneOpen = useAppStore((s) => s.chatSidePaneOpen);
  const toggleChatSidePane = useAppStore((s) => s.toggleChatSidePane);
  const fetchPageRichBlocks = useAppStore((s) => s.fetchPageRichBlocks);
  const dayRichBlocks = useJournalRichBlocks(days, fetchPageRichBlocks);

  const [captureText, setCaptureText] = useState('');
  // On phone (compact), keep the Daily Brief collapsed by default so journal notes start above the fold (v0.38.3).
  const [briefCollapsed, setBriefCollapsed] = useState(() => compact);
  const [missedReviewOpen, setMissedReviewOpen] = useState(false);
  const [dismissedMissedIds, setDismissedMissedIds] = useState<Set<string>>(() => new Set());
  const [missedBannerDismissed, setMissedBannerDismissed] = useState(false);
  const [dayPlanOpen, setDayPlanOpen] = useState(true);
  const [dayTasksOpen, setDayTasksOpen] = useState(true);
  const [dayTasksShowAll, setDayTasksShowAll] = useState(false);
  const [yearAgoOpen, setYearAgoOpen] = useState(() => {
    try {
      return window.localStorage.getItem('brulion.journalYearAgoOpen') === 'true';
    } catch {
      return false;
    }
  });
  const [jumpOpen, setJumpOpen] = useState(false);
  const [jumpDate, setJumpDate] = useState('');
  const [jumpText, setJumpText] = useState('');
  const [jumpPreview, setJumpPreview] = useState<{ iso: string | null; error: boolean }>({
    iso: null,
    error: false,
  });

  useEffect(() => {
    setBriefCollapsed(compact);
  }, [compact]);

  useEffect(() => {
    if (!vaultPath) return;
    void loadPeriodicNotes();
  }, [vaultPath, language, loadPeriodicNotes]);

  const todayIso = days.find((d) => d.isToday)?.date;

  useEffect(() => {
    if (!vaultPath) return;
    void loadJournalDayContext(todayIso);
  }, [vaultPath, todayIso, language, loadJournalDayContext]);

  useEffect(() => {
    setDismissedMissedIds(new Set());
    setMissedBannerDismissed(false);
    setMissedReviewOpen(false);
  }, [vaultPath]);

  useEffect(() => {
    const onKey = (ev: globalThis.KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && !ev.shiftKey && !ev.altKey && ev.key.toLowerCase() === 'g') {
        ev.preventDefault();
        setJumpDate(todayIso ?? new Date().toISOString().slice(0, 10));
        setJumpText('');
        setJumpPreview({ iso: null, error: false });
        setJumpOpen(true);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [todayIso]);

  useEffect(() => {
    const trimmed = jumpText.trim();
    if (!trimmed) {
      setJumpPreview({ iso: null, error: false });
      return;
    }
    let cancelled = false;
    void parseNaturalDate(trimmed).then((res) => {
      if (cancelled) return;
      if (res?.matched && res.isoDate) {
        setJumpPreview({ iso: res.isoDate, error: false });
        setJumpDate(res.isoDate);
      } else {
        setJumpPreview({ iso: null, error: true });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [jumpText, parseNaturalDate]);

  const openJumpDialog = () => {
    setJumpDate(todayIso ?? new Date().toISOString().slice(0, 10));
    setJumpText('');
    setJumpPreview({ iso: null, error: false });
    setJumpOpen(true);
  };

  const handleConfirmJump = async (targetIsoOverride?: string) => {
    const target = (targetIsoOverride ?? jumpPreview.iso ?? jumpDate).trim();
    if (!target || !/^\d{4}-\d{2}-\d{2}$/.test(target)) return;
    setJumpOpen(false);
    const existing = days.find((d) => d.date === target);
    if (existing) {
      await openPage(existing.pageId, {
        title: t('navJournal'),
        target: { destination: 'journal' },
      });
      return;
    }
    const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
    const byPath = allPages.find((p) => p.id.includes(target) || p.title.includes(target));
    if (byPath) {
      await openPage(byPath.id, {
        title: t('navJournal'),
        target: { destination: 'journal' },
      });
      return;
    }
    await createPage(target, 'folder-journals');
  };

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
  const showDailyBrief = hasDailyBriefItems;

  const visibleMissed = (journalDayContext?.missedReminders ?? []).filter(
    (m) => !dismissedMissedIds.has(m.id),
  );
  const dayPlanItems = journalDayContext?.dayPlan ?? [];
  const dayTaskItems = journalDayContext?.dayTasks ?? [];
  const yearAgoItems = journalDayContext?.yearAgo ?? [];
  const nowClock = (() => {
    const now = new Date();
    return `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
  })();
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
            data-testid="journal-jump-btn"
            onClick={openJumpDialog}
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
        <button
          type="button"
          className="asm-icon-btn"
          aria-pressed={chatSidePaneOpen}
          aria-controls="chat-pane"
          aria-label={t('aiChatPaneOpen')}
          title={t('aiChatPaneOpen')}
          data-testid="journal-chat-toggle"
          onClick={toggleChatSidePane}
        >
          <BrulionIcon name="sparkles" size={16} />
        </button>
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
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <h1 className={`day-heading ${day.isToday ? '' : 'day-heading--older'}`.trim()}>
                    {day.heading}
                  </h1>
                  {day.isToday ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid="journal-jump-btn"
                      icon={<Calendar size={14} />}
                      onClick={openJumpDialog}
                    >
                      {t('journalJumpTitle')}
                    </Button>
                  ) : null}
                </div>
              )}

              {day.isToday && !missedBannerDismissed && visibleMissed.length > 0 ? (
                <div
                  className="jv-missed"
                  role="status"
                  aria-live="polite"
                  data-severity={visibleMissed.some((m) => m.alarm) ? 'overdue' : 'missed'}
                  data-testid="journal-missed-banner"
                >
                  <div className="jv-missed__row">
                    <Bell size={15} aria-hidden="true" />
                    <span className="jv-missed__text">
                      {visibleMissed.length === 1
                        ? t('journalMissedOne')
                        : t('journalMissedMany', { count: visibleMissed.length })}
                    </span>
                    <button
                      type="button"
                      className="b-btn b-btn--ghost b-btn--sm"
                      data-testid="journal-missed-review"
                      aria-expanded={missedReviewOpen}
                      onClick={() => setMissedReviewOpen((v) => !v)}
                    >
                      {t('journalMissedReview')}
                    </button>
                    <button
                      type="button"
                      className="rbv-icon-btn"
                      data-testid="journal-missed-dismiss"
                      aria-label={t('journalMissedDismiss')}
                      onClick={() => setMissedBannerDismissed(true)}
                    >
                      <X size={14} aria-hidden="true" />
                    </button>
                  </div>
                  {missedReviewOpen ? (
                    <div className="jv-missed__list" data-testid="journal-missed-list">
                      {visibleMissed.map((item) => (
                        <div
                          key={item.id}
                          className="jv-missed__item"
                          data-testid={`journal-missed-item-${item.id}`}
                        >
                          <span className="jv-missed__time">{item.when}</span>
                          <span className="jv-missed__item-title">{markdownToPreviewText(item.text)}</span>
                          <button
                            type="button"
                            className="b-btn b-btn--ghost b-btn--sm"
                            data-testid={`journal-missed-done-${item.id}`}
                            onClick={() => {
                              void toggleTask(item.id);
                              setDismissedMissedIds((prev) => new Set(prev).add(item.id));
                            }}
                          >
                            {t('journalMissedDone')}
                          </button>
                          <button
                            type="button"
                            className="b-btn b-btn--ghost b-btn--sm"
                            data-testid={`journal-missed-snooze-${item.id}`}
                            onClick={() =>
                              setDismissedMissedIds((prev) => new Set(prev).add(item.id))
                            }
                          >
                            {t('journalMissedSnooze')}
                          </button>
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              ) : null}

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
                          <span>{markdownToPreviewText(nextAlarm.title)}</span>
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

            {day.isToday ? (
              <>
                <section
                  className="jv-section jv-plan"
                  aria-labelledby="jv-plan-heading"
                  data-testid="journal-day-plan"
                >
                  <button
                    type="button"
                    id="jv-plan-heading"
                    className="jv-section__head"
                    data-testid="journal-day-plan-toggle"
                    aria-expanded={dayPlanOpen}
                    onClick={() => setDayPlanOpen((v) => !v)}
                  >
                    {dayPlanOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    <span>{t('journalDayPlanTitle')}</span>
                    <span className="rbv-quiet-pill jv-section__count">
                      {t(`journalDayPlanCount${pluralSuffix(language, dayPlanItems.length)}`, {
                        count: dayPlanItems.length,
                      })}
                    </span>
                  </button>
                  {dayPlanOpen ? (
                    dayPlanItems.length === 0 ? (
                      <div className="rbv-empty">{t('journalDayPlanEmpty')}</div>
                    ) : (
                      <ol className="jv-plan__list">
                        {dayPlanItems.map((item, idx) => {
                          const isPast = item.time && item.time < nowClock;
                          const prevPast = idx > 0 ? dayPlanItems[idx - 1]!.time < nowClock : true;
                          const showNowLine = !isPast && prevPast && item.time !== '';
                          return (
                            <li
                              key={`${item.id}-${idx}`}
                              style={{ display: 'contents' }}
                            >
                              {showNowLine ? (
                                <div
                                  className="jv-plan__now"
                                  data-testid="journal-day-plan-now"
                                  aria-label={t('journalDayPlanNow')}
                                >
                                  <span className="jv-plan__now-dot" aria-hidden="true" />
                                  <span className="jv-plan__now-line" aria-hidden="true" />
                                </div>
                              ) : null}
                              <span className="jv-plan__time">
                                {item.time || t('journalDayPlanAllDay')}
                              </span>
                              <button
                                type="button"
                                className={[
                                  'jv-plan__item',
                                  isPast ? 'jv-plan__item--past' : '',
                                  item.kind === 'reminder' || item.alarm
                                    ? 'jv-plan__item--reminder'
                                    : '',
                                ]
                                  .filter(Boolean)
                                  .join(' ')}
                                data-testid={`journal-day-plan-item-${idx}`}
                                onClick={() => void openPage(item.pageId)}
                              >
                                {item.kind === 'reminder' || item.alarm ? (
                                  <Bell size={13} className="jv-plan__bell" aria-hidden="true" />
                                ) : null}
                                <span>{markdownToPreviewText(item.title)}</span>
                              </button>
                            </li>
                          );
                        })}
                      </ol>
                    )
                  ) : null}
                </section>

                <section
                  className="jv-section jv-tasks"
                  aria-labelledby="jv-tasks-heading"
                  data-testid="journal-day-tasks"
                >
                  <button
                    type="button"
                    id="jv-tasks-heading"
                    className="jv-section__head"
                    data-testid="journal-day-tasks-toggle"
                    aria-expanded={dayTasksOpen}
                    onClick={() => setDayTasksOpen((v) => !v)}
                  >
                    {dayTasksOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    <span>{t('journalDayTasksTitle')}</span>
                    <span className="rbv-quiet-pill jv-section__count">
                      {t('journalDayTasksCount', {
                        done: dayTaskItems.filter((tk) => tk.done).length,
                        total: dayTaskItems.length,
                      })}
                    </span>
                  </button>
                  {dayTasksOpen ? (
                    dayTaskItems.length === 0 ? (
                      <div className="rbv-empty">{t('journalDayTasksEmpty')}</div>
                    ) : (
                      <>
                        <div className="sheet-list">
                          {(dayTasksShowAll ? dayTaskItems : dayTaskItems.slice(0, 6)).map((tk) => (
                            <div
                              key={tk.id}
                              className="sheet-row jv-tasks__row"
                              data-testid={`journal-day-task-${tk.id}`}
                            >
                              <button
                                type="button"
                                className="task-check-btn"
                                role="checkbox"
                                aria-checked={tk.done}
                                aria-label={markdownToPreviewText(tk.text)}
                                onClick={() => void toggleTask(tk.id)}
                              >
                                <span
                                  className={`task-box${tk.done ? ' task-box--done' : ''}`}
                                />
                              </button>
                              <span
                                className={`jv-tasks__text${tk.done ? ' jv-tasks__text--done' : ''}`}
                              >
                                {markdownToPreviewText(tk.text)}
                              </span>
                              {tk.overdue && !tk.done ? (
                                <span className="b-chip b-chip--overdue">{tk.due ?? '!'}</span>
                              ) : null}
                              <button
                                type="button"
                                className="inline-link voice-meta"
                                onClick={() => void openPage(tk.pageId)}
                              >
                                {tk.pageTitle}
                              </button>
                            </div>
                          ))}
                        </div>
                        {!dayTasksShowAll && dayTaskItems.length > 6 ? (
                          <div className="jv-tasks__more">
                            <button
                              type="button"
                              className="rbv-quiet-pill"
                              data-testid="journal-day-tasks-more"
                              onClick={() => setDayTasksShowAll(true)}
                            >
                              {t('journalDayTasksMore', { count: dayTaskItems.length - 6 })}
                            </button>
                          </div>
                        ) : null}
                      </>
                    )
                  ) : null}
                </section>
              </>
            ) : null}

            <BlockOutliner
              pageId={day.pageId}
              pageTitle={day.heading}
              blocks={day.blocks}
              richBlocks={dayRichBlocks[day.pageId] ?? null}
              onOpenLink={(title) => openLinkedTitle(title, day.heading, day.pageId)}
              onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
              onClickTick={handleTickClick}
            />

            {day.isToday ? (
              <section className="jv-yearago" data-testid="journal-year-ago">
                <button
                  type="button"
                  className="jv-yearago__toggle"
                  data-testid="journal-year-ago-toggle"
                  aria-expanded={yearAgoOpen}
                  onClick={() => {
                    setYearAgoOpen((prev) => {
                      const next = !prev;
                      try {
                        window.localStorage.setItem(
                          'brulion.journalYearAgoOpen',
                          next ? 'true' : 'false',
                        );
                      } catch {
                        // Ignore storage limits.
                      }
                      return next;
                    });
                  }}
                >
                  <Clock size={14} aria-hidden="true" />
                  <span>{t('journalYearAgoTitle')}</span>
                  <span className="rbv-quiet-pill jv-section__count">
                    {t('journalYearAgoCount', { count: yearAgoItems.length })}
                  </span>
                </button>
                {yearAgoOpen ? (
                  <div className="jv-yearago__entries">
                    {yearAgoItems.length === 0 ? (
                      <div className="rbv-empty">{t('journalYearAgoEmpty')}</div>
                    ) : (
                      yearAgoItems.map((entry) => {
                        const year = entry.date.slice(0, 4);
                        return (
                          <div
                            key={entry.pageId}
                            className="jv-yearago__entry"
                            data-testid={`journal-year-ago-entry-${year}`}
                          >
                            <div className="jv-yearago__entry-head">
                              <span className="voice-meta">
                                {year} ·{' '}
                                {entry.yearsAgo === 1
                                  ? t('journalYearAgoOne')
                                  : t('journalYearAgoMany', { count: entry.yearsAgo })}
                              </span>
                              <button
                                type="button"
                                className="inline-link"
                                data-testid={`journal-year-ago-open-${year}`}
                                onClick={() => void openPage(entry.pageId)}
                              >
                                {t('journalYearAgoOpen')}
                              </button>
                            </div>
                            <p className="jv-yearago__snippet">{entry.excerpt || entry.title}</p>
                          </div>
                        );
                      })
                    )}
                  </div>
                ) : null}
              </section>
            ) : null}
          </section>
        );
      })}

      <Modal
        open={jumpOpen}
        onClose={() => setJumpOpen(false)}
        ariaLabel={t('journalJumpTitle')}
      >
        <form
          className="jv-jump"
          data-testid="journal-jump-dialog"
          onSubmit={(e) => {
            e.preventDefault();
            void handleConfirmJump();
          }}
        >
          <h2 className="jv-jump__title">{t('journalJumpTitle')}</h2>

          <label className="jv-jump__field">
            <span className="voice-meta">{t('journalJumpDateLabel')}</span>
            <input
              type="date"
              className="b-field"
              autoFocus
              data-testid="journal-jump-date-input"
              value={jumpDate}
              onChange={(e) => setJumpDate(e.target.value)}
            />
          </label>

          <div className="jv-jump__presets" data-testid="journal-jump-presets">
            {[
              { id: 'today', label: t('journalJumpToday'), iso: todayIso ?? jumpDate },
              {
                id: 'yesterday',
                label: t('journalJumpYesterday'),
                iso: shiftIsoDate(todayIso ?? jumpDate, -1),
              },
              {
                id: 'tomorrow',
                label: t('journalJumpTomorrow'),
                iso: shiftIsoDate(todayIso ?? jumpDate, 1),
              },
              {
                id: 'last-week',
                label: t('journalJumpLastWeek'),
                iso: shiftIsoDate(todayIso ?? jumpDate, -7),
              },
              {
                id: 'last-month',
                label: t('journalJumpLastMonth'),
                iso: shiftIsoMonths(todayIso ?? jumpDate, -1),
              },
              {
                id: 'year-ago',
                label: t('journalJumpYearAgo'),
                iso: shiftIsoYears(todayIso ?? jumpDate, -1),
              },
            ].map((sc) => (
              <button
                key={sc.id}
                type="button"
                className="b-chip b-chip--interactive"
                data-testid={`journal-jump-shortcut-${sc.id}`}
                onClick={() => {
                  setJumpDate(sc.iso);
                  setJumpPreview({ iso: sc.iso, error: false });
                }}
              >
                {sc.label}
              </button>
            ))}
          </div>

          <input
            type="text"
            className="b-field"
            data-testid="journal-jump-text-input"
            placeholder={t('journalJumpTextPlaceholder')}
            aria-label={t('journalJumpTextPlaceholder')}
            value={jumpText}
            onChange={(e) => setJumpText(e.target.value)}
          />

          {(jumpPreview.iso || jumpPreview.error) ? (
            <div
              className="jv-jump__preview"
              data-error={jumpPreview.error ? 'true' : 'false'}
              data-testid="journal-jump-preview"
            >
              {jumpPreview.error
                ? t('journalJumpInvalid')
                : t('journalJumpPreview', { date: jumpPreview.iso ?? '' })}
            </div>
          ) : null}

          <div className="jv-jump__foot">
            <Button
              type="button"
              variant="ghost"
              data-testid="journal-jump-cancel"
              onClick={() => setJumpOpen(false)}
            >
              {t('journalJumpCancel')}
            </Button>
            <Button
              type="submit"
              variant="primary"
              data-testid="journal-jump-go"
            >
              {t('journalJumpGo')}
            </Button>
          </div>
        </form>
      </Modal>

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
