import type {
  CalendarItem,
  GraphEdge,
  GraphNode,
  PageDetail,
  ReplaceFileMatch,
  ReplacePageRef,
  RpcParams,
  SavedTaskQuery,
  SearchResult,
  TabItem,
  TagEntry,
  TaskItem,
  TaskSectionKey,
} from '../../../protocol';
import { sameTabTarget, JOURNAL_TAB_TITLE } from '../theme';
import { normalizeForMatch, recomputeBlockMeta, blocksToMarkdown, mockContentHash, compileReplaceRegex, countRegexMatches, applyTextReplacement } from '../blocks';
import { RpcCallError } from '../../../client';
import type { MockContext, MockHandlerMap } from '../types';

export type TasksSearchMethod =
  | 'tasks.list'
  | 'tasks.toggle'
  | 'tasks.add'
  | 'tasks.update'
  | 'tasks.timeSummary'
  | 'tasks.savedQueries'
  | 'tasks.saveQuery'
  | 'tasks.deleteQuery'
  | 'calendar.range'
  | 'search.query'
  | 'search.savedList'
  | 'search.save'
  | 'search.delete'
  | 'tags.list'
  | 'tags.rename'
  | 'tags.blocks'
  | 'graph.data'
  | 'graph.saveConfig'
  | 'commands.list'
  | 'commands.run'
  | 'tabs.state'
  | 'tabs.open'
  | 'tabs.close'
  | 'tabs.select'
  | 'tabs.pin'
  | 'replace.preview'
  | 'replace.apply'
  | 'replace.undo';

