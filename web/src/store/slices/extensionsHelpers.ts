import type { ToastItem } from '@/components';
import { translate } from '@/i18n';
import type { BrulionClient } from '@/rpc';
import type { ExtRunningTimerDto, ExtTimersEventDto } from '@/rpc/nativeBridge';
import { isExtensionRunnable } from '@/shell/destinations';
import { resolvePageByWikilink } from '@/shell/fuzzy';
import type { LatestTicket } from '@/utils/latestWins';
import {
  clearToastTimer,
  currentTargetFromState,
  disabledTabsReconcileGuard,
  EXT_NOTIFY_TOAST_PREFIX,
  EXTENSION_WORKING_MS,
  extTimersGuard,
  orNull,
  orVoid,
  rt,
  showsTarget,
  targetIsEnabled,
} from './shared';
import type { AppState, GlobalTimerItem, ReconcileDisabledTabsOptions, StoreSetter } from './types';

/**
 * Runs `work`, and while it takes longer than a moment (a command that waits for an AI model may
 * take minutes) shows a toast that `name` is still working, until it has ended.
 */
export async function whileExtensionWorks<T>(
  get: () => AppState,
  name: string,
  work: () => Promise<T>,
  onSlow?: () => void,
): Promise<T> {
  const id = `ext-working-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  let shown = false;
  const timer = setTimeout(() => {
    shown = true;
    onSlow?.();
    get().pushToast({
      id,
      message: translate(get().language, 'extCommandWorking', { name }),
      tone: 'neutral',
      durationMs: 0,
    });
  }, EXTENSION_WORKING_MS);
  try {
    return await work();
  } finally {
    clearTimeout(timer);
    if (shown) get().dismissToast(id);
  }
}

/** Opens the page an extension's message names (`button = { page = … }`), by its title. */
export function openExtensionPage(get: () => AppState, name: string): void {
  const pages = get().tree?.folders.flatMap((folder) => folder.pages) ?? [];
  void get().openPage(resolvePageByWikilink(pages, name)?.id ?? name);
}

/** A tone as an extension writes it (docs/EXTENSIONS.md "Commands"), as a toast has it. */
export function extensionToastTone(tone: string | undefined, ok: boolean): ToastItem['tone'] {
  if (!ok || tone === 'error' || tone === 'danger') return 'danger';
  if (tone === 'success' || tone === 'warning') return tone;
  return 'neutral';
}

export function mapExtTimerDtoToGlobal(dto: ExtRunningTimerDto, nowMs: number): GlobalTimerItem {
  const durationSeconds = Math.max(1, dto.totalSeconds || dto.remainingSeconds || 1);
  return {
    id: dto.id,
    kind: 'quick',
    source: 'extension',
    extensionId: dto.extensionId,
    extensionTitle: dto.extensionTitle,
    timerId: dto.timerId,
    message: dto.message,
    subject: dto.label || dto.extensionTitle || dto.extensionId,
    durationSeconds,
    remainingSeconds: Math.max(0, dto.remainingSeconds),
    endAtMs: dto.endAtMs,
    state: dto.endAtMs <= nowMs ? 'done' : 'running',
  };
}

export function clearExtensionTimersPatch(
  state: Pick<AppState, 'activeTimers' | 'primaryTimerId'>,
): Partial<AppState> {
  const hasExt = state.activeTimers.some((tm) => tm.source === 'extension');
  if (!hasExt) return {};
  const next = state.activeTimers.filter((tm) => tm.source !== 'extension');
  const primaryStillExists =
    state.primaryTimerId !== null && next.some((tm) => tm.id === state.primaryTimerId);
  return {
    activeTimers: next,
    primaryTimerId: primaryStillExists ? state.primaryTimerId : (next[0]?.id ?? null),
  };
}

export function clearExtensionNotifyToasts(toasts: ToastItem[]): ToastItem[] {
  const removed = toasts.filter((toast) => toast.id.startsWith(EXT_NOTIFY_TOAST_PREFIX));
  if (removed.length === 0) return toasts;
  for (const toast of removed) {
    clearToastTimer(toast.id);
  }
  return toasts.filter((toast) => !toast.id.startsWith(EXT_NOTIFY_TOAST_PREFIX));
}

export function replaceExtensionTimers(
  get: () => AppState,
  set: StoreSetter,
  event: ExtTimersEventDto,
  options: { invalidateHydration: boolean },
): void {
  if (options.invalidateHydration) {
    extTimersGuard.invalidate();
  }
  if (get().lockStatus.locked || !get().vaultPath) {
    set((state) => clearExtensionTimersPatch(state));
    return;
  }
  const nowMs = Date.now();
  const extTimers = event.timers.map((dto) => mapExtTimerDtoToGlobal(dto, nowMs));
  set((state) => {
    const builtin = state.activeTimers.filter((tm) => tm.source !== 'extension');
    const next = [...builtin, ...extTimers];
    const primaryStillExists =
      state.primaryTimerId !== null && next.some((tm) => tm.id === state.primaryTimerId);
    return {
      activeTimers: next,
      primaryTimerId: primaryStillExists ? state.primaryTimerId : (next[0]?.id ?? null),
    };
  });
}

export async function runDisabledExtensionReconcilePass(
  client: BrulionClient,
  epoch: LatestTicket,
  get: () => AppState,
  set: StoreSetter,
  options: ReconcileDisabledTabsOptions,
): Promise<void> {
  if (!epoch.isCurrent() || get().client !== client) return;

  set((state) => {
    const nextBack = state.historyBack.filter((entry) => targetIsEnabled(state, entry));
    const nextForward = state.historyForward.filter((entry) => targetIsEnabled(state, entry));
    const shouldCloseQuestion =
      state.extensionQuestion !== null &&
      !isExtensionRunnable(
        state.extensions,
        state.extensionOverlay,
        state.extensionQuestion.extensionId,
      );
    if (
      nextBack.length === state.historyBack.length &&
      nextForward.length === state.historyForward.length &&
      !shouldCloseQuestion
    ) {
      return state;
    }
    return {
      historyBack: nextBack,
      historyForward: nextForward,
      ...(shouldCloseQuestion ? { extensionQuestion: null, extensionQuestionNative: null } : {}),
    };
  });

  let latestTabs = get().tabs;
  let latestActiveTabId = get().activeTabId;
  const disabledTabIds = latestTabs
    .filter((tab) => !targetIsEnabled(get(), tab.target))
    .map((tab) => tab.id);
  let closedActiveTab = false;
  let tabsChanged = false;

  for (const tabId of disabledTabIds) {
    if (!epoch.isCurrent() || get().client !== client) return;
    const liveTab = latestTabs.find((candidate) => candidate.id === tabId);
    if (!liveTab || targetIsEnabled(get(), liveTab.target)) {
      continue;
    }
    if (liveTab.id === latestActiveTabId) {
      closedActiveTab = true;
    }
    if (liveTab.pinned) {
      const unpinned = await client
        .call('tabs.pin', { tabId: liveTab.id, pinned: false })
        .catch(orNull('tabs.pin'));
      if (!epoch.isCurrent() || get().client !== client) return;
      if (unpinned) {
        latestTabs = unpinned.tabs;
        latestActiveTabId = unpinned.activeTabId;
      }
    }
    const closed = await client.call('tabs.close', { tabId: liveTab.id });
    if (!epoch.isCurrent() || get().client !== client) return;
    latestTabs = closed.tabs;
    latestActiveTabId = closed.activeTabId;
    tabsChanged = true;
  }

  if (tabsChanged) {
    set({ tabs: latestTabs, activeTabId: latestActiveTabId });
  }

  let after = get();
  if (!epoch.isCurrent() || after.client !== client) return;
  let activeTab = after.tabs.find((tab) => tab.id === after.activeTabId);
  const currentViewDisabled = !targetIsEnabled(after, currentTargetFromState(after));
  const activeTabDisabled = activeTab ? !targetIsEnabled(after, activeTab.target) : false;

  if (closedActiveTab || currentViewDisabled || activeTabDisabled || options.alignActiveView) {
    // When the active tab or shown view itself belonged to a disabled extension, prefer an
    // existing journal tab (matching `bootstrap`'s fallback semantics) before falling back to
    // whatever healthy neighbor tab became active.
    if (closedActiveTab || currentViewDisabled || activeTabDisabled) {
      const journalTab = after.tabs.find((tab) => tab.target.destination === 'journal');
      if (journalTab && journalTab.id !== after.activeTabId) {
        const selected = await client.call('tabs.select', { tabId: journalTab.id });
        if (!epoch.isCurrent() || get().client !== client) return;
        set({ tabs: selected.tabs, activeTabId: selected.activeTabId });
        after = get();
        activeTab = after.tabs.find((tab) => tab.id === after.activeTabId);
      }
    }

    if (activeTab && targetIsEnabled(after, activeTab.target)) {
      if (!showsTarget(after, activeTab.target)) {
        await get().navigate(activeTab.target, { openTab: false, recordHistory: false });
      }
    } else {
      await get().navigate({ destination: 'journal' }, { recordHistory: false });
    }
  }
}

/**
 * Serialize disabled-extension tab/view/history cleanup so concurrent `toggleExtension` and
 * `extensions.changed` paths cannot race on `tabs.close` or `navigate`.
 */
export function reconcileDisabledExtensionState(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
  options: ReconcileDisabledTabsOptions = {},
): Promise<void> {
  const epoch = disabledTabsReconcileGuard.watch();
  const prev = rt.disabledTabsReconcileInFlight;
  const run = (async () => {
    if (prev) {
      await prev.catch(orVoid('reconcileDisabledExtensionState'));
    }
    if (!epoch.isCurrent() || get().client !== client) {
      return;
    }
    await runDisabledExtensionReconcilePass(client, epoch, get, set, options);
  })();
  const tracked = run.finally(() => {
    if (rt.disabledTabsReconcileInFlight === tracked) {
      rt.disabledTabsReconcileInFlight = null;
    }
  });
  rt.disabledTabsReconcileInFlight = tracked;
  return tracked;
}
