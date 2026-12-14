import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState, useSyncExternalStore, type ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal } from '@/components';
import { translate } from '@/i18n';
import { diagClearLogs, diagGetLogs, type ExtNodeDto, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';
import { ErrorBoundary, ViewErrorBoundary } from './ErrorBoundary';
import { ExtensionViewRenderer } from './ExtensionViewRenderer';
import { OverlayErrorBoundary } from './OverlayErrorBoundary';
import { resetRenderErrorLogForTests } from './renderErrors';
import { RECOVERY_BUILT_IN_TEXTS, RootErrorBoundary } from './RootErrorBoundary';

// An error thrown while React renders is contained where it happened (docs/TAURI.md "When a
// view fails to render"): the root's recovery screen, a view's inline error, a dialog's.

/** A switch tests flip to make `Bomb` throw on its next render, and to let it render again. */
function fuse() {
  let lit = false;
  const listeners = new Set<() => void>();
  return {
    set(next: boolean) {
      lit = next;
      for (const listener of listeners) listener();
    },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    get: () => lit,
  };
}
type Fuse = ReturnType<typeof fuse>;

function Bomb({ fuse: f, children }: { fuse: Fuse; children?: ReactNode }) {
  const lit = useSyncExternalStore(f.subscribe, f.get);
  if (lit) throw new Error('Wybuchło: zażółć gęślą jaźń');
  return <>{children ?? <p data-testid="bomb-ok">działa</p>}</>;
}

/** Stands in for the desktop app: every `invoke` is written down. */
function nativeApp(answer: (command: string) => unknown = () => undefined) {
  const invoke = vi.fn(async (command: unknown, _args?: unknown) => answer(String(command)));
  window.__TAURI_INTERNALS__ = { invoke, transformCallback: vi.fn(() => 0) };
  return invoke;
}

const logged = (invoke: ReturnType<typeof nativeApp>) =>
  invoke.mock.calls
    .filter(([command]) => command === 'diag_log_event')
    .map(([, args]) => (args as { request: { category: string; level: string; message: string } }).request);

let consoleError: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  resetRenderErrorLogForTests();
  // React prints every caught error; the tests assert what the app does with it.
  consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  useAppStore.setState({ ready: true, language: 'pl' });
});

afterEach(() => {
  consoleError.mockRestore();
  vi.unstubAllGlobals();
  delete window.__TAURI_INTERNALS__;
});

