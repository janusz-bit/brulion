import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CommandEntry,
  type ExtensionAppOverlayDto,
  type ExtensionSummary,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type TreeListResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CommandPalette } from './CommandPalette';

/**
 * Behaviour of the command palette on its own: the typed-create prefixes, keyboard navigation,
 * the selection reset, `executeOption` routing and the error toast of a rejected action. The
 * store's actions are replaced by spies, so each test sees exactly what the palette asked for.
 */

const PRISTINE = useAppStore.getState();

const COMMANDS: CommandEntry[] = [
  { id: 'go-journal', title: 'Go to journal', group: 'goTo', keywords: ['dziennik'] },
  { id: 'new-page', title: 'New page', group: 'create' },
  { id: 'sync-now', title: 'Sync now', group: 'actions', keywords: ['synchronizuj'] },
];

function page(id: string, title: string, folderName = 'Notes') {
  return {
    id,
    title,
    folderId: 'notes',
    folderName,
    openTasks: 0,
    overdueTasks: 0,
    updatedAt: '2026-12-16T10:00:00Z',
  };
}

const TREE: TreeListResult = {
  favorites: [],
  recent: [],
  openTasks: 0,
  overdueTasks: 0,
  totalPages: 3,
  folders: [
    {
      id: 'notes',
      name: 'Notes',
      pageCount: 3,
      pages: [
        page('notes/zolta-lodz.md', 'Żółta łódź'),
        page('notes/gesla.md', 'Gęśla jaźń'),
        page('notes/plain.md', 'Groceries'),
      ],
    },
  ],
};

/** What the shell tells of the notebook's extensions that may run. */
function overlayOf(parts: Partial<ExtensionAppOverlayDto> = {}): ExtensionAppOverlayDto {
  return {
    commands: [],
    contributions: [],
    destinations: [],
    inputRules: [],
    live: [],
    replaced: [],
    revision: 1,
    tagStyles: [],
    themeVars: {},
    viewReplacements: [],
    ...parts,
  };
}

const WAVE = {
  extension: 'ext.hello',
  extensionTitle: 'Hello Plugin',
  commandId: 'say-hi',
  label: 'Wave at me',
};
const BOARD = {
  extension: 'ext.hello',
  extensionTitle: 'Hello Plugin',
  icon: 'puzzle',
  label: 'Hello board',
  viewId: 'board',
};

const EXTENSIONS: ExtensionSummary[] = [
  {
    id: 'ext.hello',
    name: 'Hello Plugin',
    description: '',
    builtIn: false,
    enabled: true,
    trusted: true,
    commands: [{ id: 'say-hi', title: 'Wave at me' }],
  },
];

function deferredRejection(error: unknown) {
  return () => Promise.reject(error);
}

let actions: Record<string, ReturnType<typeof vi.fn>>;

function setup(overrides: Partial<ReturnType<typeof useAppStore.getState>> = {}) {
  // The palette is closed by the time an action runs; record the state each spy saw.
  const seenOpen: Record<string, boolean> = {};
  const spy = (name: string, impl: (...args: unknown[]) => unknown = () => Promise.resolve()) =>
    vi.fn((...args: unknown[]) => {
      seenOpen[name] = useAppStore.getState().paletteOpen;
      return impl(...args);
    });
  actions = {
    runCommand: spy('runCommand'),
    runExtensionCommand: spy('runExtensionCommand'),
    openPage: spy('openPage'),
    navigate: spy('navigate'),
    openPeriodicNote: spy('openPeriodicNote'),
    openMaintenanceTab: spy('openMaintenanceTab'),
    openJournalDay: spy('openJournalDay'),
    setTemplatePickerOpen: spy('setTemplatePickerOpen', () => undefined),
    pushToast: spy('pushToast', () => undefined),
  };
  useAppStore.setState({
    language: 'en',
    paletteOpen: true,
    commands: COMMANDS,
    recentCommandIds: [],
    tree: TREE,
    extensions: EXTENSIONS,
    extensionOverlay: overlayOf({ commands: [WAVE] }),
    refreshExtensionList: () => Promise.resolve(),
    restrictedMode: false,
    activePageId: null,
    activePage: null,
    activeDestination: 'journal',
    tabs: [],
    ...actions,
    ...overrides,
  } as Partial<ReturnType<typeof useAppStore.getState>>);
  render(<CommandPalette />);
  const input = screen.getByRole('textbox', { name: /command or page name/i });
  return { input, seenOpen };
}

