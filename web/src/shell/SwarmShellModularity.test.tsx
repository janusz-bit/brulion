import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal } from '@/components/Modal';
import {
  attachWasmSnapshotPersistence,
  BrulionClient,
  createMemoryStorage,
  createMockTransport,
  type ExtensionAppOverlayDto,
  type ExtensionSummary,
  type WasmBridge,
} from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import {
  destinationOwnsPrimaryAction,
  findViewReplacement,
  getAgentsSwitcherDestinations,
  getBottomNavCandidateIds,
  getPluginDestinations,
  getVisibleRailGroups,
  isDestinationEnabled,
} from '@/shell/destinations';
import { Inspector } from '@/shell/Inspector';
import { MobileChrome } from '@/shell/MobileChrome';
import { overlayDepth, resetOverlayStackForTests } from '@/shell/overlayStack';
import { Rail } from '@/shell/Rail';
import { useAppStore } from '@/store/appStore';

function mockBuiltins(overrides: Partial<Record<string, boolean>> = {}): ExtensionSummary[] {
  return [
    {
      id: 'silownia',
      name: 'Siłownia',
      description: 'Gym',
      enabled: overrides.silownia ?? true,
      builtIn: true,
      trusted: true,
      commands: [],
    },
    {
      id: 'nawyki',
      name: 'Nawyki',
      description: 'Habits',
      enabled: overrides.nawyki ?? true,
      builtIn: true,
      trusted: true,
      commands: [],
    },
    {
      id: 'fiszki',
      name: 'Fiszki',
      description: 'Flashcards',
      enabled: overrides.fiszki ?? true,
      builtIn: true,
      trusted: true,
      commands: [],
    },
    {
      id: 'asystent',
      name: 'Asystent AI',
      description: 'AI',
      enabled: overrides.asystent ?? true,
      builtIn: true,
      trusted: true,
      commands: [],
    },
  ];
}