describe('the root boundary', () => {
  it.each<UiLanguage>(['pl', 'en', 'de'])(
    'shows the recovery screen in the notebook language (%s)',
    (language) => {
      useAppStore.setState({ ready: true, language });
      const f = fuse();
      f.set(true);
      render(
        <RootErrorBoundary>
          <Bomb fuse={f} />
        </RootErrorBoundary>,
      );
      const screenEl = screen.getByTestId('recovery-screen');
      expect(screenEl).toHaveAttribute('role', 'alert');
      expect(screenEl).toHaveAttribute('lang', language);
      expect(within(screenEl).getByRole('heading')).toHaveTextContent(
        translate(language, 'renderErrorRootTitle'),
      );
      expect(screenEl).toHaveTextContent(translate(language, 'renderErrorRootBody'));
      expect(screen.getByTestId('recovery-message')).toHaveTextContent(
        'Error: Wybuchło: zażółć gęślą jaźń',
      );
      expect(screen.getByTestId('recovery-reload')).toHaveTextContent(
        translate(language, 'renderErrorReload'),
      );
      expect(screen.getByTestId('recovery-copy')).toHaveTextContent(
        translate(language, 'renderErrorCopyDetails'),
      );
      expect(screen.queryByTestId('bomb-ok')).toBeNull();
    },
  );

  it('says the same in each language as the dictionaries do', () => {
    expect(translate('pl', 'renderErrorRootTitle')).toBe('Brulion napotkał błąd');
    expect(translate('en', 'renderErrorReload')).toBe('Reload');
    expect(translate('de', 'renderErrorCopyDetails')).toBe('Details kopieren');
    for (const language of ['pl', 'en', 'de'] as const) {
      for (const [key, text] of Object.entries(RECOVERY_BUILT_IN_TEXTS[language])) {
        expect(text, `${language}.${key}`).toBe(
          translate(language, key as keyof (typeof RECOVERY_BUILT_IN_TEXTS)['pl']),
        );
      }
    }
  });

  it('writes the error into the event log through diag_log_event, once', async () => {
    const invoke = nativeApp();
    const f = fuse();
    render(
      <RootErrorBoundary>
        <Bomb fuse={f} />
      </RootErrorBoundary>,
    );
    expect(logged(invoke)).toEqual([]);
    act(() => f.set(true));
    await screen.findByTestId('recovery-screen');
    const lines = logged(invoke);
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({ category: 'app', level: 'error' });
    expect(lines[0]!.message).toContain(
      'render error (caught) in root: Error: Wybuchło: zażółć gęślą jaźń',
    );
    expect(lines[0]!.message).toContain('components:');
    expect(lines[0]!.message).toContain('Bomb');
    expect(lines[0]!.message).not.toContain('\n');
  });

  it('shows the recovery screen also when the log cannot be written', async () => {
    const invoke = nativeApp((command) => {
      if (command === 'diag_log_event') throw new Error('the log is gone');
      return undefined;
    });
    const f = fuse();
    f.set(true);
    render(
      <RootErrorBoundary>
        <Bomb fuse={f} />
      </RootErrorBoundary>,
    );
    expect(screen.getByTestId('recovery-screen')).toBeInTheDocument();
    await waitFor(() => expect(logged(invoke)).toHaveLength(1));
    // Nothing was thrown on: the screen stays, its buttons answer.
    await act(async () => {});
    expect(screen.getByTestId('recovery-reload')).toBeEnabled();
  });

  it('keeps the error in the browser build\'s own log where there is no native app', async () => {
    await diagClearLogs();
    const f = fuse();
    f.set(true);
    render(
      <RootErrorBoundary>
        <Bomb fuse={f} />
      </RootErrorBoundary>,
    );
    const snapshot = await diagGetLogs();
    const lines = snapshot.entries.filter((entry) => entry.message.startsWith('render error'));
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({ level: 'error', group: 'app' });
  });

  it('copies the details: where, the error, the stack and the components — nothing else', async () => {
    const writeText = vi.fn(async (_text: string) => {});
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText }, userAgent: 'TestAgent/1' });
    const f = fuse();
    f.set(true);
    render(
      <RootErrorBoundary>
        <Bomb fuse={f} />
      </RootErrorBoundary>,
    );
    fireEvent.click(screen.getByTestId('recovery-copy'));
    await waitFor(() =>
      expect(screen.getByTestId('recovery-copy')).toHaveTextContent('Skopiowano'),
    );
    expect(writeText).toHaveBeenCalledTimes(1);
    const text = writeText.mock.calls[0]![0];
    expect(text).toContain('Brulion — render error');
    expect(text).toContain('Where: root');
    expect(text).toContain('Error: Error: Wybuchło: zażółć gęślą jaźń');
    expect(text).toContain('User agent: TestAgent/1');
    expect(text).toMatch(/Stack:\n/);
    expect(text).toMatch(/Components:\n[\s\S]*Bomb/);
    expect(screen.queryByTestId('recovery-details')).toBeNull();
  });

  it('shows the details to select by hand where the clipboard refuses', async () => {
    vi.stubGlobal('navigator', {
      ...navigator,
      clipboard: { writeText: () => Promise.reject(new Error('NotAllowedError')) },
    });
    const f = fuse();
    f.set(true);
    render(
      <RootErrorBoundary>
        <Bomb fuse={f} />
      </RootErrorBoundary>,
    );
    fireEvent.click(screen.getByTestId('recovery-copy'));
    const details = await screen.findByTestId('recovery-details');
    expect(details).toHaveAccessibleName('Szczegóły błędu');
    expect((details as HTMLTextAreaElement).value).toContain('Where: root');
    expect(screen.getByTestId('recovery-copy')).toHaveTextContent('Kopiuj szczegóły');
  });

  it('has block editors save what is typed as it catches the error, and reloads after the saves', async () => {
    let saved!: () => void;
    const save = new Promise<void>((resolve) => {
      saved = resolve;
    });
    const flushes: FlushActiveEditDetail[] = [];
    const onFlush = (event: Event) => {
      const detail = (event as CustomEvent<FlushActiveEditDetail>).detail;
      flushes.push(detail);
      detail.promises.push(save);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    try {
      const onReload = vi.fn();
      const f = fuse();
      render(
        <RootErrorBoundary onReload={onReload}>
          <Bomb fuse={f} />
        </RootErrorBoundary>,
      );
      expect(flushes).toHaveLength(0);
      act(() => f.set(true));
      expect(screen.getByTestId('recovery-screen')).toBeInTheDocument();
      expect(flushes).toHaveLength(1);

      fireEvent.click(screen.getByTestId('recovery-reload'));
      expect(screen.getByTestId('recovery-reload')).toBeDisabled();
      await act(async () => {});
      // The save is still on its way: the page is not reloaded under it.
      expect(onReload).not.toHaveBeenCalled();
      await act(async () => {
        saved();
        await save;
      });
      await waitFor(() => expect(onReload).toHaveBeenCalledTimes(1));
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    }
  });

  it('reloads without waiting forever for a save that never ends', async () => {
    vi.useFakeTimers();
    const onFlush = (event: Event) => {
      (event as CustomEvent<FlushActiveEditDetail>).detail.promises.push(new Promise(() => {}));
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    try {
      const onReload = vi.fn();
      const f = fuse();
      f.set(true);
      render(
        <RootErrorBoundary onReload={onReload}>
          <Bomb fuse={f} />
        </RootErrorBoundary>,
      );
      fireEvent.click(screen.getByTestId('recovery-reload'));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(999);
      });
      expect(onReload).not.toHaveBeenCalled();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(2);
      });
      expect(onReload).toHaveBeenCalledTimes(1);
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
      vi.useRealTimers();
    }
  });
});

