import { AlarmClock, AlertCircle, Bot, CalendarDays, CalendarRange, Plus } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, Chip } from '@/components';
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
  const periodicNotes = useAppStore((s) => s.periodicNotes);
  const tree = useAppStore((s) => s.tree);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const loadPeriodicNotes = useAppStore((s) => s.loadPeriodicNotes);
  const openPeriodicNote = useAppStore((s) => s.openPeriodicNote);

  const [captureText, setCaptureText] = useState('');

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

  const openLinkedTitle = (title: string, originHeading: string) => {
    const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
    const target = allPages.find((p) => foldText(p.title) === foldText(title));
    if (target) {
      void openPage(target.id, {
        title: originHeading,
        target: { destination: 'journal' },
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
        <Button type="submit" variant="primary" icon={<Plus size={16} />}>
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
                <CalendarRange size={15} aria-hidden="true" />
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
                <CalendarDays size={15} aria-hidden="true" />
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

            {day.isToday && todaySummary ? (
              <div className="today-strip" data-testid="today-summary-strip">
                <span className="today-badge">{t('todayLabel')}</span>
                {todaySummary.nextAlarm ? (
                  <button
                    type="button"
                    className="today-strip__link today-strip__link--alarm"
                    onClick={() => void navigate({ destination: 'calendar' })}
                  >
                    <AlarmClock size={14} />
                    <span className="voice-meta">{todaySummary.nextAlarm.time}</span>
                    <span>{todaySummary.nextAlarm.title}</span>
                  </button>
                ) : null}
                {todaySummary.overdueCount > 0 ? (
                  <button
                    type="button"
                    className="today-strip__link today-strip__link--overdue"
                    onClick={() => void navigate({ destination: 'tasks' })}
                  >
                    <AlertCircle size={14} />
                    <span className="voice-meta">
                      {t('todayOverdueSummary', { count: todaySummary.overdueCount })}
                    </span>
                  </button>
                ) : null}
                {todaySummary.waitingAgentsCount > 0 ? (
                  <button
                    type="button"
                    className="today-strip__link today-strip__link--agent"
                    onClick={() => void navigate({ destination: 'agents' })}
                  >
                    <Bot size={14} />
                    <span>
                      {t('todayAgentsWaiting', { count: todaySummary.waitingAgentsCount })}
                    </span>
                  </button>
                ) : null}
              </div>
            ) : null}
          </div>

          <BlockOutliner
            pageId={day.pageId}
            pageTitle={day.heading}
            blocks={day.blocks}
            onOpenLink={(title) => openLinkedTitle(title, day.heading)}
            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
            onClickTick={handleTickClick}
          />
        </section>
      ))}

      <div
        style={{
          paddingLeft: compact || focusMode ? 0 : 72,
          display: 'flex',
          alignItems: 'center',
          gap: 12,
          color: 'var(--brulion-fg-muted)',
        }}
      >
        <Button
          variant="secondary"
          size="sm"
          icon={<CalendarDays size={14} />}
          onClick={() => void navigate({ destination: 'calendar' })}
        >
          {t('goToDay')}
        </Button>
        <span className="voice-meta" style={{ fontSize: 12 }}>
          {t('daysWithNotes', { count: totalDaysWithNotes })}
        </span>
      </div>
    </div>
  );
}
