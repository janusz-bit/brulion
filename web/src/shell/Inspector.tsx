import { AlarmClock, Bell, ChevronDown, ChevronRight, Link2, Plus } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Badge, Button, EmptyState, SegmentedControl } from '@/components';
import { normalizePolishCountdown } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type {
  GraphDataResult,
  OutlineHeading,
  PageBacklinksResult,
  TaskItem,
  UiLanguage,
} from '@/rpc';
import { destinationOwnsPrimaryAction } from '@/shell/destinations';
import { useAppStore, type InspectorTab } from '@/store/appStore';
import { EncryptedTextOnScreen } from './encryptedTextOnScreen';
import { CommentsPanel } from './CommentsPanel';
import { clozeAnswersOfLine, InlineMarkdown, useClozeKinds } from './InlineMarkdown';
import { InspectorExtensionPanels } from './InspectorExtensionPanels';
import { slugifyHeading } from './OfmBlocks';
import { hasSidePanes } from './pageActions';
import { isFlashcardDeckTags, markdownToPreviewText, textHasFlashcardTag } from './plainText';
import { useViewport } from './useViewport';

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

function addIsoDays(iso: string, days: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!match) return iso;
  const dt = new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]) + days));
  return `${dt.getUTCFullYear()}-${String(dt.getUTCMonth() + 1).padStart(2, '0')}-${String(dt.getUTCDate()).padStart(2, '0')}`;
}