describe('a view\'s boundary', () => {
  function Shell({ f, language = 'pl' }: { f: Fuse; language?: UiLanguage }) {
    const [count, setCount] = useState(0);
    useAppStore.setState({ language });
    return (
      <div>
        <button type="button" data-testid="sibling" onClick={() => setCount((n) => n + 1)}>
          obok {count}
        </button>
        <ViewErrorBoundary scope="view" name="tasks">
          <Bomb fuse={f} />
        </ViewErrorBoundary>
      </div>
    );
  }

  it('shows the inline error in place while what is beside it keeps working, and recovers on "Try again"', async () => {
    const invoke = nativeApp();
    const f = fuse();
    render(<Shell f={f} />);
    expect(screen.getByTestId('bomb-ok')).toBeInTheDocument();

    act(() => f.set(true));
    const panel = screen.getByTestId('render-error');
    expect(panel).toHaveAttribute('role', 'alert');
    expect(panel).toHaveAttribute('data-error-scope', 'view:tasks');
    expect(panel).toHaveTextContent('Nie udało się pokazać tego widoku');
    expect(panel).toHaveTextContent('Reszta Brulionu działa dalej, a to, co wpisano, jest zapisane.');
    expect(screen.getByTestId('render-error-message')).toHaveTextContent(
      'Error: Wybuchło: zażółć gęślą jaźń',
    );
    expect(logged(invoke).map((line) => line.message.split(' || ')[0])).toEqual([
      'render error (caught) in view:tasks: Error: Wybuchło: zażółć gęślą jaźń',
    ]);

    // The rest of the window is as it was.
    fireEvent.click(screen.getByTestId('sibling'));
    expect(screen.getByTestId('sibling')).toHaveTextContent('obok 1');
    expect(screen.getByTestId('render-error')).toBeInTheDocument();

    // Still failing: "Try again" shows the error again, and the log is not filled with repeats.
    fireEvent.click(screen.getByTestId('render-error-retry'));
    expect(screen.getByTestId('render-error')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('render-error-retry'));
    expect(logged(invoke)).toHaveLength(1);

    // The fault is gone: "Try again" brings the view back.
    f.set(false);
    fireEvent.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }));
    expect(screen.getByTestId('bomb-ok')).toBeInTheDocument();
    expect(screen.queryByTestId('render-error')).toBeNull();
    expect(screen.getByTestId('sibling')).toHaveTextContent('obok 1');
  });

  it.each<[UiLanguage, string, string]>([
    ['en', 'This view could not be shown', 'Try again'],
    ['de', 'Diese Ansicht konnte nicht angezeigt werden', 'Erneut versuchen'],
  ])('speaks the notebook language (%s)', (language, title, retry) => {
    const f = fuse();
    f.set(true);
    render(<Shell f={f} language={language} />);
    expect(screen.getByTestId('render-error')).toHaveTextContent(title);
    expect(screen.getByTestId('render-error-retry')).toHaveTextContent(retry);
  });

  it('renders the content anew when the user goes elsewhere (resetKey)', () => {
    const f = fuse();
    f.set(true);
    const { rerender } = render(
      <ViewErrorBoundary scope="view" name="tasks" resetKey="tasks">
        <Bomb fuse={f} />
      </ViewErrorBoundary>,
    );
    expect(screen.getByTestId('render-error')).toBeInTheDocument();
    f.set(false);
    // The same place: nothing is retried by itself.
    rerender(
      <ViewErrorBoundary scope="view" name="tasks" resetKey="tasks">
        <Bomb fuse={f} />
      </ViewErrorBoundary>,
    );
    expect(screen.getByTestId('render-error')).toBeInTheDocument();
    rerender(
      <ViewErrorBoundary scope="view" name="journal" resetKey="journal">
        <Bomb fuse={f} />
      </ViewErrorBoundary>,
    );
    expect(screen.queryByTestId('render-error')).toBeNull();
    expect(screen.getByTestId('bomb-ok')).toBeInTheDocument();
  });

  it('keeps a side panel\'s frame and offers the other way out it was given', () => {
    const f = fuse();
    f.set(true);
    const useBuiltin = vi.fn();
    const { container } = render(
      <ViewErrorBoundary
        scope="inspector"
        layout="panel"
        frame="shell-inspector"
        action={{ label: 'Użyj wbudowanego widoku', onClick: useBuiltin, testId: 'use-builtin' }}
      >
        <Bomb fuse={f} />
      </ViewErrorBoundary>,
    );
    const frame = container.querySelector('.shell-inspector');
    expect(frame).not.toBeNull();
    expect(within(frame as HTMLElement).getByTestId('render-error')).toHaveTextContent(
      'Nie udało się pokazać tego panelu',
    );
    fireEvent.click(screen.getByTestId('use-builtin'));
    expect(useBuiltin).toHaveBeenCalledTimes(1);
  });

  it('catches what is thrown that is no Error', () => {
    const invoke = nativeApp();
    function Thrower(): ReactNode {
      // oxlint-disable-next-line no-throw-literal
      throw 'sam tekst';
    }
    render(
      <ViewErrorBoundary scope="view" name="odd">
        <Thrower />
      </ViewErrorBoundary>,
    );
    expect(screen.getByTestId('render-error-message')).toHaveTextContent('Error: sam tekst');
    expect(logged(invoke)[0]!.message.split(' || ')[0]).toBe(
      'render error (caught) in view:odd: Error: sam tekst',
    );
  });
});

