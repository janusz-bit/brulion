import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type NavigateTarget,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
  type TabItem,
  type TabsState,
  type UiLanguage,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

interface HarnessOptions {
  language?: UiLanguage;
  enforcePinnedCloseGuard?: boolean;
  localizeFallbackJournal?: boolean;
}

function journalTitleFor(language: UiLanguage): string {
  switch (language) {
    case 'de':
      return 'Tagebuch';
    case 'en':
      return 'Journal';
    case 'pl':
      return 'Dziennik';
  }
}

/**
 * Test harness around `createMockTransport` that also allows emitting `ShellEvent`s,
 * inspecting shell-side `tabs.state`, enforcing Rust's pinned-tab `tabs.close` guard,
 * and mimicking Rust's localized fallback journal tab titles.
 */
function createStoreHarness(options: HarnessOptions = {}) {
  const language: UiLanguage = options.language ?? 'pl';
  const base = createMockTransport({ language });
  const listeners = new Set<(event: ShellEvent) => void>();
  let currentLang: UiLanguage = language;

  const baseUnsub = base.subscribe?.((event) => {
    for (const listener of listeners) {
      listener(event);
    }
  });

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'tabs.close' && options.enforcePinnedCloseGuard) {
        const current = (await base.call('tabs.state', {})) as TabsState;
        const tabId = (params as RpcParams<'tabs.close'>).tabId;
        const target = current.tabs.find((t) => t.id === tabId);
        if (target?.pinned) {
          return current as RpcResult<M>;
        }
      }

      if (method === 'tabs.close' && options.localizeFallbackJournal) {
        const before = (await base.call('tabs.state', {})) as TabsState;
        const res = (await base.call(method, params)) as TabsState;
        if (
          before.tabs.length === 1 &&
          res.tabs.length === 1 &&
          res.tabs[0]?.target.destination === 'journal'
        ) {
          res.tabs[0] = { ...res.tabs[0], title: journalTitleFor(currentLang) };
        }
        return res as RpcResult<M>;
      }

      if (method === 'settings.set') {
        const patch = (params as RpcParams<'settings.set'>).patch;
        if (patch.language) {
          currentLang = patch.language;
        }
      }

      return base.call(method, params);
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    dispose: () => {
      baseUnsub?.();
      base.dispose?.();
    },
  };

  const direct = new BrulionClient(transport);

  return {
    transport,
    direct,
    async bootstrap() {
      await useAppStore.getState().bootstrap(new BrulionClient(transport));
    },
    emit(event: ShellEvent) {
      for (const listener of listeners) {
        listener(event);
      }
    },
    async shellTabs(): Promise<TabsState> {
      return direct.call('tabs.state', {});
    },
  };
}

const store = () => useAppStore.getState();

function selectedTab(): TabItem {
  const { tabs, activeTabId } = store();
  const found = tabs.find((tab) => tab.id === activeTabId);
  if (!found) {
    throw new Error(`activeTabId "${activeTabId}" not found in tabs: ${JSON.stringify(tabs)}`);
  }
  return found;
}

async function closeInactiveTabs() {
  const { tabs, activeTabId } = store();
  for (const tab of tabs) {
    if (tab.id !== activeTabId) {
      await store().closeTab(tab.id);
    }
  }
}

async function expectTabAndViewAligned(harness: ReturnType<typeof createStoreHarness>) {
  const state = store();
  const active = selectedTab();
  expect(active.target.destination).toBe(state.activeDestination);
  if (active.target.destination === 'extension') {
    expect(active.target.extensionId ?? null).toBe(state.activeExtensionId);
    expect(active.target.viewId ?? null).toBe(state.activeExtensionViewId);
  } else {
    expect(state.activeExtensionId).toBeNull();
    expect(state.activeExtensionViewId).toBeNull();
  }
  if (active.target.destination === 'page') {
    expect(active.target.pageId ?? null).toBe(state.activePageId);
  }
  const shell = await harness.shellTabs();
  expect(shell.activeTabId).toBe(state.activeTabId);
  expect(shell.tabs.map((t) => ({ id: t.id, target: t.target }))).toEqual(
    state.tabs.map((t) => ({ id: t.id, target: t.target })),
  );
}

