import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  BrulionClient,
  GraphConfigDto,
  GraphConfigDtoInput,
  GraphDataResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { GraphView } from './GraphView';

const NODES = [
  { id: 'Projekty/Żółte.md', title: 'Żółte — ąćęłńóśźż', x: 120, y: 120, connections: 1 },
  { id: 'Ważne.md', title: 'Zażółć gęślą jaźń', x: 320, y: 220, connections: 1 },
];
const EDGES = [{ source: 'Projekty/Żółte.md', target: 'Ważne.md' }];

const DEFAULTS: GraphConfigDto = {
  colorGroups: [],
  showTags: false,
  showAttachments: false,
  showOrphans: true,
  showArrows: false,
  centerStrength: 0.45,
  repelStrength: 10,
  linkStrength: 0.8,
  linkDistance: 140,
};

/** What `.brulion/graph.json` holds before the view opens. */
const SAVED: GraphConfigDto = {
  ...DEFAULTS,
  colorGroups: [{ query: 'tag:#ważne', color: '#e85d3f' }],
  showTags: true,
  showArrows: true,
  showOrphans: false,
  linkDistance: 175,
};

type Deferred<T> = { promise: Promise<T>; resolve: (v: T) => void };
function deferred<T>(): Deferred<T> {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

/**
 * A stand-in for the shell: `graph.data` answers with what the file holds, `graph.saveConfig`
 * replaces the whole file (as the Rust side does) and answers with it.
 */
function fakeShell(initial: GraphConfigDto) {
  const state = { file: initial };
  const saves: GraphConfigDtoInput[] = [];
  let saveGate: Deferred<void> | null = null;
  const call = vi.fn(async (method: string, params: Record<string, unknown> = {}) => {
    if (method === 'graph.data') {
      return { nodes: NODES, edges: EDGES, config: state.file } satisfies GraphDataResult;
    }
    if (method === 'graph.saveConfig') {
      const input = params.config as GraphConfigDtoInput;
      saves.push(input);
      if (saveGate) await saveGate.promise;
      state.file = { ...DEFAULTS, ...input };
      return state.file;
    }
    if (method === 'page.read') throw new Error('not in this test');
    throw new Error(`unexpected call ${method}`);
  });
  return {
    state,
    saves,
    call,
    client: { call, dispose: vi.fn() } as unknown as BrulionClient,
    holdSaves() {
      saveGate = deferred<void>();
      return () => {
        const gate = saveGate;
        saveGate = null;
        gate?.resolve();
      };
    },
  };
}

function checked(testId: string): boolean {
  return (screen.getByTestId(testId) as HTMLInputElement).checked;
}

function groupQueries(): string[] {
  return screen.queryAllByTestId('graph-group-pill').map((el) => el.textContent ?? '');
}

async function openGroups() {
  if (!screen.queryByTestId('graph-groups-panel')) {
    fireEvent.click(screen.getByTestId('graph-color-groups-btn'));
  }
  await screen.findByTestId('graph-groups-panel');
}

async function addGroup(query: string) {
  await openGroups();
  fireEvent.change(screen.getByTestId('graph-group-query'), { target: { value: query } });
  fireEvent.click(screen.getByTestId('graph-group-add'));
}

describe('GraphView settings: hydration and persistence of .brulion/graph.json', () => {
  beforeEach(() => {
    localStorage.clear();
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('hydrates late config, keeps saved groups when adding one, and survives re-entry', async () => {
    const shell = fakeShell(SAVED);
    // The view opens while `graph.data` is still in flight: an empty graph, no config yet.
    useAppStore.setState({ client: shell.client, graph: { nodes: [], edges: [] } });
    const first = render(<GraphView />);

    // `graph.data` resolves and lands in the store.
    await act(async () => {
      useAppStore.setState({
        graph: { nodes: NODES, edges: EDGES, config: SAVED, colorGroups: SAVED.colorGroups },
      });
    });

    await waitFor(() => expect(checked('graph-show-tags')).toBe(true));
    expect(checked('graph-show-arrows')).toBe(true);
    expect(checked('graph-show-orphans')).toBe(false);
    expect(checked('graph-show-attachments')).toBe(false);
    await openGroups();
    expect(groupQueries()).toEqual(['tag:#ważne']);

    await addGroup('path:Projekty/Żółte');
    await waitFor(() => expect(shell.saves).toHaveLength(1));
    const saved = shell.saves[0]!;
    expect(saved.colorGroups?.map((g) => g.query)).toEqual(['tag:#ważne', 'path:Projekty/Żółte']);
    expect(saved.colorGroups?.[0]?.color).toBe('#e85d3f');
    expect(saved).toMatchObject({
      showTags: true,
      showArrows: true,
      showOrphans: false,
      showAttachments: false,
      linkDistance: 175,
    });

    // The store learns what was saved, so the next visit starts from it.
    await waitFor(() =>
      expect(useAppStore.getState().graph.config?.colorGroups.map((g) => g.query)).toEqual([
        'tag:#ważne',
        'path:Projekty/Żółte',
      ]),
    );
    expect(useAppStore.getState().graph.colorGroups?.map((g) => g.query)).toEqual([
      'tag:#ważne',
      'path:Projekty/Żółte',
    ]);

    // Leave and come back.
    first.unmount();
    render(<GraphView />);
    expect(checked('graph-show-tags')).toBe(true);
    expect(checked('graph-show-arrows')).toBe(true);
    expect(checked('graph-show-orphans')).toBe(false);
    await openGroups();
    expect(groupQueries()).toEqual(['tag:#ważne', 'path:Projekty/Żółte']);
    // Merely re-entering writes nothing.
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20));
    });
    expect(shell.saves).toHaveLength(1);
  });

  it('adding a group before the config arrived never wipes the groups already saved', async () => {
    const shell = fakeShell(SAVED);
    // Nodes are shown, but this graph came without its config (stale / older payload).
    useAppStore.setState({ client: shell.client, graph: { nodes: NODES, edges: EDGES } });
    render(<GraphView />);

    await addGroup('path:Projekty/Żółte');
    await waitFor(() => expect(shell.saves.length).toBeGreaterThan(0));
    const last = shell.saves[shell.saves.length - 1]!;
    expect(last.colorGroups?.map((g) => g.query)).toEqual(['tag:#ważne', 'path:Projekty/Żółte']);
    expect(last).toMatchObject({ showTags: true, showArrows: true, showOrphans: false });
    expect(shell.state.file.colorGroups).toHaveLength(2);
  });

  it('persists display toggles and keeps an in-flight edit when an older config arrives', async () => {
    const shell = fakeShell(SAVED);
    useAppStore.setState({
      client: shell.client,
      graph: { nodes: NODES, edges: EDGES, config: SAVED, colorGroups: SAVED.colorGroups },
    });
    render(<GraphView />);
    expect(checked('graph-show-attachments')).toBe(false);

    const release = shell.holdSaves();
    fireEvent.click(screen.getByTestId('graph-show-attachments'));
    expect(checked('graph-show-attachments')).toBe(true);
    await waitFor(() => expect(shell.saves).toHaveLength(1));

    // A refresh that started before the save lands now, carrying the file's older content.
    await act(async () => {
      useAppStore.setState({
        graph: {
          nodes: NODES,
          edges: EDGES,
          config: { ...SAVED, showAttachments: false, showTags: false },
        },
      });
    });
    expect(checked('graph-show-attachments')).toBe(true);
    expect(checked('graph-show-tags')).toBe(true);

    await act(async () => {
      release();
    });
    await waitFor(() => expect(useAppStore.getState().graph.config?.showAttachments).toBe(true));
    expect(shell.saves[0]).toMatchObject({
      showAttachments: true,
      showTags: true,
      colorGroups: SAVED.colorGroups,
    });
    expect(checked('graph-show-attachments')).toBe(true);
    expect(checked('graph-show-tags')).toBe(true);
  });

  it('persists force sliders once (debounced) with the saved groups intact', async () => {
    const shell = fakeShell(SAVED);
    useAppStore.setState({
      client: shell.client,
      graph: { nodes: NODES, edges: EDGES, config: SAVED, colorGroups: SAVED.colorGroups },
    });
    render(<GraphView />);
    await openGroups();
    const center = screen.getByTestId('graph-force-center') as HTMLInputElement;
    expect(Number(center.value)).toBeCloseTo(0.45, 5);

    fireEvent.change(center, { target: { value: '0.7' } });
    fireEvent.change(center, { target: { value: '0.8' } });
    fireEvent.change(screen.getByTestId('graph-force-link'), { target: { value: '1.2' } });

    await waitFor(() => expect(shell.saves).toHaveLength(1));
    expect(shell.saves[0]).toMatchObject({
      centerStrength: 0.8,
      linkStrength: 1.2,
      repelStrength: 10,
      colorGroups: SAVED.colorGroups,
    });
    await waitFor(() => expect(useAppStore.getState().graph.config?.centerStrength).toBe(0.8));
  });

  it('a slider moved just before leaving is still written', async () => {
    const shell = fakeShell(SAVED);
    useAppStore.setState({
      client: shell.client,
      graph: { nodes: NODES, edges: EDGES, config: SAVED, colorGroups: SAVED.colorGroups },
    });
    const view = render(<GraphView />);
    await openGroups();
    fireEvent.change(screen.getByTestId('graph-force-repel'), { target: { value: '17' } });
    view.unmount();
    await waitFor(() => expect(shell.saves).toHaveLength(1));
    expect(shell.saves[0]).toMatchObject({ repelStrength: 17, colorGroups: SAVED.colorGroups });
    await waitFor(() => expect(useAppStore.getState().graph.config?.repelStrength).toBe(17));
  });

  it('tolerates a malformed or partial config and keeps Polish queries intact', async () => {
    // What the Rust side reads out of the same file: only the fields it understands.
    const shell = fakeShell({
      ...DEFAULTS,
      colorGroups: [{ query: 'tag:#źdźbło', color: '#00aa00' }],
      showArrows: true,
    });
    const malformed = {
      colorGroups: [
        { query: 'tag:#źdźbło', color: '#00aa00' },
        { query: '   ', color: '#123456' },
        { color: '#ffffff' },
        null,
        'path:Łódź',
      ],
      showTags: 'yes',
      showArrows: true,
      centerStrength: Number.NaN,
      repelStrength: '12',
    } as unknown as GraphConfigDto;
    useAppStore.setState({
      client: shell.client,
      graph: { nodes: NODES, edges: EDGES, config: malformed },
    });
    render(<GraphView />);

    expect(checked('graph-show-arrows')).toBe(true);
    expect(checked('graph-show-tags')).toBe(false);
    expect(checked('graph-show-orphans')).toBe(true);
    await openGroups();
    expect(groupQueries()).toEqual(['tag:#źdźbło']);
    expect(Number((screen.getByTestId('graph-force-repel') as HTMLInputElement).value)).toBe(10);
    expect(screen.getByRole('button', { name: 'Zażółć gęślą jaźń' })).toBeInTheDocument();

    await addGroup('file:ąćęłńóśźż');
    await waitFor(() => expect(shell.saves).toHaveLength(1));
    expect(shell.saves[0]?.colorGroups?.map((g) => g.query)).toEqual([
      'tag:#źdźbło',
      'file:ąćęłńóśźż',
    ]);
    expect(shell.saves[0]?.centerStrength).toBeTypeOf('number');
    expect(Number.isFinite(shell.saves[0]?.centerStrength)).toBe(true);
  });

  it('a config that is not an object at all falls back to the defaults without writing', async () => {
    const shell = fakeShell(DEFAULTS);
    useAppStore.setState({
      client: shell.client,
      graph: {
        nodes: NODES,
        edges: EDGES,
        config: 'broken' as unknown as GraphConfigDto,
        colorGroups: 42 as unknown as GraphConfigDto['colorGroups'],
      },
    });
    render(<GraphView />);
    expect(checked('graph-show-orphans')).toBe(true);
    expect(checked('graph-show-tags')).toBe(false);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20));
    });
    expect(shell.saves).toHaveLength(0);
  });
});

