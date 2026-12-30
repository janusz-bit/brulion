import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient } from '@/rpc/client';
import type { ExtensionSummary, ExtNodeDto, RpcMethodName, RpcParams, RpcResult } from '@/rpc';
import { createMockTransport } from '@/rpc/transports/mock';
import { ExtMacroScheduler, clearExtMacroCache } from '@/shell/extMacroCache';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { detectInlineRichBlock, InlineRichBlock } from '@/shell/InlineRichBlock';
import { Inspector } from '@/shell/Inspector';
import { useAppStore } from '@/store/appStore';

async function bootMockStore(
  override?: <M extends RpcMethodName>(
    method: M,
    params: RpcParams<M>,
    base: () => Promise<RpcResult<M>>,
  ) => Promise<RpcResult<M>>,
) {
  const base = createMockTransport();
  await useAppStore.getState().bootstrap(
    new BrulionClient({
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (override) {
          return override(method, params, () => base.call(method, params));
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
    }),
  );
}

const BASE_EXTENSIONS: ExtensionSummary[] = [
  {
    id: 'nawyki',
    name: 'Habits',
    description: 'Track habits',
    enabled: true,
    builtIn: true,
    trusted: true,
    commands: [],
    views: [
      { id: 'dzien', title: "The day's habits", icon: 'flame', panel: 'journal' },
      { id: 'month', title: 'Month', icon: 'flame' },
    ],
    reactions: [],
  },
  {
    id: 'off-ext',
    name: 'Off Ext',
    description: '',
    enabled: false,
    builtIn: false,
    trusted: true,
    commands: [],
    views: [],
    reactions: [],
  },
  {
    id: 'pending-ext',
    name: 'Pending Ext',
    description: '',
    enabled: true,
    builtIn: false,
    trusted: false,
    commands: [],
    views: [],
    reactions: [],
  },
];

describe('extensions inside a note', () => {
  beforeEach(() => {
    clearExtMacroCache();
    useAppStore.setState({
      extensions: BASE_EXTENSIONS,
      activePageId: 'Dom.md',
      activePage: null,
      activeDestination: 'page',
      vaultPath: '/vault',
      vaultRevision: 0,
      extensionsRevision: 0,
      lockStatus: { enabled: false, locked: false, configured: false, autoLockMinutes: 0, keyringCount: 0, wrongAttempts: 0, lockedOutUntilMs: 0, hint: '' } as never,
    });
  });

  it('evaluates extension macro chips and renders resolved, loading, error, off, pending, and unknown states', async () => {
    let resolveDelayed: ((val: RpcResult<'macros.expand'>) => void) | undefined;
    const expandMock = vi.fn((source: string) => {
      if (source.includes('nawyki/seria')) {
        return new Promise<RpcResult<'macros.expand'>>((resolve) => {
          resolveDelayed = resolve;
        });
      }
      if (source.includes('nawyki/fail')) {
        return Promise.resolve({
          ok: false,
          expanded: source,
          state: 'error',
          builtIn: true,
          error: 'boom',
        });
      }
      if (source.includes('nawyki/missing')) {
        return Promise.resolve({
          ok: false,
          expanded: source,
          state: 'unknown',
          builtIn: true,
        });
      }
      return Promise.resolve({
        ok: true,
        expanded: 'Seria: 5 dni',
        state: 'ok',
        builtIn: true,
      });
    });
    useAppStore.setState({ expandMacro: expandMock as never });

    render(
      <InlineMarkdown
        text="{{ext:nawyki/seria Czytanie}} {{ext:nawyki/fail}} {{ext:nawyki/missing}} {{ext:off-ext/x}} {{ext:pending-ext/y}} {{ext:no-such/z}}"
      />,
    );

    const chips = screen.getAllByTestId('macro-chip');
    expect(chips).toHaveLength(6);
    expect(chips[0]).toHaveAttribute('data-state', 'loading');
    expect(chips[3]).toHaveAttribute('data-state', 'off');
    expect(chips[4]).toHaveAttribute('data-state', 'pending');
    expect(chips[5]).toHaveAttribute('data-state', 'unknown');

    await waitFor(() => {
      expect(expandMock).toHaveBeenCalledTimes(3);
    });
    await waitFor(() => {
      const updated = screen.getAllByTestId('macro-chip');
      expect(updated[1]).toHaveAttribute('data-state', 'error');
      expect(updated[2]).toHaveAttribute('data-state', 'unknown');
    });

    await act(async () => {
      resolveDelayed?.({ ok: true, expanded: 'Seria: 3 dni', state: 'ok', builtIn: true });
    });

    await waitFor(() => {
      const resolved = screen.getAllByTestId('macro-chip')[0];
      expect(resolved).toHaveAttribute('data-state', 'resolved');
      expect(resolved).toHaveTextContent('Seria: 3 dni');
      expect(resolved).not.toHaveTextContent('Habits: seria');
    });
  });

  it('keeps first frame non-blocking for 200 macros and enforces per-page cap', async () => {
    const scheduled: Array<() => void> = [];
    let running = 0;
    let peakRunning = 0;
    const scheduler = new ExtMacroScheduler({
      maxPerPage: 200,
      concurrency: 4,
      chunkSize: 8,
      schedule: (cb) => {
        scheduled.push(cb);
      },
    });

    const evalFn = vi.fn(async () => {
      running += 1;
      peakRunning = Math.max(peakRunning, running);
      await Promise.resolve();
      running -= 1;
      return { ok: true, expanded: '42', state: 'ok' };
    });

    for (let i = 0; i < 200; i += 1) {
      const entry = scheduler.request({
        cacheKey: `/v\0note.md\0{{ext:nawyki/m${i}}}`,
        pageKey: '/v\0note.md',
        source: `{{ext:nawyki/m${i}}}`,
        revision: 0,
        run: evalFn,
      });
      expect(entry.state).toBe('loading');
    }
    // 201st distinct macro on the same page hits the cap immediately without running.
    const overflow = scheduler.request({
      cacheKey: '/v\0note.md\0{{ext:nawyki/m200}}',
      pageKey: '/v\0note.md',
      source: '{{ext:nawyki/m200}}',
      revision: 0,
      run: evalFn,
    });
    expect(overflow.state).toBe('error');
    expect(overflow.error).toContain('200');

    // First frame is 100% non-blocking: zero synchronous evaluations!
    expect(evalFn).not.toHaveBeenCalled();
    expect(scheduled.length).toBeGreaterThan(0);

    // Drain all scheduled chunks until queue and in-flight promises finish.
    let guard = 0;
    while ((scheduled.length > 0 || evalFn.mock.calls.length < 200) && guard < 1000) {
      guard += 1;
      const batch = scheduled.splice(0, scheduled.length);
      for (const cb of batch) cb();
      await new Promise((r) => setTimeout(r, 0));
    }
    expect(evalFn).toHaveBeenCalledTimes(200);
    expect(peakRunning).toBeLessThanOrEqual(4);
  });

  it('renders interactive ```view``` blocks instead of hanging on Loading, and handles base error state', async () => {
    const actionMock = vi.fn();
    await bootMockStore(async (method, params, base) => {
      if (method === 'extensions.sandboxRenderView') {
        const p = params as RpcParams<'extensions.sandboxRenderView'>;
        if (p.action) actionMock(p.action);
        return {
          ok: true,
          extensionId: p.extensionId,
          viewId: p.viewId ?? 'dzien',
          title: 'Habits',
          runtime: 'wasm',
          root: {
            type: 'column',
            children: [
              {
                type: 'button',
                label: 'Mark done',
                actionId: 'toggle_habit',
                payload: { habit: 'Spacer' },
              } as unknown as Record<string, unknown>,
            ],
          } as unknown as Record<string, unknown>,
          logs: [],
          durationMs: 1,
        } as RpcResult<'extensions.sandboxRenderView'>;
      }
      return base();
    });
    useAppStore.setState({ extensions: BASE_EXTENSIONS });

    const viewText = '```view\nnawyki/dzien\ndate: 2026-12-30\n```';
    const viewRich = {
      pageId: 'journals/2026-12-30.md',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      diagrams: [],
      charts: [],
      transclusions: [],
      extensionViews: [
        {
          index: 0,
          startLine: 0,
          source: 'nawyki/dzien\ndate: 2026-12-30',
          extensionId: 'nawyki',
          viewId: 'dzien',
          params: { date: '2026-12-30' },
        },
      ],
    };
    const detectedView = detectInlineRichBlock(viewText, viewRich)!;
    expect(detectedView.kind).toBe('extensionView');

    const { rerender } = render(
      <InlineRichBlock
        block={{
          id: 'b1',
          text: viewText,
          indent: 0,
          collapsed: false,
        }}
        detected={detectedView}
        pageId="journals/2026-12-30.md"
        onEditSource={() => {}}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId('inline-ext-view-rendered')).toBeInTheDocument();
    });
    const btn = screen.getByRole('button', { name: 'Mark done' });
    fireEvent.click(btn);
    await waitFor(() => {
      expect(actionMock).toHaveBeenCalledWith('toggle_habit');
    });

    // Unmatched ```base``` after richBlocksLoaded shows error instead of infinite Loading.
    const baseText = '```base\nfilters: []\n```';
    const detectedBase = detectInlineRichBlock(baseText, {
      pageId: 'Dom.md',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      diagrams: [],
      charts: [],
      transclusions: [],
      bases: [],
    })!;
    expect(detectedBase.kind).toBe('base');

    rerender(
      <InlineRichBlock
        block={{
          id: 'b2',
          text: baseText,
          indent: 0,
          collapsed: false,
        }}
        detected={detectedBase}
        pageId="Dom.md"
        onEditSource={() => {}}
      />,
    );
    expect(screen.getByTestId('inline-rich-error-b2')).toBeInTheDocument();
  });

  it('shows extension panel view in Inspector when populated and hides it completely when empty', async () => {
    let returnEmpty = false;
    await bootMockStore(async (method, params, base) => {
      if (method === 'extensions.sandboxRenderView') {
        const p = params as RpcParams<'extensions.sandboxRenderView'>;
        const root: ExtNodeDto = returnEmpty
          ? { type: 'stack', children: [] }
          : { type: 'text', text: 'Spacer poranny', icon: '', tone: '', muted: false };
        return {
          ok: true,
          extensionId: p.extensionId,
          viewId: p.viewId ?? 'dzien',
          title: "The day's habits",
          runtime: 'wasm',
          root: root as unknown as Record<string, unknown>,
          logs: [],
          durationMs: 1,
        } as RpcResult<'extensions.sandboxRenderView'>;
      }
      return base();
    });
    useAppStore.setState({
      extensions: BASE_EXTENSIONS,
      activeDestination: 'journal',
      activePage: null,
    });

    const { rerender } = render(<Inspector />);
    await waitFor(() => {
      expect(screen.getByTestId('inspector-ext-panel-nawyki-dzien')).toBeInTheDocument();
      expect(screen.getByText('Spacer poranny')).toBeInTheDocument();
    });

    // Empty panel must be completely omitted (no dead empty section).
    returnEmpty = true;
    await act(async () => {
      useAppStore.setState((s) => ({ vaultRevision: s.vaultRevision + 1 }));
    });
    rerender(<Inspector />);
    await waitFor(() => {
      expect(screen.queryByTestId('inspector-ext-panel-nawyki-dzien')).toBeNull();
    });
  });
});
