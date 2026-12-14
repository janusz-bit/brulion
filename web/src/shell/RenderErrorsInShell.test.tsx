import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ComponentType } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  diagClearLogs,
  diagGetLogs,
  type EditorCommand,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { resetRenderErrorLogForTests } from './renderErrors';
import { RootErrorBoundary } from './RootErrorBoundary';

// The shell's own boundaries (docs/TAURI.md "When a view fails to render"): a view, the side
// panel or a dialog that throws while rendering shows its error in place, and the rail, the
// tabs and the editor go on; what is typed into a block is saved as the error is caught.
//
// The real components are made to throw on request: each is wrapped so that it throws while its
// name is in `faults`, and renders as ever otherwise.

const faults = vi.hoisted(() => {
  const lit = new Set<string>();
  const listeners = new Set<() => void>();
  const notify = () => {
    for (const listener of listeners) listener();
  };
  return {
    set(name: string, on: boolean) {
      if (on) lit.add(name);
      else lit.delete(name);
      notify();
    },
    clear() {
      lit.clear();
      notify();
    },
    has: (name: string) => lit.has(name),
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
});

async function faulty<P extends object>(name: string, Actual: ComponentType<P>) {
  const { createElement, useSyncExternalStore } = await import('react');
  return function Faulty(props: P) {
    const hit = useSyncExternalStore(faults.subscribe, () => faults.has(name));
    if (hit) throw new Error(`Awaria przy rysowaniu: ${name} (żółć)`);
    return createElement(Actual, props);
  };
}

vi.mock('@/views/TasksView', async (original) => {
  const actual = await original<typeof import('@/views/TasksView')>();
  return { ...actual, TasksView: await faulty('tasks', actual.TasksView) };
});
vi.mock('@/shell/Inspector', async (original) => {
  const actual = await original<typeof import('./Inspector')>();
  return { ...actual, Inspector: await faulty('inspector', actual.Inspector) };
});
vi.mock('@/shell/ShortcutsModal', async (original) => {
  const actual = await original<typeof import('./ShortcutsModal')>();
  return { ...actual, ShortcutsModal: await faulty('shortcuts', actual.ShortcutsModal) };
});
vi.mock('@/shell/Rail', async (original) => {
  const actual = await original<typeof import('./Rail')>();
  return { ...actual, Rail: await faulty('rail', actual.Rail) };
});

const PAGE = 'page-nocny2';
const TYPED = 'p-n2-3';
const TYPED_TEXT =
  'Trzy głosy typografii: Literata do czytania, Inter do obsługi, JetBrains Mono do liczb i dat.';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
}

/** The mock notebook in the app, with every editor command written down. */
async function openApp({ root = false }: { root?: boolean } = {}) {
  setDesktopViewport();
  const base = createMockTransport();
  const commands: EditorCommand[] = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'editor.command') {
        commands.push((params as RpcParams<'editor.command'>).command);
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  const client = new BrulionClient(transport);
  const app = <App client={client} />;
  render(root ? <RootErrorBoundary>{app}</RootErrorBoundary> : app);
  await screen.findByTestId('journal-view');
  const texts = async () =>
    (await base.call('page.read', { pageId: PAGE })).blocks.map((block) => block.text);
  return { commands, texts };
}

async function openPage() {
  fireEvent.click(
    within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
  );
  return screen.findByTestId('page-view');
}

