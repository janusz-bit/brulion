import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type ExtensionAppOverlayDto,
  type ExtensionSummary,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useFileMentions } from '@/views/m10a/code/useFileMentions';
import {
  ExtensionChainSlot,
  ExtensionKeyedSlot,
  ExtensionWrapSlot,
} from './ExtensionSlotHost';
import type { SlotDecoratorEntry } from './slotResolver';

type RenderHandler = (params: {
  extensionId: string;
  viewId: string;
  payload?: Record<string, unknown>;
}) => Promise<Record<string, unknown>> | Record<string, unknown>;

let renderHandler: RenderHandler = () => ({
  ok: true,
  extensionId: 'wasm:smoke',
  viewId: 'main',
  title: 'Smoke',
  root: { type: 'text', text: 'default', icon: '', tone: '', muted: false },
  logs: [],
  durationMs: 1,
});

function createTestTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'extensions.sandboxRenderView') {
        const res = await renderHandler(
          params as unknown as {
            extensionId: string;
            viewId: string;
            payload?: Record<string, unknown>;
          },
        );
        return res as unknown as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

function makeExt(id: string, extra: Partial<ExtensionSummary> = {}): ExtensionSummary {
  return {
    id,
    name: id,
    description: '',
    enabled: true,
    builtIn: false,
    trusted: true,
    commands: [],
    ...extra,
  };
}

function makeDecorator(overrides: Partial<SlotDecoratorEntry> = {}): SlotDecoratorEntry {
  return {
    extension: 'wasm:smoke',
    extensionTitle: 'Smoke Plugin',
    generation: 3,
    id: 'footer-wrap',
    slot: 'page.footer',
    cardinality: 'wrap',
    priority: 10,
    order: 100,
    entryKey: '',
    view: 'footer_wrap',
    params: {},
    ...overrides,
  };
}

async function setupStore(
  decorators: SlotDecoratorEntry[],
  options: { restrictedMode?: boolean; extensions?: ExtensionSummary[] } = {},
) {
  await act(async () => {
    await useAppStore.getState().bootstrap(new BrulionClient(createTestTransport()));
  });
  const baseOverlay: ExtensionAppOverlayDto & { decorators?: SlotDecoratorEntry[] } = {
    commands: [],
    contributions: [],
    destinations: [],
    inputRules: [],
    live: [],
    replaced: [],
    revision: 2,
    tagStyles: [],
    themeVars: {},
    viewReplacements: [],
    decorators,
  };
  act(() => {
    useAppStore.setState((s) => ({
      restrictedMode: options.restrictedMode ?? false,
      extensions: [
        ...s.extensions.filter((e) => !e.id.startsWith('wasm:')),
        ...(options.extensions ?? [
          makeExt('wasm:smoke'),
          makeExt('wasm:outer'),
          makeExt('wasm:inner'),
          makeExt('wasm:p1'),
          makeExt('wasm:p2'),
          makeExt('wasm:p3'),
          makeExt('wasm:p4'),
          makeExt('wasm:p5'),
          makeExt('wasm:p6'),
        ]),
      ],
      extensionOverlay: baseOverlay as ExtensionAppOverlayDto,
    }));
  });
}

describe('ExtensionSlotHost — wrap, keyed, chain, trap/timeout fallback, and CSP safety', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('passes through built-in content with zero wrapper DOM when no decorator matches', async () => {
    await setupStore([]);
    const { container } = render(
      <ExtensionWrapSlot slot="page.footer">
        <footer data-testid="builtin-footer">Built-in footer</footer>
      </ExtensionWrapSlot>,
    );
    expect(screen.getByTestId('builtin-footer')).toBeInTheDocument();
    expect(container.querySelector('[data-plugin]')).toBeNull();
    expect(container.querySelector('[data-slot]')).toBeNull();
  });

  it('wraps built-in content via builtinSlot, emits data-slot/data-plugin/data-plugin-gen, and handles Polish UTF-8', async () => {
    renderHandler = ({ extensionId, viewId }) => ({
      ok: true,
      extensionId,
      viewId,
      title: 'Footer Wrap',
      generation: 7,
      root: {
        type: 'stack',
        children: [
          { type: 'text', text: 'Podsumowanie: zażółć gęślą jaźń', icon: '', tone: 'accent', muted: false },
          { type: 'builtinSlot', slot: 'page.footer' },
        ],
      },
      logs: [],
      durationMs: 1,
    });

    await setupStore([makeDecorator({ generation: 7 })]);
    render(
      <ExtensionWrapSlot slot="page.footer" params={{ page: 'Notatka.md' }}>
        <footer data-testid="builtin-footer">Built-in stats</footer>
      </ExtensionWrapSlot>,
    );

    const wrap = await screen.findByTestId('ext-wrap-page.footer-footer-wrap');
    expect(wrap).toHaveAttribute('data-slot', 'page.footer');
    expect(wrap).toHaveAttribute('data-plugin', 'wasm:smoke');
    expect(wrap).toHaveAttribute('data-plugin-gen', '7');
    expect(wrap).toHaveAttribute('data-wrap-depth', '0');
    expect(screen.getByText('Podsumowanie: zażółć gęślą jaźń')).toBeInTheDocument();
    expect(screen.getByTestId('ext-builtin-slot-page.footer')).toBeInTheDocument();
    expect(screen.getByTestId('builtin-footer')).toBeInTheDocument();
  });

  it('nests up to MAX_WRAP_DEPTH = 4 decorators outer-to-inner and cuts off depth 5+', async () => {
    const called: string[] = [];
    renderHandler = ({ extensionId, viewId }) => {
      called.push(extensionId);
      return {
        ok: true,
        extensionId,
        viewId,
        title: extensionId,
        root: {
          type: 'stack',
          children: [
            { type: 'text', text: `Layer ${extensionId}`, icon: '', tone: '', muted: false },
            { type: 'builtinSlot', slot: 'page.footer' },
          ],
        },
        logs: [],
        durationMs: 1,
      };
    };

    const sixDecorators = [1, 2, 3, 4, 5, 6].map((n) =>
      makeDecorator({
        extension: `wasm:p${n}`,
        id: `d${n}`,
        view: `v${n}`,
        priority: 100 - n,
        generation: n,
      }),
    );
    await setupStore(sixDecorators);

    render(
      <ExtensionWrapSlot slot="page.footer">
        <div data-testid="core-builtin">Core Built-in</div>
      </ExtensionWrapSlot>,
    );

    await screen.findByText('Layer wasm:p4');
    expect(screen.getByText('Layer wasm:p1')).toBeInTheDocument();
    expect(screen.getByText('Layer wasm:p2')).toBeInTheDocument();
    expect(screen.getByText('Layer wasm:p3')).toBeInTheDocument();
    expect(screen.getByText('Layer wasm:p4')).toBeInTheDocument();
    expect(screen.queryByText('Layer wasm:p5')).toBeNull();
    expect(screen.queryByText('Layer wasm:p6')).toBeNull();
    expect(screen.getByTestId('core-builtin')).toBeInTheDocument();
    expect(called).not.toContain('wasm:p5');
    expect(called).not.toContain('wasm:p6');
  });

  it('falls back to unwrapped BuiltIn when a decorator traps or returns an error', async () => {
    renderHandler = () => ({
      ok: false,
      extensionId: 'wasm:smoke',
      viewId: 'footer_wrap',
      title: 'Broken',
      error: 'wasm trap: unreachable executed',
      root: null,
      logs: [],
      durationMs: 1,
    });

    await setupStore([makeDecorator()]);
    render(
      <ExtensionWrapSlot slot="page.footer">
        <footer data-testid="builtin-footer">Safe Built-in Footer</footer>
      </ExtensionWrapSlot>,
    );

    await waitFor(() => {
      expect(screen.getByTestId('builtin-footer')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('ext-wrap-page.footer-footer-wrap')).toBeNull();
  });

  it('falls back to unwrapped BuiltIn when a decorator times out', async () => {
    renderHandler = () =>
      new Promise(() => {
        // Intentionally never resolves to simulate hung WASM/RPC call.
      });

    await setupStore([makeDecorator()]);
    render(
      <ExtensionWrapSlot slot="page.footer" timeoutMs={30}>
        <footer data-testid="builtin-footer">Built-in survives timeout</footer>
      </ExtensionWrapSlot>,
    );

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 60));
    });

    expect(screen.getByTestId('builtin-footer')).toBeInTheDocument();
    expect(screen.queryByTestId('ext-wrap-page.footer-footer-wrap')).toBeNull();
  });

  it('suppresses non-built-in decorators in Restricted Mode and never wraps protected settings/extensions', async () => {
    renderHandler = ({ extensionId, viewId }) => ({
      ok: true,
      extensionId,
      viewId,
      title: 'Should not show',
      root: { type: 'text', text: 'Injected Banner', icon: '', tone: '', muted: false },
      logs: [],
      durationMs: 1,
    });

    await setupStore(
      [
        makeDecorator({ slot: 'page.footer', id: 'f1' }),
        makeDecorator({ slot: 'settings', id: 's1' }),
        makeDecorator({ slot: 'extensions', id: 'e1' }),
      ],
      { restrictedMode: true },
    );

    const { rerender } = render(
      <ExtensionWrapSlot slot="page.footer">
        <div data-testid="builtin-content">Built-in</div>
      </ExtensionWrapSlot>,
    );
    expect(screen.getByTestId('builtin-content')).toBeInTheDocument();
    expect(screen.queryByText('Injected Banner')).toBeNull();

    // Even with Restricted Mode OFF, settings & extensions are hard-protected.
    act(() => useAppStore.setState({ restrictedMode: false }));
    rerender(
      <>
        <ExtensionWrapSlot slot="settings">
          <div data-testid="settings-builtin">Settings</div>
        </ExtensionWrapSlot>
        <ExtensionWrapSlot slot="extensions">
          <div data-testid="extensions-builtin">Extensions</div>
        </ExtensionWrapSlot>
      </>,
    );
    expect(screen.getByTestId('settings-builtin')).toBeInTheDocument();
    expect(screen.getByTestId('extensions-builtin')).toBeInTheDocument();
    expect(screen.queryByText('Injected Banner')).toBeNull();
  });

  it('renders ExtensionKeyedSlot for exact entryKey and wildcard * with CSP-safe DOM (zero <style>/<script>)', async () => {
    renderHandler = ({ extensionId, viewId, payload }) => ({
      ok: true,
      extensionId,
      viewId,
      title: 'Block Renderer',
      generation: 5,
      root: {
        type: 'stack',
        children: [
          { type: 'badge', label: `Custom ${String(payload?.lang ?? '')}`, tone: 'accent' },
          // Malicious / unsupported raw style & script nodes must never produce DOM <style>/<script>.
          { type: 'style', text: 'body { display: none !important; }' },
          { type: 'script', text: 'window.__pwned = true;' },
        ],
      },
      logs: [],
      durationMs: 1,
    });

    await setupStore([
      makeDecorator({
        slot: 'note.blockRenderer',
        cardinality: 'keyed',
        entryKey: 'smoke-card',
        id: 'smoke-renderer',
        view: 'block_view',
        generation: 5,
      }),
    ]);

    const { container } = render(
      <ExtensionKeyedSlot
        slot="note.blockRenderer"
        entryKey="smoke-card"
        params={{ lang: 'smoke-card', code: 'hello' }}
        fallback={<pre data-testid="fallback-code">hello</pre>}
      />,
    );

    const host = await screen.findByTestId('ext-keyed-note.blockRenderer-smoke-renderer');
    expect(host).toHaveAttribute('data-slot', 'note.blockRenderer');
    expect(host).toHaveAttribute('data-plugin', 'wasm:smoke');
    expect(host).toHaveAttribute('data-plugin-gen', '5');
    expect(host).toHaveAttribute('data-entry-key', 'smoke-card');
    expect(screen.getByText('Custom smoke-card')).toBeInTheDocument();
    expect(container.querySelector('style')).toBeNull();
    expect(container.querySelector('script')).toBeNull();
  });

  it('evaluates ExtensionChainSlot in priority order and falls over from trapping first candidate to second', async () => {
    renderHandler = ({ extensionId, viewId }) => {
      if (extensionId === 'wasm:outer') {
        return {
          ok: false,
          extensionId,
          viewId,
          title: 'Fail',
          error: 'trap in high priority chain handler',
          root: null,
          logs: [],
          durationMs: 1,
        };
      }
      return {
        ok: true,
        extensionId,
        viewId,
        title: 'Fallback Handler',
        generation: 2,
        root: { type: 'text', text: 'Chain winner from inner', icon: '', tone: '', muted: false },
        logs: [],
        durationMs: 1,
      };
    };

    await setupStore([
      makeDecorator({
        slot: 'search.quickAction',
        cardinality: 'chain',
        extension: 'wasm:outer',
        id: 'first',
        priority: 50,
        view: 'v_fail',
      }),
      makeDecorator({
        slot: 'search.quickAction',
        cardinality: 'chain',
        extension: 'wasm:inner',
        id: 'second',
        priority: 10,
        view: 'v_ok',
        generation: 2,
      }),
    ]);

    render(
      <ExtensionChainSlot
        slot="search.quickAction"
        fallback={<div data-testid="chain-fallback">Default</div>}
      />,
    );

    const winner = await screen.findByTestId('ext-chain-search.quickAction-second');
    expect(winner).toHaveAttribute('data-slot', 'search.quickAction');
    expect(winner).toHaveAttribute('data-plugin', 'wasm:inner');
    expect(winner).toHaveAttribute('data-plugin-gen', '2');
    expect(screen.getByText('Chain winner from inner')).toBeInTheDocument();
  });

  it('resolves agents.mentionProvider in Notes mode (projectId="") and hides it in Restricted Mode', async () => {
    await setupStore([
      makeDecorator({
        slot: 'agents.mentionProvider',
        cardinality: 'keyed',
        entryKey: '*',
        extension: 'wasm:smoke',
        id: 'smoke-mentions',
        generation: 4,
        view: '',
        params: {
          items: [
            { label: 'Smoke Żółw', insert: 'smoke:zolw', detail: 'Smoke Provider' },
          ],
        },
      }),
    ]);

    function Harness() {
      const ref = useRef<HTMLTextAreaElement | null>(null);
      const [draft, setDraft] = useState('');
      const mentions = useFileMentions({
        projectId: '',
        fieldRef: ref,
        draft,
        setDraft,
      });
      return (
        <div>
          <textarea
            ref={ref}
            data-testid="mention-input"
            value={draft}
            onChange={(e) => {
              setDraft(e.target.value);
              mentions.track(e.currentTarget);
            }}
            onKeyDown={(e) => {
              mentions.handleKeyDown(e);
            }}
            {...mentions.fieldProps}
          />
          {mentions.list}
        </div>
      );
    }

    render(<Harness />);
    const input = screen.getByTestId('mention-input') as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: '@sm', selectionStart: 3, selectionEnd: 3 } });

    const option = await screen.findByTestId('agents-mention-plugin-wasm:smoke-0');
    expect(option).toHaveAttribute('data-slot', 'agents.mentionProvider');
    expect(option).toHaveAttribute('data-plugin', 'wasm:smoke');
    expect(option).toHaveAttribute('data-plugin-gen', '4');
    expect(option).toHaveTextContent('Smoke Żółw');

    fireEvent.click(option);
    expect(input.value).toBe('@smoke:zolw ');

    // Restricted Mode suppresses plugin mention provider.
    act(() => useAppStore.setState({ restrictedMode: true }));
    fireEvent.change(input, { target: { value: '@sm', selectionStart: 3, selectionEnd: 3 } });
    expect(screen.queryByTestId('agents-mention-plugin-wasm:smoke-0')).toBeNull();
  });
});