describe('GraphView mobile clearance of the floating bottom pill', () => {
  const css = readFileSync(
    resolve(dirname(fileURLToPath(import.meta.url)), '../styles/views/GraphView.css'),
    'utf8',
  );
  const mobileShell = css.slice(css.indexOf('/* Mobile: clear the floating bottom pill'));

  it('reserves room for the pill and both safe areas around the graph on a phone', () => {
    expect(mobileShell.length).toBeGreaterThan(0);
    expect(mobileShell).toMatch(
      /--graph-pill-clearance:\s*calc\(\s*116px \+ max\(env\(safe-area-inset-bottom, 0px\), var\(--brulion-safe-bottom\)\)\s*\)/,
    );
    expect(mobileShell).toMatch(
      /--graph-top-bar:\s*calc\(56px \+ max\(env\(safe-area-inset-top, 0px\), var\(--brulion-safe-top\)\)\)/,
    );
    // The view fills the sheet under the top bar and keeps the pill's room below its content.
    expect(mobileShell).toMatch(
      /\.graph-view\.view-container \{[^}]*display:\s*flex;[^}]*flex-direction:\s*column;[^}]*min-height:\s*calc\(100dvh - var\(--graph-top-bar\)\);[^}]*padding-bottom:\s*var\(--graph-pill-clearance\);/,
    );
  });

  it('lets the canvas take only the room left above the pill, without sideways overflow', () => {
    expect(mobileShell).toMatch(/\.graph-view \.graph-cockpit-body \{[^}]*flex:\s*1 1 auto;/);
    expect(mobileShell).toMatch(
      /\.graph-view \.graph-canvas-wrap \{[^}]*min-width:\s*0;[^}]*height:\s*auto;/,
    );
    expect(mobileShell).toMatch(
      /--with-preview \.graph-canvas-wrap \{[^}]*height:\s*min\(440px, calc\(100dvh - var\(--graph-top-bar\) - var\(--graph-pill-clearance\)\)\);/,
    );
    expect(mobileShell).toMatch(/\.graph-cockpit-hint \{[^}]*overflow-wrap:\s*anywhere/);
    expect(mobileShell).toMatch(/\.graph-preview-pane \{[^}]*min-width:\s*0/);
    // The old phone rules fixed a height that ignored the safe areas and pushed the hint under
    // the pill on Android.
    expect(css).not.toContain('calc(100dvh - 230px)');
    expect(css).not.toContain('min-height: 56dvh');
  });
});
