import {
  AlarmClock,
  AlertCircle,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Calendar,
  CalendarClock,
  Check,
  ChevronDown,
  ChevronRight,
  Code2,
  ExternalLink,
  Play,
  Plus,
  RefreshCw,
  Repeat,
  Search,
  SlidersHorizontal,
  Square,
  Timer,
  Trash2,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type SyntheticEvent,
  type TouchEvent,
} from 'react';
import { Badge, Button, Chip, EmptyState, useLongPress } from '@/components';
import { TaskDependencyDialog } from '@/shell/TaskDependencyDialog';
import {
  TaskStatusMenu,
  type TaskMenuAnchor,
  type TaskPriorityValue,
  type TaskStateValue,
} from '@/shell/TaskStatusMenu';
import { caldavSyncResultText } from '@/i18n/caldavSyncText';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  normalizeRpcError,
  type SavedTaskQuery,
  type TaskDependencyRef,
  type TaskFilter,
  type TaskGroupBy,
  type TaskItem,
  type TaskPriority,
  type TaskSectionKey,
  type TaskSortBy,
  type TaskStatusKind,
  type TasksListParams,
  type TasksTimeGroup,
  type TasksTimeRange,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { getPageLookup, PageLookupContext } from '@/shell/pageLookup';
import { markdownToPreviewText } from '@/shell/plainText';
import { isNewTaskOnItsWay, setNewTaskOnItsWay } from '@/shell/sessionDrafts';
import { holdQuitFor, useNewTaskDraft } from '@/shell/useTypedDrafts';
import { useViewport } from '@/shell/useViewport';
import { useVirtualList } from '@/shell/useVirtualList';
import { useAppStore } from '@/store/appStore';
import { isRowInSight, keepRowAboveCard, scrollPane } from './keepRowAboveCard';
import { TaskDependencyChips } from './TaskDependencyChips';
import { TasksQueryDialog } from './TasksQueryDialog';
import { TasksTimeDialog } from './TasksTimeDialog';
import { useTaskDependencies } from './useTaskDependencies';

const SWIPE_OPEN_OFFSET = -156;
const SWIPE_THRESHOLD = -52;
const QUICK_REMINDER_PRESETS = ['09:00', '14:00', '18:00'] as const;
const FILTER_PANEL_STORAGE_KEY = 'brulion:tasks:filterPanelOpen';

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

/** Puts the focus on the checkbox of the task's row. */
function focusTaskCheckbox(task: TaskItem) {
  const boxes = document.querySelectorAll<HTMLElement>('.task-check-btn[data-task-id]');
  for (const box of boxes) {
    if (box.dataset.taskId === task.id) {
      box.focus();
      return;
    }
  }
}

export function computeOneHourAheadSpec(nowMs: number = Date.now()): string {
  const dt = new Date(nowMs + 60 * 60 * 1000);
  const roundedMin = Math.round(dt.getMinutes() / 5) * 5;
  dt.setMinutes(roundedMin, 0, 0);
  return `${dt.getFullYear()}-${pad2(dt.getMonth() + 1)}-${pad2(dt.getDate())} ${pad2(dt.getHours())}:${pad2(dt.getMinutes())}`;
}

function extractClockTime(value: string | null | undefined): string {
  if (!value) return '';
  const match = /(\d{2}:\d{2})$/.exec(value.trim());
  return match?.[1] ?? '';
}

function formatQuickReminderLabel(value: string): string {
  const trimmed = value.trim();
  const match = /^(\d{4}-\d{2}-\d{2})\s+(\d{2}:\d{2})$/.exec(trimmed);
  const datePart = match?.[1];
  const timePart = match?.[2];
  if (!datePart || !timePart) return trimmed;
  return datePart === getIsoDateOffset(0) ? timePart : `${datePart.slice(5)} ${timePart}`;
}

function getIsoDateOffset(days: number): string {
  const dt = new Date();
  dt.setDate(dt.getDate() + days);
  return `${dt.getFullYear()}-${pad2(dt.getMonth() + 1)}-${pad2(dt.getDate())}`;
}

function formatDurationShort(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(totalSeconds));
  const h = Math.floor(clamped / 3600);
  const m = Math.floor((clamped % 3600) / 60);
  const s = clamped % 60;
  if (h > 0) return `${h}:${pad2(m)}:${pad2(s)}`;
  return `${m}:${pad2(s)}`;
}

function stripRenderedTags(text: string, tags: string[]): string {
  if (tags.length === 0) return text;
  let cleaned = text;
  for (const tag of tags) {
    const escaped = tag.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    cleaned = cleaned.replace(new RegExp(`(^|\\s)#${escaped}(?=\\s|$)`, 'gu'), '$1');
  }
  const trimmed = cleaned.replace(/\s{2,}/g, ' ').trim();
  return trimmed.length > 0 ? trimmed : text;
}

function triggerHapticTick(): void {
  try {
    if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
      navigator.vibrate(10);
    }
  } catch {
    // Ignore environments without Vibration API support.
  }
}

/** The Tasks list knows five statuses; the menu's Logseq-only states fold onto them. */
const MENU_STATE_TO_STATUS: Record<TaskStateValue, TaskStatusKind> = {
  todo: 'todo',
  later: 'todo',
  doing: 'doing',
  now: 'doing',
  waiting: 'waiting',
  done: 'done',
  cancelled: 'cancelled',
};

const MENU_TO_PRIORITY: Record<TaskPriorityValue, TaskPriority | 'none'> = {
  a: 'high',
  b: 'medium',
  c: 'low',
  none: 'none',
};

const PRIORITY_TO_MENU: Record<TaskPriority, TaskPriorityValue> = {
  high: 'a',
  medium: 'b',
  low: 'c',
};

