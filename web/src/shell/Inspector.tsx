import { AlarmClock, Bell, Plus } from 'lucide-react';
import { useMemo } from 'react';
import { Badge, Button, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { UiLanguage } from '@/rpc';
import { useAppStore, type InspectorTab } from '@/store/appStore';
import { CommentsPanel } from './CommentsPanel';

const WEEKDAY_SHORT_BY_LANG: Record<UiLanguage, readonly [string, string, string, string, string, string, string]> = {
  pl: ['Pn', 'Wt', 'Śr', 'Cz', 'Pt', 'So', 'Nd'],
  en: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'],
  de: ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So'],
};

function formatLocalIsoDate(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

export function buildInspectorWeekDays(
  todayIso: string,
  language: UiLanguage,
): Array<{ label: string; num: string; date: string; today: boolean }> {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(todayIso);
  const anchor = match
    ? new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]), 12, 0, 0))
    : new Date();
  const normalizedToday = match ? todayIso : formatLocalIsoDate(anchor);
  // Monday-first offset (0 = Mon .. 6 = Sun)
  const weekdayMon0 = match
    ? (anchor.getUTCDay() + 6) % 7
    : (anchor.getDay() + 6) % 7;
  const labels = WEEKDAY_SHORT_BY_LANG[language] ?? WEEKDAY_SHORT_BY_LANG.en;

  return labels.map((label, idx) => {
    const delta = idx - weekdayMon0;
    const d = match
      ? new Date(anchor.getTime() + delta * 86_400_000)
      : new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate() + delta);
    const iso = match
      ? `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}-${String(d.getUTCDate()).padStart(2, '0')}`
      : formatLocalIsoDate(d);
    const num = String(match ? d.getUTCDate() : d.getDate());
    return {
      label,
      num,
      date: iso,
      today: iso === normalizedToday,
    };
  });
}