describe('disabled-extension tab strip and view alignment', () => {
  afterEach(() => {
    store().dispose();
  });

  it('keeps tab strip and view aligned when disabling a built-in extension and calling selectTab on its tab', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    // Open Habits in a second tab, then switch to Extensions to disable it.
    await store().navigate({ destination: 'habits' }, { newTab: true });
    const habitsTabId = store().activeTabId;
    expect(selectedTab().target.destination).toBe('habits');

    await store().navigate({ destination: 'extensions' }, { newTab: true });
    expect(store().activeDestination).toBe('extensions');

    await store().toggleExtension('ext-habits', false);

    // The stale Habits tab is cleaned up while Extensions stays active and shown.
    expect(store().tabs.some((tab) => tab.target.destination === 'habits')).toBe(false);
    expect(store().activeDestination).toBe('extensions');
    await expectTabAndViewAligned(harness);

    // Selecting the old tab ID is a safe no-op that keeps tab strip and view aligned.
    await store().selectTab(habitsTabId);
    expect(store().activeDestination).toBe('extensions');
    await expectTabAndViewAligned(harness);
  });

  it('aligns tab strip and view when selectTab is called on a built-in tab whose extension was disabled externally', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    await store().navigate({ destination: 'gym' }, { newTab: true });
    const gymTabId = store().activeTabId;
    const journalTab = store().tabs.find((tab) => tab.target.destination === 'journal')!;
    await store().selectTab(journalTab.id);
    expect(store().activeDestination).toBe('journal');

    // Simulate an external state change (e.g. synced config / snapshot) without toggleExtension.
    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-gym' ? { ...ext, enabled: false } : ext,
      ),
    }));

    await store().selectTab(gymTabId);

    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    expect(store().tabs.some((tab) => tab.id === gymTabId)).toBe(false);
    await expectTabAndViewAligned(harness);
  });

  it('aligns tab strip and view when selectTab is called on a custom extension tab with Polish diacritics', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    await store().toggleExtension('ext-notebook-scripts', true);
    const customTarget: NavigateTarget = {
      destination: 'extension',
      extensionId: 'ext-notebook-scripts',
      viewId: 'tablica-żółtych-zadań',
    };
    const opened = await harness.direct.call('tabs.open', {
      target: customTarget,
      title: 'Tablica żółtych zadań',
      activate: false,
    });
    useAppStore.setState({ tabs: opened.tabs, activeTabId: opened.activeTabId });
    const customTab = store().tabs.find(
      (tab) => tab.target.destination === 'extension' && tab.target.extensionId === 'ext-notebook-scripts',
    )!;
    expect(customTab.title).toBe('Tablica żółtych zadań');

    // Disable the custom extension externally, leaving its tab in the strip.
    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-notebook-scripts' ? { ...ext, enabled: false } : ext,
      ),
    }));

    await store().selectTab(customTab.id);

    expect(store().activeDestination).toBe('journal');
    expect(store().activeExtensionId).toBeNull();
    expect(store().activeExtensionViewId).toBeNull();
    expect(selectedTab().target.destination).toBe('journal');
    expect(store().tabs.some((tab) => tab.id === customTab.id)).toBe(false);
    await expectTabAndViewAligned(harness);
  });

  it('switches to a remaining healthy page tab (preserving Polish diacritics) when disabling the active extension tab', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    // Strip down to a single tab and open a Polish-titled page in place of Journal,
    // then open Flashcards in a second tab: [Page 'Zażółć gęślą jaźń', Flashcards (active)].
    await closeInactiveTabs();
    const firstPage = store().tree!.folders.flatMap((f) => f.pages)[0]!;
    const polishTitle = 'Zażółć gęślą jaźń';
    const openedPage = await harness.direct.call('tabs.open', {
      target: { destination: 'page', pageId: firstPage.id },
      title: polishTitle,
      activate: true,
      replace: true,
    });
    useAppStore.setState({ tabs: openedPage.tabs, activeTabId: openedPage.activeTabId });
    await store().navigate({ destination: 'page', pageId: firstPage.id }, { openTab: false });
    const pageTabId = store().activeTabId;
    expect(selectedTab().title).toBe(polishTitle);

    await store().navigate({ destination: 'flashcards' }, { newTab: true });
    expect(store().activeDestination).toBe('flashcards');
    expect(selectedTab().target.destination).toBe('flashcards');

    await store().toggleExtension('ext-flashcards', false);

    // Flashcards tab closed -> healthy page tab becomes active and its view is shown;
    // Polish tab title is preserved and disabled flashcards is NOT pushed back onto historyBack.
    expect(store().activeDestination).toBe('page');
    expect(store().activePageId).toBe(firstPage.id);
    expect(store().activeTabId).toBe(pageTabId);
    expect(selectedTab().title).toBe(polishTitle);
    expect(store().tabs.some((tab) => tab.target.destination === 'flashcards')).toBe(false);
    expect(store().historyBack.some((entry) => entry.destination === 'flashcards')).toBe(false);
    await expectTabAndViewAligned(harness);
  });

  it('keeps the healthy active non-journal tab when selectTab is called on an inactive disabled tab', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    // Strip becomes [Tasks (active), Habits (inactive)].
    await closeInactiveTabs();
    await store().navigate({ destination: 'tasks' });
    const tasksTabId = store().activeTabId;
    await store().navigate({ destination: 'habits' }, { newTab: true });
    const habitsTabId = store().activeTabId;
    await store().selectTab(tasksTabId);
    expect(store().activeDestination).toBe('tasks');

    // Disable ext-habits externally, leaving its inactive tab behind.
    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-habits' ? { ...ext, enabled: false } : ext,
      ),
    }));

    await store().selectTab(habitsTabId);

    // Stale Habits tab is closed while Tasks remains active and shown (not overwritten).
    expect(store().activeTabId).toBe(tasksTabId);
    expect(store().activeDestination).toBe('tasks');
    expect(selectedTab().target.destination).toBe('tasks');
    expect(store().tabs.some((tab) => tab.id === habitsTabId)).toBe(false);
    await expectTabAndViewAligned(harness);
  });

  it('handles the single-tab edge case when disabling the only open tab (Polish & German fallback titles)', async () => {
    const harness = createStoreHarness({
      language: 'de',
      localizeFallbackJournal: true,
    });
    await harness.bootstrap();

    // Close any extra mock startup tabs so Habits becomes the ONLY tab in the strip.
    await closeInactiveTabs();
    // Replace the sole initial journal tab in-place with Habits so Habits is the ONLY tab.
    await store().navigate({ destination: 'habits' });
    expect(store().tabs).toHaveLength(1);
    expect(selectedTab().target.destination).toBe('habits');
    expect(store().activeDestination).toBe('habits');

    await store().toggleExtension('ext-habits', false);

    expect(store().tabs).toHaveLength(1);
    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    expect(selectedTab().title).toBe('Tagebuch');
    await expectTabAndViewAligned(harness);
  });

  it('handles selecting a single disabled pinned tab under Rust-faithful tabs.close guard', async () => {
    const harness = createStoreHarness({
      language: 'pl',
      enforcePinnedCloseGuard: true,
      localizeFallbackJournal: true,
    });
    await harness.bootstrap();

    // Close any extra mock startup tabs so Habits is the ONLY tab, then pin it.
    await closeInactiveTabs();
    await store().navigate({ destination: 'habits' });
    expect(store().tabs).toHaveLength(1);
    const habitsTabId = store().activeTabId;
    const pinned = await harness.direct.call('tabs.pin', { tabId: habitsTabId, pinned: true });
    useAppStore.setState({ tabs: pinned.tabs, activeTabId: pinned.activeTabId });
    expect(selectedTab().pinned).toBe(true);

    // Disable ext-habits externally, then invoke selectTab on that pinned disabled tab.
    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-habits' ? { ...ext, enabled: false } : ext,
      ),
    }));

    await store().selectTab(habitsTabId);

    expect(store().tabs).toHaveLength(1);
    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    expect(selectedTab().title).toBe('Dziennik');
    await expectTabAndViewAligned(harness);
  });

  it('gates web-only agents tab when assistant extension is disabled on web, without gating desktop', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();
    useAppStore.setState({ platform: 'web' });

    await store().navigate({ destination: 'agents' }, { newTab: true });
    const agentsTabId = store().activeTabId;
    expect(selectedTab().target.destination).toBe('agents');

    await store().toggleExtension('ext-assistant', false);

    expect(store().tabs.some((tab) => tab.id === agentsTabId)).toBe(false);
    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    await expectTabAndViewAligned(harness);

    // On desktop, agents (Code Mode) remains enabled even while ext-assistant is off.
    useAppStore.setState({ platform: 'linux' });
    await store().navigate({ destination: 'agents' }, { newTab: true });
    expect(store().activeDestination).toBe('agents');
    expect(selectedTab().target.destination).toBe('agents');
    await expectTabAndViewAligned(harness);
  });

  it('never lands on a disabled neighbor tab when closing another tab', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    // Strip becomes exactly [Habits, Tasks (active)].
    await closeInactiveTabs();
    await store().navigate({ destination: 'habits' });
    await store().navigate({ destination: 'tasks' }, { newTab: true });
    const tasksTabId = store().activeTabId;
    expect(store().tabs.map((t) => t.target.destination)).toEqual(['habits', 'tasks']);

    // Disable ext-habits externally without closing its tab yet.
    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-habits' ? { ...ext, enabled: false } : ext,
      ),
    }));

    // Closing Tasks would normally activate its neighbor Habits; both strip & view must fall back to Journal.
    await store().closeTab(tasksTabId);

    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    expect(store().tabs.some((tab) => tab.target.destination === 'habits')).toBe(false);
    await expectTabAndViewAligned(harness);
  });

  it('skips disabled extension entries in goBack and goForward while keeping tabs aligned', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    await store().navigate({ destination: 'tasks' });
    await store().navigate({ destination: 'habits' });
    await store().navigate({ destination: 'calendar' });
    expect(store().historyBack.map((entry) => entry.destination)).toEqual([
      'journal',
      'tasks',
      'habits',
    ]);

    // Disable ext-habits externally without clearing history first.
    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-habits' ? { ...ext, enabled: false } : ext,
      ),
    }));

    await store().goBack();

    // Skips disabled 'habits' and lands cleanly on 'tasks' with matching tab.
    expect(store().activeDestination).toBe('tasks');
    expect(selectedTab().target.destination).toBe('tasks');
    await expectTabAndViewAligned(harness);

    // Inject a disabled entry in historyForward and verify goForward skips it to 'calendar'.
    useAppStore.setState({
      historyForward: [{ destination: 'habits' }, { destination: 'calendar' }],
    });
    await store().goForward();

    expect(store().activeDestination).toBe('calendar');
    expect(selectedTab().target.destination).toBe('calendar');
    await expectTabAndViewAligned(harness);
  });

  it('allows re-enabling a previously disabled extension and opening its tab normally', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    await store().navigate({ destination: 'gym' }, { newTab: true });
    expect(selectedTab().target.destination).toBe('gym');

    await store().toggleExtension('ext-gym', false);
    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    expect(store().tabs.some((tab) => tab.target.destination === 'gym')).toBe(false);
    await expectTabAndViewAligned(harness);

    // Re-enable Gym and open it again in a new tab.
    await store().toggleExtension('ext-gym', true);
    await store().navigate({ destination: 'gym' }, { newTab: true });

    expect(store().activeDestination).toBe('gym');
    expect(selectedTab().target.destination).toBe('gym');
    await expectTabAndViewAligned(harness);

    // Also test re-enabling a custom extension view.
    await store().toggleExtension('ext-notebook-scripts', true);
    const customTarget: NavigateTarget = {
      destination: 'extension',
      extensionId: 'ext-notebook-scripts',
      viewId: 'przegląd-ćwiczeń',
    };
    await store().navigate(customTarget, { newTab: true });
    expect(store().activeDestination).toBe('extension');
    expect(store().activeExtensionId).toBe('ext-notebook-scripts');
    expect(store().activeExtensionViewId).toBe('przegląd-ćwiczeń');
    expect(selectedTab().target).toEqual(customTarget);
    await expectTabAndViewAligned(harness);

    await store().toggleExtension('ext-notebook-scripts', false);
    expect(store().activeDestination).toBe('journal');
    expect(store().activeExtensionId).toBeNull();
    expect(selectedTab().target.destination).toBe('journal');
    await expectTabAndViewAligned(harness);

    await store().toggleExtension('ext-notebook-scripts', true);
    await store().navigate(customTarget, { newTab: true });
    expect(store().activeDestination).toBe('extension');
    expect(store().activeExtensionId).toBe('ext-notebook-scripts');
    expect(selectedTab().target).toEqual(customTarget);
    await expectTabAndViewAligned(harness);
  });

  it('aligns the tab strip even if navigate(..., { openTab: false }) is called directly for a disabled target', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    await store().navigate({ destination: 'habits' }, { newTab: true });
    expect(selectedTab().target.destination).toBe('habits');

    useAppStore.setState((state) => ({
      extensions: state.extensions.map((ext) =>
        ext.id === 'ext-habits' ? { ...ext, enabled: false } : ext,
      ),
    }));

    await store().navigate({ destination: 'habits' }, { openTab: false });

    expect(store().activeDestination).toBe('journal');
    expect(selectedTab().target.destination).toBe('journal');
    await expectTabAndViewAligned(harness);
  });

  it('reconciles open disabled tabs when an external extensions.changed event arrives', async () => {
    const harness = createStoreHarness({ language: 'pl' });
    await harness.bootstrap();

    await store().navigate({ destination: 'habits' }, { newTab: true });
    await store().navigate({ destination: 'tasks' }, { newTab: true });
    expect(store().tabs.some((tab) => tab.target.destination === 'habits')).toBe(true);
    expect(selectedTab().target.destination).toBe('tasks');

    // Toggle ext-habits off directly in the backend shell (emits extensions.changed).
    await harness.direct.call('extensions.toggle', { id: 'ext-habits', enabled: false });

    // Wait for the async extensions.changed handler to finish reconciling.
    await vi.waitFor(() => {
      expect(store().tabs.some((tab) => tab.target.destination === 'habits')).toBe(false);
    });

    expect(store().activeDestination).toBe('tasks');
    expect(selectedTab().target.destination).toBe('tasks');
    await expectTabAndViewAligned(harness);
  });
});