describe('a dialog\'s boundary', () => {
  it('shows the error inside the dialog\'s frame, which still closes', () => {
    const f = fuse();
    const onClose = vi.fn();
    render(
      <Modal open onClose={onClose} ariaLabel="Skróty klawiszowe">
        <Bomb fuse={f}>
          <p data-testid="dialog-content">treść okna</p>
        </Bomb>
      </Modal>,
    );
    const dialog = screen.getByRole('dialog', { name: 'Skróty klawiszowe' });
    expect(within(dialog).getByTestId('dialog-content')).toBeInTheDocument();

    act(() => f.set(true));
    const panel = within(dialog).getByTestId('render-error');
    expect(panel).toHaveTextContent('Nie udało się pokazać tego okna');
    expect(panel).toHaveAttribute('data-error-scope', 'dialog:Skróty klawiszowe');

    f.set(false);
    fireEvent.click(within(dialog).getByTestId('render-error-retry'));
    expect(within(dialog).getByTestId('dialog-content')).toBeInTheDocument();

    act(() => f.set(true));
    fireEvent.click(within(dialog).getByTestId('render-error-close'));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('replaces a dialog that cannot render at all by one saying so, and closing clears its flag', () => {
    const f = fuse();
    function Harness() {
      const [open, setOpen] = useState(true);
      return (
        <>
          <button type="button" data-testid="open" onClick={() => setOpen(true)}>
            otwórz
          </button>
          <OverlayErrorBoundary name="shortcuts" open={open} onClose={() => setOpen(false)}>
            {open ? (
              <Bomb fuse={f}>
                <div role="dialog" aria-label="Skróty" data-testid="real-dialog" />
              </Bomb>
            ) : null}
          </OverlayErrorBoundary>
        </>
      );
    }
    f.set(true);
    render(<Harness />);
    const failure = screen.getByRole('alertdialog', { name: 'Nie udało się pokazać tego okna' });
    expect(within(failure).getByTestId('render-error')).toHaveAttribute(
      'data-error-scope',
      'overlay:shortcuts',
    );
    // Beside the failed dialog the window answers.
    expect(screen.getByTestId('open')).toBeInTheDocument();

    fireEvent.click(within(failure).getByTestId('render-error-close'));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.queryByTestId('real-dialog')).toBeNull();

    // Asked for again once the fault is gone, it is rendered afresh.
    f.set(false);
    fireEvent.click(screen.getByTestId('open'));
    expect(screen.getByTestId('real-dialog')).toBeInTheDocument();
  });

  it('offers "Try again" alone where there is nothing behind the dialog to close to', () => {
    const f = fuse();
    f.set(true);
    render(
      <OverlayErrorBoundary name="intro" open>
        <Bomb fuse={f} />
      </OverlayErrorBoundary>,
    );
    const failure = screen.getByRole('alertdialog');
    expect(within(failure).queryByTestId('render-error-close')).toBeNull();
    f.set(false);
    fireEvent.click(within(failure).getByTestId('render-error-retry'));
    expect(screen.getByTestId('bomb-ok')).toBeInTheDocument();
  });
});

describe('an extension view\'s boundary', () => {
  it('shows the inline error for a tree that cannot be drawn and tries the next tree anew', () => {
    // A tree is the extension's to get wrong; this one fails as soon as it is read.
    const broken = {
      get type(): string {
        throw new Error('drzewo rozszerzenia');
      },
    } as unknown as ExtNodeDto;
    const good: ExtNodeDto = { type: 'text', text: 'dobre drzewo: żółw' } as ExtNodeDto;
    const handlers = {
      onAction: vi.fn(),
      onOpenView: vi.fn(),
      onRunCommand: vi.fn(),
      onOpenPage: vi.fn(),
    };
    const { rerender } = render(
      <ExtensionViewRenderer node={broken} activeViewId="main" {...handlers} />,
    );
    const panel = screen.getByTestId('render-error');
    expect(panel).toHaveAttribute('data-error-scope', 'extension-view:main');
    expect(screen.getByTestId('render-error-message')).toHaveTextContent(
      'Error: drzewo rozszerzenia',
    );
    rerender(<ExtensionViewRenderer node={good} activeViewId="main" {...handlers} />);
    expect(screen.queryByTestId('render-error')).toBeNull();
    expect(screen.getByText('dobre drzewo: żółw')).toBeInTheDocument();
  });
});

describe('the boundary itself', () => {
  it('passes through what renders', () => {
    render(
      <ErrorBoundary scope="x" fallback={() => <p>fallback</p>}>
        <p>ok</p>
      </ErrorBoundary>,
    );
    expect(screen.getByText('ok')).toBeInTheDocument();
    expect(screen.queryByText('fallback')).toBeNull();
  });
});