export function Inspector() {
  const { t, language } = useI18n();
  const inspectorTab = useAppStore((s) => s.inspectorTab);
  const setInspectorTab = useAppStore((s) => s.setInspectorTab);
  const activePage = useAppStore((s) => s.activePage);
  const outline = useAppStore((s) => s.activePageOutline);
  const backlinks = useAppStore((s) => s.activePageBacklinks);
  const taskSections = useAppStore((s) => s.taskSections);
  const todaySummary = useAppStore((s) => s.todaySummary);
  const calendarToday = useAppStore((s) => s.calendarToday);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const graph = useAppStore((s) => s.graph);
  const outlineStyle = useAppStore((s) => s.outlineStyle);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);

  const todayIso = todaySummary?.date ?? calendarToday ?? formatLocalIsoDate(new Date());
  const weekDays = useMemo(() => buildInspectorWeekDays(todayIso, language), [todayIso, language]);

  const tabs: Array<{ value: InspectorTab; label: string }> = [
    { value: 'outline', label: t('inspectorOutline') },
    { value: 'links', label: t('inspectorLinks') },
    { value: 'comments', label: t('inspectorComments') },
    { value: 'day', label: t('inspectorDay') },
    { value: 'graph', label: t('inspectorGraph') },
  ];

  const overdueItems = taskSections.find((s) => s.key === 'overdue')?.items ?? [];
  const todayItems = taskSections.find((s) => s.key === 'today')?.items ?? [];
  const tomorrowItems = taskSections.find((s) => s.key === 'tomorrow')?.items ?? [];

  return (
    <aside className="shell-inspector" aria-label="Inspector" data-testid="inspector">
      <SegmentedControl
        options={tabs}
        value={inspectorTab}
        onChange={setInspectorTab}
        ariaLabel="Inspector"
        block
      />

      {inspectorTab === 'outline' ? (
        <div className="inspector-section">
          <div className="inspector-section__head">
            <span>{t('inspectorOutline')}</span>
            <Badge>{outline.length}</Badge>
          </div>
          {outline.length === 0 ? (
            <EmptyState message={t('noHeadings')} />
          ) : (
            outline.map((heading) => (
              <div
                key={heading.id}
                style={{
                  paddingLeft: (heading.level - 1) * 12,
                  color: 'var(--brulion-fg-muted)',
                  fontSize: 'var(--brulion-text-body)',
                }}
              >
                {heading.text}
              </div>
            ))
          )}
        </div>
      ) : null}

      {inspectorTab === 'links' ? (
        <div className="inspector-section">
          <div className="inspector-section__head">
            <span>{t('linkedReferences')}</span>
            <Badge>{backlinks.linked.length}</Badge>
          </div>
          {backlinks.linked.length === 0 ? (
            <EmptyState message={t('noBacklinks')} />
          ) : (
            backlinks.linked.map((ref) => (
              <button
                key={`${ref.pageId}-${ref.blockId}`}
                type="button"
                className="inspector-link-card"
                onClick={() =>
                  void openPage(
                    ref.pageId,
                    activePage
                      ? {
                          title: activePage.title,
                          target: { destination: 'page', pageId: activePage.id },
                        }
                      : undefined,
                  )
                }
              >
                <span style={{ fontWeight: 600, fontSize: 13 }}>{ref.pageTitle}</span>
                <span style={{ fontSize: 12, color: 'var(--brulion-fg-muted)' }}>
                  {ref.snippet}
                </span>
              </button>
            ))
          )}
        </div>
      ) : null}

      {inspectorTab === 'comments' ? <CommentsPanel /> : null}

      {inspectorTab === 'day' ? (
        <>
          <div className="inspector-week" data-testid="inspector-week">
            {weekDays.map((day) => (
              <button
                key={day.date}
                type="button"
                data-date={day.date}
                data-today={day.today ? 'true' : 'false'}
                className={`inspector-week__day ${day.today ? 'inspector-week__day--today' : ''}`.trim()}
                onClick={() => void navigate({ destination: 'calendar', date: day.date })}
              >
                <span style={{ fontSize: 11 }}>{day.label}</span>
                <span className="voice-meta" style={{ fontSize: 12 }}>
                  {day.num}
                </span>
              </button>
            ))}
          </div>

          {overdueItems.length > 0 ? (
            <div className="inspector-section">
              <div
                className="inspector-section__head"
                style={{ color: 'var(--brulion-danger-text)' }}
              >
                <span>{t('tasksSectionOverdue')}</span>
                <Badge kind="danger">{overdueItems.length}</Badge>
              </div>
              {overdueItems.slice(0, 3).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="inspector-link-card"
                  onClick={() => void navigate({ destination: 'tasks' })}
                >
                  <span style={{ fontSize: 13 }}>{item.text}</span>
                  <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-danger-text)' }}>
                    {item.dueLabel}
                  </span>
                </button>
              ))}
            </div>
          ) : null}

          <div className="inspector-section">
            <div className="inspector-section__head">
              <span>{t('tasksSectionToday')}</span>
              <Badge>{todayItems.length}</Badge>
            </div>
            {todayItems.slice(0, 3).map((item) => (
              <button
                key={item.id}
                type="button"
                className="inspector-link-card"
                onClick={() => void navigate({ destination: 'tasks' })}
              >
                <span style={{ fontSize: 13 }}>{item.text}</span>
                {item.reminderLabel ? (
                  <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-reminder)' }}>
                    {item.reminderLabel}
                  </span>
                ) : null}
              </button>
            ))}
          </div>

          {tomorrowItems.length > 0 ? (
            <div className="inspector-section">
              <div className="inspector-section__head">
                <span>{t('tasksSectionTomorrow')}</span>
                <Badge>{tomorrowItems.length}</Badge>
              </div>
              {tomorrowItems.slice(0, 2).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="inspector-link-card"
                  onClick={() => void navigate({ destination: 'tasks' })}
                >
                  <span style={{ fontSize: 13 }}>{item.text}</span>
                </button>
              ))}
            </div>
          ) : null}

          {upcomingReminder ? (
            <div className="inspector-alarm">
              <AlarmClock
                size={18}
                style={{ color: 'var(--brulion-reminder)', flexShrink: 0, marginTop: 2 }}
              />
              <div style={{ minWidth: 0 }}>
                <div style={{ fontSize: 12, color: 'var(--brulion-reminder)', fontWeight: 600 }}>
                  {t('nextAlarm')} ·{' '}
                  <span className="voice-meta">
                    {upcomingReminder.time} ({upcomingReminder.countdown})
                  </span>
                </div>
                <div style={{ fontSize: 13 }}>{upcomingReminder.title}</div>
              </div>
            </div>
          ) : null}

          <div className="inspector-actions">
            <Button
              variant="secondary"
              size="sm"
              icon={<Bell size={14} />}
              onClick={() => void navigate({ destination: 'calendar' })}
            >
              {t('addReminder')}
            </Button>
            <Button
              variant="primary"
              size="sm"
              icon={<Plus size={14} />}
              onClick={() => void navigate({ destination: 'tasks' })}
            >
              {t('addTaskAction')}
            </Button>
          </div>
        </>
      ) : null}

      {inspectorTab === 'graph' ? (
        <div className="inspector-section">
          <div className="inspector-section__head">
            <span>{t('inspectorGraph')}</span>
            <Badge>{graph.nodes.length}</Badge>
          </div>
          {graph.nodes.length === 0 ? (
            <EmptyState message={t('localGraphEmpty')} />
          ) : (
            <svg viewBox="0 0 440 320" style={{ width: '100%', height: 220 }}>
              {graph.edges.map((edge) => {
                const a = graph.nodes.find((n) => n.id === edge.source);
                const b = graph.nodes.find((n) => n.id === edge.target);
                if (!a || !b) return null;
                return (
                  <line
                    key={`${edge.source}-${edge.target}`}
                    x1={a.x}
                    y1={a.y}
                    x2={b.x}
                    y2={b.y}
                    stroke="var(--brulion-fg-faint)"
                    strokeWidth={outlineStyle === 'lines' ? 2.5 : 1.2}
                    strokeOpacity={0.6}
                  />
                );
              })}
              {graph.nodes.map((node) => (
                <g
                  key={node.id}
                  style={{ cursor: 'pointer' }}
                  onClick={() => void openPage(node.id)}
                >
                  <circle
                    cx={node.x}
                    cy={node.y}
                    r={node.isToday ? 7 : 5}
                    fill={node.isToday ? 'var(--brulion-accent)' : 'var(--brulion-bg-canvas)'}
                    stroke={node.isToday ? 'var(--brulion-accent)' : 'var(--brulion-fg)'}
                    strokeWidth={2}
                  />
                  <text
                    x={Math.min(350, Math.max(70, node.x))}
                    y={Math.min(305, node.y + 18)}
                    textAnchor="middle"
                    fill="var(--brulion-fg-muted)"
                    fontSize="11"
                  >
                    {node.title.slice(0, 18)}
                  </text>
                </g>
              ))}
            </svg>
          )}
        </div>
      ) : null}
    </aside>
  );
}