/** Clicks into the block and types `text` over what it holds — without leaving it. */
function typeInto(container: HTMLElement, blockId: string, text: string): HTMLTextAreaElement {
  const row = container.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`);
  if (!row) throw new Error(`no block ${blockId}`);
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  const input = container.querySelector<HTMLTextAreaElement>(
    `textarea[data-block-input="${blockId}"]`,
  );
  if (!input) throw new Error(`block ${blockId} is not edited after a click`);
  fireEvent.change(input, { target: { value: text } });
  return input;
}

async function renderErrorLines(): Promise<string[]> {
  const snapshot = await diagGetLogs();
  return snapshot.entries
    .filter((entry) => entry.level === 'error' && entry.message.startsWith('render error'))
    .map((entry) => entry.message.split(' || ')[0]!);
}

let consoleError: ReturnType<typeof vi.spyOn>;

beforeEach(async () => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
  faults.clear();
  resetRenderErrorLogForTests();
  await diagClearLogs();
  consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
});

afterEach(() => {
  consoleError.mockRestore();
  faults.clear();
  useAppStore.getState().dispose();
});

describe('a destination view that throws while rendering', () => {
  it('shows its error in the sheet while the rail, the tree and the tabs go on, and comes back on "Try again"', async () => {
    await openApp();
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await screen.findByTestId('tasks-view');

    act(() => faults.set('tasks', true));
    const sheet = screen.getByRole('main');
    const panel = within(sheet).getByTestId('render-error');
    expect(panel).toHaveAttribute('data-error-scope', 'view:tasks');
    expect(panel).toHaveTextContent('Nie udało się pokazać tego widoku');
    expect(screen.queryByTestId('tasks-view')).toBeNull();
    expect(screen.queryByTestId('recovery-screen')).toBeNull();
    expect(await renderErrorLines()).toEqual([
      'render error (caught) in view:tasks: Error: Awaria przy rysowaniu: tasks (żółć)',
    ]);

    // The shell around the failed view is whole and answers.
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();
    expect(screen.getByTestId('page-tree')).toBeInTheDocument();
    expect(screen.getByTestId('tab-strip')).toBeInTheDocument();
    expect(screen.getByTestId('inspector')).toBeInTheDocument();
    fireEvent.click(
      within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
    );
    await screen.findByTestId('page-view');
    expect(screen.queryByTestId('render-error')).toBeNull();

    // Back in the view that fails, it fails again — and only it.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    expect(within(screen.getByRole('main')).getByTestId('render-error')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('render-error-retry'));
    expect(screen.getByTestId('render-error')).toBeInTheDocument();

    // The fault is gone: "Try again" shows the view.
    faults.set('tasks', false);
    fireEvent.click(screen.getByTestId('render-error-retry'));
    await screen.findByTestId('tasks-view');
    expect(screen.queryByTestId('render-error')).toBeNull();
  });
});

describe('the side panel throwing while a block is typed into', () => {
  it('shows its error in the panel\'s place, saves what was typed, and the editor goes on', async () => {
    const { commands, texts } = await openApp();
    const pageView = await openPage();
    const typed = `${TYPED_TEXT} — dopisane: gęślą jaźń`;
    const input = typeInto(pageView, TYPED, typed);
    expect(commands).toEqual([]);

    act(() => faults.set('inspector', true));
    const frame = document.querySelector<HTMLElement>('.shell-inspector');
    expect(frame).not.toBeNull();
    const panel = within(frame!).getByTestId('render-error');
    expect(panel).toHaveAttribute('data-error-scope', 'inspector');
    expect(panel).toHaveTextContent('Nie udało się pokazać tego panelu');
    expect(screen.queryByTestId('inspector')).toBeNull();

    // What was typed went to the notebook as the error was caught — no blur came.
    await waitFor(async () => expect(await texts()).toContain(typed));
    expect(commands).toEqual([
      { type: 'updateBlock', blockId: TYPED, text: typed, baseText: TYPED_TEXT },
    ]);

    // The editor is the one that was there, with the caret's block still open, and takes more.
    expect(input.isConnected).toBe(true);
    expect(input.value).toBe(typed);
    fireEvent.change(input, { target: { value: `${typed} i dalej` } });
    expect(input.value).toBe(`${typed} i dalej`);
    fireEvent.blur(input);
    await waitFor(async () => expect(await texts()).toContain(`${typed} i dalej`));
    expect(await renderErrorLines()).toEqual([
      'render error (caught) in inspector: Error: Awaria przy rysowaniu: inspector (żółć)',
    ]);

    faults.set('inspector', false);
    fireEvent.click(within(frame!).getByTestId('render-error-retry'));
    expect(await screen.findByTestId('inspector')).toBeInTheDocument();
    expect(screen.queryByTestId('render-error')).toBeNull();
  });
});

describe('a dialog that throws while rendering', () => {
  it('is replaced by a dialog saying so; closing it clears the flag and the next opening works', async () => {
    await openApp();
    faults.set('shortcuts', true);
    act(() => useAppStore.getState().setShortcutsOpen(true));
    const failure = await screen.findByRole('alertdialog', {
      name: 'Nie udało się pokazać tego okna',
    });
    expect(within(failure).getByTestId('render-error')).toHaveAttribute(
      'data-error-scope',
      'overlay:shortcuts',
    );
    expect(screen.getByTestId('journal-view')).toBeInTheDocument();
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();

    fireEvent.click(within(failure).getByTestId('render-error-close'));
    expect(useAppStore.getState().shortcutsOpen).toBe(false);
    expect(screen.queryByRole('alertdialog')).toBeNull();

    faults.set('shortcuts', false);
    act(() => useAppStore.getState().setShortcutsOpen(true));
    expect(await screen.findByTestId('shortcuts-modal')).toBeInTheDocument();
  });
});

describe('the shell itself throwing while a block is typed into', () => {
  it('shows the recovery screen, and what was typed is saved once', async () => {
    const { commands, texts } = await openApp({ root: true });
    const pageView = await openPage();
    const typed = `${TYPED_TEXT} — przed awarią całego okna`;
    typeInto(pageView, TYPED, typed);
    expect(commands).toEqual([]);

    act(() => faults.set('rail', true));
    const recovery = screen.getByTestId('recovery-screen');
    expect(recovery).toHaveTextContent('Brulion napotkał błąd');
    expect(screen.queryByTestId('app-shell')).toBeNull();

    await waitFor(async () => expect(await texts()).toContain(typed));
    // The editor's own farewell (its clean-up) does not save the same text again.
    await act(async () => {});
    expect(commands).toEqual([
      { type: 'updateBlock', blockId: TYPED, text: typed, baseText: TYPED_TEXT },
    ]);
    expect(await renderErrorLines()).toEqual([
      'render error (caught) in root: Error: Awaria przy rysowaniu: rail (żółć)',
    ]);
  });
});
