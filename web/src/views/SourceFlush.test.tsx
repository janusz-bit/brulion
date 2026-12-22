import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, RpcCallError, type RpcTransport } from '@/rpc';
import * as nativeBridge from '@/rpc/nativeBridge';
import { flushActiveEdits } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';

/**
 * Whoever needs what is typed in its file now (`flushActiveEdits`: a replace in the whole notebook
 * or its undo, the app quitting, a part of the window that failed to render) gets it from the
 * Source editors too, on the terms of `draftFlush.ts`: a save only when something is typed or on
 * its way, one save however often it is asked for, and a failure that nobody waits for is logged.
 */

type Field = HTMLTextAreaElement;

/** The app in Source mode; the writes of notes are counted, and can be held or made to fail. */
async function startApp() {
  const base = createMockTransport({ language: 'en' });
  const writes: string[] = [];
  const control = { failures: 0, gate: null as Promise<void> | null };
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: { pageId?: string }) => {
      if (method === 'page.write') {
        writes.push(params.pageId ?? '');
        await control.gate;
        if (control.failures > 0) {
          control.failures -= 1;
          throw new RpcCallError('read-only file', 'io_error');
        }
      }
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  const client = new BrulionClient(transport);
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().updateSettings({ editorSourceMode: true });
  });
  return { client, writes, control };
}

async function openPage(): Promise<{ field: Field; pageId: string }> {
  await act(async () => {
    await useAppStore.getState().openPage('page-nocny2');
  });
  const field = (await screen.findByLabelText('Page Markdown source')) as Field;
  return { field, pageId: 'page-nocny2' };
}

async function openDay(): Promise<{ field: Field; pageId: string }> {
  const field = await waitFor(() => {
    const day = document.querySelector('.journal-day__source') as Field | null;
    expect(day).not.toBeNull();
    expect(day).toBeEnabled();
    return day!;
  });
  return { field, pageId: field.dataset.testid!.replace('journal-day-source-', '') };
}

const type = (field: Field, text: string) =>
  fireEvent.change(field, { target: { value: `${field.value}\n${text}` } });

const settled = (saves: Promise<unknown>[]) =>
  act(async () => {
    await Promise.allSettled(saves);
  });

const contentOf = async (client: BrulionClient, pageId: string) =>
  (await client.call('page.read', { pageId })).content;

/** Holds the writes until the function given back is called. */
function hold(control: { gate: Promise<void> | null }) {
  let open = () => {};
  control.gate = new Promise((resolve) => {
    open = () => {
      control.gate = null;
      resolve();
    };
  });
  return () => open();
}

const unhandled: unknown[] = [];
const noteUnhandled = (reason: unknown) => unhandled.push(reason);

beforeEach(() => {
  unhandled.length = 0;
  process.on('unhandledRejection', noteUnhandled);
  window.localStorage.clear();
  useAppStore.getState().dispose();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
});

afterEach(() => {
  process.off('unhandledRejection', noteUnhandled);
  vi.restoreAllMocks();
  useAppStore.getState().dispose();
});

describe.each([
  ['the Source of a page', openPage, 'the log'],
  // A day says itself that it could not be saved.
  ['a day of the journal in Source mode', openDay, 'a toast'],
])('flushActiveEdits and %s', (_name, open, told) => {
  it('starts nothing while nothing is typed', async () => {
    const { writes } = await startApp();
    await open();
    expect(flushActiveEdits()).toEqual([]);
    expect(writes).toEqual([]);
  });

  it('writes what is typed at once, and then has nothing left', async () => {
    const { client, writes } = await startApp();
    const { field, pageId } = await open();
    type(field, 'Dopisane: źdźbło');
    const saves = flushActiveEdits();
    expect(saves).toHaveLength(1);
    await settled(saves);
    expect(writes).toEqual([pageId]);
    expect(await contentOf(client, pageId)).toContain('Dopisane: źdźbło');
    expect(flushActiveEdits()).toEqual([]);
  });

  it('gives the save on its way to everyone who asks, and writes once', async () => {
    const { client, writes, control } = await startApp();
    const { field, pageId } = await open();
    const release = hold(control);
    type(field, 'Dopisane: źdźbło');
    const first = flushActiveEdits();
    await waitFor(() => expect(writes).toEqual([pageId]));
    const second = flushActiveEdits();
    expect([first.length, second.length]).toEqual([1, 1]);
    release();
    await settled([...first, ...second]);
    expect(writes).toEqual([pageId]);

    // Typed on while a save is on its way: that text needs a save of its own.
    const releaseNext = hold(control);
    type(field, 'raz');
    const third = flushActiveEdits();
    await waitFor(() => expect(writes).toHaveLength(2));
    type(field, 'dwa');
    const fourth = flushActiveEdits();
    releaseNext();
    await settled([...third, ...fourth]);
    expect(writes).toHaveLength(3);
    expect(await contentOf(client, pageId)).toMatch(/źdźbło\nraz\ndwa/);
  });

  it(`fails once, says it in ${told}, leaves no unhandled rejection and keeps the text`, async () => {
    const log = vi.spyOn(nativeBridge, 'diagLogEvent').mockResolvedValue(undefined);
    const saidIn = {
      'the log': () => log.mock.calls.filter((call) => call[2].includes('read-only file')),
      'a toast': () =>
        useAppStore.getState().toasts.filter((toast) => toast.message.includes('read-only file')),
    }[told as 'the log' | 'a toast'];
    const { client, writes, control } = await startApp();
    const { field, pageId } = await open();
    control.failures = 1;
    const release = hold(control);
    type(field, 'Dopisane: źdźbło');
    // `ErrorBoundary` asks and never looks at the answer.
    void flushActiveEdits();
    await waitFor(() => expect(writes).toEqual([pageId]));
    void flushActiveEdits();
    release();
    await waitFor(() => expect(saidIn()).toHaveLength(1));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(unhandled).toEqual([]);
    expect(saidIn()).toHaveLength(1);
    expect(writes).toEqual([pageId]);

    // The text is still a draft: the next one who asks has it written.
    await settled(flushActiveEdits());
    expect(await contentOf(client, pageId)).toContain('Dopisane: źdźbło');
  });
});