function listbox() {
  return screen.getByRole('listbox');
}

function options() {
  return within(listbox()).queryAllByRole('option');
}

function selectedIndex(): number | null {
  const selected = options().filter((o) => o.getAttribute('aria-selected') === 'true');
  expect(selected.length).toBeLessThanOrEqual(1);
  return selected[0] ? Number(selected[0].getAttribute('data-palette-index')) : null;
}

function type(input: HTMLElement, value: string) {
  fireEvent.change(input, { target: { value } });
}

function key(input: HTMLElement, k: string) {
  fireEvent.keyDown(input, { key: k });
}

/** A query no command, lifecycle action, page or extension matches. */
const NOTHING = '§§§';

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
  vi.restoreAllMocks();
});

describe('Command palette: typed-create prefixes', () => {
  it.each([
    ['nowa strona Pomysły', 'Pomysły'],
    ['new page Ideas', 'Ideas'],
    ['neue Seite Ideen', 'Ideen'],
    // The prefix is matched case- and diacritic-insensitively; the title keeps its own case.
    ['NOWA STRONA Żółw ąćęłńóśźż', 'Żółw ąćęłńóśźż'],
    ['New Page   Zażółć gęślą jaźń   ', 'Zażółć gęślą jaźń'],
    ['   NEUE SEITE Größe', 'Größe'],
  ])('“%s” offers exactly one “create %s” option and Enter creates it', (query, title) => {
    const { input } = setup();
    type(input, query);

    const opts = options();
    expect(opts).toHaveLength(1);
    expect(opts[0]).toHaveTextContent(`New page “${title}”`);
    expect(selectedIndex()).toBe(0);

    key(input, 'Enter');
    expect(actions.runCommand).toHaveBeenCalledTimes(1);
    expect(actions.runCommand).toHaveBeenCalledWith('new-page', title);
  });

  it('a prefix with no title after it is no create option', () => {
    const { input } = setup();
    for (const query of ['nowa strona', 'nowa strona    ', 'new page ', 'neue seite']) {
      type(input, query);
      const texts = options().map((o) => o.textContent ?? '');
      expect(texts.some((t) => t.includes('New page “'))).toBe(false);
    }
    key(input, 'Enter');
    expect(actions.runCommand).not.toHaveBeenCalledWith('new-page', expect.anything());
  });

  it('a prefix not at the start of the query is not a create command', () => {
    const { input } = setup();
    type(input, 'my new page Ideas');
    const texts = options().map((o) => o.textContent ?? '');
    expect(texts.some((t) => t.includes('New page “'))).toBe(false);
  });

  it('clicking the create option creates the page with the typed title', () => {
    const { input } = setup();
    type(input, 'nowa strona Łąka');
    fireEvent.click(within(listbox()).getByRole('option', { name: /Łąka/ }));
    expect(actions.runCommand).toHaveBeenCalledWith('new-page', 'Łąka');
  });
});