export function createTasksSearchHandlers(ctx: MockContext): Pick<MockHandlerMap, TasksSearchMethod> {
  return {
    'tasks.list': (params) => {
    const p = params as RpcParams<'tasks.list'>;
    return ctx.buildTasksList(p);
    },

    'tasks.toggle': (params) => {
    const p = params as RpcParams<'tasks.toggle'>;
    let toggled: TaskItem | null = null;
    ctx.tasks = ctx.tasks.map((item) => {
      if (item.id !== p.taskId) return item;
      const nextDone = p.done ?? !item.done;
      toggled = { ...item, done: nextDone };
      return toggled;
    });
    if (!toggled) {
      throw new Error(`Task not found: ${p.taskId}`);
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'tasks' });
    return { task: toggled, counts: ctx.computeTaskCounts() };
    },

    'tasks.add': (params) => {
    const p = params as RpcParams<'tasks.add'>;
    const text = p.text.trim();
    const isoDue =
      p.due && /^\d{4}-\d{2}-\d{2}$/.test(p.due.trim())
        ? p.due.trim()
        : p.due === 'tomorrow'
          ? '2026-12-08'
          : '2026-12-07';
    const section: TaskSectionKey =
      isoDue === '2026-12-08' ? 'tomorrow' : isoDue > '2026-12-08' ? 'thisWeek' : 'today';
    const dueLabel =
      isoDue === '2026-12-07' ? 'dziś' : isoDue === '2026-12-08' ? 'wt 8 gru' : isoDue;
    const tags = Array.from(text.matchAll(/#([\p{L}\p{N}_/-]+)/gu), (m) => m[1] ?? '');
    const targetDate =
      p.journalDate && /^\d{4}-\d{2}-\d{2}$/.test(p.journalDate.trim())
        ? p.journalDate.trim()
        : isoDue;
    const pageId = p.pageId ?? `journal-${targetDate}`;
    const pageTitle = ctx.pages.get(pageId)?.title ?? targetDate;
    const item: TaskItem = {
      id: ctx.nextId('task'),
      text,
      done: false,
      section,
      dueLabel,
      reminderLabel: p.reminder,
      priority: p.priority,
      status: 'todo',
      tags,
      pageId,
      pageTitle,
    };
    ctx.tasks = [item, ...ctx.tasks];
    const remTimeMatch = p.reminder?.match(/(\d{2}:\d{2})/);
    const calKind: CalendarItem['kind'] = p.reminder
      ? p.alarm
        ? 'alarm'
        : 'reminder'
      : 'task';
    ctx.calendarItems = [
      ...ctx.calendarItems,
      {
        id: ctx.nextId('cal'),
        date: isoDue,
        ...(remTimeMatch?.[1] ? { time: remTimeMatch[1] } : {}),
        title: text,
        kind: calKind,
        pageId,
        done: false,
      },
    ];
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'tasks' });
    return { task: item, counts: ctx.computeTaskCounts() };
    },

    'tasks.update': (params) => {
    const p = params as RpcParams<'tasks.update'>;
    let updated: TaskItem | null = null;
    ctx.tasks = ctx.tasks.map((item) => {
      if (item.id !== p.taskId) return item;
      const next = { ...item };
      if (p.due !== undefined) {
        if (p.due === '') {
          delete next.dueDate;
          delete next.dueLabel;
          delete next.overdue;
          next.section = 'later';
        } else if (p.due === 'tomorrow' || p.due === '2026-12-08') {
          next.dueDate = '2026-12-08';
          next.dueLabel = 'wt 8 gru';
          next.overdue = false;
          next.section = 'tomorrow';
        } else if (p.due === 'today' || p.due === '2026-12-07') {
          next.dueDate = '2026-12-07';
          next.dueLabel = 'dziś';
          next.overdue = false;
          next.section = 'today';
        } else {
          next.dueDate = p.due;
          next.dueLabel = p.due;
          next.overdue = false;
          next.section = p.due <= '2026-12-13' ? 'thisWeek' : 'later';
        }
      }
      if (p.scheduled !== undefined) {
        if (p.scheduled === '') delete next.scheduledDate;
        else next.scheduledDate = p.scheduled;
      }
      if (p.reminder !== undefined) {
        if (p.reminder === '') delete next.reminderLabel;
        else next.reminderLabel = p.reminder;
      }
      if (p.status !== undefined) {
        next.status = p.status;
        next.done = p.status === 'done' || p.status === 'cancelled';
      }
      if (p.priority !== undefined) {
        if (p.priority === 'high' || p.priority === 'medium' || p.priority === 'low') {
          next.priority = p.priority;
        } else {
          delete next.priority;
        }
      }
      if (p.clockAction === 'start') {
        next.clockRunning = true;
        next.clockedSeconds = (next.clockedSeconds ?? 0) + 60;
      } else if (p.clockAction === 'stop') {
        next.clockRunning = false;
      }
      updated = next;
      return next;
    });
    if (!updated) {
      throw new Error(`Task not found: ${p.taskId}`);
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'tasks' });
    return { task: updated, counts: ctx.computeTaskCounts() };
    },

    'tasks.timeSummary': () => {
    const clocked = ctx.tasks.filter((t) => (t.clockedSeconds ?? 0) > 0);
    const totalSeconds = clocked.reduce((acc, t) => acc + (t.clockedSeconds ?? 0), 0);
    return {
      rows: clocked.map((t) => ({
        key: t.id,
        label: t.text,
        seconds: t.clockedSeconds ?? 0,
        duration: `${Math.max(1, Math.round((t.clockedSeconds ?? 0) / 60))} min`,
        tasks: 1,
        path: t.pageId,
        line: 1,
      })),
      totalSeconds,
      totalLabel: totalSeconds > 0 ? `${Math.max(1, Math.round(totalSeconds / 60))} min` : '0 min',
      tasks: clocked.length,
    };
    },

    'tasks.savedQueries': () => {
    return { queries: ctx.savedTaskQueries.map((q) => ({ ...q })) };
    },

    'tasks.saveQuery': (params) => {
    const p = params as RpcParams<'tasks.saveQuery'>;
    const id = p.id?.trim() || ctx.nextId('tq');
    const next: SavedTaskQuery = {
      id,
      name: p.name.trim(),
      queryText: p.queryText?.trim() ?? 'type:tasks status:open',
      filter: p.filter ?? 'all',
      search: p.search ?? '',
      statuses: p.statuses ?? [],
      priorities: p.priorities ?? [],
      tags: p.tags ?? [],
      pages: p.pages ?? [],
      groupBy: p.groupBy ?? 'date',
      sortBy: p.sortBy ?? 'due',
    };
    const exists = ctx.savedTaskQueries.some((q) => q.id === id);
    ctx.savedTaskQueries = exists
      ? ctx.savedTaskQueries.map((q) => (q.id === id ? next : q))
      : [...ctx.savedTaskQueries, next];
    return { queries: ctx.savedTaskQueries.map((q) => ({ ...q })) };
    },

    'tasks.deleteQuery': (params) => {
    const p = params as RpcParams<'tasks.deleteQuery'>;
    const before = ctx.savedTaskQueries.length;
    ctx.savedTaskQueries = ctx.savedTaskQueries.filter((q) => q.id !== p.id);
    return {
      deleted: ctx.savedTaskQueries.length < before,
      queries: ctx.savedTaskQueries.map((q) => ({ ...q })),
    };
    },

    'calendar.range': (params) => {
    const p = params as RpcParams<'calendar.range'>;
    const items = ctx.calendarItems.filter((item) => item.date >= p.start && item.date <= p.end);
    return {
      start: p.start,
      end: p.end,
      today: '2026-12-07',
      items,
    };
    },

    'search.query': (params) => {
    const p = params as RpcParams<'search.query'>;
    const trimmed = p.query.trim();
    const rawTokens = trimmed.split(/\s+/).filter(Boolean);
    const compiledRegexes: RegExp[] = [];
    const plainTerms: string[] = [];
    const compileMockRegex = (pattern: string) => {
      try {
        return new RegExp(pattern, p.caseSensitive ? 'u' : 'iu');
      } catch (err) {
        const detail = err instanceof Error ? err.message : String(err);
        throw new RpcCallError(`Invalid regular expression: ${detail}`, 'invalid_params');
      }
    };
    for (const tok of rawTokens) {
      const body = tok.startsWith('-') && tok.length > 1 ? tok.slice(1) : tok;
      if (body.length >= 3 && body.startsWith('/') && body.endsWith('/')) {
        compiledRegexes.push(compileMockRegex(body.slice(1, -1)));
      } else if (p.regex) {
        compiledRegexes.push(compileMockRegex(body));
      } else {
        const folded = normalizeForMatch(tok);
        if (folded) plainTerms.push(folded);
      }
    }
    const results: SearchResult[] = [];
    const hasConditions = compiledRegexes.length > 0 || plainTerms.length > 0;

    for (const page of ctx.pages.values()) {
      const matchesText = (rawText: string) => {
        if (!hasConditions) return false;
        const hay = p.caseSensitive ? rawText : normalizeForMatch(rawText);
        return (
          plainTerms.every((term) => hay.includes(term)) &&
          compiledRegexes.every((re) => re.test(rawText))
        );
      };
      const matchingBlocks = page.blocks.filter((b) =>
        matchesText(`${page.title} ${b.text} ${(b.tags ?? []).join(' ')}`),
      );
      const titleMatches = matchesText(page.title);
      if (titleMatches || matchingBlocks.length > 0) {
        const first = matchingBlocks[0] ?? page.blocks[0];
        results.push({
          id: `sr-${page.id}`,
          pageId: page.id,
          pageTitle: page.title,
          folderName: page.folderName,
          kind: page.folderId === 'folder-journals' ? 'journal' : first?.isTask ? 'task' : 'page',
          snippet: first?.text || page.title,
          matchedTerms: rawTokens,
          tags: page.tags,
          extraMatches: Math.max(0, matchingBlocks.length - 1),
        });
      }
    }
    return {
      query: p.query,
      total: results.length,
      results: results.slice(0, p.limit ?? 25),
    };
    },

    'search.savedList': () => {
    return { items: [...ctx.mockSavedSearches] };
    },

    'search.save': (params) => {
    const p = params as RpcParams<'search.save'>;
    const id = `ss-${p.name.toLowerCase().replace(/[^a-z0-9]+/g, '-') || Date.now()}`;
    const entry = {
      id,
      name: p.name.trim(),
      query: p.query.trim(),
      semantic: Boolean(p.semantic),
      createdAt: '2026-12-09',
    };
    ctx.mockSavedSearches = [entry, ...ctx.mockSavedSearches.filter((s) => s.id !== id)];
    return { items: [...ctx.mockSavedSearches] };
    },

    'search.delete': (params) => {
    const p = params as RpcParams<'search.delete'>;
    ctx.mockSavedSearches = ctx.mockSavedSearches.filter((s) => s.id !== p.id);
    return { items: [...ctx.mockSavedSearches] };
    },

    'tags.list': () => {
    const tagMap = new Map<string, Set<string>>();
    for (const page of ctx.pages.values()) {
      for (const tag of page.tags) {
        const set = tagMap.get(tag) ?? new Set<string>();
        set.add(page.id);
        tagMap.set(tag, set);
      }
      for (const block of page.blocks) {
        for (const tag of block.tags ?? []) {
          const set = tagMap.get(tag) ?? new Set<string>();
          set.add(page.id);
          tagMap.set(tag, set);
        }
      }
    }
    const entries: TagEntry[] = Array.from(tagMap.entries())
      .map(([name, pageSet]) => {
        const slash = name.lastIndexOf('/');
        return {
          name,
          count: pageSet.size,
          parent: slash > 0 ? name.slice(0, slash) : undefined,
          pageIds: Array.from(pageSet),
        };
      })
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
    return { tags: entries };
    },

    'tags.rename': (params) => {
    const p = params as RpcParams<'tags.rename'>;
    const oldT = p.oldTag.trim().replace(/^#/, '');
    const newT = p.newTag.trim().replace(/^#/, '');
    let updatedPages = 0;
    let replacements = 0;
    if (oldT && newT && oldT !== newT) {
      const rx = new RegExp(`#${oldT.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?=/|\\b)`, 'gi');
      for (const [id, pg] of ctx.pages.entries()) {
        const matches = pg.content.match(rx)?.length ?? 0;
        if (matches > 0 || pg.tags.some((tg) => tg === oldT || tg.startsWith(`${oldT}/`))) {
          const nextContent = pg.content.replace(rx, `#${newT}`);
          const nextTags = pg.tags.map((tg) =>
            tg === oldT ? newT : tg.startsWith(`${oldT}/`) ? `${newT}${tg.slice(oldT.length)}` : tg,
          );
          ctx.pages.set(id, { ...pg, content: nextContent, tags: nextTags });
          updatedPages += 1;
          replacements += Math.max(1, matches);
        }
      }
    }
    const tagCounts = new Map<string, number>();
    for (const pg of ctx.pages.values()) {
      for (const tg of pg.tags) tagCounts.set(tg, (tagCounts.get(tg) ?? 0) + 1);
    }
    const tagsOut = Array.from(tagCounts.entries()).map(([name, count]) => ({
      name,
      count,
      parent: name.includes('/') ? name.split('/').slice(0, -1).join('/') : undefined,
      pageIds: Array.from(ctx.pages.values())
        .filter((pg) => pg.tags.includes(name))
        .map((pg) => pg.id),
    }));
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { updatedPages, replacements, tags: tagsOut };
    },

    'tags.blocks': (params) => {
    const p = params as RpcParams<'tags.blocks'>;
    const wanted = p.tag.trim().replace(/^#/, '').toLowerCase();
    const items: Array<{
      pageId: string;
      pageTitle: string;
      blockId: string;
      line: number;
      text: string;
      tags: string[];
    }> = [];
    for (const pg of ctx.pages.values()) {
      pg.blocks.forEach((b, idx) => {
        const bTags = (b.tags ?? []).map((x) => x.toLowerCase());
        if (
          bTags.some((x) => x === wanted || x.startsWith(`${wanted}/`)) ||
          b.text.toLowerCase().includes(`#${wanted}`)
        ) {
          items.push({
            pageId: pg.id,
            pageTitle: pg.title,
            blockId: b.id,
            line: idx,
            text: b.text.slice(0, 200),
            tags: b.tags ?? [wanted],
          });
        }
      });
    }
    const offset = Math.max(0, p.offset ?? 0);
    const limit = p.limit ?? 50;
    return {
      items: items.slice(offset, offset + limit),
      total: items.length,
    };
    },

    'graph.data': () => {
    const pageList = Array.from(ctx.pages.values());
    const byTitle = new Map<string, PageDetail>();
    for (const page of pageList) {
      byTitle.set(normalizeForMatch(page.title), page);
    }
    const edges: GraphEdge[] = [];
    const edgeKeys = new Set<string>();
    const degree = new Map<string, number>();

    for (const page of pageList) {
      for (const block of page.blocks) {
        for (const linkTitle of block.links ?? []) {
          const target = byTitle.get(normalizeForMatch(linkTitle));
          if (target && target.id !== page.id) {
            const key = [page.id, target.id].sort().join('::');
            if (!edgeKeys.has(key)) {
              edgeKeys.add(key);
              edges.push({ source: page.id, target: target.id });
              degree.set(page.id, (degree.get(page.id) ?? 0) + 1);
              degree.set(target.id, (degree.get(target.id) ?? 0) + 1);
            }
          }
        }
      }
    }

    const total = Math.max(1, pageList.length);
    const nodes: GraphNode[] = pageList.map((page, index) => {
      const angle = (index / total) * Math.PI * 2 - Math.PI / 2;
      const radius = page.id === 'journal-2026-12-07' ? 0 : 120;
      return {
        id: page.id,
        title: page.title,
        isToday: page.id === 'journal-2026-12-07',
        isJournal: page.folderId === 'folder-journals',
        connections: degree.get(page.id) ?? 0,
        x: Math.round(220 + Math.cos(angle) * radius),
        y: Math.round(160 + Math.sin(angle) * radius),
      };
    });
    return { nodes, edges };
    },

    'graph.saveConfig': (params) => {
    const p = params as RpcParams<'graph.saveConfig'>;
    // Rust reads a left-out key as its zero value (`GraphConfigDto`'s `#[serde(default)]`).
    ctx.mockGraphConfig = {
      centerStrength: p.config.centerStrength ?? 0,
      colorGroups: [...(p.config.colorGroups ?? [])],
      linkDistance: p.config.linkDistance ?? 0,
      linkStrength: p.config.linkStrength ?? 0,
      repelStrength: p.config.repelStrength ?? 0,
      showArrows: p.config.showArrows ?? false,
      showAttachments: p.config.showAttachments ?? false,
      showOrphans: p.config.showOrphans ?? false,
      showTags: p.config.showTags ?? false,
    };
    return ctx.mockGraphConfig;
    },

    'commands.list': (params) => {
    const p = params as RpcParams<'commands.list'>;
    const isExtOn = (id: string) => {
      const found = ctx.extensions.find(
        (e) =>
          e.id === id ||
          (id === 'nawyki' && e.id === 'ext-habits') ||
          (id === 'fiszki' && e.id === 'ext-flashcards') ||
          (id === 'silownia' && e.id === 'ext-gym'),
      );
      return found ? found.enabled : true;
    };
    const all = ctx.buildCommands().filter((cmd) => {
      if (cmd.id === 'go-habits') return isExtOn('nawyki');
      if (cmd.id === 'go-flashcards') return isExtOn('fiszki');
      if (cmd.id === 'go-gym') return isExtOn('silownia');
      return true;
    });
    const q = normalizeForMatch((p.query ?? '').trim());
    const filtered =
      q.length === 0
        ? all
        : all.filter((cmd) => {
            const hay = normalizeForMatch(
              `${cmd.title} ${cmd.description ?? ''} ${(cmd.keywords ?? []).join(' ')}`,
            );
            return hay.includes(q);
          });
    return { commands: filtered, recentIds: [...ctx.recentCommandIds] };
    },

    'commands.run': async (params) => {
    const p = params as RpcParams<'commands.run'>;
    ctx.recentCommandIds = [p.commandId, ...ctx.recentCommandIds.filter((id) => id !== p.commandId)].slice(0, 4);
    switch (p.commandId) {
      case 'go-journal':
        return { ok: true, navigate: { destination: 'journal' } };
      case 'go-tasks':
        return { ok: true, navigate: { destination: 'tasks' } };
      case 'go-calendar':
        return { ok: true, navigate: { destination: 'calendar' } };
      case 'go-flashcards':
        return { ok: true, navigate: { destination: 'flashcards' } };
      case 'go-habits':
        return { ok: true, navigate: { destination: 'habits' } };
      case 'go-gym':
        return { ok: true, navigate: { destination: 'gym' } };
      case 'go-canvas':
        return { ok: true, navigate: { destination: 'canvas', canvasId: 'canvas-main' } };
      case 'go-agents':
        return { ok: true, navigate: { destination: 'agents' } };
      case 'go-projects':
        return { ok: true, navigate: { destination: 'projects' } };
      case 'go-extensions':
        return { ok: true, navigate: { destination: 'extensions' } };
      case 'go-settings':
        return { ok: true, navigate: { destination: 'settings' } };
      case 'go-attachments':
        return { ok: true, navigate: { destination: 'attachments' } };
      case 'new-page': {
        const created = await ctx.call('page.create', { title: p.argument });
        return {
          ok: true,
          navigate: { destination: 'page', pageId: created.id },
        };
      }
      case 'new-folder': {
        if (p.argument?.trim()) {
          const created = await ctx.call('folder.create', { name: p.argument.trim() });
          return { ok: true, message: created.path };
        }
        return { ok: true };
      }
      case 'new-tab': {
        const target = { destination: 'allPages' as const };
        await ctx.call('tabs.open', { target, activate: true });
        return { ok: true, navigate: target };
      }
      case 'move-page': {
        return { ok: true };
      }
      case 'toggle-theme': {
        await ctx.call('theme.setAppearance', { dark: !ctx.settings.dark });
        return { ok: true };
      }
      case 'toggle-outline-style': {
        await ctx.call('theme.setAppearance', {
          outlineStyle: ctx.settings.outlineStyle === 'dots' ? 'lines' : 'dots',
        });
        return { ok: true };
      }
      case 'sync-now': {
        await ctx.call('sync.trigger', {});
        return { ok: true };
      }
      case 'open-docs':
        throw new RpcCallError(
          'The documentation is a notebook of its own: open it with vault.openDocs',
          'refused',
        );
      default:
        return { ok: true };
    }
    },

    'tabs.state': () => {
    return { tabs: [...ctx.tabs], activeTabId: ctx.activeTabId };
    },

    'tabs.open': (params) => {
    const p = params as RpcParams<'tabs.open'>;
    const existing = ctx.tabs.find((t) => sameTabTarget(t.target, p.target));
    if (existing) {
      if (p.activate !== false) {
        ctx.activeTabId = existing.id;
      }
      return { tabs: [...ctx.tabs], activeTabId: ctx.activeTabId };
    }
    const resolvedTitle =
      p.title ??
      (p.target.pageId ? ctx.pages.get(p.target.pageId)?.title : undefined) ??
      p.target.destination;
    if (p.replace === true) {
      const activeIdx = ctx.tabs.findIndex((t) => t.id === ctx.activeTabId);
      const activeTab = activeIdx >= 0 ? ctx.tabs[activeIdx] : undefined;
      if (activeTab && !activeTab.pinned) {
        const updated: TabItem = {
          ...activeTab,
          title: resolvedTitle,
          target: p.target,
        };
        ctx.tabs = ctx.tabs.map((t, i) => (i === activeIdx ? updated : t));
        return { tabs: [...ctx.tabs], activeTabId: ctx.activeTabId };
      }
    }
    const tab: TabItem = {
      id: ctx.nextId('tab'),
      title: resolvedTitle,
      target: p.target,
    };
    ctx.tabs = [...ctx.tabs, tab];
    if (p.activate !== false) {
      ctx.activeTabId = tab.id;
    }
    return { tabs: [...ctx.tabs], activeTabId: ctx.activeTabId };
    },

    'tabs.close': (params) => {
    const p = params as RpcParams<'tabs.close'>;
    const idx = ctx.tabs.findIndex((t) => t.id === p.tabId);
    // Rust `tabs_close`: a pinned tab is never closed; the state comes back unchanged.
    if (idx >= 0 && !ctx.tabs[idx]!.pinned) {
      ctx.tabs = ctx.tabs.filter((t) => t.id !== p.tabId);
      if (ctx.tabs.length === 0) {
        ctx.tabs = [
          {
            id: 'tab-journal',
            title: JOURNAL_TAB_TITLE[ctx.settings.language],
            target: { destination: 'journal' },
          },
        ];
      }
      if (ctx.activeTabId === p.tabId) {
        ctx.activeTabId = (ctx.tabs[Math.max(0, idx - 1)] ?? ctx.tabs[0])!.id;
      }
    }
    return { tabs: [...ctx.tabs], activeTabId: ctx.activeTabId };
    },

    'tabs.select': (params) => {
    const p = params as RpcParams<'tabs.select'>;
    if (ctx.tabs.some((t) => t.id === p.tabId)) {
      ctx.activeTabId = p.tabId;
    }
    return { tabs: [...ctx.tabs], activeTabId: ctx.activeTabId };
    },

    'tabs.pin': (params) => {
    const p = params as RpcParams<'tabs.pin'>;
    ctx.tabs = ctx.tabs.map((t) => (t.id === p.tabId ? { ...t, pinned: p.pinned || undefined } : t));
    ctx.tabs.sort((a, b) => Number(!a.pinned) - Number(!b.pinned));
    return { tabs: ctx.tabs.map((t) => ({ ...t })), activeTabId: ctx.activeTabId };
    },

    'replace.preview': (params) => {
    const p = params as RpcParams<'replace.preview'>;
    const re = compileReplaceRegex(p.find, Boolean(p.caseSensitive), Boolean(p.regex));
    if (!re) {
      return { totalMatches: 0, files: [] };
    }
    const files: ReplaceFileMatch[] = [];
    let totalMatches = 0;

    for (const page of ctx.pages.values()) {
      let pageMatches = 0;
      const samples: { line: number; before: string; after: string }[] = [];

      page.blocks.forEach((block, idx) => {
        const count = countRegexMatches(block.text, re);
        if (count > 0) {
          pageMatches += count;
          if (samples.length < 5) {
            samples.push({
              line: idx + 1,
              before: block.text,
              after: applyTextReplacement(block.text, re, p.replace, Boolean(p.regex)),
            });
          }
        }
      });

      if (pageMatches > 0) {
        totalMatches += pageMatches;
        files.push({
          pageId: page.id,
          pageTitle: page.title,
          count: pageMatches,
          hash: mockContentHash(page.content),
          samples,
        });
      }
    }

    return { totalMatches, files };
    },

    'replace.apply': (params) => {
    const p = params as RpcParams<'replace.apply'>;
    const re = compileReplaceRegex(p.find, Boolean(p.caseSensitive), Boolean(p.regex));
    if (!re) {
      return {
        replacedCount: 0,
        modifiedPages: 0,
        changed: [],
        failed: [],
        undoToken: null,
      };
    }
    const changed: ReplacePageRef[] = [];
    const replaced: NonNullable<typeof ctx.replaceUndo>['pages'] = [];
    const allowedIds = p.pageIds !== undefined ? new Set(p.pageIds) : null;
    let replacedCount = 0;
    let modifiedPages = 0;

    for (const page of ctx.pages.values()) {
      if (allowedIds && !allowedIds.has(page.id)) {
        continue;
      }
      let pageHits = 0;
      const nextBlocks = page.blocks.map((block) => {
        const count = countRegexMatches(block.text, re);
        if (count === 0) return block;
        pageHits += count;
        return {
          ...block,
          text: applyTextReplacement(block.text, re, p.replace, Boolean(p.regex)),
        };
      });

      const expected = p.expectedHashes?.[page.id];
      if (expected !== undefined && expected !== mockContentHash(page.content)) {
        changed.push({ pageId: page.id, pageTitle: page.title });
        continue;
      }
      if (pageHits > 0) {
        ctx.pushUndoSnapshot(page);
        const normalized = recomputeBlockMeta(nextBlocks);
        const updated: PageDetail = {
          ...page,
          blocks: normalized,
          content: blocksToMarkdown(normalized),
          updatedAt: 'teraz',
        };
        ctx.pages.set(page.id, updated);
        replaced.push({ before: page, after: updated.content });
        replacedCount += pageHits;
        modifiedPages += 1;
      }
    }

    if (modifiedPages > 0) {
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    }

    if (replaced.length > 0) {
      ctx.replaceUndo = { token: ctx.nextId('replace'), pages: replaced };
    }
    return {
      replacedCount,
      modifiedPages,
      changed,
      failed: [],
      undoToken: replaced.length > 0 ? (ctx.replaceUndo?.token ?? null) : null,
    };
    },

    'replace.undo': (params) => {
    const p = params as RpcParams<'replace.undo'>;
    if (!ctx.replaceUndo || ctx.replaceUndo.token !== p.token) {
      throw new RpcCallError('This replace can no longer be undone', 'not_found');
    }
    const left: ReplacePageRef[] = [];
    let restoredPages = 0;
    for (const { before, after } of ctx.replaceUndo.pages) {
      if (ctx.pages.get(before.id)?.content === after) {
        ctx.pages.set(before.id, before);
        restoredPages += 1;
      } else {
        left.push({ pageId: before.id, pageTitle: before.title });
      }
    }
    ctx.replaceUndo = null;
    if (restoredPages > 0) {
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    }
    return { restoredPages, changed: left, failed: [] };
    },
  };
}