export function TasksView() {
  const { t, tp, language } = useI18n();
  const viewport = useViewport();
  const showSwipeDomByDefault = viewport.usesPill;
  const tasksListColRef = useRef<HTMLDivElement>(null);
  const taskFilter = useAppStore((s) => s.taskFilter);
  const taskListParams = useAppStore((s) => s.taskListParams);
  const taskSections = useAppStore((s) => s.taskSections);
  const taskCounts = useAppStore((s) => s.taskCounts);
  const availableTags = useAppStore((s) => s.taskAvailableTags);
  const availablePages = useAppStore((s) => s.taskAvailablePages);
  const taskQueryText = useAppStore((s) => s.taskQueryText);
  const savedQueries = useAppStore((s) => s.savedTaskQueries);
  const loadTasks = useAppStore((s) => s.loadTasks);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const getTasksTimeSummary = useAppStore((s) => s.getTasksTimeSummary);
  const loadSavedTaskQueries = useAppStore((s) => s.loadSavedTaskQueries);
  const saveTaskQuery = useAppStore((s) => s.saveTaskQuery);
  const deleteTaskQuery = useAppStore((s) => s.deleteTaskQuery);
  const addTask = useAppStore((s) => s.addTask);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const followLink = useAppStore((s) => s.followLink);
  const tree = useAppStore((s) => s.tree);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const pageLookup = useMemo(() => getPageLookup(tree), [tree]);
  const handleClickTaskTag = useCallback(
    (tag: string) => {
      void navigate({ destination: 'tags', tag });
    },
    [navigate],
  );
  const openLinkByPageIdRef = useRef<{
    followLink: typeof followLink;
    vaultPath: string;
    handlers: Map<string, (title: string) => void>;
  }>({ followLink, vaultPath, handlers: new Map() });
  if (
    openLinkByPageIdRef.current.followLink !== followLink ||
    openLinkByPageIdRef.current.vaultPath !== vaultPath
  ) {
    openLinkByPageIdRef.current = { followLink, vaultPath, handlers: new Map() };
  }
  const getOpenLinkForPage = useCallback((pageId: string) => {
    const cache = openLinkByPageIdRef.current;
    let handler = cache.handlers.get(pageId);
    if (!handler) {
      handler = (title: string) => {
        void cache.followLink(title, { fromPageId: pageId });
      };
      cache.handlers.set(pageId, handler);
    }
    return handler;
  }, []);
  const availablePageTitleById = useMemo(
    () => new Map(availablePages.map((p) => [p.id, p.title])),
    [availablePages],
  );
  const caldavConfig = useAppStore((s) => s.caldavConfig);
  const caldavSyncing = useAppStore((s) => s.caldavSyncing);
  const loadCaldavConfig = useAppStore((s) => s.loadCaldavConfig);
  const syncCaldavNow = useAppStore((s) => s.syncCaldavNow);
  const pushToast = useAppStore((s) => s.pushToast);

  const nativeTauri = isTauriRuntime();
  // What is being typed for a new task stays until it is added.
  const {
    text: newTaskText,
    due: newTaskDue,
    reminder: newTaskReminder,
    vaultPath: newTaskVaultPath,
    setText: setNewTaskText,
    setDue: setNewTaskDue,
    setReminder: setNewTaskReminder,
    added: newTaskAdded,
  } = useNewTaskDraft();
  const [reminderPickerOpen, setReminderPickerOpen] = useState(false);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [swipedTaskId, setSwipedTaskId] = useState<string | null>(null);
  const [draggingSwipe, setDraggingSwipe] = useState<{ taskId: string; offset: number } | null>(
    null,
  );

  // Advanced filter bar & saved queries state
  const [filterPanelOpen, setFilterPanelOpen] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(FILTER_PANEL_STORAGE_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const [searchInput, setSearchInput] = useState(taskListParams.query ?? '');
  const [activeSavedQueryId, setActiveSavedQueryId] = useState<string | null>(null);
  const [queryDialogOpen, setQueryDialogOpen] = useState(false);
  const [timeDialogOpen, setTimeDialogOpen] = useState(false);
  const [activePopover, setActivePopover] = useState<'due' | 'scheduled' | 'reminder' | null>(null);
  const [statusMenu, setStatusMenu] = useState<{
    taskId: string;
    anchor: TaskMenuAnchor;
  } | null>(null);
  const [popoverDateInput, setPopoverDateInput] = useState('');
  const [popoverReminderDate, setPopoverReminderDate] = useState('');
  const [popoverTimeInput, setPopoverTimeInput] = useState('09:00');
  const [popoverReminderAlarm, setPopoverReminderAlarm] = useState(false);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const clockAnchorRef = useRef<{
    taskId: string;
    baseSeconds: number;
    startedAt: number;
  } | null>(null);

  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const filterToggleRef = useRef<HTMLButtonElement | null>(null);
  const workspaceRef = useRef<HTMLDivElement | null>(null);
  const touchStartRef = useRef<{ taskId: string; x: number; y: number; active: boolean } | null>(
    null,
  );

  useEffect(() => {
    void loadSavedTaskQueries();
  }, [loadSavedTaskQueries]);

  useEffect(() => {
    if (!nativeTauri) return;
    void loadCaldavConfig();
  }, [nativeTauri, loadCaldavConfig]);

  // Persist filter panel open state
  const toggleFilterPanel = useCallback(() => {
    setFilterPanelOpen((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem(FILTER_PANEL_STORAGE_KEY, String(next));
      } catch {
        // ignore
      }
      return next;
    });
  }, []);

  const closeFilterPanel = useCallback(() => {
    setFilterPanelOpen(false);
    try {
      window.localStorage.setItem(FILTER_PANEL_STORAGE_KEY, 'false');
    } catch {
      // ignore
    }
  }, []);

  const applyFilterPatch = useCallback(
    (patch: Partial<TasksListParams>, keepSavedId = false) => {
      if (!keepSavedId) setActiveSavedQueryId(null);
      const nextFilter = patch.filter ?? taskFilter;
      const nextQuery = patch.query !== undefined ? patch.query : (taskListParams.query ?? '');
      void loadTasks(nextFilter, nextQuery, patch);
    },
    [loadTasks, taskFilter, taskListParams.query],
  );

  // Debounced search query
  useEffect(() => {
    const current = taskListParams.query ?? '';
    if (searchInput === current) return;
    const handle = window.setTimeout(() => {
      applyFilterPatch({ query: searchInput });
    }, 150);
    return () => window.clearTimeout(handle);
  }, [searchInput, taskListParams.query, applyFilterPatch]);

  const allDisplayedTasks = useMemo(
    () => taskSections.flatMap((sec) => sec.items),
    [taskSections],
  );

  const runningClockTask = useMemo(
    () => allDisplayedTasks.find((item) => item.clockRunning) ?? null,
    [allDisplayedTasks],
  );
  const runningClockTaskId = runningClockTask?.id ?? null;
  const runningClockBaseSeconds = runningClockTask?.clockedSeconds ?? 0;

  useEffect(() => {
    if (!runningClockTaskId) {
      clockAnchorRef.current = null;
      return;
    }
    const now = Date.now();
    clockAnchorRef.current = {
      taskId: runningClockTaskId,
      baseSeconds: runningClockBaseSeconds,
      startedAt: now,
    };
    setNowMs(now);
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [runningClockTaskId, runningClockBaseSeconds]);

  const getDisplayClockSeconds = useCallback(
    (item: TaskItem): number => {
      const base = item.clockedSeconds ?? 0;
      if (!item.clockRunning) return base;
      const anchor = clockAnchorRef.current;
      if (!anchor || anchor.taskId !== item.id || anchor.baseSeconds !== base) {
        return base;
      }
      const elapsedSec = Math.max(0, Math.floor((nowMs - anchor.startedAt) / 1000));
      return base + elapsedSec;
    },
    [nowMs],
  );

  const selectedTask = useMemo(
    () =>
      selectedTaskId ? allDisplayedTasks.find((item) => item.id === selectedTaskId) ?? null : null,
    [selectedTaskId, allDisplayedTasks],
  );

  // A `⛔` chip leads to the task it waits for: its card when the list shows it, else its note.
  const openDependency = useCallback(
    (dependency: TaskDependencyRef) => {
      const target = dependency.taskId;
      if (!target) return;
      if (allDisplayedTasks.some((item) => item.id === target)) {
        setSelectedTaskId(target);
        setActivePopover(null);
        return;
      }
      const line = target.lastIndexOf('#L');
      if (line >= 0) void openPage(target.slice(0, line));
    },
    [allDisplayedTasks, openPage],
  );

  const selectedPresent = selectedTask !== null;

  // The card scrolls inside itself: a date popover opened in it is brought into view.
  useLayoutEffect(() => {
    if (!activePopover) return;
    workspaceRef.current
      ?.querySelector('[data-testid="task-date-popover"]')
      ?.scrollIntoView?.({ block: 'nearest' });
  }, [activePopover, selectedTaskId]);

  useEffect(() => {
    if (selectedTaskId && !selectedTask) {
      setSelectedTaskId(null);
      setActivePopover(null);
    }
  }, [selectedTaskId, selectedTask]);

  const selectedPriorities = taskListParams.priorities ?? [];
  const selectedStatuses = taskListParams.statuses ?? [];
  const selectedTags = taskListParams.tags ?? [];
  const selectedPages = taskListParams.pages ?? [];
  const groupBy: TaskGroupBy = taskListParams.groupBy ?? 'date';
  const sortBy: TaskSortBy = taskListParams.sortBy ?? 'due';

  const activeFilterPills = useMemo(() => {
    const pills: Array<{ key: string; label: string; onRemove: () => void }> = [];
    if ((taskListParams.query ?? '').trim()) {
      pills.push({
        key: 'search',
        label: `"${taskListParams.query?.trim()}"`,
        onRemove: () => {
          setSearchInput('');
          applyFilterPatch({ query: '' });
        },
      });
    }
    for (const p of selectedPriorities) {
      const label =
        p === 'high'
          ? t('tasksPriorityHigh')
          : p === 'medium'
            ? t('tasksPriorityMedium')
            : t('tasksPriorityLow');
      pills.push({
        key: `priority-${p}`,
        label: `${t('tasksFilterPriority')}: ${label}`,
        onRemove: () => applyFilterPatch({ priorities: selectedPriorities.filter((x) => x !== p) }),
      });
    }
    for (const st of selectedStatuses) {
      const label =
        st === 'todo'
          ? t('tasksStatusTodo')
          : st === 'doing'
            ? t('tasksStatusDoing')
            : st === 'waiting'
              ? t('tasksStatusWaiting')
              : st === 'done'
                ? t('tasksStatusDone')
                : t('tasksStatusCancelled');
      pills.push({
        key: `status-${st}`,
        label: `${t('tasksFilterStatus')}: ${label}`,
        onRemove: () => applyFilterPatch({ statuses: selectedStatuses.filter((x) => x !== st) }),
      });
    }
    for (const tag of selectedTags) {
      pills.push({
        key: `tag-${tag}`,
        label: `#${tag}`,
        onRemove: () => applyFilterPatch({ tags: selectedTags.filter((x) => x !== tag) }),
      });
    }
    for (const pid of selectedPages) {
      const title = availablePageTitleById.get(pid) ?? pid;
      pills.push({
        key: `page-${pid}`,
        label: `${t('tasksFilterPage')}: ${title}`,
        onRemove: () => applyFilterPatch({ pages: selectedPages.filter((x) => x !== pid) }),
      });
    }
    if (groupBy !== 'date') {
      const groupLabel =
        groupBy === 'page'
          ? t('tasksGroupPage')
          : groupBy === 'priority'
            ? t('tasksGroupPriority')
            : groupBy === 'tag'
              ? t('tasksGroupTag')
              : t('tasksGroupDate');
      pills.push({
        key: `group-${groupBy}`,
        label: `${t('tasksFilterGroupBy')}: ${groupLabel}`,
        onRemove: () => applyFilterPatch({ groupBy: 'date' }),
      });
    }
    if (sortBy !== 'due') {
      const sortLabel =
        sortBy === 'priority'
          ? t('tasksSortPriority')
          : sortBy === 'page'
            ? t('tasksSortPage')
            : sortBy === 'status'
              ? t('tasksSortStatus')
              : t('tasksSortDue');
      pills.push({
        key: `sort-${sortBy}`,
        label: `${t('tasksFilterSortBy')}: ${sortLabel}`,
        onRemove: () => applyFilterPatch({ sortBy: 'due' }),
      });
    }
    return pills;
  }, [
    taskListParams.query,
    selectedPriorities,
    selectedStatuses,
    selectedTags,
    selectedPages,
    groupBy,
    sortBy,
    availablePageTitleById,
    t,
    applyFilterPatch,
  ]);

  const findPickedRow = useCallback(() => {
    const row = workspaceRef.current?.querySelector('.task-row--selected');
    const card = workspaceRef.current?.querySelector('[data-testid="task-detail-card"]');
    return row && card ? { row, card } : null;
  }, []);

  // Whether the user has the picked row before their eyes. It is noted while they scroll and after
  // each change, because a layout effect and the ResizeObserver see only what the change has made.
  const pickedRowInSightRef = useRef(false);
  const notePickedRow = useCallback(() => {
    const picked = findPickedRow();
    pickedRowInSightRef.current = picked !== null && isRowInSight(picked.row, picked.card);
  }, [findPickedRow]);

  // The control used last. (Clicks count too: WebKit on macOS does not focus a clicked button.)
  const usedControlRef = useRef<Element | null>(null);
  const noteUsedControl = useCallback((event: SyntheticEvent) => {
    usedControlRef.current = (event.target as Element).closest('button, input, select');
  }, []);

  // After a change above the list, or of the pane's size, the card gets the room it lacks only from
  // a user who is at the picked row, and never at the cost of the filters: "Filters", the search
  // field at the top of their panel (a key opens it, too) and the control used last stay in the pane.
  const makeRoomForCard = useCallback(() => {
    const picked = pickedRowInSightRef.current ? findPickedRow() : null;
    if (picked) {
      const controls = [filterToggleRef.current, searchInputRef.current, usedControlRef.current];
      keepRowAboveCard(picked.row, picked.card, controls.filter((el) => el !== null));
    }
    notePickedRow();
  }, [findPickedRow, notePickedRow]);

  // Measure the enclosing scroll pane so `.task-detail-card` caps its height to a top-and-bottom
  // split pane instead of the full window, without putting `container-type: size` on `.shell-sheet`.
  useLayoutEffect(() => {
    const workspace = workspaceRef.current;
    if (!workspace) return;
    const pane = scrollPane(workspace);
    if (!pane) {
      workspace.style.removeProperty('--tasks-pane-height');
      return;
    }
    let lastWidth = pane.clientWidth;
    let lastHeight = pane.clientHeight;
    const syncPaneHeight = () => {
      const height = pane.clientHeight;
      if (height > 0) {
        workspace.style.setProperty('--tasks-pane-height', `${height}px`);
      } else {
        workspace.style.removeProperty('--tasks-pane-height');
      }
    };
    syncPaneHeight();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      const nextWidth = pane.clientWidth;
      const nextHeight = pane.clientHeight;
      syncPaneHeight();
      if (nextWidth !== lastWidth || nextHeight !== lastHeight) {
        lastWidth = nextWidth;
        lastHeight = nextHeight;
        // A phone's keyboard makes the pane lower, too: nothing moves under who types above the list.
        const field = document.activeElement;
        const isTypingAbove =
          field instanceof HTMLInputElement && pane.contains(field) && !workspace.contains(field);
        if (isTypingAbove) notePickedRow();
        else makeRoomForCard();
      }
    });
    observer.observe(pane);
    return () => observer.disconnect();
  }, [makeRoomForCard, notePickedRow]);

  useEffect(() => {
    const workspace = workspaceRef.current;
    const pane = selectedPresent && workspace ? scrollPane(workspace) : null;
    if (!pane) return;
    pane.addEventListener('scroll', notePickedRow, { passive: true });
    return () => pane.removeEventListener('scroll', notePickedRow);
  }, [selectedPresent, notePickedRow]);

  const flatTaskRows = useMemo(() => {
    type SectionRow = {
      kind: 'section';
      key: string;
      secId: string;
      section: (typeof taskSections)[number];
      isCollapsed: boolean;
      isOverdue: boolean;
      isUndatedOnly: boolean;
    };
    type TaskRowEntry = {
      kind: 'task';
      key: string;
      secId: string;
      item: TaskItem;
    };
    const out: Array<SectionRow | TaskRowEntry> = [];
    taskSections.forEach((section, secIdx) => {
      const secId = section.label ? `${section.key}-${section.label}-${secIdx}` : section.key;
      const isCollapsed = Boolean(collapsed[secId]);
      const isOverdue = !section.label && section.key === 'overdue';
      const isUndatedOnly =
        !section.label &&
        section.key === 'later' &&
        section.items.every((item) => !item.dueLabel);
      out.push({
        kind: 'section',
        key: `sec:${secId}`,
        secId,
        section,
        isCollapsed,
        isOverdue,
        isUndatedOnly,
      });
      if (!isCollapsed) {
        for (const item of section.items) {
          out.push({ kind: 'task', key: `task:${item.id}`, secId, item });
        }
      }
    });
    return out;
  }, [taskSections, collapsed]);

  const flatTaskIndexById = useMemo(() => {
    const map = new Map<string, number>();
    for (let i = 0; i < flatTaskRows.length; i += 1) {
      const row = flatTaskRows[i]!;
      if (row.kind === 'task') map.set(row.item.id, i);
    }
    return map;
  }, [flatTaskRows]);

  const pinnedTaskIndices = useMemo(() => {
    const pinned = new Set<number>();
    const pinId = (id: string | null | undefined) => {
      if (!id) return;
      const idx = flatTaskIndexById.get(id);
      if (idx !== undefined) pinned.add(idx);
    };
    pinId(selectedTaskId);
    pinId(swipedTaskId);
    pinId(draggingSwipe?.taskId);
    pinId(statusMenu?.taskId);
    return Array.from(pinned).sort((a, b) => a - b);
  }, [flatTaskIndexById, selectedTaskId, swipedTaskId, draggingSwipe?.taskId, statusMenu?.taskId]);

  const virtualTasks = useVirtualList(tasksListColRef, {
    count: flatTaskRows.length,
    getKey: useCallback((idx: number) => flatTaskRows[idx]?.key ?? String(idx), [flatTaskRows]),
    estimatedItemHeight: 68,
    overscan: 12,
    pinnedIndices: pinnedTaskIndices,
  });
  const scrollToVirtualTask = virtualTasks.scrollToIndex;
  const flatTaskIndexByIdRef = useRef(flatTaskIndexById);
  flatTaskIndexByIdRef.current = flatTaskIndexById;
  const scrollToVirtualTaskRef = useRef(scrollToVirtualTask);
  scrollToVirtualTaskRef.current = scrollToVirtualTask;

  // The card docked at the bottom of a narrow column lies over the lower rows: a row picked there
  // or wholly below it is scrolled up just above it. Only a new pick takes the user to the row, from
  // anywhere in the list — filtering, collapsing, or virtual measurement updates must not yank scroll.
  useLayoutEffect(() => {
    if (selectedTaskId) {
      const idx = flatTaskIndexByIdRef.current.get(selectedTaskId);
      if (idx !== undefined) scrollToVirtualTaskRef.current(idx, 'nearest');
    }
    const picked = selectedTaskId && selectedPresent ? findPickedRow() : null;
    if (picked) keepRowAboveCard(picked.row, picked.card);
  }, [selectedTaskId, selectedPresent, findPickedRow]);

  // Something opened or closed above the list: the filters, the reminder's times, the saved queries.
  // (The filters' pills take one line, while a filter is being typed or picked: nothing moves then.)
  useLayoutEffect(() => {
    makeRoomForCard();
  }, [filterPanelOpen, savedQueries.length, reminderPickerOpen, makeRoomForCard]);

  // A pick, a new list or the pills move the row without a scroll.
  useLayoutEffect(() => {
    notePickedRow();
  }, [
    selectedTaskId,
    selectedPresent,
    taskSections,
    collapsed,
    activeFilterPills.length,
    notePickedRow,
  ]);

  const handleResetFilters = useCallback(() => {
    setSearchInput('');
    setActiveSavedQueryId(null);
    void loadTasks('all', '', {
      filter: 'all',
      query: '',
      statuses: [],
      priorities: [],
      tags: [],
      pages: [],
      groupBy: 'date',
      sortBy: 'due',
    });
  }, [loadTasks]);

  const handleApplySavedQuery = (sq: SavedTaskQuery) => {
    setActiveSavedQueryId(sq.id);
    setSearchInput(sq.search);
    void loadTasks(sq.filter, sq.search, {
      filter: sq.filter,
      query: sq.search,
      statuses: sq.statuses,
      priorities: sq.priorities,
      tags: sq.tags,
      pages: sq.pages,
      groupBy: sq.groupBy,
      sortBy: sq.sortBy,
    });
  };

  const handleMoveToTomorrow = useCallback(
    async (item: TaskItem) => {
      triggerHapticTick();
      setSwipedTaskId(null);
      try {
        await updateTask({ taskId: item.id, due: 'tomorrow' });
        pushToast({
          id: `task-tomorrow-${item.id}-${Date.now()}`,
          message: t('tasksMovedToTomorrowToast'),
          tone: 'neutral',
        });
      } catch (err) {
        pushToast({
          id: `task-tomorrow-err-${Date.now()}`,
          message: normalizeRpcError(err).message || t('tasksMoveTomorrowFailed'),
          tone: 'danger',
        });
      }
    },
    [updateTask, pushToast, t],
  );

  const handleToggleClock = useCallback(
    async (item: TaskItem) => {
      try {
        const action = item.clockRunning ? 'stop' : 'start';
        if (action === 'start') {
          const otherRunning = allDisplayedTasks.find((x) => x.clockRunning && x.id !== item.id);
          if (otherRunning) {
            await updateTask({ taskId: otherRunning.id, clockAction: 'stop' });
            pushToast({
              id: `task-clock-switch-${Date.now()}`,
              message: t('tasksClockSwitchedToast', { task: otherRunning.text }),
              tone: 'neutral',
            });
          }
        }
        await updateTask({ taskId: item.id, clockAction: action });
      } catch (err) {
        pushToast({
          id: `task-clock-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      }
    },
    [allDisplayedTasks, updateTask, pushToast, t],
  );

  const handleFetchTimeSummary = useCallback(
    (range: TasksTimeRange, group: TasksTimeGroup) => getTasksTimeSummary({ range, group }),
    [getTasksTimeSummary],
  );

  // Closing the card or one of its popovers gives the focus back to what it came from: what was
  // focused goes with them and would leave it on <body>.
  const closeCard = useCallback(() => {
    setSelectedTaskId(null);
    setActivePopover(null);
    if (selectedTask) focusTaskCheckbox(selectedTask);
  }, [selectedTask]);
  const closePopover = useCallback(() => {
    const button = workspaceRef.current?.querySelector<HTMLElement>(
      `[data-testid="task-detail-${activePopover}-btn"]`,
    );
    setActivePopover(null);
    button?.focus();
  }, [activePopover]);

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (queryDialogOpen || timeDialogOpen) return;
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      // Esc in the card, also in a date or time field of its popovers.
      if (e.key === 'Escape' && target?.closest?.('[data-testid="task-detail-card"]')) {
        e.preventDefault();
        if (activePopover) closePopover();
        else closeCard();
        return;
      }
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }
      if (target instanceof Element && target.closest('[role="dialog"]')) return;

      if (e.key === '/') {
        e.preventDefault();
        setFilterPanelOpen(true);
        requestAnimationFrame(() => searchInputRef.current?.focus());
      } else if (e.key.toLowerCase() === 'f') {
        e.preventDefault();
        toggleFilterPanel();
      } else if (e.key.toLowerCase() === 'q') {
        e.preventDefault();
        setQueryDialogOpen(true);
      } else if (e.shiftKey && e.key.toLowerCase() === 't') {
        e.preventDefault();
        setTimeDialogOpen(true);
      } else if (e.key === 'Escape') {
        if (activePopover) setActivePopover(null);
        else if (target === document.body) closeCard();
        else if (selectedTaskId) setSelectedTaskId(null);
      } else if (selectedTask && e.key.toLowerCase() === 't' && !e.shiftKey) {
        e.preventDefault();
        void handleMoveToTomorrow(selectedTask);
      } else if (selectedTask && e.key.toLowerCase() === 'c') {
        e.preventDefault();
        void handleToggleClock(selectedTask);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    queryDialogOpen,
    timeDialogOpen,
    activePopover,
    selectedTaskId,
    selectedTask,
    toggleFilterPanel,
    handleMoveToTomorrow,
    handleToggleClock,
    closeCard,
    closePopover,
  ]);

  const handleSyncCaldavTasks = async () => {
    if (caldavSyncing) return;
    try {
      const res = await syncCaldavNow();
      pushToast({
        id: `tasks-caldav-sync-${Date.now()}`,
        message: res.ok
          ? t('tasksCaldavSyncSuccessToast', {
              pulled: res.tasksPulled,
              pushed: res.tasksPushed,
            })
          : caldavSyncResultText(res, language),
        tone: res.ok ? 'success' : 'danger',
      });
    } catch (err) {
      pushToast({
        id: `tasks-caldav-sync-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  const sectionLabel = (key: TaskSectionKey, customLabel?: string): string => {
    if (customLabel) return customLabel;
    switch (key) {
      case 'overdue':
        return t('tasksSectionOverdue');
      case 'today':
        return t('tasksSectionToday');
      case 'tomorrow':
        return t('tasksSectionTomorrow');
      case 'thisWeek':
        return t('tasksSectionThisWeek');
      case 'later':
        return t('tasksSectionLater');
    }
  };

  const renderPriorityChip = (priority: TaskPriority) => {
    const label =
      priority === 'high'
        ? t('tasksPriorityHigh')
        : priority === 'medium'
          ? t('tasksPriorityMedium')
          : t('tasksPriorityLow');
    const icon =
      priority === 'high' ? (
        <ArrowUp size={12} />
      ) : priority === 'medium' ? (
        <ArrowRight size={12} />
      ) : (
        <ArrowDown size={12} />
      );
    return (
      <Chip kind="neutral" className="task-priority-chip" icon={icon}>
        {label}
      </Chip>
    );
  };

  const filters: Array<{
    id: TaskFilter;
    label: string;
    count: number;
    kind?: 'overdue' | 'reminder';
  }> = [
    { id: 'all', label: t('tasksFilterAll'), count: taskCounts.open },
    { id: 'overdue', label: t('tasksFilterOverdue'), count: taskCounts.overdue, kind: 'overdue' },
    { id: 'today', label: t('tasksFilterToday'), count: taskCounts.today },
    { id: 'reminder', label: t('tasksFilterReminder'), count: taskCounts.reminder, kind: 'reminder' },
    { id: 'done', label: t('tasksFilterDone'), count: taskCounts.done },
  ];

  const handleToggleTask = useCallback(
    async (taskId: string) => {
      try {
        await toggleTask(taskId);
      } catch (err) {
        pushToast({
          id: `task-toggle-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      }
    },
    [toggleTask, pushToast],
  );

  const handleAdd = async (event: FormEvent) => {
    event.preventDefault();
    if (!newTaskText.trim() || isNewTaskOnItsWay(newTaskVaultPath)) return;
    const trimmedReminder = newTaskReminder?.trim() ?? '';
    const reminderArg = trimmedReminder
      ? /^\d{4}-\d{2}-\d{2}\b/.test(trimmedReminder)
        ? trimmedReminder
        : newTaskDue === 'tomorrow'
          ? `${getIsoDateOffset(1)} ${trimmedReminder}`
          : trimmedReminder
      : undefined;
    setNewTaskOnItsWay(newTaskVaultPath, true);
    const settle = holdQuitFor({ inNotebook: true });
    try {
      await addTask(newTaskText, newTaskDue, reminderArg);
      newTaskAdded(newTaskText);
      setReminderPickerOpen(false);
    } catch (err) {
      pushToast({
        id: `task-add-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setNewTaskOnItsWay(newTaskVaultPath, false);
      settle();
    }
  };

  const handleSwipeComplete = (item: TaskItem) => {
    triggerHapticTick();
    setSwipedTaskId(null);
    void handleToggleTask(item.id);
  };

  const handleRowTouchStart = (taskId: string, event: TouchEvent<HTMLDivElement>) => {
    const touch = event.touches[0];
    if (!touch) return;
    touchStartRef.current = { taskId, x: touch.clientX, y: touch.clientY, active: false };
  };

  const handleRowTouchMove = (taskId: string, event: TouchEvent<HTMLDivElement>) => {
    const start = touchStartRef.current;
    if (!start || start.taskId !== taskId) return;
    const touch = event.touches[0];
    if (!touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (!start.active) {
      if (Math.abs(dx) < 10) return;
      if (Math.abs(dy) > Math.abs(dx)) {
        touchStartRef.current = null;
        return;
      }
      start.active = true;
    }
    const baseOffset = swipedTaskId === taskId ? SWIPE_OPEN_OFFSET : 0;
    const clamped = Math.max(SWIPE_OPEN_OFFSET, Math.min(0, baseOffset + dx));
    setDraggingSwipe({ taskId, offset: clamped });
  };

  const handleRowTouchEnd = (taskId: string, event: TouchEvent<HTMLDivElement>) => {
    const start = touchStartRef.current;
    touchStartRef.current = null;
    if (!start || start.taskId !== taskId) {
      setDraggingSwipe(null);
      return;
    }
    const touch = event.changedTouches[0];
    const dx = touch ? touch.clientX - start.x : 0;
    const finalOffset =
      draggingSwipe && draggingSwipe.taskId === taskId
        ? draggingSwipe.offset
        : swipedTaskId === taskId
          ? SWIPE_OPEN_OFFSET + dx
          : dx;
    setDraggingSwipe(null);

    if (finalOffset <= SWIPE_THRESHOLD) {
      if (swipedTaskId !== taskId) triggerHapticTick();
      setSwipedTaskId(taskId);
    } else if (dx > 24 && swipedTaskId === taskId) {
      setSwipedTaskId(null);
    }
  };

  const priorityOptions: Array<{ id: TaskPriority; label: string }> = [
    { id: 'high', label: t('tasksPriorityHigh') },
    { id: 'medium', label: t('tasksPriorityMedium') },
    { id: 'low', label: t('tasksPriorityLow') },
  ];

  const statusOptions: Array<{ id: TaskStatusKind; label: string }> = [
    { id: 'todo', label: t('tasksStatusTodo') },
    { id: 'doing', label: t('tasksStatusDoing') },
    { id: 'waiting', label: t('tasksStatusWaiting') },
    { id: 'done', label: t('tasksStatusDone') },
    { id: 'cancelled', label: t('tasksStatusCancelled') },
  ];

  const statusMenuTask = statusMenu
    ? (allDisplayedTasks.find((task) => task.id === statusMenu.taskId) ?? null)
    : null;

  // The status menu's "Dependencies…" edits the task's blockers in `TaskDependencyDialog`. The
  // dialog gives the focus back to where it was when it opened, and the menu that opened it is
  // gone by then, so the task's checkbox takes it first.
  const taskDependencies = useTaskDependencies(statusMenuTask, focusTaskCheckbox);

  useAndroidBackHandler(activePopover !== null, BACK_PRIORITY.POPOVER, () => {
    setActivePopover(null);
  });
  useAndroidBackHandler(reminderPickerOpen, BACK_PRIORITY.POPOVER, () => {
    setReminderPickerOpen(false);
  });
  // A finger held on a task's checkbox opens its status menu, as a right-click does.
  const statusLongPress = useLongPress<string>((taskId, at) => {
    setStatusMenu({ taskId, anchor: at });
  });
  useAndroidBackHandler(swipedTaskId !== null, BACK_PRIORITY.POPOVER, () => {
    setSwipedTaskId(null);
  });
  useAndroidBackHandler(Boolean(selectedTask), BACK_PRIORITY.MODAL, () => {
    setSelectedTaskId(null);
    setActivePopover(null);
  });
  useAndroidBackHandler(filterPanelOpen, BACK_PRIORITY.EDITOR_MENU, closeFilterPanel);

  const applyDetailDate = async (field: 'due' | 'scheduled', value: string) => {
    if (!selectedTask) return;
    setActivePopover(null);
    try {
      await updateTask(
        field === 'due'
          ? { taskId: selectedTask.id, due: value }
          : { taskId: selectedTask.id, scheduled: value },
      );
    } catch (err) {
      pushToast({
        id: `task-date-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  const applyDetailReminder = async (value: string, alarm?: boolean) => {
    if (!selectedTask) return;
    setActivePopover(null);
    try {
      await updateTask({
        taskId: selectedTask.id,
        reminder: value,
        ...(alarm !== undefined ? { alarm } : {}),
      });
    } catch (err) {
      pushToast({
        id: `task-reminder-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  return (
    <div
      className={`view-container ${selectedTask ? 'tasks-view-container--with-detail' : ''}`.trim()}
      data-testid="tasks-view"
      onClickCapture={noteUsedControl}
      onFocusCapture={noteUsedControl}
    >
      <div className="view-header">
        <h1 className="view-title">{t('navTasks')}</h1>
        <div className="tasks-header-right">
          {nativeTauri && caldavConfig.syncTasksBidirectional ? (
            <>
              {caldavConfig.lastSyncedAt ? (
                <span data-testid="tasks-caldav-last-sync">
                  <Chip kind="neutral" className="voice-meta">
                    {t('tasksCaldavSyncedPill', { time: caldavConfig.lastSyncedAt })}
                  </Chip>
                </span>
              ) : null}
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={caldavSyncing}
                icon={<RefreshCw size={13} />}
                data-testid="tasks-caldav-sync-btn"
                onClick={() => void handleSyncCaldavTasks()}
              >
                {t('tasksCaldavSyncBtn')}
              </Button>
            </>
          ) : null}
          <div className="tasks-header-actions">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon={<Code2 size={14} />}
              data-testid="tasks-query-btn"
              onClick={() => setQueryDialogOpen(true)}
            >
              {t('tasksQueryBtn')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon={<Timer size={14} />}
              data-testid="tasks-time-btn"
              onClick={() => setTimeDialogOpen(true)}
            >
              {t('tasksTimeBtn')}
            </Button>
          </div>
          <Badge>{taskCounts.open}</Badge>
        </div>
      </div>

      <div className="task-add-form">
        <form className="task-add-bar" onSubmit={(e) => void handleAdd(e)}>
          <input
            type="text"
            className="b-field b-field--page"
            placeholder={t('tasksQuickAddPlaceholder')}
            aria-label={t('tasksQuickAddPlaceholder')}
            value={newTaskText}
            onChange={(e) => setNewTaskText(e.target.value)}
          />
          <Chip
            kind="due"
            onClick={() => setNewTaskDue((prev) => (prev === 'today' ? 'tomorrow' : 'today'))}
            icon={<Calendar size={12} />}
          >
            {newTaskDue === 'today' ? t('tasksDueToday') : t('tasksDueTomorrow')}
          </Chip>
          <button
            type="button"
            className={`b-chip ${newTaskReminder ? 'b-chip--reminder' : 'b-chip--neutral'} task-add-bar__reminder-btn`.trim()}
            data-testid="tasks-quick-reminder-btn"
            aria-label={t('tasksReminderChipAria')}
            aria-expanded={reminderPickerOpen}
            onClick={() => setReminderPickerOpen((prev) => !prev)}
          >
            <AlarmClock size={12} aria-hidden="true" />
            {newTaskReminder ? (
              <span className="voice-meta">{formatQuickReminderLabel(newTaskReminder)}</span>
            ) : null}
          </button>
          <Button
            type="submit"
            variant="primary"
            className="task-add-bar__submit"
            aria-label={t('tasksAddButton')}
            icon={<Plus size={16} />}
          >
            <span className="task-add-bar__submit-label">{t('tasksAddButton')}</span>
          </Button>
        </form>

        {reminderPickerOpen ? (
          <div
            className="task-reminder-presets"
            data-testid="tasks-reminder-presets"
            role="group"
            aria-label={t('tasksReminderChipAria')}
          >
            {QUICK_REMINDER_PRESETS.map((preset) => (
              <Chip
                key={preset}
                kind="reminder"
                active={newTaskReminder === preset}
                icon={<AlarmClock size={11} />}
                onClick={() => {
                  setNewTaskReminder(preset);
                  setReminderPickerOpen(false);
                }}
              >
                <span className="voice-meta">{preset}</span>
              </Chip>
            ))}
            <Chip
              kind="reminder"
              onClick={() => {
                setNewTaskReminder(computeOneHourAheadSpec());
                setReminderPickerOpen(false);
              }}
            >
              {t('tasksReminderIn1h')}
            </Chip>
            <label className="task-reminder-presets__time-wrap">
              <span className="task-reminder-presets__time-label">
                {t('tasksReminderCustomTime')}
              </span>
              <input
                type="time"
                className="b-field task-reminder-presets__time"
                data-testid="tasks-reminder-time-input"
                aria-label={t('tasksReminderCustomTime')}
                value={extractClockTime(newTaskReminder)}
                onChange={(e) => {
                  const val = e.target.value.trim();
                  setNewTaskReminder(val || null);
                }}
              />
            </label>
            {newTaskReminder ? (
              <button
                type="button"
                className="task-reminder-presets__clear"
                data-testid="tasks-reminder-clear-btn"
                aria-label={t('tasksReminderNone')}
                onClick={() => {
                  setNewTaskReminder(null);
                  setReminderPickerOpen(false);
                }}
              >
                <X size={13} />
                <span>{t('tasksReminderNone')}</span>
              </button>
            ) : null}
          </div>
        ) : null}
      </div>

      <div className="tasks-filter-bar-row">
        <div className="filter-row" role="group" aria-label={t('navTasks')}>
          {filters.map((filter) => (
            <Chip
              key={filter.id}
              kind={filter.kind ?? 'neutral'}
              active={taskFilter === filter.id && selectedStatuses.length === 0}
              onClick={() => applyFilterPatch({ filter: filter.id, statuses: [] })}
            >
              {filter.label} <span className="voice-meta">{filter.count}</span>
            </Chip>
          ))}
        </div>

        <Button
          ref={filterToggleRef}
          type="button"
          variant="ghost"
          size="sm"
          className="tasks-filter-toggle"
          aria-expanded={filterPanelOpen}
          aria-controls="tasks-filter-panel-region"
          data-testid="tasks-filter-toggle"
          icon={<SlidersHorizontal size={14} />}
          onClick={toggleFilterPanel}
        >
          <span>{t('tasksFiltersToggle')}</span>
          {activeFilterPills.length > 0 ? (
            <span className="tasks-filter-toggle__count voice-meta">{activeFilterPills.length}</span>
          ) : null}
        </Button>
      </div>

      {savedQueries.length > 0 ? (
        <div
          className="tasks-saved-queries"
          role="toolbar"
          aria-label={t('tasksSavedQueriesAria')}
          data-testid="tasks-saved-queries"
        >
          {savedQueries.map((sq) => {
            const active = activeSavedQueryId === sq.id;
            return (
              <div key={sq.id} className="tasks-saved-queries__chip">
                <Chip
                  kind={active ? 'accent' : 'neutral'}
                  active={active}
                  data-testid={`tasks-saved-query-${sq.id}`}
                  onClick={() => handleApplySavedQuery(sq)}
                >
                  <span>{sq.name}</span>
                </Chip>
                <button
                  type="button"
                  className="tasks-saved-queries__remove"
                  aria-label={`${t('commonDelete')}: ${sq.name}`}
                  data-testid={`tasks-saved-query-remove-${sq.id}`}
                  onClick={async () => {
                    try {
                      await deleteTaskQuery(sq.id);
                      if (active) setActiveSavedQueryId(null);
                      pushToast({
                        id: `task-query-del-${Date.now()}`,
                        message: t('tasksSavedQueryDeletedToast', { name: sq.name }),
                        tone: 'neutral',
                      });
                    } catch (err) {
                      pushToast({
                        id: `task-query-del-err-${Date.now()}`,
                        message: normalizeRpcError(err).message,
                        tone: 'danger',
                      });
                    }
                  }}
                >
                  <X size={12} />
                </button>
              </div>
            );
          })}
        </div>
      ) : null}

      {filterPanelOpen ? (
        <section
          id="tasks-filter-panel-region"
          className="tasks-filter-panel"
          aria-label={t('tasksFiltersToggle')}
          data-testid="tasks-filter-panel"
        >
          <div className="tasks-filter-panel__search">
            <Search size={14} className="tasks-filter-panel__search-icon" aria-hidden="true" />
            <input
              ref={searchInputRef}
              type="search"
              className="b-field b-field--capsule tasks-filter-panel__search-input"
              placeholder={t('tasksFilterSearchPlaceholder')}
              aria-label={t('tasksFilterSearchPlaceholder')}
              data-testid="tasks-filter-search"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
            />
          </div>

          <div className="tasks-filter-panel__group">
            <span className="tasks-filter-panel__label">{t('tasksFilterPriority')}</span>
            <div className="tasks-filter-panel__chips">
              {priorityOptions.map((opt) => {
                const on = selectedPriorities.includes(opt.id);
                return (
                  <Chip
                    key={opt.id}
                    kind="neutral"
                    active={on}
                    data-testid={`tasks-filter-priority-${opt.id}`}
                    onClick={() =>
                      applyFilterPatch({
                        priorities: on
                          ? selectedPriorities.filter((x) => x !== opt.id)
                          : [...selectedPriorities, opt.id],
                      })
                    }
                  >
                    {opt.label}
                  </Chip>
                );
              })}
            </div>
          </div>

          <div className="tasks-filter-panel__group">
            <span className="tasks-filter-panel__label">{t('tasksFilterStatus')}</span>
            <div className="tasks-filter-panel__chips">
              {statusOptions.map((opt) => {
                const on = selectedStatuses.includes(opt.id);
                return (
                  <Chip
                    key={opt.id}
                    kind="neutral"
                    active={on}
                    data-testid={`tasks-filter-status-${opt.id}`}
                    onClick={() =>
                      applyFilterPatch({
                        filter: 'all',
                        statuses: on
                          ? selectedStatuses.filter((x) => x !== opt.id)
                          : [...selectedStatuses, opt.id],
                      })
                    }
                  >
                    {opt.label}
                  </Chip>
                );
              })}
            </div>
          </div>

          <label className="tasks-filter-panel__group" htmlFor="tasks-filter-tag-select">
            <span className="tasks-filter-panel__label">{t('tasksFilterTag')}</span>
            <select
              id="tasks-filter-tag-select"
              className="b-field"
              data-testid="tasks-filter-tag"
              value={selectedTags[0] ?? ''}
              onChange={(e) => {
                const val = e.target.value;
                applyFilterPatch({ tags: val ? [val] : [] });
              }}
            >
              <option value="">{t('tasksFilterAll')}</option>
              {availableTags.map((tag) => (
                <option key={tag} value={tag}>
                  #{tag}
                </option>
              ))}
            </select>
          </label>

          <label className="tasks-filter-panel__group" htmlFor="tasks-filter-page-select">
            <span className="tasks-filter-panel__label">{t('tasksFilterPage')}</span>
            <select
              id="tasks-filter-page-select"
              className="b-field"
              data-testid="tasks-filter-page"
              value={selectedPages[0] ?? ''}
              onChange={(e) => {
                const val = e.target.value;
                applyFilterPatch({ pages: val ? [val] : [] });
              }}
            >
              <option value="">{t('tasksFilterAll')}</option>
              {availablePages.map((pg) => (
                <option key={pg.id} value={pg.id}>
                  {pg.title} ({pg.count})
                </option>
              ))}
            </select>
          </label>

          <label className="tasks-filter-panel__group" htmlFor="tasks-filter-group-select">
            <span className="tasks-filter-panel__label">{t('tasksFilterGroupBy')}</span>
            <select
              id="tasks-filter-group-select"
              className="b-field"
              data-testid="tasks-filter-group"
              value={groupBy}
              onChange={(e) => applyFilterPatch({ groupBy: e.target.value as TaskGroupBy })}
            >
              <option value="date">{t('tasksGroupDate')}</option>
              <option value="page">{t('tasksGroupPage')}</option>
              <option value="priority">{t('tasksGroupPriority')}</option>
              <option value="tag">{t('tasksGroupTag')}</option>
            </select>
          </label>

          <label className="tasks-filter-panel__group" htmlFor="tasks-filter-sort-select">
            <span className="tasks-filter-panel__label">{t('tasksFilterSortBy')}</span>
            <select
              id="tasks-filter-sort-select"
              className="b-field"
              data-testid="tasks-filter-sort"
              value={sortBy}
              onChange={(e) => applyFilterPatch({ sortBy: e.target.value as TaskSortBy })}
            >
              <option value="due">{t('tasksSortDue')}</option>
              <option value="priority">{t('tasksSortPriority')}</option>
              <option value="page">{t('tasksSortPage')}</option>
              <option value="status">{t('tasksSortStatus')}</option>
            </select>
          </label>
        </section>
      ) : null}

      {activeFilterPills.length > 0 ? (
        <div
          className="tasks-active-filters"
          role="list"
          data-testid="tasks-active-filters"
        >
          {activeFilterPills.map((pill) => (
            <span
              key={pill.key}
              role="listitem"
              className="tasks-active-filters__pill"
              data-testid={`tasks-active-filter-${pill.key}`}
            >
              <span>{pill.label}</span>
              <button
                type="button"
                className="tasks-active-filters__remove"
                aria-label={t('tasksFilterRemoveAria', { label: pill.label })}
                data-testid={`tasks-active-filter-remove-${pill.key}`}
                onClick={pill.onRemove}
              >
                <X size={12} />
              </button>
            </span>
          ))}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="tasks-filters-reset"
            onClick={handleResetFilters}
          >
            {t('tasksFiltersReset')}
          </Button>
          <span
            className="voice-meta suite-form__hint"
            aria-live="polite"
            data-testid="tasks-results-count"
          >
            {tp('tasksResultsCount', allDisplayedTasks.length)}
          </span>
        </div>
      ) : null}

      <PageLookupContext.Provider value={pageLookup}>
      <div className="tasks-workspace-host" data-testid="tasks-workspace-host" ref={workspaceRef}>
        <div
          className={`tasks-workspace ${selectedTask ? 'tasks-workspace--with-detail' : ''}`.trim()}
        >
          <div className="tasks-list-col" ref={tasksListColRef}>
            {taskSections.length === 0 ? (
              activeFilterPills.length > 0 ? (
                <div className="habits-empty-wrap">
                  <EmptyState message={t('tasksEmptyFiltered')} />
                  <Button variant="ghost" size="sm" onClick={handleResetFilters}>
                    {t('tasksFiltersReset')}
                  </Button>
                </div>
              ) : (
                <EmptyState message={t('tasksEmpty')} />
              )
            ) : (() => {
              const renderTaskRow = (item: TaskItem, virtualIndex?: number) => {
                const isSelected = selectedTaskId === item.id;
                const isSwiped = swipedTaskId === item.id;
                const translateX =
                  draggingSwipe && draggingSwipe.taskId === item.id
                    ? draggingSwipe.offset
                    : isSwiped
                      ? SWIPE_OPEN_OFFSET
                      : 0;
                const renderSwipeActions = showSwipeDomByDefault || isSwiped || translateX !== 0;
                const displayClockSec = getDisplayClockSeconds(item);

                return (
                  <div
                    key={item.id}
                    className="task-swipe-wrap"
                    data-virtual-index={virtualIndex}
                    data-testid={`task-swipe-${item.id}`}
                    data-swiped={isSwiped ? 'true' : 'false'}
                    data-swiping={translateX !== 0 ? 'true' : 'false'}
                  >
                    {renderSwipeActions ? (
                      <div
                        className="task-swipe-actions"
                        aria-hidden={!isSwiped}
                        data-testid={`task-swipe-actions-${item.id}`}
                      >
                        <button
                          type="button"
                          className="task-swipe-btn task-swipe-btn--tomorrow"
                          data-testid={`task-swipe-tomorrow-${item.id}`}
                          tabIndex={isSwiped ? 0 : -1}
                          onClick={() => void handleMoveToTomorrow(item)}
                        >
                          <Calendar size={13} aria-hidden="true" />
                          <span>{t('tasksActionTomorrow')}</span>
                        </button>
                        <button
                          type="button"
                          className="task-swipe-btn task-swipe-btn--danger"
                          data-testid={`task-swipe-complete-${item.id}`}
                          tabIndex={isSwiped ? 0 : -1}
                          onClick={() => handleSwipeComplete(item)}
                        >
                          <Trash2 size={13} aria-hidden="true" />
                          <span>{t('tasksSwipeComplete')}</span>
                        </button>
                      </div>
                    ) : null}

                    <div
                      role="presentation"
                      className={`task-row task-row--swipeable ${isSelected ? 'task-row--selected' : ''}`.trim()}
                      data-testid={`task-row-${item.id}`}
                      data-selected={isSelected ? 'true' : 'false'}
                      style={
                        translateX !== 0
                          ? { transform: `translateX(${translateX}px)` }
                          : undefined
                      }
                      onClick={() => {
                        if (swipedTaskId) {
                          setSwipedTaskId(null);
                          return;
                        }
                        setSelectedTaskId((prev) => (prev === item.id ? null : item.id));
                        setActivePopover(null);
                      }}
                      onTouchStart={(e) => handleRowTouchStart(item.id, e)}
                      onTouchMove={(e) => handleRowTouchMove(item.id, e)}
                      onTouchEnd={(e) => handleRowTouchEnd(item.id, e)}
                    >
                      <button
                        type="button"
                        className="task-check-btn"
                        data-task-id={item.id}
                        role="checkbox"
                        aria-checked={item.done}
                        aria-label={markdownToPreviewText(item.text)}
                        data-task-status={item.status ?? (item.done ? 'done' : 'todo')}
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleToggleTask(item.id);
                        }}
                        {...statusLongPress.bind(item.id)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          if (statusLongPress.justFired()) return;
                          setStatusMenu({
                            taskId: item.id,
                            anchor: { x: e.clientX, y: e.clientY },
                          });
                        }}
                      >
                        <span
                          className={`task-box ${
                            item.done
                              ? 'task-box--done'
                              : item.status === 'doing' ||
                                  item.status === 'waiting' ||
                                  item.status === 'cancelled'
                                ? `task-state--${item.status}`
                                : ''
                          }`.trim()}
                        >
                          {item.done ? <Check size={12} strokeWidth={2.5} /> : null}
                        </span>
                      </button>

                      <div className="task-row__main">
                        <div
                          className={`task-row__text ${item.done ? 'task-row__text--done' : ''}`.trim()}
                          data-testid={`task-row-text-${item.id}`}
                        >
                          <InlineMarkdown
                            text={stripRenderedTags(item.text, item.tags)}
                            vaultPath={vaultPath}
                            onOpenLink={getOpenLinkForPage(item.pageId)}
                            onClickTag={handleClickTaskTag}
                          />
                        </div>

                        <div className="task-row__chips">
                          {item.clockRunning ? (
                            <Chip
                              kind="accent"
                              className="task-clock-chip voice-meta"
                              icon={<Timer size={12} />}
                              data-testid={`task-clock-badge-${item.id}`}
                              aria-label={t('tasksClockRunningAria', {
                                elapsed: formatDurationShort(displayClockSec),
                              })}
                            >
                              {formatDurationShort(displayClockSec)}
                            </Chip>
                          ) : null}

                          {item.dueLabel ? (
                            <Chip
                              kind={
                                item.overdue && !item.done
                                  ? 'overdue'
                                  : item.done
                                    ? 'done'
                                    : 'due'
                              }
                              icon={
                                item.overdue && !item.done ? (
                                  <AlertCircle size={12} />
                                ) : (
                                  <Calendar size={12} />
                                )
                              }
                            >
                              {item.dueLabel}
                            </Chip>
                          ) : null}

                          {item.reminderLabel ? (
                            <Chip kind="reminder" icon={<AlarmClock size={12} />}>
                              <span className="voice-meta">
                                {item.reminderAlarm
                                  ? `! ${item.reminderLabel}`
                                  : item.reminderLabel}
                              </span>
                            </Chip>
                          ) : null}

                          {item.recurrenceLabel ? (
                            <Chip kind="recurrence" icon={<Repeat size={12} />}>
                              {item.recurrenceLabel}
                            </Chip>
                          ) : null}

                          {item.priority ? renderPriorityChip(item.priority) : null}

                          <TaskDependencyChips task={item} onOpenDependency={openDependency} />

                          {item.tags.map((tag) => (
                            <span role="presentation" key={tag} onClick={(e) => e.stopPropagation()}>
                              <Chip
                                kind="tag"
                                onClick={() => void navigate({ destination: 'tags', tag })}
                              >
                                #{tag}
                              </Chip>
                            </span>
                          ))}

                          <button
                            type="button"
                            className="voice-meta"
                            style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}
                            onClick={(e) => {
                              e.stopPropagation();
                              void openPage(item.pageId);
                            }}
                          >
                            {item.pageTitle}
                          </button>
                        </div>
                      </div>

                      <div
                        role="presentation"
                        className="task-row__actions"
                        data-testid={`task-row-actions-${item.id}`}
                        onClick={(e) => e.stopPropagation()}
                      >
                        {!item.done && item.section !== 'tomorrow' ? (
                          <button
                            type="button"
                            className="task-row__action"
                            title={t('tasksActionTomorrow')}
                            aria-label={t('tasksActionTomorrow')}
                            data-testid={`task-row-tomorrow-${item.id}`}
                            onClick={() => void handleMoveToTomorrow(item)}
                          >
                            <Calendar size={14} />
                          </button>
                        ) : null}
                        <button
                          type="button"
                          className="task-row__action"
                          title={t('tasksActionSchedule')}
                          aria-label={t('tasksActionSchedule')}
                          data-testid={`task-row-schedule-${item.id}`}
                          onClick={() => {
                            setSelectedTaskId(item.id);
                            setPopoverDateInput(item.dueDate ?? getIsoDateOffset(0));
                            setActivePopover('due');
                          }}
                        >
                          <CalendarClock size={14} />
                        </button>
                        <button
                          type="button"
                          className={`task-row__action ${item.clockRunning ? 'task-row__action--running' : ''}`.trim()}
                          title={
                            item.clockRunning ? t('tasksClockStop') : t('tasksClockStart')
                          }
                          aria-label={
                            item.clockRunning ? t('tasksClockStop') : t('tasksClockStart')
                          }
                          data-testid={`task-row-clock-${item.id}`}
                          onClick={() => void handleToggleClock(item)}
                        >
                          {item.clockRunning ? <Square size={13} /> : <Play size={13} />}
                        </button>
                      </div>
                    </div>
                  </div>
                );
              };

              const renderSectionHead = (
                section: (typeof taskSections)[number],
                secId: string,
                isCollapsed: boolean,
                isOverdue: boolean,
                isUndatedOnly: boolean,
                virtualIndex?: number,
                key?: string,
              ) => (
                <button
                  key={key}
                  type="button"
                  data-virtual-index={virtualIndex}
                  className={`task-section__head ${isOverdue ? 'task-section__head--overdue' : ''}`.trim()}
                  aria-expanded={!isCollapsed}
                  onClick={() =>
                    setCollapsed((prev) => ({ ...prev, [secId]: !prev[secId] }))
                  }
                >
                  {isCollapsed ? <ChevronRight size={15} /> : <ChevronDown size={15} />}
                  <span>
                    {isUndatedOnly
                      ? t('tasksSectionNoDue')
                      : sectionLabel(section.key, section.label)}
                  </span>
                  <Badge kind={isOverdue ? 'danger' : 'neutral'}>{section.items.length}</Badge>
                  {section.dateRange && !isUndatedOnly ? (
                    <span
                      className="voice-meta"
                      style={{ fontSize: 11, color: 'var(--brulion-fg-faint)', marginLeft: 4 }}
                    >
                      {section.dateRange}
                    </span>
                  ) : null}
                </button>
              );

              if (virtualTasks.virtualized) {
                return virtualTasks.segments.map((segment) => {
                  if (segment.kind === 'spacer') {
                    return (
                      <div
                        key={segment.key}
                        className="virtual-spacer"
                        aria-hidden="true"
                        style={{ height: `${segment.height}px` }}
                      />
                    );
                  }
                  const slice = [];
                  for (let idx = segment.start; idx < segment.end; idx += 1) {
                    const row = flatTaskRows[idx]!;
                    if (row.kind === 'section') {
                      slice.push(
                        renderSectionHead(
                          row.section,
                          row.secId,
                          row.isCollapsed,
                          row.isOverdue,
                          row.isUndatedOnly,
                          idx,
                          row.key,
                        ),
                      );
                    } else {
                      slice.push(renderTaskRow(row.item, idx));
                    }
                  }
                  return slice;
                });
              }

              return taskSections.map((section, secIdx) => {
                const secId = section.label ? `${section.key}-${section.label}-${secIdx}` : section.key;
                const isCollapsed = Boolean(collapsed[secId]);
                const isOverdue = !section.label && section.key === 'overdue';
                const isUndatedOnly =
                  !section.label &&
                  section.key === 'later' &&
                  section.items.every((item) => !item.dueLabel);
                return (
                  <section key={secId} className="task-section">
                    {renderSectionHead(section, secId, isCollapsed, isOverdue, isUndatedOnly)}
                    {!isCollapsed ? section.items.map((item) => renderTaskRow(item)) : null}
                  </section>
                );
              });
            })()}
          </div>

          {selectedTask ? (
            <aside
              // Another task's card starts at its top, not where the last one was scrolled to.
              key={selectedTask.id}
              className="task-detail-card"
              data-testid="task-detail-card"
              aria-label={t('tasksDetailTitle')}
            >
              <div className="task-detail-card__head">
                <span className="task-detail-card__eyebrow">{t('tasksDetailTitle')}</span>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  aria-label={t('close')}
                  data-testid="task-detail-close"
                  icon={<X size={15} />}
                  onClick={closeCard}
                />
              </div>

              <p className="task-detail-card__text" data-testid="task-detail-text">
                {markdownToPreviewText(selectedTask.text)}
              </p>

              <div className="task-detail-card__meta">
                <div className="task-detail-card__row">
                  <span className="task-detail-card__key">{t('tasksDetailSource')}</span>
                  <button
                    type="button"
                    className="task-detail-card__source-btn"
                    data-testid="task-detail-source-link"
                    onClick={() => void openPage(selectedTask.pageId)}
                  >
                    {selectedTask.pageTitle}
                  </button>
                </div>

                <div className="task-detail-card__row task-detail-card__value-wrap">
                  <span className="task-detail-card__key">{t('tasksDetailDue')}</span>
                  <button
                    type="button"
                    className="task-detail-card__value-btn"
                    data-testid="task-detail-due-btn"
                    onClick={() => {
                      setPopoverDateInput(selectedTask.dueDate ?? getIsoDateOffset(0));
                      setActivePopover((prev) => (prev === 'due' ? null : 'due'));
                    }}
                  >
                    <Calendar size={12} />
                    <span>{selectedTask.dueLabel ?? t('tasksDetailNone')}</span>
                  </button>

                  {activePopover === 'due' ? (
                    <div className="suite-popover task-date-popover" data-testid="task-date-popover">
                      <div className="task-date-popover__presets">
                        <Chip
                          kind="due"
                          data-testid="task-date-preset-today"
                          onClick={() => void applyDetailDate('due', 'today')}
                        >
                          {t('tasksDueToday')}
                        </Chip>
                        <Chip
                          kind="due"
                          data-testid="task-date-preset-tomorrow"
                          onClick={() => void applyDetailDate('due', 'tomorrow')}
                        >
                          {t('tasksDueTomorrow')}
                        </Chip>
                        <Chip
                          kind="due"
                          data-testid="task-date-preset-next-week"
                          onClick={() => void applyDetailDate('due', getIsoDateOffset(7))}
                        >
                          {t('tasksDatePresetNextWeek')}
                        </Chip>
                      </div>
                      <input
                        type="date"
                        className="b-field voice-meta"
                        data-testid="task-date-input"
                        value={popoverDateInput}
                        onChange={(e) => setPopoverDateInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' && popoverDateInput) {
                            e.preventDefault();
                            void applyDetailDate('due', popoverDateInput);
                          }
                        }}
                      />
                      <div className="task-date-popover__footer">
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid="task-date-preset-clear"
                          onClick={() => void applyDetailDate('due', '')}
                        >
                          {t('tasksDateClear')}
                        </Button>
                        <Button
                          variant="primary"
                          size="sm"
                          data-testid="task-date-apply-btn"
                          disabled={!popoverDateInput}
                          onClick={() => {
                            if (popoverDateInput) void applyDetailDate('due', popoverDateInput);
                          }}
                        >
                          {t('save')}
                        </Button>
                      </div>
                    </div>
                  ) : null}
                </div>

                <div className="task-detail-card__row task-detail-card__value-wrap">
                  <span className="task-detail-card__key">{t('tasksDetailScheduled')}</span>
                  <button
                    type="button"
                    className="task-detail-card__value-btn"
                    data-testid="task-detail-scheduled-btn"
                    onClick={() => {
                      setPopoverDateInput(selectedTask.scheduledDate ?? getIsoDateOffset(0));
                      setActivePopover((prev) => (prev === 'scheduled' ? null : 'scheduled'));
                    }}
                  >
                    <CalendarClock size={12} />
                    <span>{selectedTask.scheduledDate ?? t('tasksDetailNone')}</span>
                  </button>

                  {activePopover === 'scheduled' ? (
                    <div className="suite-popover task-date-popover" data-testid="task-date-popover">
                      <div className="task-date-popover__presets">
                        <Chip
                          kind="due"
                          onClick={() => void applyDetailDate('scheduled', getIsoDateOffset(0))}
                        >
                          {t('tasksDueToday')}
                        </Chip>
                        <Chip
                          kind="due"
                          onClick={() => void applyDetailDate('scheduled', getIsoDateOffset(1))}
                        >
                          {t('tasksDueTomorrow')}
                        </Chip>
                      </div>
                      <input
                        type="date"
                        className="b-field voice-meta"
                        data-testid="task-scheduled-date-input"
                        value={popoverDateInput}
                        onChange={(e) => setPopoverDateInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' && popoverDateInput) {
                            e.preventDefault();
                            void applyDetailDate('scheduled', popoverDateInput);
                          }
                        }}
                      />
                      <div className="task-date-popover__footer">
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => void applyDetailDate('scheduled', '')}
                        >
                          {t('tasksDateClear')}
                        </Button>
                        <Button
                          variant="primary"
                          size="sm"
                          disabled={!popoverDateInput}
                          onClick={() => {
                            if (popoverDateInput) void applyDetailDate('scheduled', popoverDateInput);
                          }}
                        >
                          {t('save')}
                        </Button>
                      </div>
                    </div>
                  ) : null}
                </div>

                <div className="task-detail-card__row task-detail-card__value-wrap">
                  <span className="task-detail-card__key">{t('tasksDetailReminder')}</span>
                  <button
                    type="button"
                    className="task-detail-card__value-btn"
                    data-testid="task-detail-reminder-btn"
                    onClick={() => {
                      setPopoverReminderDate(
                        selectedTask.reminderDate ??
                          selectedTask.dueDate ??
                          selectedTask.scheduledDate ??
                          getIsoDateOffset(0),
                      );
                      setPopoverTimeInput(selectedTask.reminderTime ?? '09:00');
                      setPopoverReminderAlarm(Boolean(selectedTask.reminderAlarm));
                      setActivePopover((prev) => (prev === 'reminder' ? null : 'reminder'));
                    }}
                  >
                    <AlarmClock size={12} />
                    <span className="voice-meta">
                      {selectedTask.reminderLabel
                        ? selectedTask.reminderAlarm
                          ? `! ${selectedTask.reminderLabel}`
                          : selectedTask.reminderLabel
                        : t('tasksDetailNone')}
                    </span>
                  </button>

                  {activePopover === 'reminder' ? (
                    <div className="suite-popover task-date-popover" data-testid="task-date-popover">
                      <div className="task-date-popover__presets">
                        {QUICK_REMINDER_PRESETS.map((preset) => (
                          <Chip
                            key={preset}
                            kind="reminder"
                            onClick={() => {
                              const spec = popoverReminderDate
                                ? `${popoverReminderDate} ${preset}`
                                : preset;
                              void applyDetailReminder(spec, popoverReminderAlarm);
                            }}
                          >
                            <span className="voice-meta">{preset}</span>
                          </Chip>
                        ))}
                        <Chip
                          kind="reminder"
                          onClick={() =>
                            void applyDetailReminder(computeOneHourAheadSpec(), popoverReminderAlarm)
                          }
                        >
                          {t('tasksReminderIn1h')}
                        </Chip>
                      </div>
                      <div className="task-date-popover__fields">
                        <input
                          type="date"
                          className="b-field voice-meta"
                          aria-label={t('dateChipDateLabel')}
                          data-testid="task-reminder-date-input"
                          value={popoverReminderDate}
                          onChange={(e) => setPopoverReminderDate(e.target.value)}
                        />
                        <input
                          type="time"
                          className="b-field voice-meta"
                          aria-label={t('dateChipTimeLabel')}
                          data-testid="task-time-input"
                          value={popoverTimeInput}
                          onChange={(e) => setPopoverTimeInput(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter' && (popoverReminderDate || popoverTimeInput)) {
                              e.preventDefault();
                              const spec = [popoverReminderDate, popoverTimeInput]
                                .filter(Boolean)
                                .join(' ');
                              if (spec) void applyDetailReminder(spec, popoverReminderAlarm);
                            }
                          }}
                        />
                      </div>
                      <label className="task-date-popover__toggle">
                        <input
                          type="checkbox"
                          data-testid="task-reminder-alarm-toggle"
                          checked={popoverReminderAlarm}
                          onChange={(e) => setPopoverReminderAlarm(e.target.checked)}
                        />
                        <span>{t('dateChipAlarmLabel')}</span>
                      </label>
                      <div className="task-date-popover__footer">
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid="task-reminder-clear-btn"
                          onClick={() => void applyDetailReminder('')}
                        >
                          {t('tasksReminderNone')}
                        </Button>
                        <Button
                          variant="primary"
                          size="sm"
                          data-testid="task-reminder-apply-btn"
                          disabled={!popoverReminderDate && !popoverTimeInput}
                          onClick={() => {
                            const spec = [popoverReminderDate, popoverTimeInput]
                              .filter(Boolean)
                              .join(' ');
                            if (spec) void applyDetailReminder(spec, popoverReminderAlarm);
                          }}
                        >
                          {t('save')}
                        </Button>
                      </div>
                    </div>
                  ) : null}
                </div>

                <div className="task-detail-card__row">
                  <span className="task-detail-card__key">{t('tasksDetailPriority')}</span>
                  {selectedTask.priority ? (
                    renderPriorityChip(selectedTask.priority)
                  ) : (
                    <span className="settings-field-desc">{t('tasksDetailNone')}</span>
                  )}
                </div>

                <div className="task-detail-card__row">
                  <span className="task-detail-card__key">{t('tasksDetailTime')}</span>
                  <div className="tasks-header-actions">
                    <span className="voice-meta" data-testid="task-detail-time-total">
                      {formatDurationShort(getDisplayClockSeconds(selectedTask))}
                    </span>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={selectedTask.clockRunning ? <Square size={12} /> : <Play size={12} />}
                      data-testid="task-detail-clock-btn"
                      onClick={() => void handleToggleClock(selectedTask)}
                    >
                      {selectedTask.clockRunning ? t('tasksClockStop') : t('tasksClockStart')}
                    </Button>
                  </div>
                </div>

                {(selectedTask.dependsOn?.length ?? 0) > 0 || selectedTask.dependencyCycle ? (
                  <div
                    className="task-detail-card__row task-detail-card__row--stacked"
                    data-testid="task-detail-dependencies"
                  >
                    <span className="task-detail-card__key">{t('tasksDetailWaitsFor')}</span>
                    <div className="task-detail-card__chips">
                      <TaskDependencyChips task={selectedTask} onOpenDependency={openDependency} />
                    </div>
                  </div>
                ) : null}

                {selectedTask.dependencyMissing ? (
                  <p
                    className="task-detail-card__problem"
                    role="status"
                    data-testid="task-detail-dependency-missing"
                  >
                    {t('tasksDepMissing')}
                  </p>
                ) : null}

                {selectedTask.blockingCount ? (
                  <div className="task-detail-card__row" data-testid="task-detail-blocks">
                    <span className="task-detail-card__key">{t('tasksDetailBlocks')}</span>
                    <span className="voice-meta">{selectedTask.blockingCount}</span>
                  </div>
                ) : null}

                <div className="task-detail-card__row">
                  <span className="task-detail-card__key">{t('tasksDetailRecurrence')}</span>
                  {selectedTask.recurrenceLabel ? (
                    <Chip kind="recurrence" icon={<Repeat size={12} />}>
                      {selectedTask.recurrenceLabel}
                    </Chip>
                  ) : (
                    <span className="settings-field-desc">{t('tasksDetailNone')}</span>
                  )}
                </div>
              </div>

              <div className="task-detail-card__actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<Calendar size={13} />}
                  data-testid="task-detail-tomorrow-btn"
                  disabled={selectedTask.done || selectedTask.section === 'tomorrow'}
                  onClick={() => void handleMoveToTomorrow(selectedTask)}
                >
                  {t('tasksActionTomorrow')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<ExternalLink size={13} />}
                  data-testid="task-detail-open-note-btn"
                  onClick={() => void openPage(selectedTask.pageId)}
                >
                  {t('tasksActionOpenNote')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<Check size={13} />}
                  data-testid="task-detail-toggle-btn"
                  onClick={() => void handleToggleTask(selectedTask.id)}
                >
                  {selectedTask.done ? t('tasksActionToggleOpen') : t('tasksActionToggleDone')}
                </Button>
              </div>
            </aside>
          ) : null}
        </div>
      </div>
      </PageLookupContext.Provider>

      <TasksQueryDialog
        open={queryDialogOpen}
        queryText={taskQueryText}
        existingQueries={savedQueries}
        onClose={() => setQueryDialogOpen(false)}
        onSaveQuery={async (name) => {
          await saveTaskQuery({
            name,
            queryText: taskQueryText,
            filter: taskFilter,
            search: searchInput,
            statuses: selectedStatuses,
            priorities: selectedPriorities,
            tags: selectedTags,
            pages: selectedPages,
            groupBy,
            sortBy,
          });
        }}
        onApplyExample={(patch) => applyFilterPatch(patch)}
      />

      <TaskStatusMenu
        open={Boolean(statusMenuTask)}
        anchor={statusMenu?.anchor ?? null}
        currentStatus={
          statusMenuTask ? (statusMenuTask.status ?? (statusMenuTask.done ? 'done' : 'todo')) : 'todo'
        }
        currentPriority={
          statusMenuTask?.priority ? PRIORITY_TO_MENU[statusMenuTask.priority] : 'none'
        }
        dependencyCount={taskDependencies.menuDependencyCount}
        onSelectStatus={(status) => {
          if (!statusMenuTask) return;
          void updateTask({
            taskId: statusMenuTask.id,
            status: MENU_STATE_TO_STATUS[status],
          }).catch((err) => {
            pushToast({
              id: `task-status-err-${Date.now()}`,
              message: normalizeRpcError(err).message,
              tone: 'danger',
            });
          });
        }}
        onSelectPriority={(priority) => {
          if (!statusMenuTask) return;
          void updateTask({
            taskId: statusMenuTask.id,
            priority: MENU_TO_PRIORITY[priority],
          }).catch((err) => {
            pushToast({
              id: `task-priority-err-${Date.now()}`,
              message: normalizeRpcError(err).message,
              tone: 'danger',
            });
          });
        }}
        onOpenDependencies={() => void taskDependencies.openDependencies()}
        onClose={() => setStatusMenu(null)}
      />

      <TaskDependencyDialog {...taskDependencies.dialogProps} />

      <TasksTimeDialog
        open={timeDialogOpen}
        onClose={() => setTimeDialogOpen(false)}
        onFetchSummary={handleFetchTimeSummary}
        onOpenTaskPage={(pageId) => void openPage(pageId)}
      />
    </div>
  );
}
