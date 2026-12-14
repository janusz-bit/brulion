import { act, screen, waitFor } from '@testing-library/react';
import { Component, type ReactNode } from 'react';
import { createRoot, type Root, type RootOptions } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { startApp } from '@/boot';
import { BrulionClient, createMockTransport, diagClearLogs, diagGetLogs } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { FLUSH_ACTIVE_EDIT_EVENT, flushActiveEdits, settleWithin } from './draftFlush';
import {
  describeError,
  formatRenderErrorDetails,
  recordRenderError,
  renderErrorRootOptions,
  resetRenderErrorLogForTests,
} from './renderErrors';
import { clearInjectedRenderFaults, setInjectedRenderFault } from './renderFaults';
import { RootErrorBoundary } from './RootErrorBoundary';

// `createRoot`'s hooks (`onCaughtError`, `onUncaughtError`) write render errors into the event
// log — once each, however many places heard of the error, and without ever throwing.

function nativeApp(answer: (command: string) => unknown = () => undefined) {
  const invoke = vi.fn(async (command: unknown, _args?: unknown) => answer(String(command)));
  window.__TAURI_INTERNALS__ = { invoke, transformCallback: vi.fn(() => 0) };
  return invoke;
}

const logged = (invoke: ReturnType<typeof nativeApp>) =>
  invoke.mock.calls
    .filter(([command]) => command === 'diag_log_event')
    .map(([, args]) => (args as { request: { level: string; message: string } }).request.message);

function Bomb(): ReactNode {
  throw new Error('Wybuchło przy rysowaniu: żółć');
}

const mounted: Array<{ el: HTMLElement; root: Root }> = [];

function mount(options: RootOptions) {
  const el = document.createElement('div');
  document.body.append(el);
  const root = createRoot(el, options);
  mounted.push({ el, root });
  return { el, root };
}

/**
 * Renders as the app does, outside React's `act`: inside it (tests only) React hands an uncaught
 * error back to the test instead of calling the root's `onUncaughtError`.
 */
async function outsideAct(run: () => void, until: () => void): Promise<void> {
  const scope = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
  const before = scope.IS_REACT_ACT_ENVIRONMENT;
  scope.IS_REACT_ACT_ENVIRONMENT = false;
  try {
    run();
    await waitFor(until);
  } finally {
    scope.IS_REACT_ACT_ENVIRONMENT = before;
  }
}

let consoleError: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  resetRenderErrorLogForTests();
  consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  useAppStore.setState({ ready: true, language: 'pl' });
});

afterEach(() => {
  for (const { el, root } of mounted.splice(0)) {
    act(() => {
      try {
        root.unmount();
      } catch {
        // Unmounted by the test.
      }
    });
    el.remove();
  }
  consoleError.mockRestore();
  vi.useRealTimers();
  delete window.__TAURI_INTERNALS__;
});

