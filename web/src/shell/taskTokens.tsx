import {
  AlarmClock,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  BellRing,
  Calendar,
  Check,
  Hourglass,
  PlaneTakeoff,
  Plus,
  Repeat,
  X,
} from 'lucide-react';
import type { ReactNode } from 'react';

/**
 * A task's tokens in a line shown as text — a search result, a match under it — drawn as the
 * chips draw them: an icon and a short date in the UI's language, never the note's own emoji
 * (empty boxes without an emoji font, DESIGN.md "Shapes") and ISO dates. The line keeps every
 * other word; `renderText` draws the text between the tokens (the search's highlight).
 */
const TOKEN_RE =
  /(⏰!|⏰|📅|📆|🗓|⏳|⌛|🛫|✅|❌|➕)️?[ \t]*(\d{4}-\d{2}-\d{2})(?:[ \t]+(\d{1,2}:\d{2}))?|(🔁)️?|([🔺⏫🔼🔽⏬])️?/gu;

function tokenIcon(mark: string): ReactNode {
  switch (mark) {
    case '⏰':
      return <AlarmClock size={13} aria-hidden="true" />;
    case '⏰!':
      return <BellRing size={13} aria-hidden="true" />;
    case '⏳':
    case '⌛':
      return <Hourglass size={13} aria-hidden="true" />;
    case '🛫':
      return <PlaneTakeoff size={13} aria-hidden="true" />;
    case '✅':
      return <Check size={13} aria-hidden="true" />;
    case '❌':
      return <X size={13} aria-hidden="true" />;
    case '➕':
      return <Plus size={13} aria-hidden="true" />;
    default:
      return <Calendar size={13} aria-hidden="true" />;
  }
}

/** "pt, 18 gru" (the year too when it is not this year): a local date, never through UTC. */
export function formatTokenDate(iso: string, language: string, today = new Date()): string {
  const [year, month, day] = iso.split('-').map(Number);
  if (!year || !month || !day) return iso;
  const date = new Date(year, month - 1, day);
  const locale = language === 'pl' ? 'pl-PL' : language === 'de' ? 'de-DE' : 'en-GB';
  return new Intl.DateTimeFormat(locale, {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
    ...(year !== today.getFullYear() ? { year: 'numeric' } : {}),
  }).format(date);
}

export function renderTaskTokens(
  text: string,
  language: string,
  renderText: (part: string) => ReactNode = (part) => part,
  today = new Date(),
): ReactNode {
  const nodes: ReactNode[] = [];
  let cursor = 0;
  let key = 0;
  for (const match of text.matchAll(TOKEN_RE)) {
    const at = match.index ?? 0;
    if (at > cursor) nodes.push(<span key={key++}>{renderText(text.slice(cursor, at))}</span>);
    const [, mark, iso, time, repeat, priority] = match;
    if (mark && iso) {
      const value = `${formatTokenDate(iso, language, today)}${time ? ` ${time}` : ''}`;
      nodes.push(
        <span key={key++} className="task-token" data-token={mark}>
          {tokenIcon(mark)}
          <span>{value}</span>
        </span>,
      );
    } else if (repeat) {
      nodes.push(
        <span key={key++} className="task-token task-token--mark" data-token="🔁">
          <Repeat size={13} aria-hidden="true" />
        </span>,
      );
    } else if (priority) {
      // Highest and high up, medium across, low and lowest down — the outliner's arrows.
      nodes.push(
        <span key={key++} className="task-token task-token--mark" data-token={priority}>
          {priority === '🔺' || priority === '⏫' ? (
            <ArrowUp size={13} aria-hidden="true" />
          ) : priority === '🔼' ? (
            <ArrowRight size={13} aria-hidden="true" />
          ) : (
            <ArrowDown size={13} aria-hidden="true" />
          )}
        </span>,
      );
    }
    cursor = at + match[0].length;
  }
  if (nodes.length === 0) return renderText(text);
  if (cursor < text.length) nodes.push(<span key={key++}>{renderText(text.slice(cursor))}</span>);
  return nodes;
}