describe('Swarm Shell, Extension Modularity, Overlay Stack & Nocny 2 Regressions', () => {
  beforeEach(async () => {
    resetOverlayStackForTests();
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
  });

  afterEach(() => {
    cleanup();
    resetOverlayStackForTests();
    vi.restoreAllMocks();
  });

  it('P0-1: disabled built-in extensions vanish from Rail, MobileChrome pill & drawer, Agents switcher, and Settings Layout candidates', () => {
    const disabled = mockBuiltins({ nawyki: false, fiszki: false, silownia: false });
    const railGroups = getVisibleRailGroups({
      extensions: disabled,
      uiLayout: null,
      platform: 'web',
    });
    const railIds = railGroups.flat().map((d) => d.id);
    expect(railIds).not.toContain('habits');
    expect(railIds).not.toContain('flashcards');
    expect(railIds).not.toContain('gym');
    expect(railIds).toContain('journal');
    expect(railIds).toContain('tasks');

    const switcherIds = getAgentsSwitcherDestinations({
      extensions: disabled,
      platform: 'web',
    }).map((d) => d.id);
    expect(switcherIds).not.toContain('habits');
    expect(switcherIds).not.toContain('flashcards');
    expect(switcherIds).not.toContain('gym');
    expect(switcherIds).toContain('bases');

    const bottomCandidates = getBottomNavCandidateIds({
      extensions: disabled,
      platform: 'web',
    });
    expect(bottomCandidates).not.toContain('habits');
    expect(bottomCandidates).not.toContain('flashcards');
    expect(bottomCandidates).not.toContain('gym');

    // Disabling `asystent` hides `agents` on Web but keeps Desktop Code Mode reachable.
    const noAssistant = mockBuiltins({ asystent: false });
    expect(isDestinationEnabled('agents', noAssistant, 'web')).toBe(false);
    expect(isDestinationEnabled('agents', noAssistant, 'linux')).toBe(true);

    // Live Rail DOM omits disabled items immediately.
    useAppStore.setState({ extensions: disabled, platform: 'web' });
    const { container } = render(<Rail />);
    expect(container.querySelector('[data-destination="habits"]')).toBeNull();
    expect(container.querySelector('[data-destination="flashcards"]')).toBeNull();
    expect(container.querySelector('[data-destination="gym"]')).toBeNull();
    expect(container.querySelector('[data-destination="journal"]')).not.toBeNull();

    cleanup();
    useAppStore.setState({ mobileDrawerOpen: true, extensions: disabled, platform: 'web' });
    const mobile = render(<MobileChrome title="Dziennik" />);
    expect(mobile.container.querySelector('[data-destination="habits"]')).toBeNull();
    expect(mobile.container.querySelector('[data-destination="flashcards"]')).toBeNull();
    expect(mobile.container.querySelector('[data-destination="gym"]')).toBeNull();
  });

  it('P2-3: Rail respects custom ordering persisted in uiLayout.railItems', () => {
    const enabled = mockBuiltins();
    const groups = getVisibleRailGroups({
      extensions: enabled,
      platform: 'linux',
      uiLayout: {
        dslText: '',
        layoutFollowsNotebook: false,
        sidebarHidden: false,
        railExpands: true,
        tabBar: true,
        sidebarSections: [],
        railItems: [
          { id: 'tasks', visible: true, separatorAfter: false },
          { id: 'journals', visible: true, separatorAfter: false },
          { id: 'calendar', visible: true, separatorAfter: false },
        ],
        bottomNavTabs: [],
        maxBottomTabs: 5,
        moreHidden: [],
        availableMoreIds: [],
        warnings: [],
      },
    });
    const ids = groups.flat().map((d) => d.id);
    expect(ids.indexOf('tasks')).toBeLessThan(ids.indexOf('journal'));
  });

  it('Modularity: user plugin overlay destinations & viewReplacements honor Restricted Mode and never replace Settings or Extensions', () => {
    const customExt: ExtensionSummary = {
      id: 'wasm:Plugins/Custom.md',
      name: 'Custom App',
      description: 'User WASM plugin',
      enabled: true,
      builtIn: false,
      trusted: true,
      commands: [],
    };
    const extensions = [...mockBuiltins(), customExt];
    const overlay: ExtensionAppOverlayDto = {
      revision: 2,
      destinations: [
        {
          extension: customExt.id,
          extensionTitle: customExt.name,
          viewId: 'dashboard',
          label: 'Custom Dashboard',
          icon: 'sparkles',
        },
      ],
      commands: [],
      live: [],
      replaced: [],
      contributions: [],
      themeVars: { '--brulion-accent': '#3b82f6' },
      inputRules: [],
      tagStyles: [],
      viewReplacements: [
        {
          extension: customExt.id,
          extensionTitle: customExt.name,
          builtin: 'habits',
          view: 'dashboard',
        },
        {
          extension: customExt.id,
          extensionTitle: customExt.name,
          builtin: 'settings',
          view: 'dashboard',
        },
      ],
    };

    // Restricted Mode blocks plugin screens and replacements.
    expect(getPluginDestinations({ overlay, extensions, restrictedMode: true })).toHaveLength(0);
    expect(
      findViewReplacement({ destination: 'habits', overlay, extensions, restrictedMode: true }),
    ).toBeNull();

    // Outside Restricted Mode, plugin destinations & non-protected view replacements activate.
    expect(getPluginDestinations({ overlay, extensions, restrictedMode: false })).toHaveLength(1);
    expect(
      findViewReplacement({ destination: 'habits', overlay, extensions, restrictedMode: false })
        ?.view,
    ).toBe('dashboard');
    // Settings & Extensions are permanently protected against view replacement.
    expect(
      findViewReplacement({ destination: 'settings', overlay, extensions, restrictedMode: false }),
    ).toBeNull();
  });

  it('P0-4 & P1-5: terminal role=textbox and Intro/Start screens suppress global shortcuts like Ctrl+W and Ctrl+K', async () => {
    const closeTabSpy = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({
      activeTabId: 'tab-1',
      tabs: [
        { id: 'tab-1', title: 'Journal', target: { destination: 'journal' } },
        { id: 'tab-2', title: 'Agents', target: { destination: 'agents' } },
      ],
      closeTab: closeTabSpy,
    });

    const { container } = render(
      <div>
        <AppShell />
        <div className="cide-term__screen" role="textbox" aria-label="Terminal" tabIndex={0} data-testid="fake-term" />
      </div>,
    );
    const term = screen.getByTestId('fake-term');
    term.focus();

    fireEvent.keyDown(term, { key: 'w', ctrlKey: true, bubbles: true });
    fireEvent.keyDown(term, { key: 'k', ctrlKey: true, bubbles: true });
    expect(closeTabSpy).not.toHaveBeenCalled();
    expect(useAppStore.getState().paletteOpen).toBe(false);

    // Behind Start screen, Ctrl+K must not open Command Palette.
    useAppStore.setState({ startScreenOpen: true });
    fireEvent.keyDown(container, { key: 'k', ctrlKey: true, bubbles: true });
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });

  it('P2-1: stacked Modals close ONLY topmost on Escape, and inner preventDefault() keeps outer Modal open', () => {
    const onCloseOuter = vi.fn();
    const onCloseInner = vi.fn();
    const onInnerInputEsc = vi.fn();

    const { rerender } = render(
      <>
        <Modal open onClose={onCloseOuter} ariaLabel="Outer">
          <input
            data-testid="inner-input"
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                onInnerInputEsc();
              }
            }}
          />
        </Modal>
        <Modal open onClose={onCloseInner} ariaLabel="Inner">
          <button type="button">OK</button>
        </Modal>
      </>,
    );

    expect(overlayDepth()).toBe(2);

    // First Escape closes ONLY the inner (topmost) modal!
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onCloseInner).toHaveBeenCalledTimes(1);
    expect(onCloseOuter).not.toHaveBeenCalled();

    // Unmount inner modal, then dispatch Escape from inner input that calls preventDefault().
    rerender(
      <Modal open onClose={onCloseOuter} ariaLabel="Outer">
        <input
          data-testid="inner-input"
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              onInnerInputEsc();
            }
          }}
        />
      </Modal>,
    );
    fireEvent.keyDown(screen.getByTestId('inner-input'), { key: 'Escape' });
    expect(onInnerInputEsc).toHaveBeenCalledTimes(1);
    expect(onCloseOuter).not.toHaveBeenCalled();

    // Unconsumed Escape closes the outer modal.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onCloseOuter).toHaveBeenCalledTimes(1);
  });

  it('Nocny 2: Inspector "+ Task" respects One Warm Light Rule and Mobile Drawer sync footer reports local vaults honestly', () => {
    expect(destinationOwnsPrimaryAction('journal')).toBe(false);
    expect(destinationOwnsPrimaryAction('habits')).toBe(true);
    expect(destinationOwnsPrimaryAction('tasks')).toBe(true);

    // On Journal (no primary CTA), Inspector renders "+ Task" as primary.
    useAppStore.setState({ activeDestination: 'journal', inspectorTab: 'day' });
    const j = render(<Inspector />);
    const jBtn = j.container.querySelector('.inspector-actions .b-btn--primary');
    expect(jBtn).not.toBeNull();
    cleanup();

    // On Habits (owns primary CTA), Inspector demotes "+ Task" to secondary.
    useAppStore.setState({ activeDestination: 'habits', inspectorTab: 'day' });
    const h = render(<Inspector />);
    expect(h.container.querySelector('.inspector-actions .b-btn--primary')).toBeNull();
    cleanup();

    // On Tasks, Inspector hides redundant "+ Task".
    useAppStore.setState({ activeDestination: 'tasks', inspectorTab: 'day' });
    const tView = render(<Inspector />);
    expect(tView.container.querySelectorAll('.inspector-actions button')).toHaveLength(1);
    cleanup();

    // Mobile drawer shows local status ("To urządzenie") instead of fake "Zsynchronizowano".
    useAppStore.setState({
      language: 'pl',
      mobileDrawerOpen: true,
      syncStatus: { state: 'local', lastSyncedAt: '', conflictCount: 0, provider: 'Local' },
    });
    render(<MobileChrome title="Dziennik" />);
    expect(screen.getByTestId('mobile-drawer-sync-btn').textContent).toContain('To urządzenie');
  });

  it('P0-2: attachWasmSnapshotPersistence detects dirty state structurally via persistenceRevision() for arbitrary mutations', async () => {
    let rev = 10;
    const storage = createMemoryStorage();
    const bridge: WasmBridge = {
      rpc: (method) => {
        if (method === 'habits.create') {
          rev += 1;
        }
        return '{}';
      },
      subscribe: () => () => {},
      exportSnapshot: () => JSON.stringify({ version: 1, rev }),
      importSnapshot: () => {},
      persistenceRevision: () => rev,
    };

    const persistence = await attachWasmSnapshotPersistence(bridge, storage, {
      debounceMs: 10,
      flushOnPageHide: false,
    });

    // `habits.create` is NOT in any static allowlist and emits no event — revision bump MUST persist!
    bridge.rpc('habits.create', '{"name":"Reading"}');
    await waitFor(async () => {
      const saved = await storage.load();
      expect(saved).toContain('"rev":11');
    });
    persistence.dispose();
  });

  it('Review regressions: navigate() blocks disabled destinations and Ctrl+Shift+L reads live extensions state', async () => {
    const disabled = mockBuiltins({ nawyki: false, asystent: false });
    useAppStore.setState({
      extensions: disabled,
      platform: 'web',
      activeDestination: 'journal',
    });

    await useAppStore.getState().navigate({ destination: 'habits' });
    expect(useAppStore.getState().activeDestination).toBe('journal');

    await useAppStore.getState().navigate({ destination: 'agents' });
    expect(useAppStore.getState().activeDestination).toBe('journal');

    render(<AppShell />);
    fireEvent.keyDown(window, { key: 'L', ctrlKey: true, shiftKey: true });
    expect(useAppStore.getState().activeDestination).toBe('journal');
  });
});
