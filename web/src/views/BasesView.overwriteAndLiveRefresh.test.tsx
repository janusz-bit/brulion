import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type PageRichBlocksResult,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { InlineRichBlock, detectInlineRichBlock } from '@/shell/InlineRichBlock';
import { RichPageBlocks } from '@/shell/RichPageBlocks';
import { useAppStore } from '@/store/appStore';
import { BasesView } from './BasesView';

const ORIGINAL_YAML = `filters:
  and:
    - file.hasTag("książka")
views:
  - type: table
    name: Książki
    order:
      - file.name
      - note.status
`;

const EXTERNAL_YAML = `filters:
  and:
    - file.hasTag("książka")
views:
  - type: table
    name: Zewnętrzna
    order:
      - file.name
      - note.status
      - note.author
`;

interface NoteState {
  title: string;
  status: string;
}

function makeBaseHarness() {
  const listeners = new Set<(event: ShellEvent) => void>();
  const files = new Map<string, string>([['Książki.base', ORIGINAL_YAML]]);
  const notes = new Map<string, NoteState>([
    ['Wiedźmin.md', { title: 'Wiedźmin', status: 'Do przeczytania' }],
  ]);
  const hashes = new Map<string, string>([['Książki.base', 'hash-v1']]);
  let hashSeq = 1;
  const nextHash = () => `hash-v${++hashSeq}`;
  const baseTransport = createMockTransport({ language: 'en' });
  const calls: Array<{ method: string; params: unknown }> = [];

  const normalizeKey = (raw: string) => {
    const trimmed = raw.trim().normalize('NFC');
    const withExt = trimmed.toLowerCase().endsWith('.base') ? trimmed : `${trimmed}.base`;
    return withExt.toLowerCase();
  };

  const findExisting = (raw: string) => {
    const key = normalizeKey(raw);
    for (const path of files.keys()) {
      if (normalizeKey(path) === key) return path;
    }
    return undefined;
  };

  const buildBlock = (path?: string): RichBaseBlock => ({
    index: 0,
    startLine: 0,
    title: path ? path.replace(/\.base$/i, '') : 'All Notes',
    path,
    activeView: 0,
    views: [{ index: 0, name: 'Książki', kind: 'table' }],
    kind: 'table',
    columns: [
      { id: 'file.name', label: 'Name', property: 'file.name', typeName: 'text', editable: false },
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
    ],
    rows: Array.from(notes.entries()).map(([notePath, n]) => ({
      path: notePath,
      title: n.title,
      cells: [
        { text: n.title, markdown: n.title, empty: false, error: false, pageId: notePath },
        { text: n.status, markdown: n.status, empty: n.status === '', error: false },
      ],
    })),
    groups: [],
    total: notes.size,
    limited: false,
  });

  const emitVaultChanged = (reason: 'pages' | 'created' | 'deleted' = 'pages') => {
    const event: ShellEvent = { type: 'vault.changed', vaultPath: '/vault', reason };
    for (const listener of listeners) listener(event);
  };

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (method === 'bases.list') {
        return {
          bases: Array.from(files.keys()).map((path) => ({
            path,
            name: path.replace(/\.base$/i, ''),
            viewCount: 1,
            updatedAt: 'now',
          })),
        } as unknown as RpcResult<M>;
      }
      if (method === 'bases.evaluate') {
        const p = (params ?? {}) as RpcParams<'bases.evaluate'>;
        const path = p.path ? findExisting(p.path) ?? p.path : Array.from(files.keys())[0];
        if (p.yaml !== undefined) {
          return {
            ...(path ? { path } : {}),
            yaml: p.yaml,
            result: buildBlock(path),
          } as unknown as RpcResult<M>;
        }
        if (path && !files.has(path)) {
          throw new RpcCallError(`Base file not found: ${path}`, 'not_found');
        }
        const yaml = (path ? files.get(path) : undefined) ?? ORIGINAL_YAML;
        return {
          ...(path ? { path } : {}),
          yaml,
          ...(path ? { hash: hashes.get(path) } : {}),
          result: buildBlock(path),
        } as unknown as RpcResult<M>;
      }
      if (method === 'bases.save') {
        const p = params as RpcParams<'bases.save'> & {
          onlyNew?: boolean;
          expectedHash?: string;
          expectedValue?: string;
        };
        if (p.rowPageId && p.property) {
          const note = notes.get(p.rowPageId);
          if (!note) throw new RpcCallError('Not found', 'not_found');
          if (p.expectedValue !== undefined && note.status !== p.expectedValue && note.status !== (p.value ?? '')) {
            throw new RpcCallError('The property changed since you opened this cell', 'conflict');
          }
          note.status = p.value ?? '';
          return { ok: true, path: p.rowPageId, message: 'Property updated' } as unknown as RpcResult<M>;
        }
        const rawPath = p.path ?? 'Database.base';
        const existing = findExisting(rawPath);
        if (p.onlyNew && existing) {
          throw new RpcCallError(`Nothing was written: there is a base named ${existing} already`, 'exists');
        }
        if (p.expectedHash !== undefined) {
          if (!existing) {
            throw new RpcCallError(`Base file was deleted: ${rawPath}`, 'not_found');
          }
          if (hashes.get(existing) !== p.expectedHash) {
            throw new RpcCallError(`Base file changed externally: ${existing}`, 'conflict');
          }
        }
        const target = existing ?? (rawPath.endsWith('.base') ? rawPath : `${rawPath}.base`);
        files.set(target, p.yaml ?? '');
        const hash = nextHash();
        hashes.set(target, hash);
        return { ok: true, path: target, message: 'Base saved', hash } as unknown as RpcResult<M>;
      }
      if (method === 'bases.saveCells') {
        const p = params as RpcParams<'bases.saveCells'> & {
          cells: Array<{
            rowPageId: string;
            property: string;
            value?: string;
            expectedValue?: string;
          }>;
        };
        let savedCount = 0;
        let refusedCount = 0;
        const results = p.cells.map((cell, index) => {
          const note = notes.get(cell.rowPageId);
          if (!note) {
            refusedCount += 1;
            return { index, rowPageId: cell.rowPageId, property: cell.property, ok: false, error: 'Not found' };
          }
          if (
            cell.expectedValue !== undefined &&
            note.status !== cell.expectedValue &&
            note.status !== (cell.value ?? '')
          ) {
            refusedCount += 1;
            return {
              index,
              rowPageId: cell.rowPageId,
              property: cell.property,
              ok: false,
              code: 'conflict',
              error: `The property '${cell.property}' changed since you opened this cell`,
            };
          }
          note.status = cell.value ?? '';
          savedCount += 1;
          return { index, rowPageId: cell.rowPageId, property: cell.property, ok: true };
        });
        return {
          ok: refusedCount === 0,
          results,
          savedCount,
          refusedCount,
          modifiedPages: savedCount > 0 ? 1 : 0,
        } as unknown as RpcResult<M>;
      }
      return baseTransport.call(method, params);
    },
    subscribe(listener) {
      listeners.add(listener);
      const unsub = baseTransport.subscribe(listener);
      return () => {
        listeners.delete(listener);
        unsub();
      };
    },
  };

  return { client: new BrulionClient(transport), files, notes, hashes, calls, emitVaultChanged, buildBlock, nextHash };
}