describe("createRoot's render error hooks", () => {
  it('log an error a boundary caught once, under the boundary\'s name', async () => {
    const invoke = nativeApp();
    const { root } = mount(renderErrorRootOptions());
    await act(async () => {
      root.render(
        <RootErrorBoundary>
          <Bomb />
        </RootErrorBoundary>,
      );
    });
    expect(screen.getByTestId('recovery-screen')).toBeInTheDocument();
    // Both the root's `onCaughtError` and the boundary's `componentDidCatch` heard of it.
    const lines = logged(invoke);
    expect(lines).toHaveLength(1);
    expect(lines[0]).toContain('render error (caught) in root: Error: Wybuchło przy rysowaniu: żółć');
    // The console keeps the line React would have printed.
    expect(consoleError.mock.calls.some(([first]) => first instanceof Error)).toBe(true);
  });

  it('log an error caught by a boundary that is not the app\'s own', async () => {
    class Foreign extends Component<{ children: ReactNode }, { failed: boolean }> {
      override state = { failed: false };
      static getDerivedStateFromError() {
        return { failed: true };
      }
      override render() {
        return this.state.failed ? <p data-testid="foreign">obce</p> : this.props.children;
      }
    }
    const invoke = nativeApp();
    const { root } = mount(renderErrorRootOptions());
    await act(async () => {
      root.render(
        <Foreign>
          <Bomb />
        </Foreign>,
      );
    });
    expect(screen.getByTestId('foreign')).toBeInTheDocument();
    expect(logged(invoke)).toHaveLength(1);
    expect(logged(invoke)[0]).toContain('render error (caught) in boundary: Error: Wybuchło');
  });

  it('log an error nothing caught as uncaught and hand it to the last resort', async () => {
    const invoke = nativeApp();
    const onFatal = vi.fn();
    const { el, root } = mount(renderErrorRootOptions({ onFatal }));
    await outsideAct(
      () => root.render(<Bomb />),
      () => expect(logged(invoke)).toHaveLength(1),
    );
    // React removed the whole tree.
    expect(el).toBeEmptyDOMElement();
    const lines = logged(invoke);
    expect(lines[0]).toContain('render error (uncaught) in root: Error: Wybuchło przy rysowaniu: żółć');
    expect(onFatal).toHaveBeenCalledTimes(1);
    expect(onFatal.mock.calls[0]![0]).toBeInstanceOf(Error);
  });

  it('never throw, whatever the log or the last resort do', async () => {
    nativeApp((command) => {
      if (command === 'diag_log_event') throw new Error('no log');
      return undefined;
    });
    const hooks = renderErrorRootOptions({
      onFatal: () => {
        throw new Error('the last resort failed');
      },
    });
    const info = { componentStack: '\n    at Bomb' };
    expect(() => hooks.onUncaughtError!(new Error('a'), info)).not.toThrow();
    expect(() => hooks.onCaughtError!(new Error('b'), { ...info, errorBoundary: undefined })).not.toThrow();
    expect(() => hooks.onCaughtError!(undefined, {})).not.toThrow();
    await act(async () => {});
  });
});

describe('the event log\'s lines for render errors', () => {
  it('writes one error once, and a repeat of the same failure not again within a few seconds', () => {
    vi.useFakeTimers();
    const invoke = nativeApp();
    const error = new Error('to samo');
    expect(recordRenderError('view:tasks', error, '\n    at Tasks')).toBe(true);
    // The same error object, heard of a second time.
    expect(recordRenderError('view:tasks', error, '\n    at Tasks')).toBe(false);
    // "Try again" failing the same way makes a new error object each time.
    expect(recordRenderError('view:tasks', new Error('to samo'))).toBe(false);
    // Another place, or another error, is another line.
    expect(recordRenderError('inspector', new Error('to samo'))).toBe(true);
    expect(recordRenderError('view:tasks', new Error('co innego'))).toBe(true);
    vi.advanceTimersByTime(5_001);
    expect(recordRenderError('view:tasks', new Error('to samo'))).toBe(true);
    expect(logged(invoke)).toHaveLength(4);
  });

  it('stops after a bounded number of lines in one run', () => {
    const invoke = nativeApp();
    for (let i = 0; i < 80; i += 1) {
      recordRenderError('view:loop', new Error(`błąd ${i}`));
    }
    const lines = logged(invoke);
    expect(lines).toHaveLength(50);
    expect(lines[49]).toContain('further render errors of this run are not logged');
  });

  it('keeps a line short and on one line', () => {
    const invoke = nativeApp();
    const error = new Error('x'.repeat(10_000));
    error.stack = `Error: x\n    at a (file.js:1:1)\n    at b (file.js:2:2)`;
    recordRenderError('view:long', error, '\n    at A\n    at B');
    const [line] = logged(invoke);
    expect(line!.length).toBeLessThanOrEqual(4_000);
    expect(line).not.toContain('\n');
  });

  it('describes whatever was thrown', () => {
    expect(describeError(new TypeError('x is undefined'))).toMatchObject({
      name: 'TypeError',
      message: 'x is undefined',
    });
    expect(describeError('tekst')).toEqual({ name: 'Error', message: 'tekst', stack: '' });
    expect(describeError({ code: 7 })).toEqual({ name: 'Error', message: '{"code":7}', stack: '' });
    expect(describeError(undefined).message).toBe('undefined');
    const loop: Record<string, unknown> = {};
    loop.self = loop;
    expect(describeError(loop).message).toBe('[object Object]');
  });

  it('formats the details for a bug report', () => {
    const error = new TypeError('x is undefined');
    error.stack = 'TypeError: x is undefined\n    at Tasks (tasks.js:1:1)';
    const text = formatRenderErrorDetails({
      scope: 'view:tasks',
      error,
      componentStack: '\n    at Tasks\n    at AppShell',
      context: ['Version: 0.48.0'],
    });
    expect(text).toContain('Where: view:tasks\n');
    expect(text).toContain('Version: 0.48.0\n');
    expect(text).toContain('Error: TypeError: x is undefined\n');
    expect(text).toContain('Stack:\nTypeError: x is undefined\n    at Tasks (tasks.js:1:1)');
    expect(text).toContain('Components:\nat Tasks\n    at AppShell');
  });
});