function extractTaskIsoDate(item: TaskItem): string | null {
  const candidate = item.dueDate ?? item.scheduledDate ?? '';
  const match = /^(\d{4}-\d{2}-\d{2})/.exec(candidate.trim());
  return match ? match[1]! : null;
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

function scrollToHeading(headingId: string, headingText: string) {
  const anchorId = `heading-${slugifyHeading(headingText)}`;
  const byAnchor = document.getElementById(anchorId);
  if (byAnchor && typeof byAnchor.scrollIntoView === 'function') {
    byAnchor.scrollIntoView({ behavior: 'smooth', block: 'center' });
    return;
  }
  const byBlock = document.querySelector(`[data-block-id="${CSS.escape(headingId)}"]`);
  if (byBlock && typeof byBlock.scrollIntoView === 'function') {
    byBlock.scrollIntoView({ behavior: 'smooth', block: 'center' });
    return;
  }
  const headings = document.querySelectorAll('.block-heading, .reading-heading');
  for (const el of headings) {
    if (el.textContent?.trim() === headingText.trim() && typeof el.scrollIntoView === 'function') {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      return;
    }
  }
}

const EMPTY_OUTLINE: OutlineHeading[] = [];
const EMPTY_BACKLINKS: PageBacklinksResult = { linked: [], unlinked: [] };
const EMPTY_GRAPH: GraphDataResult = { nodes: [], edges: [] };
const MAX_STACK_PREVIEW_LINES = 18;

interface StackPreviewLine {
  kind: 'heading' | 'bullet' | 'line';
  level?: number;
  indent: number;
  text: string;
  taskState?: 'open' | 'done';
}

function stripYamlFrontmatter(content: string): string {
  const normalized = content.replace(/^\uFEFF/, '');
  const fmMatch = /^---\r?\n[\s\S]*?\r?\n(?:---|\.\.\.)(?:\r?\n|$)/.exec(normalized);
  return fmMatch ? normalized.slice(fmMatch[0].length) : normalized;
}

function parseStackPreviewLines(content: string): StackPreviewLine[] {
  const body = stripYamlFrontmatter(content);
  const rawLines = body.split(/\r?\n/);
  const result: StackPreviewLine[] = [];
  let inFence = false;

  for (const rawLine of rawLines) {
    if (result.length >= MAX_STACK_PREVIEW_LINES) break;
    const trimmed = rawLine.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith('```')) {
      inFence = !inFence;
      continue;
    }
    if (inFence) {
      result.push({ kind: 'line', indent: 0, text: trimmed });
      continue;
    }
    if (/^(?:---+|\*\*\*+|___+)$/.test(trimmed)) {
      continue;
    }

    const headingMatch = /^(#{1,6})\s+(.+)$/.exec(trimmed);
    if (headingMatch) {
      result.push({
        kind: 'heading',
        level: headingMatch[1]!.length,
        indent: 0,
        text: headingMatch[2]!.trim(),
      });
      continue;
    }

    const bulletMatch = /^([ \t]*)(?:[-*+]|\d+\.)\s+(?:\[([ xX-])\]\s+)?(.*)$/.exec(rawLine);
    if (bulletMatch) {
      const leading = (bulletMatch[1] ?? '').replaceAll('\t', '  ');
      const indent = Math.min(4, Math.floor(leading.length / 2));
      const checkbox = bulletMatch[2];
      const text = (bulletMatch[3] ?? '').trim();
      if (!text) continue;
      result.push({
        kind: 'bullet',
        indent,
        text,
        taskState: checkbox ? (checkbox.toLowerCase() === 'x' ? 'done' : 'open') : undefined,
      });
      continue;
    }

    result.push({ kind: 'line', indent: 0, text: trimmed });
  }

  return result;
}

/** How many tasks each list of the Day tab shows before "+N more" (the Tasks view has them all). */
const DAY_LIST_OVERDUE = 3;
const DAY_LIST_TODAY = 3;
const DAY_LIST_TOMORROW = 2;

export function Inspector() {
  const { t, language } = useI18n();
  const viewport = useViewport();
  const isPhone = viewport.mode === 'phone';
  const client = useAppStore((s) => s.client);
  const inspectorTab = useAppStore((s) => s.inspectorTab);
  const setInspectorTab = useAppStore((s) => s.setInspectorTab);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const storeActivePage = useAppStore((s) => s.activePage);
  const storeOutline = useAppStore((s) => s.activePageOutline);
  const storeBacklinks = useAppStore((s) => s.activePageBacklinks);
  const storeRichBlocks = useAppStore((s) => s.activePageRichBlocks);
  // The store keeps the last opened page while another destination is shown (the journal
  // included: it renders its own days, not `activePage`), so page data counts only on a page.
  const pageScoped = activeDestination === 'page';
  const activePage = pageScoped ? storeActivePage : null;
  const outline = pageScoped ? storeOutline : EMPTY_OUTLINE;
  const backlinks = pageScoped ? storeBacklinks : EMPTY_BACKLINKS;
  const richBlocks = pageScoped ? storeRichBlocks : null;
  // The outline names a heading by the words the page shows: in a flashcard deck note (or a
  // heading with a deck tag of its own) a cloze is drawn as its answer (docs/SYNTAX.md §15), so
  // the same lines and cloze kinds as the editor's decide here.
  const pageIsFlashcardDeck = isFlashcardDeckTags(activePage?.tags);
  const headingIsDeckLine = (text: string) => pageIsFlashcardDeck || textHasFlashcardTag(text);
  const clozeKinds = useClozeKinds(outline.some((heading) => headingIsDeckLine(heading.text)));
  const taskSections = useAppStore((s) => s.taskSections);
  const todaySummary = useAppStore((s) => s.todaySummary);
  const calendarToday = useAppStore((s) => s.calendarToday);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const graph = useAppStore((s) => s.graph);
  const outlineStyle = useAppStore((s) => s.outlineStyle);
  const openPage = useAppStore((s) => s.openPage);
  const followLink = useAppStore((s) => s.followLink);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);
  const setActiveTag = useAppStore((s) => s.setActiveTag);
  const navigate = useAppStore((s) => s.navigate);
  const pushToast = useAppStore((s) => s.pushToast);
  const stackedPages = useAppStore((s) => s.stackedPages);
  const toggleStackCard = useAppStore((s) => s.toggleStackCard);
  const removeFromSidebarStack = useAppStore((s) => s.removeFromSidebarStack);
  const clearSidebarStack = useAppStore((s) => s.clearSidebarStack);

  const [localDepth, setLocalDepth] = useState(1);
  const [localIncoming, setLocalIncoming] = useState(true);
  const [localOutgoing, setLocalOutgoing] = useState(true);
  const [localGraph, setLocalGraph] = useState<GraphDataResult | null>(null);
  const [linkingKey, setLinkingKey] = useState<string | null>(null);

  useEffect(() => {
    if (inspectorTab !== 'graph' || !client || !activePage?.id) {
      setLocalGraph(null);
      return;
    }
    let cancelled = false;
    void client
      .call('graph.data', {
        centerPageId: activePage.id,
        depth: localDepth,
        incoming: localIncoming,
        outgoing: localOutgoing,
        neighborLinks: true,
      })
      .then((res) => {
        if (!cancelled) setLocalGraph(res);
      })
      .catch(() => {
        if (!cancelled) setLocalGraph(EMPTY_GRAPH);
      });
    return () => {
      cancelled = true;
    };
  }, [inspectorTab, client, activePage?.id, localDepth, localIncoming, localOutgoing]);

  const effectiveLocalGraph = activePage ? (localGraph ?? EMPTY_GRAPH) : graph;
  const localGraphViewBox = useMemo(() => {
    const nodes = effectiveLocalGraph.nodes;
    if (nodes.length === 0) return '0 0 440 320';
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    for (const n of nodes) {
      if (n.x < minX) minX = n.x;
      if (n.x > maxX) maxX = n.x;
      if (n.y < minY) minY = n.y;
      if (n.y > maxY) maxY = n.y;
    }
    const padX = 88;
    const padTop = 36;
    const padBottom = 48;
    const x = Math.floor(minX - padX);
    const y = Math.floor(minY - padTop);
    const width = Math.max(260, Math.ceil(maxX - minX + padX * 2));
    const height = Math.max(180, Math.ceil(maxY - minY + padTop + padBottom));
    return `${x} ${y} ${width} ${height}`;
  }, [effectiveLocalGraph.nodes]);
  const footnotes = richBlocks?.footnotes ?? [];
  const outgoing = backlinks.outgoing ?? [];
  const outgoingUnlinked = backlinks.outgoingUnlinked ?? [];

  const handleLinkMention = async (sourcePageId: string, snippet: string, key: string) => {
    if (!client || !activePage) return;
    setLinkingKey(key);
    try {
      const res = await client.call('page.linkMention', {
        sourcePageId,
        targetPageId: activePage.id,
        snippet,
      });
      if (res.linked) {
        pushToast({ id: `link-${Date.now()}`, message: t('inspectorLinkMentionBtn'), tone: 'success' });
        await openPage(activePage.id);
      }
    } catch (err) {
      pushToast({ id: `link-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setLinkingKey(null);
    }
  };

  // A task of the day's lists opens where it is written: its page, at its line (a task's id is
  // `<page>#L<line>`). The lists are short on purpose — the panel is 300 px wide — and say how
  // many more the Tasks view holds.
  const openTaskSource = (item: TaskItem) => {
    const line = /#L(\d+)$/.exec(item.id);
    void openPage(item.pageId, line ? { line: Number(line[1]) } : undefined);
  };
  const moreTasksRow = (hidden: number, testId: string) =>
    hidden > 0 ? (
      <button
        type="button"
        className="inspector-more-btn"
        data-testid={testId}
        onClick={() => void navigate({ destination: 'tasks' })}
      >
        {t('calendarMore', { count: hidden })}
      </button>
    ) : null;

  const todayIso = todaySummary?.date ?? calendarToday ?? formatLocalIsoDate(new Date());
  const tomorrowIso = useMemo(() => addIsoDays(todayIso, 1), [todayIso]);
  const weekDays = useMemo(() => buildInspectorWeekDays(todayIso, language), [todayIso, language]);

  const stackTabBaseLabel = t('inspectorTabStack') || 'Stack';
  const stackTabLabel =
    stackedPages.length > 0 ? `${stackTabBaseLabel} (${stackedPages.length})` : stackTabBaseLabel;
  const stackHintLabel = t('inspectorStackHint') || 'Shift+Click links to stack';
  const stackClearLabel = t('inspectorStackClear') || 'Clear stack';
  const stackEmptyLabel =
    t('inspectorStackEmpty') || 'Shift+Click any page or [[link]] to stack it here.';
  const stackOpenMainLabel = t('inspectorStackOpenMain') || 'Open as main page';
  const stackRemoveLabel = t('inspectorStackRemove') || 'Remove from stack';

  const tabs: Array<{ value: InspectorTab; label: string }> = [
    { value: 'outline', label: t('inspectorOutline') },
    { value: 'links', label: t('inspectorLinks') },
    { value: 'comments', label: t('inspectorComments') },
    { value: 'day', label: t('inspectorDay') },
    { value: 'graph', label: t('inspectorGraph') },
    { value: 'stack', label: stackTabLabel },
  ];

  const { overdueItems, todayItems, tomorrowItems } = useMemo(() => {
    const overdueMap = new Map<string, TaskItem>();
    const todayMap = new Map<string, TaskItem>();
    const tomorrowMap = new Map<string, TaskItem>();

    for (const section of taskSections) {
      for (const item of section.items) {
        const isoDate = extractTaskIsoDate(item);
        const isOverdue =
          !item.done &&
          (section.key === 'overdue' ||
            Boolean(item.overdue) ||
            (isoDate !== null && isoDate < todayIso));
        if (isOverdue) {
          overdueMap.set(item.id, item);
          continue;
        }
        if (isoDate !== null) {
          if (isoDate === todayIso) {
            todayMap.set(item.id, item);
          } else if (isoDate === tomorrowIso) {
            tomorrowMap.set(item.id, item);
          }
          continue;
        }
        if (section.key === 'today') {
          todayMap.set(item.id, item);
        } else if (section.key === 'tomorrow') {
          tomorrowMap.set(item.id, item);
        }
      }
    }

    return {
      overdueItems: Array.from(overdueMap.values()),
      todayItems: Array.from(todayMap.values()),
      tomorrowItems: Array.from(tomorrowMap.values()),
    };
  }, [taskSections, todayIso, tomorrowIso]);

  return (
    <aside className="shell-inspector" aria-label={t('a11yInspector')} data-testid="inspector">
      <SegmentedControl
        options={tabs}
        value={inspectorTab}
        onChange={setInspectorTab}
        ariaLabel={t('a11yInspector')}
        block
        className="shell-inspector__tabs"
        data-testid="inspector-tabs"
      />

      {!pageScoped && (inspectorTab === 'outline' || inspectorTab === 'links') ? (
        <div className="inspector-section" data-testid="inspector-no-page">
          <EmptyState message={t('inspectorNoPage')} />
        </div>
      ) : null}

      {pageScoped && inspectorTab === 'outline' ? (
        <>
          <div className="inspector-section">
            <div className="inspector-section__head">
              <span>{t('inspectorOutline')}</span>
              <Badge>{outline.length}</Badge>
            </div>
            {outline.length === 0 ? (
              <EmptyState message={t('noHeadings')} />
            ) : (
              outline.map((heading) => (
                <button
                  key={heading.id}
                  type="button"
                  className="inspector-outline-btn"
                  data-testid={`inspector-outline-${heading.id}`}
                  style={{
                    paddingLeft: (heading.level - 1) * 12 + 4,
                  }}
                  onClick={() => scrollToHeading(heading.id, heading.text)}
                >
                  {markdownToPreviewText(
                    clozeAnswersOfLine(heading.text, headingIsDeckLine(heading.text), clozeKinds),
                  )}
                </button>
              ))
            )}
          </div>

          <div className="inspector-section" data-testid="inspector-footnotes">
            <div className="inspector-section__head">
              <span>{t('inspectorFootnotesTab')}</span>
              <Badge>{footnotes.length}</Badge>
            </div>
            {footnotes.length === 0 ? (
              <span className="settings-field-desc">{t('inspectorNoFootnotes')}</span>
            ) : (
              footnotes.map((fn) => (
                <button
                  key={`${fn.id}-${fn.index}`}
                  type="button"
                  className="inspector-link-card"
                  onClick={() => {
                    const escapedId =
                      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
                        ? CSS.escape(fn.id)
                        : fn.id.replace(/["\\]/g, '\\$&');
                    const target =
                      document.getElementById(`ofm-fn-${fn.id}`) ??
                      document.getElementById(`ofm-fnref-${fn.id}`) ??
                      document.getElementById(`fn-${fn.id}`) ??
                      document.getElementById(`fnref-${fn.id}`) ??
                      document.querySelector<HTMLElement>(`[data-footnote-id="${escapedId}"]`);
                    if (target && typeof target.scrollIntoView === 'function') {
                      target.scrollIntoView({ behavior: 'smooth', block: 'center' });
                    }
                  }}
                >
                  <span style={{ fontWeight: 600, fontSize: 12 }}>[^{fn.id}]</span>
                  <span style={{ fontSize: 12, color: 'var(--brulion-fg-muted)' }}>
                    {markdownToPreviewText(fn.text)}
                  </span>
                </button>
              ))
            )}
          </div>
        </>
      ) : null}

      {pageScoped && inspectorTab === 'links' ? (
        <>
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

          <div className="inspector-section" data-testid="inspector-unlinked-mentions">
            <div className="inspector-section__head">
              <span>{t('inspectorUnlinkedMentions')}</span>
              <Badge>{backlinks.unlinked.length}</Badge>
            </div>
            {backlinks.unlinked.length === 0 ? (
              <span className="settings-field-desc">{t('graphPreviewNoLinks')}</span>
            ) : (
              backlinks.unlinked.map((ref) => {
                const key = `${ref.pageId}-${ref.blockId}`;
                return (
                  <div key={key} className="inspector-unlinked-card">
                    <button
                      type="button"
                      className="inspector-link-card"
                      onClick={() => void openPage(ref.pageId)}
                    >
                      <span style={{ fontWeight: 600, fontSize: 13 }}>{ref.pageTitle}</span>
                      <span style={{ fontSize: 12, color: 'var(--brulion-fg-muted)' }}>
                        {ref.snippet}
                      </span>
                    </button>
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={linkingKey === key}
                      icon={<Link2 size={12} />}
                      data-testid={`inspector-link-mention-${ref.pageId}`}
                      onClick={() => void handleLinkMention(ref.pageId, ref.snippet, key)}
                    >
                      {t('inspectorLinkMentionBtn')}
                    </Button>
                  </div>
                );
              })
            )}
          </div>

          <div className="inspector-section" data-testid="inspector-outgoing-links">
            <div className="inspector-section__head">
              <span>{t('inspectorOutgoingLinks')}</span>
              <Badge>{outgoing.length + outgoingUnlinked.length}</Badge>
            </div>
            {outgoing.length === 0 && outgoingUnlinked.length === 0 ? (
              <span className="settings-field-desc">{t('graphPreviewNoLinks')}</span>
            ) : (
              <>
                {outgoing.map((ref) => (
                  <button
                    key={`out-${ref.pageId}-${ref.blockId}`}
                    type="button"
                    className="inspector-link-card"
                    onClick={() => void openPage(ref.pageId)}
                  >
                    <span style={{ fontWeight: 600, fontSize: 13 }}>{ref.pageTitle}</span>
                    {ref.snippet ? (
                      <span style={{ fontSize: 12, color: 'var(--brulion-fg-muted)' }}>
                        {ref.snippet}
                      </span>
                    ) : null}
                  </button>
                ))}
                {outgoingUnlinked.map((ref) => (
                  <div key={`out-un-${ref.pageId}-${ref.blockId}`} className="inspector-unlinked-card">
                    <button
                      type="button"
                      className="inspector-link-card"
                      onClick={() => void openPage(ref.pageId)}
                    >
                      <span style={{ fontWeight: 600, fontSize: 13 }}>{ref.pageTitle}</span>
                      <span style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                        {t('inspectorUnlinkedMentions')}
                      </span>
                    </button>
                  </div>
                ))}
              </>
            )}
          </div>
        </>
      ) : null}

      {inspectorTab === 'comments' ? (
        pageScoped ? (
          <CommentsPanel />
        ) : (
          <div className="inspector-section comments-panel" data-testid="comments-panel">
            <EmptyState message={t('commentsNoActivePage')} />
          </div>
        )
      ) : null}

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
            <div className="inspector-section" data-testid="inspector-day-overdue">
              <div
                className="inspector-section__head"
                style={{ color: 'var(--brulion-danger-text)' }}
              >
                <span>{t('tasksSectionOverdue')}</span>
                <Badge kind="danger">{overdueItems.length}</Badge>
              </div>
              {overdueItems.slice(0, DAY_LIST_OVERDUE).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="inspector-link-card"
                  title={item.pageTitle}
                  onClick={() => openTaskSource(item)}
                >
                  <span style={{ fontSize: 13 }}>{markdownToPreviewText(item.text)}</span>
                  <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-danger-text)' }}>
                    {item.dueLabel}
                  </span>
                </button>
              ))}
              {moreTasksRow(overdueItems.length - DAY_LIST_OVERDUE, 'inspector-day-overdue-more')}
            </div>
          ) : null}

          <div className="inspector-section" data-testid="inspector-day-today">
            <div className="inspector-section__head">
              <span>{t('tasksSectionToday')}</span>
              <Badge>{todayItems.length}</Badge>
            </div>
            {todayItems.slice(0, DAY_LIST_TODAY).map((item) => (
              <button
                key={item.id}
                type="button"
                className="inspector-link-card"
                title={item.pageTitle}
                onClick={() => openTaskSource(item)}
              >
                <span style={{ fontSize: 13 }}>{markdownToPreviewText(item.text)}</span>
                {item.reminderLabel ? (
                  <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-reminder)' }}>
                    {item.reminderLabel}
                  </span>
                ) : null}
              </button>
            ))}
            {moreTasksRow(todayItems.length - DAY_LIST_TODAY, 'inspector-day-today-more')}
          </div>

          {tomorrowItems.length > 0 ? (
            <div className="inspector-section" data-testid="inspector-day-tomorrow">
              <div className="inspector-section__head">
                <span>{t('tasksSectionTomorrow')}</span>
                <Badge>{tomorrowItems.length}</Badge>
              </div>
              {tomorrowItems.slice(0, DAY_LIST_TOMORROW).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="inspector-link-card"
                  title={item.pageTitle}
                  onClick={() => openTaskSource(item)}
                >
                  <span style={{ fontSize: 13 }}>{markdownToPreviewText(item.text)}</span>
                </button>
              ))}
              {moreTasksRow(tomorrowItems.length - DAY_LIST_TOMORROW, 'inspector-day-tomorrow-more')}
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
                    {upcomingReminder.time} ({normalizePolishCountdown(upcomingReminder.countdown)})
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
            {activeDestination !== 'tasks' ? (
              <Button
                variant={destinationOwnsPrimaryAction(activeDestination) ? 'secondary' : 'primary'}
                size="sm"
                icon={<Plus size={14} />}
                onClick={() => void navigate({ destination: 'tasks' })}
              >
                {t('addTaskAction')}
              </Button>
            ) : null}
          </div>
        </>
      ) : null}

      {inspectorTab === 'graph' ? (
        <div className="inspector-section" data-testid="inspector-local-graph">
          <div className="inspector-section__head">
            <span>{t('graphLocalToggle')}</span>
            <Badge>{effectiveLocalGraph.nodes.length}</Badge>
          </div>
          {activePage ? (
            <div className="inspector-graph-controls">
              <label className="inspector-graph-depth">
                <span>
                  {t('graphDepthLabel')}: {localDepth}
                </span>
                <input
                  type="range"
                  min={1}
                  max={3}
                  value={localDepth}
                  aria-label={t('graphDepthLabel')}
                  onChange={(e) => setLocalDepth(Number(e.target.value))}
                />
              </label>
              <div className="inspector-graph-toggles">
                <label className="inspector-graph-check">
                  <input
                    type="checkbox"
                    checked={localIncoming}
                    onChange={(e) => setLocalIncoming(e.target.checked)}
                  />
                  <span>{t('graphPreviewIncoming')}</span>
                </label>
                <label className="inspector-graph-check">
                  <input
                    type="checkbox"
                    checked={localOutgoing}
                    onChange={(e) => setLocalOutgoing(e.target.checked)}
                  />
                  <span>{t('graphPreviewOutgoing')}</span>
                </label>
              </div>
            </div>
          ) : null}
          {effectiveLocalGraph.nodes.length === 0 ? (
            <EmptyState message={t('localGraphEmpty')} />
          ) : (
            <svg
              viewBox={localGraphViewBox}
              preserveAspectRatio="xMidYMid meet"
              data-testid="inspector-local-graph-svg"
              style={{ width: '100%', height: 220 }}
            >
              {effectiveLocalGraph.edges.map((edge) => {
                const a = effectiveLocalGraph.nodes.find((n) => n.id === edge.source);
                const b = effectiveLocalGraph.nodes.find((n) => n.id === edge.target);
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
              {effectiveLocalGraph.nodes.map((node) => {
                const isCenter = activePage?.id === node.id || node.isToday;
                return (
                  <g
                    key={node.id}
                    style={{ cursor: 'pointer' }}
                    onClick={() => void openPage(node.id)}
                  >
                    <circle
                      cx={node.x}
                      cy={node.y}
                      r={isCenter ? 7 : 5}
                      fill={isCenter ? 'var(--brulion-accent)' : 'var(--brulion-bg-canvas)'}
                      stroke={isCenter ? 'var(--brulion-accent)' : 'var(--brulion-fg)'}
                      strokeWidth={2}
                    />
                    <text
                      x={node.x}
                      y={node.y + 18}
                      textAnchor="middle"
                      fill="var(--brulion-fg-muted)"
                      fontSize="11"
                    >
                      {node.title.slice(0, 18)}
                    </text>
                  </g>
                );
              })}
            </svg>
          )}
        </div>
      ) : null}

      {inspectorTab === 'stack' ? (
        <div className="inspector-stack" data-testid="inspector-stack-panel">
          {!isPhone || stackedPages.length > 0 ? (
            <div className="inspector-stack__header">
              {!isPhone ? <span className="inspector-stack__hint">{stackHintLabel}</span> : null}
              {stackedPages.length > 0 ? (
                <button
                  type="button"
                  className="inspector-stack__clear"
                  data-testid="inspector-stack-clear"
                  onClick={clearSidebarStack}
                >
                  {stackClearLabel}
                </button>
              ) : null}
            </div>
          ) : null}

          {stackedPages.length === 0 ? (
            <EmptyState message={stackEmptyLabel} />
          ) : (
            <div className="inspector-stack__list">
              {stackedPages.map((card) => {
                const previewLines = card.collapsed ? [] : parseStackPreviewLines(card.content);
                return (
                  <article
                    key={card.id}
                    className={`inspector-stack__card${card.collapsed ? ' inspector-stack__card--collapsed' : ''}`}
                    data-testid={`inspector-stack-card-${card.id}`}
                  >
                    <div
                      className={`inspector-stack__card-head${card.collapsed ? '' : ' inspector-stack__card-head--expanded'}`}
                    >
                      <button
                        type="button"
                        className="inspector-stack__toggle"
                        data-testid={`inspector-stack-toggle-${card.id}`}
                        aria-expanded={!card.collapsed}
                        aria-label={t(card.collapsed ? 'inspectorStackExpand' : 'inspectorStackCollapse', {
                          title: card.title,
                        })}
                        onClick={() => toggleStackCard(card.id)}
                      >
                        {card.collapsed ? (
                          <ChevronRight size={14} aria-hidden="true" />
                        ) : (
                          <ChevronDown size={14} aria-hidden="true" />
                        )}
                      </button>
                      <button
                        type="button"
                        className="inspector-stack__title"
                        title={card.title}
                        onClick={(e) => {
                          if (e.altKey && hasSidePanes()) {
                            e.preventDefault();
                            void openInSplitPane(card.id);
                            return;
                          }
                          void openPage(card.id);
                        }}
                      >
                        {card.title}
                      </button>
                      <div className="inspector-stack__actions">
                        <button
                          type="button"
                          className="inspector-stack__action"
                          data-testid={`inspector-stack-open-${card.id}`}
                          title={stackOpenMainLabel}
                          aria-label={stackOpenMainLabel}
                          onClick={() => void openPage(card.id)}
                        >
                          ↗
                        </button>
                        <button
                          type="button"
                          className="inspector-stack__action inspector-stack__action--remove"
                          data-testid={`inspector-stack-remove-${card.id}`}
                          title={stackRemoveLabel}
                          aria-label={stackRemoveLabel}
                          onClick={() => removeFromSidebarStack(card.id)}
                        >
                          ×
                        </button>
                      </div>
                    </div>

                    {!card.collapsed ? (
                      <div className="inspector-stack__body">
                        {card.tags.length > 0 ? (
                          <div className="inspector-stack__tags">
                            {card.tags.map((tag) => (
                              <button
                                key={tag}
                                type="button"
                                className="inspector-stack__tag"
                                onClick={() => {
                                  setActiveTag(tag);
                                  void navigate({ destination: 'tags', tag });
                                }}
                              >
                                #{tag}
                              </button>
                            ))}
                          </div>
                        ) : null}

                        {card.loading && previewLines.length === 0 ? (
                          <span className="inspector-stack__loading">…</span>
                        ) : previewLines.length > 0 ? (
                          <div className="inspector-stack__lines">
                            {card.encrypted ? <EncryptedTextOnScreen pageId={card.id} /> : null}
                            {previewLines.map((line, idx) => {
                              const openLink = (target: string) => {
                                void followLink(target, { fromPageId: card.id });
                              };
                              const clickTag = (tag: string) => {
                                setActiveTag(tag);
                                void navigate({ destination: 'tags', tag });
                              };
                              if (line.kind === 'heading') {
                                const headingLevel = Math.min(3, Math.max(1, line.level ?? 1));
                                return (
                                  <div
                                    key={`${card.id}-h-${idx}`}
                                    className={`inspector-stack__heading inspector-stack__heading--h${headingLevel}`}
                                  >
                                    <InlineMarkdown
                                      text={line.text}
                                      onOpenLink={openLink}
                                      onClickTag={clickTag}
                                    />
                                  </div>
                                );
                              }
                              if (line.kind === 'bullet') {
                                return (
                                  <div
                                    key={`${card.id}-b-${idx}`}
                                    className="inspector-stack__bullet"
                                    style={
                                      line.indent > 0
                                        ? { paddingLeft: line.indent * 14 }
                                        : undefined
                                    }
                                  >
                                    <span
                                      className="inspector-stack__bullet-dot"
                                      aria-hidden="true"
                                    >
                                      {line.taskState === 'done'
                                        ? '☑'
                                        : line.taskState === 'open'
                                          ? '☐'
                                          : '•'}
                                    </span>
                                    <span className="inspector-stack__line">
                                      <InlineMarkdown
                                        text={line.text}
                                        onOpenLink={openLink}
                                        onClickTag={clickTag}
                                      />
                                    </span>
                                  </div>
                                );
                              }
                              return (
                                <div key={`${card.id}-l-${idx}`} className="inspector-stack__line">
                                  <InlineMarkdown
                                    text={line.text}
                                    onOpenLink={openLink}
                                    onClickTag={clickTag}
                                  />
                                </div>
                              );
                            })}
                          </div>
                        ) : null}
                      </div>
                    ) : null}
                  </article>
                );
              })}
            </div>
          )}
        </div>
      ) : null}

      <InspectorExtensionPanels
        isJournal={
          activeDestination === 'journal' ||
          Boolean(activePage?.id && /^\d{4}-\d{2}-\d{2}/.test(activePage.id.split('/').pop() ?? ''))
        }
        isPage={pageScoped}
        pageTitle={activePage?.title}
        pagePath={activePage?.id}
        date={
          activePage?.id?.match(/(\d{4}-\d{2}-\d{2})/)?.[1] ??
          (activeDestination === 'journal' ? todayIso : undefined)
        }
      />
    </aside>
  );
}