describe('BasesView overwrite protection, live refresh, and stale cell conflicts', () => {
  beforeEach(() => {
    window.localStorage.clear();
    useAppStore.setState({ activeBasePath: null, toasts: [], language: 'en' });
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('refuses "New base" with an existing name (without .base) and keeps the typed text in the field', async () => {
    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    render(<BasesView />);
    await screen.findByText('Wiedźmin');

    fireEvent.click(screen.getByRole('button', { name: 'New base' }));
    const input = screen.getByPlaceholderText('e.g. Projects.base') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'Książki' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      expect(useAppStore.getState().toasts.length).toBeGreaterThan(0);
    });
    expect(input.value).toBe('Książki');
    expect(h.files.get('Książki.base')).toBe(ORIGINAL_YAML);
    const createCall = h.calls.find(
      (c) => c.method === 'bases.save' && (c.params as { path?: string }).path === 'Książki.base',
    );
    expect((createCall?.params as { onlyNew?: boolean } | undefined)?.onlyNew).toBe(true);
  });

  it('refuses saving YAML over an externally changed or deleted base and keeps unsaved YAML in the panel', async () => {
    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    render(<BasesView />);
    await screen.findByText('Wiedźmin');

    fireEvent.click(screen.getByRole('button', { name: 'YAML' }));
    const editor = screen.getByLabelText('Base YAML') as HTMLTextAreaElement;
    const unsaved = `${ORIGINAL_YAML}# moja zmiana ąćęłńóśźż\n`;
    fireEvent.change(editor, { target: { value: unsaved } });

    // External change arrives while YAML panel has unsaved edits.
    h.files.set('Książki.base', EXTERNAL_YAML);
    h.hashes.set('Książki.base', h.nextHash());
    act(() => h.emitVaultChanged('pages'));

    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(useAppStore.getState().toasts.length).toBeGreaterThan(0);
    });
    expect(editor.value).toBe(unsaved);
    expect(h.files.get('Książki.base')).toBe(EXTERNAL_YAML);

    // External deletion case
    h.files.delete('Książki.base');
    useAppStore.setState({ toasts: [] });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(useAppStore.getState().toasts.length).toBeGreaterThan(0);
    });
    expect(editor.value).toBe(unsaved);
    expect(h.files.has('Książki.base')).toBe(false);
  });

  it('refreshes open base on vault.changed without losing typed Polish cell text or jumping scroll', async () => {
    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    render(<BasesView />);
    await screen.findByText('Wiedźmin');

    const wrap = screen.getByTestId('base-table-view');
    Object.defineProperty(wrap, 'scrollTop', { value: 180, writable: true, configurable: true });

    // Begin editing a cell with Polish diacritics.
    const statusCell = screen.getByTestId('base-cell-Wiedźmin.md-note.status');
    fireEvent.click(within(statusCell).getByRole('button'));
    const input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'W trakcie — ąćęłńóśźż' } });

    // External program adds a new note belonging to the base.
    h.notes.set('Solaris.md', { title: 'Solaris', status: 'Nowa' });
    act(() => h.emitVaultChanged('pages'));

    await waitFor(() => {
      expect(screen.getByText('Solaris')).toBeInTheDocument();
    });
    // Typed input stays intact and scroll did not jump.
    const inputAfter = screen.getByTestId('base-cell-input') as HTMLInputElement;
    expect(inputAfter.value).toBe('W trakcie — ąćęłńóśźż');
    expect(wrap.scrollTop).toBe(180);
  });

  it('refuses saving a stale cell value, keeps synced value, and offers Copy toast', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    });

    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    render(<BasesView />);
    await screen.findByText('Wiedźmin');

    const statusCell = screen.getByTestId('base-cell-Wiedźmin.md-note.status');
    fireEvent.click(within(statusCell).getByRole('button'));
    const input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'Moja notatka — źdźbło' } });

    // Sync changes the cell underneath while editing.
    h.notes.set('Wiedźmin.md', { title: 'Wiedźmin', status: 'Zsynchronizowane' });

    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      const conflictToast = useAppStore.getState().toasts.find((t) => t.actionLabel === 'Copy');
      expect(conflictToast).toBeDefined();
      expect(conflictToast?.message).toContain('Moja notatka — źdźbło');
    });
    expect(h.notes.get('Wiedźmin.md')?.status).toBe('Zsynchronizowane');
    const toast = useAppStore.getState().toasts.find((t) => t.actionLabel === 'Copy')!;
    act(() => toast.onAction?.());
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('Moja notatka — źdźbło'));

    // Undo after external conflict must also pass expectedValue.
    const batchCall = h.calls.filter((c) => c.method === 'bases.saveCells').at(-1);
    expect(batchCall).toBeDefined();
    expect(
      (batchCall!.params as { cells: Array<{ expectedValue?: string }> }).cells[0]?.expectedValue,
    ).toBe('Do przeczytania');
  });

  it('guards undo and redo against stale cell values changed externally', async () => {
    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    render(<BasesView />);
    await screen.findByText('Wiedźmin');

    // Edit Wiedźmin status: "Do przeczytania" -> "Czytam"
    const statusCell = screen.getByTestId('base-cell-Wiedźmin.md-note.status');
    fireEvent.click(within(statusCell).getByRole('button'));
    const input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'Czytam' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(h.notes.get('Wiedźmin.md')?.status).toBe('Czytam'));

    // External sync changes status before user presses Ctrl+Z.
    h.notes.set('Wiedźmin.md', { title: 'Wiedźmin', status: 'Wypożyczona' });
    useAppStore.setState({ toasts: [] });

    const gridCell = screen.getByTestId('base-cell-Wiedźmin.md-note.status');
    fireEvent.keyDown(gridCell, { key: 'z', ctrlKey: true });

    await waitFor(() => {
      const conflictToast = useAppStore.getState().toasts.find((t) => t.actionLabel === 'Copy');
      expect(conflictToast).toBeDefined();
    });
    expect(h.notes.get('Wiedźmin.md')?.status).toBe('Wypożyczona');
    const undoCall = h.calls.filter((c) => c.method === 'bases.saveCells').at(-1);
    expect(undoCall).toBeDefined();
    expect(
      (undoCall!.params as { cells: Array<{ expectedValue?: string; value?: string }> }).cells[0],
    ).toMatchObject({
      value: 'Do przeczytania',
      expectedValue: 'Czytam',
    });
  });

  it('keeps typed cell input alive when an external refresh filters out its row', async () => {
    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    render(<BasesView />);
    await screen.findByText('Wiedźmin');

    const statusCell = screen.getByTestId('base-cell-Wiedźmin.md-note.status');
    fireEvent.click(within(statusCell).getByRole('button'));
    const input = screen.getByTestId('base-cell-input') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'Nie zgub — żółć' } });

    // External change removes Wiedźmin from the evaluated rows and adds Solaris.
    h.notes.delete('Wiedźmin.md');
    h.notes.set('Solaris.md', { title: 'Solaris', status: 'Nowa' });
    act(() => h.emitVaultChanged('deleted'));

    await act(async () => {
      await new Promise((r) => setTimeout(r, 120));
    });
    expect((screen.getByTestId('base-cell-input') as HTMLInputElement).value).toBe('Nie zgub — żółć');
  });

  it('refreshes embedded bases in RichPageBlocks and InlineRichBlock on vault.changed', async () => {
    const h = makeBaseHarness();
    await act(async () => {
      await useAppStore.getState().bootstrap(h.client);
    });

    const makeRich = (): PageRichBlocksResult => ({
      pageId: 'Panel.md',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      bases: [h.buildBlock('Książki.base')],
      diagrams: [],
      charts: [],
      transclusions: [],
    });

    function RichHost() {
      const [rich, setRich] = useState<PageRichBlocksResult>(makeRich);
      return (
        <RichPageBlocks
          richBlocks={rich}
          pageId="Panel.md"
          onRichBlocksReload={() => {
            setRich(makeRich());
          }}
        />
      );
    }

    const { unmount } = render(<RichHost />);
    await screen.findByText('Wiedźmin');

    h.notes.set('QuoVadis.md', { title: 'Quo Vadis', status: 'Plan' });
    act(() => h.emitVaultChanged('pages'));
    await waitFor(() => {
      expect(screen.getByText('Quo Vadis')).toBeInTheDocument();
    });
    unmount();

    const baseSource = '```base\nviews:\n  - type: table\n    name: Książki\n```';
    function InlineHost() {
      const [rich, setRich] = useState<PageRichBlocksResult>(makeRich);
      const detected = detectInlineRichBlock(baseSource, rich)!;
      return (
        <InlineRichBlock
          block={{ id: 'blk-1', indent: 0, text: baseSource, isTask: false, done: false, tags: [], hasChildren: false }}
          detected={detected}
          pageId="Panel.md"
          onEditSource={vi.fn()}
          onRichBlocksReload={() => {
            setRich(makeRich());
          }}
        />
      );
    }

    render(<InlineHost />);
    await screen.findByText('Quo Vadis');

    h.notes.set('Przedwiośnie.md', { title: 'Przedwiośnie', status: 'Nowa' });
    act(() => h.emitVaultChanged('pages'));
    await waitFor(() => {
      expect(screen.getByText('Przedwiośnie')).toBeInTheDocument();
    });
  });
});