describe('Command palette: keyboard navigation', () => {
  it('ArrowDown and ArrowUp wrap around a non-empty list', () => {
    const { input } = setup();
    const count = options().length;
    expect(count).toBeGreaterThan(3);
    expect(selectedIndex()).toBe(0);

    key(input, 'ArrowUp');
    expect(selectedIndex()).toBe(count - 1);
    expect(input).toHaveAttribute('aria-activedescendant', `palette-opt-${count - 1}`);

    key(input, 'ArrowDown');
    expect(selectedIndex()).toBe(0);

    key(input, 'ArrowDown');
    key(input, 'ArrowDown');
    expect(selectedIndex()).toBe(2);
    key(input, 'ArrowUp');
    expect(selectedIndex()).toBe(1);
  });

  it('Enter runs the option the arrows moved to', () => {
    const { input } = setup();
    // Empty query: the backend's commands first, in their order.
    key(input, 'ArrowDown');
    key(input, 'ArrowDown');
    key(input, 'Enter');
    expect(actions.runCommand).toHaveBeenCalledWith('sync-now', undefined);
  });

  it.each([['ArrowDown'], ['ArrowUp'], ['ArrowDown', 'ArrowDown'], ['ArrowUp', 'ArrowUp']])(
    '%s on an empty list neither crashes nor leaves a broken selection',
    (...keys: string[]) => {
      const { input } = setup();
      type(input, NOTHING);
      expect(options()).toHaveLength(0);
      expect(screen.getByText('No matching commands')).toBeInTheDocument();

      for (const k of keys) key(input, k);
      expect(input).not.toHaveAttribute('aria-activedescendant');

      // The list fills while the query stays the same: the first row is selected, not NaN or -1.
      act(() => {
        useAppStore.setState({
          commands: [...COMMANDS, { id: 'odd', title: `Odd ${NOTHING} command`, group: 'actions' }],
        });
      });
      expect(options()).toHaveLength(1);
      expect(selectedIndex()).toBe(0);
      expect(input).toHaveAttribute('aria-activedescendant', 'palette-opt-0');
      key(input, 'Enter');
      expect(actions.runCommand).toHaveBeenCalledWith('odd', undefined);
    },
  );

  it('Enter on an empty list does nothing and keeps the palette open', () => {
    const { input } = setup();
    type(input, NOTHING);
    key(input, 'ArrowDown');
    key(input, 'Enter');
    for (const fn of Object.values(actions)) expect(fn).not.toHaveBeenCalled();
    expect(useAppStore.getState().paletteOpen).toBe(true);
    expect(listbox()).toBeInTheDocument();
  });

  it('Escape closes the palette without running anything', () => {
    const { input } = setup();
    key(input, 'ArrowDown');
    key(input, 'Escape');
    expect(useAppStore.getState().paletteOpen).toBe(false);
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(actions.runCommand).not.toHaveBeenCalled();
  });

  it('the selection goes back to the first row when the query changes', () => {
    const { input } = setup();
    key(input, 'ArrowDown');
    key(input, 'ArrowDown');
    key(input, 'ArrowDown');
    expect(selectedIndex()).toBe(3);

    type(input, 'g');
    expect(options().length).toBeGreaterThan(1);
    expect(selectedIndex()).toBe(0);

    key(input, 'ArrowDown');
    expect(selectedIndex()).toBe(1);
    type(input, 'gr');
    expect(selectedIndex()).toBe(0);
  });

  it('reopening the palette clears the old query and selection', () => {
    const { input } = setup();
    type(input, 'sync');
    key(input, 'ArrowDown');
    act(() => useAppStore.setState({ paletteOpen: false }));
    act(() => useAppStore.setState({ paletteOpen: true }));
    const reopened = screen.getByRole('textbox', { name: /command or page name/i });
    expect(reopened).toHaveValue('');
    expect(selectedIndex()).toBe(0);
  });
});

