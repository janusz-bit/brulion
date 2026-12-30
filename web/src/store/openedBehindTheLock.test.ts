import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { clearAllSessionDrafts, getNewTaskDraft, updateNewTaskDraft } from '@/shell/sessionDrafts';
import { useAppStore } from './appStore';

// A notebook with a PIN opens locked: the shell tells of it and of the lock before it answers the
// call that opened it, and refuses everything else. What the core data does not have (templates,
// attachments, flashcards, extensions …) stayed empty after the PIN until the next open.

const SEJF = '/sejf żółwia';
const LISTS = [
  'templates.list',
  'attachments.list',
  'flashcards.due',
  'extensions.list',
  'periodic.list',
  'backups.list',
  'extensions.contributions',
] as const;

function shell() {
  const base = createMockTransport();
  const listeners = new Set<(event: ShellEvent) => void>();
  const send = (event: ShellEvent) => {
    for (const listener of listeners) listener(event);
  };
  const answered: string[] = [];
  let isLocked = false;
  /** Lets the answers go that wait. */
  let held: Array<() => void> | null = null;
  let heldMethod: RpcMethodName = 'templates.list';
  let lockingMethod: RpcMethodName | null = null;
  const refuse = () => {
    if (isLocked) throw new RpcCallError('Aplikacja jest zablokowana.', 'locked');
  };
  const transport: RpcTransport = {
    call: async (method: RpcMethodName, params: never) => {
      if (method === 'lock.status') {
        return { ...(await base.call('lock.status', {})), locked: isLocked } as never;
      }
      if (method === 'vault.open' || method === 'vault.create' || method === 'vault.openDocs') {
        // (On the way back from the documentation the shell knows the notebook.)
        const path = method === 'vault.openDocs' ? SEJF : (params as { path: string }).path;
        const status = await base.call('vault.open', { path });
        isLocked = path === SEJF;
        send({ type: 'vault.changed', vaultPath: path, reason: 'opened' });
        if (isLocked) send({ type: 'lock.changed', locked: true });
        await new Promise((r) => setTimeout(r, 5));
        const opened = { ...(status as object), path };
        if (method === 'vault.openDocs') return { status: opened, isDocsVault: false } as never;
        return opened as never;
      }
      if (method === lockingMethod) {
        lockingMethod = null;
        isLocked = true;
        send({ type: 'lock.changed', locked: true });
      }
      refuse();
      const answer = await base.call(method, params);
      if (held && method === heldMethod) await new Promise<void>((r) => held!.push(r));
      answered.push(method);
      return answer;
    },
    subscribe: (listener: (event: ShellEvent) => void) => {
      const stop = base.subscribe(listener);
      listeners.add(listener);
      return () => {
        stop();
        listeners.delete(listener);
      };
    },
  } as RpcTransport;
  return {
    client: new BrulionClient(transport),
    /** The files of the notebook, changed behind the shell's back. */
    files: base,
    answered,
    lock: async (locked: boolean) => {
      isLocked = locked;
      send({ type: 'lock.changed', locked });
      await new Promise((r) => setTimeout(r, 0));
    },
    hold: (method: RpcMethodName = 'templates.list') => {
      held = [];
      heldMethod = method;
    },
    /** The app locks when it is asked for `method` next. */
    lockAt: (method: RpcMethodName) => {
      lockingMethod = method;
    },
    waiting: () => held?.length ?? 0,
    letGo: async () => {
      const waiting = held ?? [];
      held = null;
      waiting.forEach((go) => go());
      await new Promise((r) => setTimeout(r, 20));
    },
  };
}

const store = () => useAppStore.getState();
const initial = useAppStore.getState();
const unhandled = vi.fn();
let app: ReturnType<typeof shell>;

beforeEach(async () => {
  unhandled.mockClear();
  process.on('unhandledRejection', unhandled);
  app = shell();
  await store().bootstrap(app.client);
  await vi.waitFor(() => expect(app.answered).toContain('graph.data'));
});

afterEach(() => {
  cleanup();
  process.off('unhandledRejection', unhandled);
  store().dispose();
  useAppStore.setState(initial, true);
  clearAllSessionDrafts();
});

