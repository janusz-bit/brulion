import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { buildLiveUiStatePayload, useAppStore } from '@/store/appStore';

function eventDrivenTransport() {
  const base = createMockTransport({ language: 'pl' });
  const listeners = new Set<(event: ShellEvent) => void>();
  const extCalls: Array<{ extensionId: string; commandId: string }> = [];
  const cmdCalls: string[] = [];

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'extensions.runCommand') {
        const p = params as RpcParams<'extensions.runCommand'>;
        extCalls.push({ extensionId: p.extensionId, commandId: p.commandId });
        return { ok: true, message: 'done' } as RpcResult<M>;
      }
      if (method === 'commands.run') {
        const p = params as RpcParams<'commands.run'>;
        cmdCalls.push(p.commandId);
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      listeners.add(listener);
      const stop = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        stop();
      };
    },
  };

  return {
    transport,
    extCalls,
    cmdCalls,
    emit(event: ShellEvent) {
      for (const listener of listeners) {
        listener(event);
      }
    },
  };
}

describe('brulion.app frontend store bridge', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('dispatches ext-cmd toast actions to runExtensionCommand, including Polish identifiers', async () => {
    const harness = eventDrivenTransport();
    await useAppStore.getState().bootstrap(new BrulionClient(harness.transport));

    harness.emit({
      type: 'toast',
      id: 'ext-toast-1',
      message: 'Gotowe dla Żółw',
      tone: 'success',
      actionLabel: 'Otwórz',
      actionCommandId: 'ext-cmd:wtyczka-żółw\turuchom',
    });

    const toast = useAppStore.getState().toasts.find((t) => t.id === 'ext-toast-1');
    expect(toast).toBeDefined();
    expect(toast?.actionLabel).toBe('Otwórz');
    expect(typeof toast?.onAction).toBe('function');

    toast?.onAction?.();
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(harness.extCalls).toEqual([{ extensionId: 'wtyczka-żółw', commandId: 'uruchom' }]);
    expect(harness.cmdCalls).toEqual([]);
  });

  it('keeps standard command toast actions wired to runCommand', async () => {
    const harness = eventDrivenTransport();
    await useAppStore.getState().bootstrap(new BrulionClient(harness.transport));

    harness.emit({
      type: 'toast',
      id: 'std-toast-1',
      message: 'Zadania',
      tone: 'neutral',
      actionLabel: 'Pokaż',
      actionCommandId: 'go-tasks',
    });

    const toast = useAppStore.getState().toasts.find((t) => t.id === 'std-toast-1');
    expect(toast).toBeDefined();
    toast?.onAction?.();
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(harness.cmdCalls).toContain('go-tasks');
    expect(harness.extCalls).toEqual([]);
  });

  it('builds live UI state payload with sidePanel, route details, and Polish page titles', async () => {
    const harness = eventDrivenTransport();
    await useAppStore.getState().bootstrap(new BrulionClient(harness.transport));

    useAppStore.setState({
      activeDestination: 'page',
      activePage: {
        id: 'Żółw.md',
        title: 'Żółw',
        folderId: '',
        folderName: '',
        favorite: false,
        mode: 'document',
        blocks: [],
        content: '',
        updatedAt: '2026-12-29T00:00:00Z',
        tags: [],
        properties: [],
      },
      inspectorOpen: true,
      splitPageId: null,
      activeTag: 'ignored-outside-tags',
      activeExtensionId: null,
      activeExtensionViewId: null,
    });

    const pagePayload = buildLiveUiStatePayload(useAppStore.getState());
    expect(pagePayload.destination).toBe('page');
    expect(pagePayload.pageId).toBe('Żółw.md');
    expect(pagePayload.pageTitle).toBe('Żółw');
    expect(pagePayload.sidePanel).toBe(true);
    expect(pagePayload.tag).toBe('');

    useAppStore.setState({
      activeDestination: 'tags',
      activeTag: 'żółw',
      inspectorOpen: false,
      splitPageId: null,
    });
    const tagPayload = buildLiveUiStatePayload(useAppStore.getState());
    expect(tagPayload.destination).toBe('tags');
    expect(tagPayload.tag).toBe('żółw');
    expect(tagPayload.sidePanel).toBe(false);

    useAppStore.setState({
      activeDestination: 'extension',
      activeExtensionId: 'moje-rozszerzenie',
      activeExtensionViewId: 'pulpit',
    });
    const extPayload = buildLiveUiStatePayload(useAppStore.getState());
    expect(extPayload.destination).toBe('extension');
    expect(extPayload.extensionId).toBe('moje-rozszerzenie');
    expect(extPayload.viewId).toBe('pulpit');

    // Partial/uninitialized activePage (e.g. missing id) while on journal must not throw.
    useAppStore.setState({
      activeDestination: 'journal',
      activePage: { title: 'Partial' } as never,
      todaySummary: { date: '2026-12-29' } as never,
    });
    const partialJournalPayload = buildLiveUiStatePayload(useAppStore.getState());
    expect(partialJournalPayload.destination).toBe('journal');
    expect(partialJournalPayload.pageId).toBe('');
    expect(partialJournalPayload.date).toBe('2026-12-29');
  });
});