describe('startApp', () => {
  it('mounts the root with the hooks and puts a plain card where an uncaught error left nothing', async () => {
    const invoke = nativeApp();
    const el = document.createElement('div');
    document.body.append(el);
    let options!: RootOptions;
    let root!: Root;
    try {
      act(() => {
        void startApp(el, {
          initRuntime: () => new Promise(() => {}),
          createRootFn: (container, rootOptions) => {
            options = rootOptions;
            root = createRoot(container, rootOptions);
            return root;
          },
        });
      });
      expect(screen.getByTestId('boot-frame')).toBeInTheDocument();
      expect(options.onCaughtError).toBeTypeOf('function');
      expect(options.onUncaughtError).toBeTypeOf('function');

      // Even the recovery screen failed: React empties the root, and says so.
      await outsideAct(
        () => root.render(<Bomb />),
        () => expect(screen.getByTestId('boot-error')).toBeInTheDocument(),
      );
      expect(logged(invoke).some((line) => line.includes('render error (uncaught) in root'))).toBe(true);
      expect(screen.getByTestId('boot-error')).toHaveTextContent('Wybuchło przy rysowaniu: żółć');
      expect(screen.getByRole('button')).toBeInTheDocument();
    } finally {
      el.remove();
    }
  });
});

describe('startApp with the app mounted', () => {
  afterEach(() => {
    clearInjectedRenderFaults();
  });

  it('shows the recovery screen when the app fails to render, and logs it once', async () => {
    const el = document.createElement('div');
    document.body.append(el);
    let root!: Root;
    try {
      const client = new BrulionClient(createMockTransport());
      await act(async () => {
        await startApp(el, {
          initRuntime: () => Promise.resolve({ client }),
          createRootFn: (container, rootOptions) => {
            root = createRoot(container, rootOptions);
            return root;
          },
        });
      });
      await screen.findByTestId('journal-view');
      await diagClearLogs();

      // The whole app fails to render (the fault the remote control can make).
      act(() => setInjectedRenderFault('root', true));
      expect(screen.getByTestId('recovery-screen')).toHaveTextContent('Brulion napotkał błąd');
      expect(screen.queryByTestId('app-shell')).toBeNull();
      const lines = (await diagGetLogs()).entries.filter((entry) =>
        entry.message.startsWith('render error'),
      );
      expect(lines).toHaveLength(1);
      expect(lines[0]!.message).toContain('render error (caught) in root:');
    } finally {
      act(() => root?.unmount());
      el.remove();
      useAppStore.getState().dispose();
    }
  });
});

describe('flushActiveEdits', () => {
  it('tells every listening editor to save now and returns the saves started', async () => {
    const save = Promise.resolve('saved');
    const onFlush = (event: Event) => {
      (event as CustomEvent<{ promises: Promise<unknown>[] }>).detail.promises.push(save);
    };
    expect(flushActiveEdits()).toEqual([]);
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    try {
      const saves = flushActiveEdits();
      expect(saves).toEqual([save]);
      await expect(settleWithin(saves, 50)).resolves.toBeUndefined();
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    }
  });

  it('does not wait longer than asked for saves that hang', async () => {
    vi.useFakeTimers();
    let done = false;
    void settleWithin([new Promise(() => {})], 500).then(() => {
      done = true;
    });
    await vi.advanceTimersByTimeAsync(499);
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(2);
    expect(done).toBe(true);
  });
});