describe('a notebook that opens locked', () => {
  it('has all of its lists once its PIN is given', async () => {
    const isOpen = await store().openVault(SEJF);
    expect(isOpen).toBe(true);
    expect(store().vaultPath).toBe(SEJF);
    expect(store().lockStatus.locked).toBe(true);
    expect(store().templates).toEqual([]);
    app.answered.length = 0;

    await app.lock(false);
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    expect(app.answered).toEqual(expect.arrayContaining([...LISTS]));
    expect(store().attachmentsHydrated).toBe(true);
    expect(store().backupsInfo).not.toBeNull();
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('has its own shortcuts and CSS once its PIN is given', async () => {
    render(createElement(AppShell));
    await act(async () => void (await store().openVault(SEJF)));
    await app.files.call('hotkeys.set', { commandId: 'go-calendar', keys: 'Ctrl+Alt+J' });
    await app.files.call('snippets.save', { name: 'sejf', css: '.sejf { color: teal; }' });
    const css = () => document.getElementById('brulion-user-snippets')?.textContent ?? '';
    const press = () => fireEvent.keyDown(document.body, { key: 'j', ctrlKey: true, altKey: true });

    await act(() => app.lock(false));
    await vi.waitFor(() => expect(css()).toContain('.sejf'));
    await act(async () => void press());
    await vi.waitFor(() => expect(store().activeDestination).toBe('calendar'));
  });

  // The side panel asks for the bookmarks itself, and what it saves is the whole list.
  it('has its own bookmarks in the side panel, and adds to those', async () => {
    window.innerWidth = 1280;
    render(createElement(AppShell));
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));
    const shown = () => screen.getByTestId('pagetree-bookmarks').textContent;
    const { items: others } = await app.files.call('bookmarks.list', {});
    await vi.waitFor(() => expect(shown()).toContain(others[0]!.title));
    await act(async () => void (await store().openVault(SEJF)));
    const own = { id: 'bm-1', kind: 'file', title: 'Skrytka żółwia', path: 'Skrytka.md' };
    await app.files.call('bookmarks.save', { items: [own] });

    await act(() => app.lock(false));
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));
    await vi.waitFor(() => expect(shown()).toContain('Skrytka żółwia'));
    expect(shown()).not.toContain(others[0]!.title);
    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    await vi.waitFor(async () => {
      const { items } = await app.files.call('bookmarks.list', {});
      expect(items.map((item) => item.kind)).toEqual(['file', 'group']);
    });
  });

  it('has what the view on the screen asks for itself', async () => {
    render(createElement(AppShell));
    await act(() => store().navigate({ destination: 'pdf' }));
    const files = () =>
      Array.from((screen.getByTestId('pdf-file-select') as HTMLSelectElement).options, (o) => o.value);
    await vi.waitFor(() => expect(files()).toContainEqual(expect.stringMatching(/\.pdf$/)));
    await act(async () => void (await store().openVault(SEJF)));
    await vi.waitFor(() => expect(files()).toEqual(['']));

    await act(() => app.lock(false));
    await vi.waitFor(() => expect(files()).toContainEqual(expect.stringMatching(/\.pdf$/)));
  });

  const openSketch = async () => {
    render(createElement(AppShell));
    await act(() => store().navigate({ destination: 'canvas' }));
    fireEvent.click(await screen.findByText(/^(Sketch \/ drawing|Szkic \/ Rysunek)$/));
  };

  it('leaves the sketch of the notebook before it, though it is not saved', async () => {
    const { vaultPath: first } = store();
    await openSketch();
    const paper = await screen.findByTestId('drawing-svg');
    const strokes = () => screen.getByTestId('drawing-stroke-count').textContent;
    const none = strokes();
    for (const [type, at] of [['pointerdown', 10], ['pointermove', 60], ['pointerup', 90]] as const) {
      fireEvent(paper, new MouseEvent(type, { bubbles: true, clientX: at, clientY: at }));
    }
    const drawn = strokes();
    expect(drawn).not.toBe(none);
    await act(async () => void (await store().openVault(SEJF)));
    await act(() => app.lock(false));
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    await act(async () => void (await store().openVault(first)));
    expect(store().vaultPath).toBe(first);
    expect(strokes()).toBe(drawn);
  });

  it('has its own pictures to lay under a sketch', async () => {
    await openSketch();
    await act(async () => void (await store().openVault(SEJF)));
    const own = { path: 'assets/tło sejfu.png', name: 'tło sejfu.png', kind: 'image' };
    const call = app.client.call.bind(app.client);
    vi.spyOn(app.client, 'call').mockImplementation((async (method: never, params: never) => {
      const answer = await call(method, params);
      return method === 'attachments.list' ? { ...(answer as object), items: [own] } : answer;
    }) as never);
    await act(() => app.lock(false));
    fireEvent.click(screen.getByTestId('drawing-backdrop-btn'));
    await vi.waitFor(() =>
      expect(screen.getByTestId('drawing-backdrop-dialog')).toHaveTextContent('tło sejfu.png'),
    );
  });

  it('is not taken for one when its first read failed for another reason', async () => {
    const call = app.client.call.bind(app.client);
    const broken = vi.spyOn(app.client, 'call').mockImplementation((async (method: never, params: never) => {
      if (method === 'tree.list') throw new RpcCallError('Dysk nie odpowiada.', 'io');
      return call(method, params);
    }) as never);
    await expect(store().openVault('/łąka')).rejects.toThrow('Dysk');
    broken.mockRestore();
    await store().refreshCoreData();
    await app.lock(true);
    await app.lock(false);
    expect(store().openedBehindLock).toBe(0);
  });

  it('reads them once, not after every lock', async () => {
    await store().openVault(SEJF);
    await app.lock(false);
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    await app.lock(true);
    app.answered.length = 0;
    await app.lock(false);
    await new Promise((r) => setTimeout(r, 50));
    expect(app.answered).toContain('tree.list');
    expect(app.answered).not.toContain('templates.list');
  });

  it('shows nothing that comes after the app locked again, and reads it after the next PIN', async () => {
    await store().openVault(SEJF);
    app.hold();
    await app.lock(false);
    await vi.waitFor(() => expect(app.waiting()).toBe(1));
    await app.lock(true);
    await app.letGo();
    expect(store().templates).toEqual([]);
    expect(store().lockStatus.locked).toBe(true);
    await app.lock(false);
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
  });

  it('shows no macros nor extensions that come after the app locked again', async () => {
    for (const method of ['macros.list', 'extensions.contributions'] as const) {
      await store().openVault(SEJF);
      useAppStore.setState({ userMacros: [], extensionContributions: [] });
      app.hold(method);
      await app.lock(false);
      await vi.waitFor(() => expect(app.waiting()).toBe(1));
      await app.lock(true);
      const { userMacros, extensionContributions } = store();
      await app.letGo();
      expect(store().userMacros).toBe(userMacros);
      expect(store().extensionContributions).toBe(extensionContributions);
      await app.lock(false);
      await vi.waitFor(() => expect(store().userMacros.length).toBeGreaterThan(0));
      await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    }
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('shows its journal after the PIN when it was to be made in a folder that has one', async () => {
    await store().navigate({ destination: 'graph' });
    await store().createVault('Sejf', SEJF);
    expect(store().lockStatus.locked).toBe(true);
    expect(store().toasts).toEqual([]);
    await app.lock(false);
    await vi.waitFor(() => expect(store().activeDestination).toBe('journal'));
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('has what was typed for it after it was to be made in the folder it is in', async () => {
    updateNewTaskDraft(SEJF, () => ({ text: 'Kupić żółty ser' }));
    await store().createVault('Sejf', SEJF);
    expect(store().vaultPath).toBe(SEJF);
    expect(getNewTaskDraft(SEJF).text).toBe('Kupić żółty ser');
  });

  it('shows its journal after the PIN on the way back from the documentation', async () => {
    await store().navigate({ destination: 'graph' });
    useAppStore.setState({ isDocsVault: true });
    await store().openDocsVault({ toggle: true, silent: true });
    expect(store().vaultPath).toBe(SEJF);
    expect(store().toasts).toEqual([]);
    await app.lock(false);
    await vi.waitFor(() => expect(store().activeDestination).toBe('journal'));
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('leaves the user where they went after the PIN', async () => {
    await store().createVault('Sejf', SEJF);
    app.hold('extensions.contributions');
    await app.lock(false);
    await vi.waitFor(() => expect(app.waiting()).toBe(1));
    expect(store().activeDestination).toBe('journal');
    await store().navigate({ destination: 'calendar' });
    await app.letGo();
    await vi.waitFor(() => expect(store().templates.length).toBeGreaterThan(0));
    expect(store().activeDestination).toBe('calendar');
  });

  it('leaves no refusal unheard when the app locks while its journal is opened', async () => {
    await store().createVault('Sejf', SEJF);
    app.lockAt('periodic.list');
    await app.lock(false);
    await vi.waitFor(() => expect(store().lockStatus.locked).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('gives nothing to another notebook that was opened meanwhile', async () => {
    await store().openVault(SEJF);
    app.hold();
    await app.lock(false);
    await vi.waitFor(() => expect(app.waiting()).toBe(1));
    useAppStore.setState({ vaultPath: '/inny', templates: [] });
    await app.letGo();
    expect(store().templates).toEqual([]);
  });
});

describe('a notebook that is read again while the app locks', () => {
  for (const method of ['tree.list', 'journal.dayContext', 'page.backlinks'] as const) {
    it(`shows nothing of what was read before the lock (${method})`, async () => {
      const page = await app.client.call('page.create', { title: 'Żółw' });
      await store().openPage(page.id);
      app.hold(method);
      const read = store().refreshCoreData();
      await vi.waitFor(() => expect(app.waiting()).toBe(1));
      await app.lock(true);
      const { tree, taskSections, calendarItems, activePage } = store();
      await app.letGo();
      await read;
      expect(store().tree).toBe(tree);
      expect(store().taskSections).toBe(taskSections);
      expect(store().calendarItems).toBe(calendarItems);
      expect(store().activePage).toBe(activePage);
      await app.lock(false);
      await vi.waitFor(() => expect(store().tree).not.toBe(tree));
    });
  }
});

describe('an open notebook that locks while its lists are read', () => {
  for (const method of ['macros.list', 'extensions.contributions'] as const) {
    it(`has them after the unlock (${method})`, async () => {
      useAppStore.setState({ userMacros: [], extensionContributions: [] });
      const shown = () =>
        method === 'macros.list' ? store().userMacros : store().extensionContributions;
      app.hold(method);
      const read =
        method === 'macros.list' ? store().loadUserMacros() : store().loadExtensionContributions();
      await vi.waitFor(() => expect(app.waiting()).toBe(1));
      await app.lock(true);
      await app.letGo();
      await read;
      expect(shown()).toEqual([]);
      await app.lock(false);
      await vi.waitFor(() => expect(shown().length).toBeGreaterThan(0));
    });
  }
});
