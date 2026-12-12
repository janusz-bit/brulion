import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import * as nativeBridge from '@/rpc/nativeBridge';
import { useAppStore } from './appStore';

describe('Deep Audit Store Regressions', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('decouples Android reminder sync from browsed loadCalendar month ranges', async () => {
    const scheduleSpy = vi
      .spyOn(nativeBridge, 'scheduleAndroidReminders')
      .mockResolvedValue({ scheduled: 0, exact: true });

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ platform: 'android' });
    scheduleSpy.mockClear();

    // Browsing a distant past month in CalendarView must NOT overwrite scheduled Android reminders
    await useAppStore.getState().loadCalendar('2024-01-01', '2024-01-31', 'month');
    expect(scheduleSpy).not.toHaveBeenCalled();
  });

  it('tracks pendingJumpLine when openPage is called with a finite line >= 0 and clears via clearPendingJumpLine', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;

    expect(useAppStore.getState().pendingJumpLine).toBeNull();
    await useAppStore.getState().openPage(pageId, { line: 7 });
    expect(useAppStore.getState().pendingJumpLine).toEqual({ pageId, line: 7 });

    useAppStore.getState().clearPendingJumpLine();
    expect(useAppStore.getState().pendingJumpLine).toBeNull();
  });

  it('prevents stale slower page.read responses from overwriting a newer navigate() call', async () => {
    const base = createMockTransport();
    let resolveSlowRead: (() => void) | null = null;
    const slowGate = new Promise<void>((resolve) => {
      resolveSlowRead = resolve;
    });

    const pages = (await base.call('tree.list', {})).folders.flatMap((f) => f.pages);
    const pageA = pages[0]!;
    const pageB = pages[1]!;

    const wrappedTransport: RpcTransport = {
      kind: base.kind,
      call: async (method, params) => {
        if (method === 'page.read' && (params as { pageId?: string }).pageId === pageA.id) {
          await slowGate;
        }
        return base.call(method, params);
      },
      subscribe: base.subscribe,
      dispose: base.dispose,
    };

    const client = new BrulionClient(wrappedTransport);
    await useAppStore.getState().bootstrap(client);

    // Start slow navigation to pageA, then immediately navigate to pageB
    const navA = useAppStore.getState().navigate({ destination: 'page', pageId: pageA.id });
    const navB = useAppStore.getState().navigate({ destination: 'page', pageId: pageB.id });
    await navB;
    expect(useAppStore.getState().activePage?.id).toBe(pageB.id);

    // Now let the older slow pageA read finish — activePage must stay pageB!
    resolveSlowRead!();
    await navA;
    expect(useAppStore.getState().activePage?.id).toBe(pageB.id);
    expect(useAppStore.getState().activePageId).toBe(pageB.id);
  });
});
