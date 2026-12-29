import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ANDROID_PLUGIN_NAME,
  BrulionClient,
  createMockTransport,
  type CalendarItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from './appStore';

interface RecordedCall {
  method: RpcMethodName;
  params: unknown;
}

function countByMethod(calls: RecordedCall[], method: RpcMethodName): number {
  return calls.filter((c) => c.method === method).length;
}

function createDeferred() {
  let resolve!: () => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushAsync(ms = 30): Promise<void> {
  await new Promise((r) => setTimeout(r, ms));
}

describe('runEditorCommand RPC storm elimination & refreshCoreData coalescing', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('issues at most one stats.summary and zero duplicate tree/tasks/tags/page.read RPCs per runEditorCommand on a page (sync event-first transport)', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    let bumpTreeOpenTasks = false;
    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        calls.push({ method, params });
        const result = await base.call(method, params);
        if (method === 'tree.list' && bumpTreeOpenTasks) {
          const treeRes = result as RpcResult<'tree.list'>;
          return { ...treeRes, openTasks: treeRes.openTasks + 1 } as RpcResult<M>;
        }
        return result;
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);

    const page = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal)!;
    await useAppStore.getState().openPage(page.id);
    await flushAsync();

    calls.length = 0;

    const res = await useAppStore.getState().runEditorCommand(page.id, {
      type: 'appendBlock',
      text: 'Zażółć gęślą jaźń #test',
      indent: 0,
    });
    await flushAsync(240);

    expect(res).not.toBeNull();
    expect(useAppStore.getState().activePage?.blocks.some((b) => b.text.includes('Zażółć'))).toBe(
      true,
    );

    expect(countByMethod(calls, 'editor.command')).toBe(1);
    expect(countByMethod(calls, 'stats.summary')).toBeLessThanOrEqual(1);
    expect(countByMethod(calls, 'tree.list')).toBe(1);
    expect(countByMethod(calls, 'tasks.list')).toBe(1);
    expect(countByMethod(calls, 'tags.list')).toBe(1);
    expect(countByMethod(calls, 'page.backlinks')).toBe(1);
    expect(countByMethod(calls, 'page.outline')).toBe(1);
    expect(countByMethod(calls, 'page.richBlocks')).toBe(1);
    expect(countByMethod(calls, 'page.read')).toBe(0);
    expect(countByMethod(calls, 'journal.list')).toBe(0);
    expect(countByMethod(calls, 'tabs.state')).toBe(0);
    expect(countByMethod(calls, 'notifications.list')).toBe(0);
    expect(countByMethod(calls, 'agents.list')).toBe(0);
    expect(countByMethod(calls, 'calendar.range')).toBe(0);
    expect(calls.length).toBeLessThanOrEqual(8);
  });

  it('skips duplicate refreshCoreData when vault.changed arrives asynchronously AFTER editor.command resolves (Tauri IPC ordering) while still reacting to genuine external changes', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    const listeners = new Set<(ev: ShellEvent) => void>();
    let delayVaultChangedFromEditor = false;
    let deferredOwnEvent: ShellEvent | null = null;

    base.subscribe((ev) => {
      if (delayVaultChangedFromEditor && ev.type === 'vault.changed') {
        deferredOwnEvent = ev;
        return;
      }
      for (const listener of listeners) {
        listener(ev);
      }
    });

    const emitManual = (ev: ShellEvent) => {
      for (const listener of listeners) {
        listener(ev);
      }
    };

    const transport: RpcTransport = {
      kind: 'tauri',
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        calls.push({ method, params });
        if (method === 'editor.command') {
          delayVaultChangedFromEditor = true;
          try {
            const out = await base.call(method, params);
            const evToDelay = deferredOwnEvent;
            deferredOwnEvent = null;
            if (evToDelay) {
              setTimeout(() => emitManual(evToDelay), 5);
            }
            return out;
          } finally {
            delayVaultChangedFromEditor = false;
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
        listeners.clear();
        base.dispose?.();
      },
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    const page = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal)!;
    await useAppStore.getState().openPage(page.id);
    await flushAsync();

    calls.length = 0;

    await useAppStore.getState().runEditorCommand(page.id, {
      type: 'appendBlock',
      text: 'Edycja Tauri ąćęłńóśźż',
      indent: 0,
    });
    // Wait past the 5ms delayed IPC event delivery and derived refresh debounce.
    await flushAsync(240);

    expect(countByMethod(calls, 'stats.summary')).toBe(1);
    expect(countByMethod(calls, 'tree.list')).toBe(1);
    expect(countByMethod(calls, 'tasks.list')).toBe(1);
    expect(countByMethod(calls, 'tags.list')).toBe(1);
    expect(countByMethod(calls, 'page.read')).toBe(0);
    expect(calls.length).toBeLessThanOrEqual(8);

    // Now simulate a genuine external disk change (watcher -> vault.changed).
    calls.length = 0;
    const vaultPath = useAppStore.getState().vaultPath!;
    emitManual({ type: 'vault.changed', vaultPath, reason: 'pages' });
    await flushAsync(40);

    expect(countByMethod(calls, 'tree.list')).toBe(1);
    expect(countByMethod(calls, 'page.read')).toBe(1);
    expect(countByMethod(calls, 'stats.summary')).toBe(1);
  });

  it('does not swallow a subsequent external vault.changed after a non-mutating toggleBlockFold that emits no event', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    const listeners = new Set<(ev: ShellEvent) => void>();
    let suppressMockEvent = false;

    base.subscribe((ev) => {
      if (suppressMockEvent && ev.type === 'vault.changed') return;
      for (const l of listeners) l(ev);
    });

    const emitManual = (ev: ShellEvent) => {
      for (const l of listeners) l(ev);
    };

    const transport: RpcTransport = {
      kind: 'tauri',
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        calls.push({ method, params });
        if (
          method === 'editor.command' &&
          (params as RpcParams<'editor.command'>).command.type === 'toggleBlockFold'
        ) {
          suppressMockEvent = true;
          try {
            return await base.call(method, params);
          } finally {
            suppressMockEvent = false;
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
        listeners.clear();
        base.dispose?.();
      },
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    const page = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal)!;
    await useAppStore.getState().openPage(page.id);
    await flushAsync();

    const firstBlockId = useAppStore.getState().activePage!.blocks[0]!.id;
    calls.length = 0;

    await useAppStore.getState().runEditorCommand(page.id, {
      type: 'toggleBlockFold',
      blockId: firstBlockId,
    });
    await flushAsync(20);

    // Non-mutating fold should not trigger a derived RPC storm.
    expect(countByMethod(calls, 'editor.command')).toBe(1);
    expect(countByMethod(calls, 'stats.summary')).toBe(0);
    expect(countByMethod(calls, 'page.read')).toBe(0);

    // Immediately afterward, an external change arrives and MUST trigger refreshCoreData.
    calls.length = 0;
    emitManual({
      type: 'vault.changed',
      vaultPath: useAppStore.getState().vaultPath!,
      reason: 'pages',
    });
    await flushAsync(40);

    expect(countByMethod(calls, 'tree.list')).toBe(1);
    expect(countByMethod(calls, 'page.read')).toBe(1);
  });

  it('coalesces a burst of vault.changed events to at most one refreshCoreData in flight and at most one queued follow-up', async () => {
    const base = createMockTransport({ language: 'pl' });
    const listeners = new Set<(ev: ShellEvent) => void>();
    base.subscribe((ev) => {
      for (const l of listeners) l(ev);
    });
    const emitManual = (ev: ShellEvent) => {
      for (const l of listeners) l(ev);
    };

    let treeCallCount = 0;
    let inFlightTrees = 0;
    let maxConcurrentTrees = 0;
    let gatePass1: ReturnType<typeof createDeferred> | null = null;
    let gatePass2: ReturnType<typeof createDeferred> | null = null;
    let gateEnabled = false;

    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        if (gateEnabled && method === 'tree.list') {
          treeCallCount += 1;
          const callNo = treeCallCount;
          inFlightTrees += 1;
          maxConcurrentTrees = Math.max(maxConcurrentTrees, inFlightTrees);
          try {
            if (callNo === 1 && gatePass1) {
              await gatePass1.promise;
            } else if (callNo === 2 && gatePass2) {
              await gatePass2.promise;
            }
            return await base.call(method, params);
          } finally {
            inFlightTrees -= 1;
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
        listeners.clear();
        base.dispose?.();
      },
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    await flushAsync();

    const vaultPath = useAppStore.getState().vaultPath!;
    gatePass1 = createDeferred();
    gatePass2 = createDeferred();
    gateEnabled = true;

    // Emit a burst of 6 vault.changed events while pass 1 is held in flight.
    for (let i = 0; i < 6; i += 1) {
      emitManual({ type: 'vault.changed', vaultPath, reason: 'pages' });
    }
    await flushAsync(15);

    // Exactly 1 pass must be in flight (never 6 concurrent passes!).
    expect(treeCallCount).toBe(1);
    expect(maxConcurrentTrees).toBe(1);

    // Also verify an explicit awaited refreshCoreData() shares the single queued follow-up pass.
    let awaitedResolved = false;
    const awaitedRefresh = useAppStore
      .getState()
      .refreshCoreData()
      .then(() => {
        awaitedResolved = true;
      });

    // Release pass 1 -> pass 2 (the single queued follow-up) starts, awaitedRefresh still waits.
    gatePass1.resolve();
    await flushAsync(15);
    expect(treeCallCount).toBe(2);
    expect(maxConcurrentTrees).toBe(1);
    expect(awaitedResolved).toBe(false);

    // Release pass 2 -> everything settles at exactly 2 passes total (1 in flight + 1 queued).
    gatePass2.resolve();
    await awaitedRefresh;
    await flushAsync(15);

    expect(awaitedResolved).toBe(true);
    expect(treeCallCount).toBe(2);
    expect(maxConcurrentTrees).toBe(1);
  });

  it('never rolls back authoritative editor.command blocks when an older refreshCoreData page.read resolves late', async () => {
    const base = createMockTransport({ language: 'pl' });
    const staleReadGate = createDeferred();
    let holdNextPageRead = false;
    let staleReadSnapshot: RpcResult<'page.read'> | null = null;

    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        if (method === 'page.read' && holdNextPageRead) {
          holdNextPageRead = false;
          // Read the OLD pre-edit content immediately, then delay returning it until after edit!
          staleReadSnapshot = (await base.call(method, params)) as RpcResult<'page.read'>;
          await staleReadGate.promise;
          return staleReadSnapshot as RpcResult<M>;
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    const page = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal)!;
    await useAppStore.getState().openPage(page.id);
    await flushAsync();

    // Start an external refreshCoreData whose page.read captures pre-edit blocks and stalls.
    holdNextPageRead = true;
    const refreshPromise = useAppStore.getState().refreshCoreData();
    await flushAsync(20);
    expect(staleReadSnapshot).not.toBeNull();

    // While the stale page.read is still in flight, the user appends a new block.
    await useAppStore.getState().runEditorCommand(page.id, {
      type: 'appendBlock',
      text: 'Świeżo wpisany blok ąćęłńóśźż',
      indent: 0,
    });
    // Let any reactions to the edit settle BEFORE the older refreshCoreData's page.read arrives.
    await flushAsync(20);
    expect(
      useAppStore
        .getState()
        .activePage?.blocks.some((b) => b.text === 'Świeżo wpisany blok ąćęłńóśźż'),
    ).toBe(true);

    // Release the stale page.read -> activePage must NOT roll back to pre-edit blocks!
    staleReadGate.resolve();
    await refreshPromise;
    await flushAsync(20);

    expect(
      useAppStore
        .getState()
        .activePage?.blocks.some((b) => b.text === 'Świeżo wpisany blok ąćęłńóśźż'),
    ).toBe(true);
  });

  it('preserves split pane updates, journal day updates, and clears unwritten flag on first edit without duplicate page.read', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    let bumpTreeOpenTasks = false;
    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        calls.push({ method, params });
        const result = await base.call(method, params);
        if (method === 'tree.list' && bumpTreeOpenTasks) {
          const treeRes = result as RpcResult<'tree.list'>;
          return { ...treeRes, openTasks: treeRes.openTasks + 1 } as RpcResult<M>;
        }
        return result;
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);

    // 1. Open a page AND open the same page in split pane; mark it unwritten to simulate an
    //    unwritten journal day opened as a page.
    const page = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal)!;
    await useAppStore.getState().openPage(page.id);
    await useAppStore.getState().openInSplitPane(page.id);
    useAppStore.setState((state) => ({
      activePage: state.activePage ? { ...state.activePage, unwritten: true } : null,
      splitPage: state.splitPage ? { ...state.splitPage, unwritten: true } : null,
    }));
    await flushAsync();

    calls.length = 0;
    await useAppStore.getState().runEditorCommand(page.id, {
      type: 'appendBlock',
      text: 'Pierwszy wpis w dniu: żółw',
      indent: 0,
    });
    await flushAsync(240);

    expect(useAppStore.getState().activePage?.unwritten).toBeFalsy();
    expect(useAppStore.getState().splitPage?.unwritten).toBeFalsy();
    expect(
      useAppStore
        .getState()
        .splitPage?.blocks.some((b) => b.text === 'Pierwszy wpis w dniu: żółw'),
    ).toBe(true);
    expect(countByMethod(calls, 'page.read')).toBe(0);
    expect(countByMethod(calls, 'stats.summary')).toBe(1);

    // 2. Navigate to Journal and run an editor command on today's journal day.
    await useAppStore.getState().navigate({ destination: 'journal' });
    await flushAsync();
    const today = useAppStore.getState().journalDays.find((d) => d.isToday)!;
    calls.length = 0;

    await useAppStore.getState().runEditorCommand(today.pageId, {
      type: 'appendBlock',
      text: 'Wpis w dzienniku: gęś',
      indent: 0,
    });
    await flushAsync(240);

    const updatedToday = useAppStore
      .getState()
      .journalDays.find((d) => d.pageId === today.pageId)!;
    expect(updatedToday.blocks.some((b) => b.text === 'Wpis w dzienniku: gęś')).toBe(true);
    expect(countByMethod(calls, 'tree.list')).toBe(1);
    expect(countByMethod(calls, 'tasks.list')).toBe(1);
    expect(countByMethod(calls, 'tags.list')).toBe(1);
    expect(countByMethod(calls, 'journal.dayContext')).toBe(1);
    expect(countByMethod(calls, 'journal.list')).toBe(0);
    expect(countByMethod(calls, 'stats.summary')).toBe(0);
  });

  it('re-syncs native Android alarms via schedule_reminders after runEditorCommand mutates a journal block', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    const scheduledBatches: Array<Array<{ id?: string; title?: string; at?: number }>> = [];
    let cbId = 1;
    const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'plugin:event|listen') return cbId++;
      if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`) {
        const items = Array.isArray(args.items)
          ? (args.items as Array<{ id?: string; title?: string; at?: number }>)
          : [];
        scheduledBatches.push(items);
        return { scheduled: items.length, exact: true };
      }
      return null;
    });
    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
      transformCallback: vi.fn(() => cbId++),
      unregisterCallback: vi.fn(),
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: vi.fn(),
    };

    try {
      const future = new Date(Date.now() + 90 * 60_000);
      future.setSeconds(0, 0);
      const pad = (n: number) => String(n).padStart(2, '0');
      const futureDate = `${future.getFullYear()}-${pad(future.getMonth() + 1)}-${pad(future.getDate())}`;
      const futureTime = `${pad(future.getHours())}:${pad(future.getMinutes())}`;
      let reminderAdded = false;

      const transport: RpcTransport = {
        kind: 'tauri',
        call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
          calls.push({ method, params });
          const res = await base.call(method, params);
          if (method === 'app.bootstrap') {
            return {
              ...(res as RpcResult<'app.bootstrap'>),
              platform: 'android',
            } as RpcResult<M>;
          }
          if (method === 'editor.command') {
            const cmd = (params as RpcParams<'editor.command'>).command;
            if ('text' in cmd && typeof cmd.text === 'string' && cmd.text.includes('⏰')) {
              reminderAdded = true;
            }
          }
          if (method === 'calendar.range' && reminderAdded) {
            const existing = res as RpcResult<'calendar.range'>;
            const reminderItem: CalendarItem = {
              id: 'rem-lucja-1',
              title: 'Zadzwonić do Łucji',
              date: futureDate,
              time: futureTime,
              kind: 'reminder',
              done: false,
              hasReminder: true,
              isAlarm: false,
              pageId: 'journals/today.md',
              line: 10,
            };
            return {
              ...existing,
              items: [...existing.items, reminderItem],
            } as RpcResult<M>;
          }
          return res;
        },
        subscribe: (listener) => base.subscribe(listener),
        dispose: () => base.dispose?.(),
      };

      const client = new BrulionClient(transport);
      await useAppStore.getState().bootstrap(client);
      await flushAsync();

      const today = useAppStore.getState().journalDays.find((d) => d.isToday)!;
      calls.length = 0;
      scheduledBatches.length = 0;

      await useAppStore.getState().runEditorCommand(today.pageId, {
        type: 'appendBlock',
        text: `Zadzwonić do Łucji ⏰ ${futureDate} ${futureTime}`,
        indent: 0,
      });
      await flushAsync(240);

      expect(countByMethod(calls, 'calendar.range')).toBe(1);
      expect(scheduledBatches.length).toBeGreaterThanOrEqual(1);
      const lastBatch = scheduledBatches[scheduledBatches.length - 1]!;
      expect(lastBatch.some((item) => item.title?.includes('Zadzwonić do Łucji'))).toBe(true);
    } finally {
      delete window.__TAURI_INTERNALS__;
      delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
        .__TAURI_EVENT_PLUGIN_INTERNALS__;
    }
  });

  it('coalesces a rapid burst of 5 runEditorCommand edits into a single derived refresh pass and preserves unchanged tree/tags references', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    let bumpTreeOpenTasks = false;
    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        calls.push({ method, params });
        const result = await base.call(method, params);
        if (method === 'tree.list' && bumpTreeOpenTasks) {
          const treeRes = result as RpcResult<'tree.list'>;
          return { ...treeRes, openTasks: treeRes.openTasks + 1 } as RpcResult<M>;
        }
        return result;
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    const page = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal)!;
    await useAppStore.getState().openPage(page.id);
    await flushAsync();

    // Stabilize initial tree/tags references after one edit without changing tags or tasks.
    await useAppStore.getState().runEditorCommand(page.id, {
      type: 'appendBlock',
      text: 'Pierwszy wiersz bazowy zażółć',
      indent: 0,
    });
    await flushAsync(260);

    const treeBefore = useAppStore.getState().tree;
    const tagsBefore = useAppStore.getState().tags;
    expect(treeBefore).not.toBeNull();
    calls.length = 0;

    // Rapid burst of 5 edits that do NOT add new pages, tasks, or tags.
    for (let i = 0; i < 5; i += 1) {
      await useAppStore.getState().runEditorCommand(page.id, {
        type: 'appendBlock',
        text: `Szybki wpis numer ${i} bez nowych tagów`,
        indent: 0,
      });
    }
    await flushAsync(260);

    expect(countByMethod(calls, 'editor.command')).toBe(5);
    // Derived RPCs MUST be coalesced to 1 pass, NOT 5 passes!
    expect(countByMethod(calls, 'tree.list')).toBe(1);
    expect(countByMethod(calls, 'tasks.list')).toBe(1);
    expect(countByMethod(calls, 'tags.list')).toBe(1);
    expect(countByMethod(calls, 'page.backlinks')).toBe(1);
    expect(countByMethod(calls, 'page.outline')).toBe(1);
    expect(countByMethod(calls, 'page.richBlocks')).toBe(1);
    expect(countByMethod(calls, 'stats.summary')).toBe(1);

    // Because tree and tags are structurally identical, their references MUST stay identical!
    expect(useAppStore.getState().tree).toBe(treeBefore);
    expect(useAppStore.getState().tags).toBe(tagsBefore);

    // Now make an edit that DOES add a new tag and changes tree counts -> tree and tags MUST update!
    bumpTreeOpenTasks = true;
    await useAppStore.getState().runEditorCommand(page.id, {
      type: 'appendBlock',
      text: 'Nowe zadanie z tagiem #żółw_wave_b',
      indent: 0,
      isTask: true,
    });
    await flushAsync(260);

    expect(useAppStore.getState().tags).not.toBe(tagsBefore);
    expect(useAppStore.getState().tags.some((t) => t.name === 'żółw_wave_b')).toBe(true);
    expect(useAppStore.getState().tree).not.toBe(treeBefore);
    expect(useAppStore.getState().tree?.openTasks).toBe(treeBefore!.openTasks + 1);
  });

  it('cancels and discards stale derived refreshes on page switch and App Lock so old page data never overwrites current state', async () => {
    const base = createMockTransport({ language: 'pl' });
    const calls: RecordedCall[] = [];
    const staleBacklinksGate = createDeferred();
    let holdBacklinksForPageId: string | null = null;

    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        calls.push({ method, params });
        if (
          method === 'page.backlinks' &&
          holdBacklinksForPageId &&
          (params as RpcParams<'page.backlinks'>).pageId === holdBacklinksForPageId
        ) {
          holdBacklinksForPageId = null;
          await staleBacklinksGate.promise;
          return {
            linked: [
              {
                blockId: 'blk-stale',
                pageId: 'stale-page.md',
                pageTitle: 'STALE BACKLINK',
                snippet: 'never should land on page B',
                updatedAt: '2026-12-29',
              },
            ],
            unlinked: [],
            outgoing: [],
            outgoingUnlinked: [],
          } as RpcResult<M>;
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    const nonJournalPages = useAppStore
      .getState()
      .tree!.folders.flatMap((f) => f.pages)
      .filter((p) => !p.isJournal);
    const pageA = nonJournalPages[0]!;
    const pageB = nonJournalPages[1]!;

    // 1. Edit pageA and immediately switch to pageB BEFORE the debounce fires:
    //    pageA's page-scoped derived RPCs (backlinks/outline/richBlocks/stats) MUST NOT fire!
    await useAppStore.getState().openPage(pageA.id);
    await flushAsync();
    calls.length = 0;

    await useAppStore.getState().runEditorCommand(pageA.id, {
      type: 'appendBlock',
      text: 'Edycja tuż przed zmianą strony',
      indent: 0,
    });
    await useAppStore.getState().openPage(pageB.id);
    await flushAsync(260);

    const stalePageABacklinks = calls.filter(
      (c) =>
        c.method === 'page.backlinks' &&
        (c.params as RpcParams<'page.backlinks'>).pageId === pageA.id,
    );
    expect(stalePageABacklinks).toHaveLength(0);
    expect(useAppStore.getState().activePageId).toBe(pageB.id);

    // 2. Edit pageA, let derived refresh start and stall on page.backlinks, then switch to pageB:
    //    when stale page.backlinks resolves late, pageB's backlinks MUST NOT be overwritten!
    await useAppStore.getState().openPage(pageA.id);
    await flushAsync();
    holdBacklinksForPageId = pageA.id;
    await useAppStore.getState().runEditorCommand(pageA.id, {
      type: 'appendBlock',
      text: 'Edycja z opóźnionym backlinks',
      indent: 0,
    });
    await flushAsync(260);
    await useAppStore.getState().openPage(pageB.id);
    staleBacklinksGate.resolve();
    await flushAsync(50);

    expect(
      useAppStore
        .getState()
        .activePageBacklinks.linked.some((b) => b.pageTitle === 'STALE BACKLINK'),
    ).toBe(false);

    // 3. Edit pageB, then immediately simulate a vault switch BEFORE the debounce fires:
    //    derived RPCs for the previous vault MUST NOT fire!
    calls.length = 0;
    await useAppStore.getState().runEditorCommand(pageB.id, {
      type: 'appendBlock',
      text: 'Edycja tuż przed zmianą notatnika',
      indent: 0,
    });
    useAppStore.setState({ vaultPath: '/vault/other-notebook' });
    await flushAsync(260);

    expect(countByMethod(calls, 'tree.list')).toBe(0);
    expect(countByMethod(calls, 'page.backlinks')).toBe(0);
    expect(countByMethod(calls, 'stats.summary')).toBe(0);

    // Restore original vaultPath for App Lock check.
    const originalVault = (await client.call('vault.status', {})).path ?? '';
    useAppStore.setState({ vaultPath: originalVault });

    // 4. Edit pageB, then immediately lock the app BEFORE the debounce fires:
    //    derived RPCs MUST NOT fire while locked!
    calls.length = 0;
    await useAppStore.getState().runEditorCommand(pageB.id, {
      type: 'appendBlock',
      text: 'Edycja tuż przed blokadą',
      indent: 0,
    });
    await useAppStore.getState().lockVault();
    await flushAsync(260);

    expect(countByMethod(calls, 'page.backlinks')).toBe(0);
    expect(countByMethod(calls, 'page.outline')).toBe(0);
    expect(countByMethod(calls, 'stats.summary')).toBe(0);
  });

  it('does not discard in-flight refreshCoreData tree/tags/tasks updates when navigate() runs with no pending editor.command derived refresh', async () => {
    const base = createMockTransport({ language: 'pl' });
    const treeGate = createDeferred();
    let holdNextTreeList = false;
    let injectSeededPage = false;

    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        if (method === 'tree.list' && holdNextTreeList) {
          holdNextTreeList = false;
          const res = (await base.call(method, params)) as RpcResult<'tree.list'>;
          await treeGate.promise;
          if (injectSeededPage) {
            const extraPage = {
              id: 'Projekty/Brulion QA Przegląd.md',
              title: 'Brulion QA Przegląd',
              folderId: 'Projekty',
              folderName: 'Projekty',
              openTasks: 2,
              overdueTasks: 0,
              updatedAt: '2026-12-29 16:00',
            };
            return {
              ...res,
              totalPages: res.totalPages + 1,
              openTasks: res.openTasks + 2,
              folders: [
                ...res.folders,
                {
                  id: 'Projekty',
                  name: 'Projekty',
                  pageCount: 1,
                  pages: [extraPage],
                },
              ],
            } as RpcResult<M>;
          }
          return res as RpcResult<M>;
        }
        if (method === 'tags.list' && injectSeededPage) {
          const res = (await base.call(method, params)) as RpcResult<'tags.list'>;
          return {
            tags: [
              ...res.tags,
              {
                name: 'qa-baza',
                count: 1,
                pageIds: ['Projekty/Brulion QA Przegląd.md'],
              },
            ],
          } as RpcResult<M>;
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };

    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    await flushAsync();

    // Start on a non-journal destination, then trigger refreshCoreData (as the watcher does
    // after files are written on disk) and navigate to journal before tree.list resolves.
    await useAppStore.getState().navigate({ destination: 'allPages' });
    await flushAsync();

    holdNextTreeList = true;
    injectSeededPage = true;
    const refreshPromise = useAppStore.getState().refreshCoreData();
    await flushAsync(20);

    // No pending editor.command derived refresh exists — navigating must not invalidate
    // the in-flight refreshCoreData derived ticket.
    await useAppStore.getState().navigate({ destination: 'journal' });

    treeGate.resolve();
    await refreshPromise;
    await flushAsync(20);

    const tree = useAppStore.getState().tree;
    expect(
      tree?.folders.some(
        (f) =>
          f.id === 'Projekty' &&
          f.pages.some((p) => p.title === 'Brulion QA Przegląd'),
      ),
    ).toBe(true);
    expect(useAppStore.getState().tags.some((t) => t.name === 'qa-baza')).toBe(true);
  });
});
