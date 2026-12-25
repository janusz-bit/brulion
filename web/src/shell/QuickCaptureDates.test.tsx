import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  RpcCallError,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

// Quick capture reads a date written into the line ("In a quick capture it is enough to write
// the date in the text", the guide's "Reminders and alarms"): the shell makes it a task with a
// reminder or a due date (`journal.capture`), the window says what it became.

/** The mock notebook, with every call written down. */
function recordingClient() {
  const base = createMockTransport();
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), calls, base };
}

async function openCapture(text: string) {
  const server = recordingClient();
  render(<App client={server.client} />);
  await screen.findByTestId('app-shell');
  useAppStore.getState().openQuickCapture(text);
  await screen.findByTestId('quick-capture');
  return server;
}

const toastTexts = () => useAppStore.getState().toasts.map((toast) => toast.message);

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
});

afterEach(() => {
  useAppStore.getState().dispose();
  window.localStorage.clear();
});

describe('quick capture reads the date written into the line', () => {
  it('saves a line with a day and a time as a task with a reminder, and says so', async () => {
    const { calls, base } = await openCapture('Kupić chleb żytni jutro o 18');
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('quick-capture')).not.toBeInTheDocument());

    // The shell reads the line: the window does not append it as a block of its own.
    expect(calls.filter((call) => call.method === 'journal.capture')).toEqual([
      { method: 'journal.capture', params: { text: 'Kupić chleb żytni jutro o 18' } },
    ]);
    expect(
      calls.some(
        (call) =>
          call.method === 'editor.command' &&
          (call.params as RpcParams<'editor.command'>).command.type === 'appendBlock' &&
          call.params !== undefined &&
          JSON.stringify(call.params).includes('jutro o 18'),
      ),
    ).toBe(false);

    const journal = await base.call('page.read', { pageId: 'journal-2026-12-07' });
    const captured = journal.blocks.at(-1)!;
    expect(captured.text).toBe('Kupić chleb żytni ⏰ 2026-12-08 18:00');
    expect(captured.isTask).toBe(true);
    expect(toastTexts()).toContain('Zadanie z przypomnieniem: wt., 8 gru, 18:00');
  }, 20_000);

  it('keeps a line without a date a note of today', async () => {
    const { calls, base } = await openCapture('Pomysł na prezent: zażółć gęślą jaźń');
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('quick-capture')).not.toBeInTheDocument());

    expect(calls.filter((call) => call.method === 'journal.capture')).toHaveLength(1);
    const journal = await base.call('page.read', { pageId: 'journal-2026-12-07' });
    const captured = journal.blocks.at(-1)!;
    expect(captured.text).toBe('Pomysł na prezent: zażółć gęślą jaźń');
    expect(captured.isTask).toBe(false);
    expect(toastTexts().some((message) => message.startsWith('Zadanie z'))).toBe(false);
  }, 20_000);

  it('offers the date words only where they are read, and never as emoji', async () => {
    await openCapture('');
    const date = screen.getByTestId('capture-hint-date');
    const time = screen.getByTestId('capture-hint-time');
    expect(date).toHaveTextContent(/^jutro$/);
    expect(time).toHaveTextContent(/^o 18:00$/);

    fireEvent.click(date);
    fireEvent.click(time);
    expect(screen.getByTestId<HTMLTextAreaElement>('capture-textarea').value).toBe(
      'jutro o 18:00 ',
    );

    // A new page keeps its text and a task of the list gets today: no date words there.
    fireEvent.click(screen.getByTestId('capture-target-page'));
    expect(screen.queryByTestId('capture-hint-date')).toBeNull();
    expect(screen.getByTestId('capture-hint-tag')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('capture-target-task'));
    expect(screen.queryByTestId('capture-hint-time')).toBeNull();
  }, 20_000);
});

describe('the quick capture window', () => {
  it('keeps what is typed while the notebook loads and goes on after it', async () => {
    const { act } = await import('@testing-library/react');
    const base = createMockTransport();
    let release: (() => void) | null = null;
    const transport: RpcTransport = {
      kind: base.kind,
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'app.bootstrap') {
          // The notebook takes its time to load.
          await new Promise<void>((resolve) => {
            release = resolve;
          });
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
    };
    render(<App client={new BrulionClient(transport)} windowKindOverride="quick-capture" />);
    const early = await screen.findByTestId<HTMLTextAreaElement>('capture-early-textarea');
    expect(early).toHaveFocus();
    fireEvent.change(early, { target: { value: 'Kupić chleb żytni' } });

    await waitFor(() => expect(release).not.toBeNull());
    await act(async () => {
      release?.();
    });
    const field = await screen.findByTestId<HTMLTextAreaElement>('capture-textarea');
    expect(field.value).toBe('Kupić chleb żytni');
    expect(screen.queryByTestId('capture-early-textarea')).toBeNull();
  }, 20_000);
});

describe('a capture the notebook cannot take', () => {
  it('shows the error and keeps what was typed when the day cannot be read', async () => {
    const base = createMockTransport();
    const message =
      "Cannot read today's journal journals/2026-12-07.md: nothing was written";
    let captures = 0;
    const transport: RpcTransport = {
      kind: base.kind,
      call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'journal.capture') {
          captures += 1;
          return Promise.reject(new RpcCallError(message, 'io_error'));
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
    };
    render(<App client={new BrulionClient(transport)} />);
    await screen.findByTestId('app-shell');
    useAppStore.getState().openQuickCapture('Kupić chleb żytni jutro o 18');
    await screen.findByTestId('quick-capture');

    fireEvent.click(screen.getByTestId('capture-save-btn'));
    const error = await screen.findByTestId('capture-error');
    expect(error).toHaveTextContent(message);
    expect(captures).toBe(1);

    // The window stays, with the text and its stored draft, and nothing says it was saved.
    expect(screen.getByTestId('quick-capture')).toBeInTheDocument();
    expect(screen.getByTestId<HTMLTextAreaElement>('capture-textarea').value).toBe(
      'Kupić chleb żytni jutro o 18',
    );
    expect(window.localStorage.getItem(
        `brulion.quickCapture.draft.v2:${useAppStore.getState().vaultPath}`,
      )).toBe(
      'Kupić chleb żytni jutro o 18',
    );
    expect(useAppStore.getState().toasts.some((toast) => toast.tone === 'success')).toBe(false);
  }, 20_000);
});