describe('Command palette: executeOption routing', () => {
  it('a command runs through runCommand without an argument', () => {
    const { input } = setup();
    type(input, 'sync now');
    expect(options()[0]).toHaveTextContent('Sync now');
    key(input, 'Enter');
    expect(actions.runCommand).toHaveBeenCalledWith('sync-now', undefined);
  });

  it('a page opens through openPage', () => {
    const { input } = setup();
    type(input, 'groceries');
    fireEvent.click(within(listbox()).getByRole('option', { name: /Groceries/ }));
    expect(actions.openPage).toHaveBeenCalledWith('notes/plain.md');
    expect(actions.runCommand).not.toHaveBeenCalled();
  });

  it('an extension command closes the palette before it runs', () => {
    const { input, seenOpen } = setup();
    type(input, 'wave at me');
    fireEvent.click(within(listbox()).getByRole('option', { name: /Wave at me.*Extension: Hello Plugin/ }));
    expect(actions.runExtensionCommand).toHaveBeenCalledWith('ext.hello', 'say-hi');
    expect(seenOpen.runExtensionCommand).toBe(false);
  });

  it('an extension view navigates to it, after closing the palette', () => {
    const { input, seenOpen } = setup({
      extensionOverlay: overlayOf({ destinations: [BOARD] }),
    });
    type(input, 'hello board');
    fireEvent.click(within(listbox()).getByRole('option', { name: /Hello board/ }));
    expect(actions.navigate).toHaveBeenCalledWith({
      destination: 'extension',
      extensionId: 'ext.hello',
      viewId: 'board',
    });
    expect(seenOpen.navigate).toBe(false);
  });

  describe('what extensions are offered', () => {
    const offered = (overrides: Parameters<typeof setup>[0]) => {
      const { input } = setup(overrides);
      type(input, 'hello');
      const names = options()
        .map((o) => o.textContent ?? '')
        .filter((text) => text.includes('Extension: '));
      cleanup();
      return names;
    };
    const overlay = overlayOf({ commands: [WAVE], destinations: [BOARD] });
    const hello = EXTENSIONS[0]!;

    it('names the extension each command and view comes from', () => {
      const names = offered({ extensionOverlay: overlay });
      expect(names).toHaveLength(2);
      expect(names).toContainEqual(
        expect.stringMatching(/Hello board.*Extension: Hello Plugin/),
      );
      expect(names).toContainEqual(expect.stringMatching(/Wave at me.*Extension: Hello Plugin/));
    });

    it('offers nothing of one switched off, no longer approved, or not listed', () => {
      for (const extensions of [
        [{ ...hello, enabled: false }],
        [{ ...hello, trusted: false }],
        [],
      ]) {
        expect(offered({ extensionOverlay: overlay, extensions })).toEqual([]);
      }
    });

    it('offers nothing of the notebook in Restricted mode, the built-ins still', () => {
      const gym: ExtensionSummary = {
        id: 'silownia',
        name: 'Hello Gym',
        description: '',
        builtIn: true,
        enabled: true,
        trusted: true,
        commands: [{ id: 'start', title: 'Start a workout' }],
      };
      const state = { extensionOverlay: overlay, extensions: [hello, gym] };
      expect(offered({ ...state, restrictedMode: true })).toEqual([
        expect.stringMatching(/Start a workout.*Extension: Hello Gym/),
      ]);
      expect(offered(state)).toHaveLength(3);
      // A page that took the gym's place is the notebook's own code, too.
      const replaced = { ...state, extensionOverlay: { ...overlay, replaced: ['silownia'] } };
      expect(offered({ ...replaced, restrictedMode: true })).toEqual([]);
      expect(offered(replaced)).toHaveLength(3);
    });

    it('offers what was loaded for this run of the app, which no list switches on', () => {
      const live = { ...overlay, live: ['ext.hello'] };
      expect(offered({ extensionOverlay: live, extensions: [] })).toHaveLength(2);
    });

    it('lists them without a query too, after the commands of the app', () => {
      setup({ extensionOverlay: overlay });
      const all = options().map((o) => o.textContent ?? '');
      const wave = all.findIndex((text) => text.includes('Wave at me'));
      expect(wave).toBeGreaterThan(all.findIndex((text) => text.includes('Sync now')));
      expect(all.some((text) => text.includes('Hello board'))).toBe(true);
    });

    it('asks for the extensions again when it opens: a changed page has lost its approval', () => {
      const refreshExtensionList = vi.fn(() => Promise.resolve());
      setup({ extensionOverlay: overlay, refreshExtensionList });
      expect(refreshExtensionList).toHaveBeenCalledTimes(1);
    });
  });

  it.each([
    ['This week', 'openPeriodicNote', ['weekly']],
    ['Trash', 'openMaintenanceTab', ['trash']],
    ['Statistics', 'openMaintenanceTab', ['stats']],
    ['New from template', 'setTemplatePickerOpen', [true]],
  ] as const)('lifecycle “%s” closes the palette, then calls %s', (title, action, args) => {
    const { input, seenOpen } = setup();
    type(input, title);
    fireEvent.click(within(listbox()).getByRole('option', { name: new RegExp(`^${title}`) }));
    expect(actions[action]).toHaveBeenCalledTimes(1);
    expect(actions[action]).toHaveBeenCalledWith(...args);
    expect(seenOpen[action]).toBe(false);
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });

  it('lifecycle “Yesterday’s journal” opens yesterday’s local date', () => {
    const { input, seenOpen } = setup();
    type(input, 'wczoraj');
    key(input, 'Enter');
    const d = new Date();
    d.setDate(d.getDate() - 1);
    const pad = (n: number) => String(n).padStart(2, '0');
    const yesterday = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
    expect(actions.openJournalDay).toHaveBeenCalledWith(yesterday);
    expect(seenOpen.openJournalDay).toBe(false);
  });

  it('a rejected action becomes a danger toast with its message', async () => {
    const { input } = setup({
      openPeriodicNote: vi.fn(deferredRejection(new Error('Dysk pełny: zapis nieudany'))),
    } as never);
    type(input, 'This week');
    key(input, 'Enter');
    await vi.waitFor(() => expect(actions.pushToast).toHaveBeenCalledTimes(1));
    expect(actions.pushToast).toHaveBeenCalledWith(
      expect.objectContaining({
        message: 'Dysk pełny: zapis nieudany',
        tone: 'danger',
        id: expect.stringMatching(/^palette-err-/),
      }),
    );
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });

  it('a rejection that is no Error is shown as text', async () => {
    const { input } = setup({ runCommand: vi.fn(deferredRejection('zażółć')) } as never);
    type(input, 'sync now');
    key(input, 'Enter');
    await vi.waitFor(() =>
      expect(actions.pushToast).toHaveBeenCalledWith(
        expect.objectContaining({ message: 'zażółć', tone: 'danger' }),
      ),
    );
  });

  it('an action that succeeds shows no toast', async () => {
    const { input } = setup();
    type(input, 'This week');
    key(input, 'Enter');
    await Promise.resolve();
    await Promise.resolve();
    expect(actions.openPeriodicNote).toHaveBeenCalled();
    expect(actions.pushToast).not.toHaveBeenCalled();
  });
});

