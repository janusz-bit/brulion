import { AlarmClock, AlertCircle, Bot, CalendarDays, Plus } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { MarginTick } from '@/rpc';
import { BlockItem } from '@/shell/BlockItem';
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
  const tree = useAppStore((s) => s.tree);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);

  const [captureText, setCaptureText] = useState('');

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

          <div className="block-list">
            {day.blocks.map((block) => (
              <BlockItem
                key={block.id}
                block={block}
                onToggleTask={(blockId) =>
                  void runEditorCommand(day.pageId, { type: 'toggleBlockTask', blockId })
                }
                onToggleFold={(blockId) =>
                  void runEditorCommand(day.pageId, { type: 'toggleBlockFold', blockId })
                }
                onOpenLink={(title) => openLinkedTitle(title, day.heading)}
                onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                onClickTick={handleTickClick}
              />
            ))}
          </div>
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