describe('Command palette: malformed and edge queries', () => {
  it('a whitespace-only query lists everything, recent commands first', () => {
    const { input } = setup({ recentCommandIds: ['sync-now'] });
    const full = options().length;
    type(input, '   \t  ');
    expect(options()).toHaveLength(full);
    expect(screen.getByText('Recent')).toBeInTheDocument();
    expect(options()[0]).toHaveTextContent('Sync now');
    key(input, 'Enter');
    expect(actions.runCommand).toHaveBeenCalledWith('sync-now', undefined);
  });

  it.each(['.*', '.*+?^$()[]', '\\', '[', '(?:', '$^', '{{{'])(
    'regex metacharacters “%s” are matched as text, not as a pattern',
    (query) => {
      const { input } = setup();
      expect(() => type(input, query)).not.toThrow();
      // Nothing in the fixture contains these characters in order, so nothing is listed.
      expect(options()).toHaveLength(0);
      expect(screen.getByText('No matching commands')).toBeInTheDocument();
      key(input, 'Enter');
      expect(actions.runCommand).not.toHaveBeenCalled();
    },
  );

  it.each([
    ['zolta lodz', 'Żółta łódź'],
    ['ŻÓŁTA', 'Żółta łódź'],
    ['gesla jazn', 'Gęśla jaźń'],
    ['gęśla', 'Gęśla jaźń'],
  ])('“%s” finds the page “%s” with or without diacritics', (query, title) => {
    const { input } = setup();
    type(input, query);
    const pages = within(listbox()).getAllByRole('option', { name: new RegExp(title) });
    expect(pages).toHaveLength(1);
    fireEvent.click(pages[0]!);
    expect(actions.openPage).toHaveBeenCalledWith(
      title === 'Żółta łódź' ? 'notes/zolta-lodz.md' : 'notes/gesla.md',
    );
  });

  it('a Polish keyword without diacritics finds its command', () => {
    const { input } = setup();
    type(input, 'synchronizuj');
    expect(options()[0]).toHaveTextContent('Sync now');
  });
});

describe('Command palette: sync-now and page-rename integration', () => {
  it('running sync-now via Command Palette delegates to triggerSync() instead of commands.run stub', async () => {
    const base = createMockTransport({ language: 'en' });
    const rpcCalls: Array<{ method: string; params: unknown }> = [];
    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push({ method, params });
        return base.call(method, params);
      },
      subscribe(listener) {
        return base.subscribe(listener);
      },
    };
    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);

    const triggerSyncSpy = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({
      paletteOpen: true,
      triggerSync: triggerSyncSpy,
    });
    rpcCalls.length = 0;

    render(<CommandPalette />);
    const input = screen.getByRole('textbox', { name: /command or page name/i });
    type(input, 'sync now');
    expect(options()[0]).toHaveTextContent('Sync now');
    key(input, 'Enter');

    await waitFor(() => expect(triggerSyncSpy).toHaveBeenCalledTimes(1));
    expect(useAppStore.getState().paletteOpen).toBe(false);
    expect(
      rpcCalls.filter(
        (c) =>
          c.method === 'commands.run' &&
          (c.params as { commandId?: string } | undefined)?.commandId === 'sync-now',
      ),
    ).toHaveLength(0);
  });

  it('running page-rename from Command Palette exits Reading mode and focuses & selects the page title', async () => {
    Object.defineProperty(window, 'innerWidth', {
      writable: true,
      configurable: true,
      value: 1280,
    });
    window.dispatchEvent(new Event('resize'));
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const pageView = await screen.findByTestId('page-view');

    // Switch into Reading mode first so the title input is unmounted.
    fireEvent.keyDown(window, { key: 'E', code: 'KeyE', ctrlKey: true, shiftKey: true });
    await within(pageView).findByTestId('page-reading-view');
    expect(within(pageView).queryByLabelText('Page title')).not.toBeInTheDocument();

    // Open Command Palette and run "Rename page".
    act(() => useAppStore.getState().setPaletteOpen(true));
    const paletteInput = await screen.findByRole('textbox', { name: /command or page name/i });
    fireEvent.change(paletteInput, { target: { value: 'Rename page' } });
    fireEvent.keyDown(paletteInput, { key: 'Enter' });

    await waitFor(() => {
      expect(within(pageView).queryByTestId('page-reading-view')).not.toBeInTheDocument();
    });
    const title = (await within(pageView).findByLabelText('Page title')) as HTMLInputElement;
    await waitFor(() => {
      expect(document.activeElement).toBe(title);
      expect(title.selectionStart).toBe(0);
      expect(title.selectionEnd).toBe(title.value.length);
    });
  });

  describe('restored pre-Rust commands', () => {
    async function openRestoredApp(language: 'en' | 'pl' = 'pl') {
      Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
      window.dispatchEvent(new Event('resize'));
      const client = new BrulionClient(createMockTransport({ language }));
      render(<App client={client} />);
      await screen.findByTestId('journal-view');
      return client;
    }

    async function searchRestoredPalette(query: string) {
      act(() => useAppStore.getState().setPaletteOpen(true));
      const input = await screen.findByRole('textbox', { name: /polecenie|command/i });
      fireEvent.change(input, { target: { value: query } });
      return screen.getByRole('listbox', { name: /paleta poleceń|command palette|command results/i });
    }

    it('finds yesterday’s journal and back by their Polish names', async () => {
      await openRestoredApp('pl');
      let list = await searchRestoredPalette('wczoraj');
      expect(within(list).getByText('Wczorajszy dziennik')).toBeInTheDocument();
      list = await searchRestoredPalette('wstecz');
      expect(within(list).getByText('Wstecz')).toBeInTheDocument();
    });

    it('offers page commands only while a page is open and switches the note mode', async () => {
      const client = await openRestoredApp('pl');
      let list = await searchRestoredPalette('zmień nazwę');
      expect(within(list).queryByText('Zmień nazwę strony…')).toBeNull();

      await act(async () => {
        await useAppStore.getState().openPage('page-books');
      });
      await screen.findByTestId('page-view');
      const call = vi.spyOn(client, 'call');
      list = await searchRestoredPalette('zmień nazwę');
      expect(within(list).getByText('Zmień nazwę strony…')).toBeInTheDocument();

      list = await searchRestoredPalette('przełącz tryb');
      fireEvent.click(within(list).getByText('Przełącz tryb notatki (dokument ↔ konspekt)'));
      await waitFor(() => {
        expect(call).toHaveBeenCalledWith(
          'editor.command',
          expect.objectContaining({ command: { type: 'setMode', mode: 'outline' } }),
        );
      });
    });
  });
});
