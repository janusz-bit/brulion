import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { flushActiveEdits } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';

/** Settings → Editor → Source mode (`editorSourceMode`) in the screens it is about. */

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

function recordingTransport() {
  const base = createMockTransport({ language: 'en' });
  const calls: Array<[RpcMethodName, unknown]> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push([method, params]);
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { transport, calls };
}

async function startApp() {
  const { transport, calls } = recordingTransport();
  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  return calls;
}

async function setSourceMode(on: boolean) {
  await act(async () => {
    await useAppStore.getState().updateSettings({ editorSourceMode: on });
  });
  expect(useAppStore.getState().settings?.editorSourceMode).toBe(on);
}

async function openPage(pageId: string) {
  await act(async () => {
    await useAppStore.getState().openPage(pageId);
  });
  return screen.findByTestId('page-view');
}

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
});

describe('Source mode setting on a note', () => {
  it('opens a note as its Markdown when the setting is on, and as blocks when it is off', async () => {
    await startApp();
    await setSourceMode(true);
    const page = await openPage('page-nocny2');
    const source = await within(page).findByLabelText('Page Markdown source');
    expect(source.tagName).toBe('TEXTAREA');
    expect(source).toHaveValue(useAppStore.getState().activePage!.content);
    expect(within(page).queryByTestId('outliner-append-trigger')).toBeNull();

    await setSourceMode(false);
    await waitFor(() => expect(within(page).queryByLabelText('Page Markdown source')).toBeNull());
    expect(within(page).getByTestId('outliner-append-trigger')).toBeInTheDocument();
  });

  it('opens the next note in Source too, and the mode switch still leaves it', async () => {
    await startApp();
    await setSourceMode(true);
    await openPage('page-nocny2');
    await screen.findByLabelText('Page Markdown source');

    const page = await openPage('page-tauri');
    expect(await within(page).findByLabelText('Page Markdown source')).toBeInTheDocument();

    // An explicit choice in the note is still free.
    fireEvent.click(within(page).getByRole('tab', { name: 'Reading' }));
    await within(page).findByTestId('page-reading-view');
    expect(within(page).queryByLabelText('Page Markdown source')).toBeNull();
  });

  it('turns an open note into Source when the setting is switched on, keeping its text', async () => {
    await startApp();
    const page = await openPage('page-nocny2');
    expect(await within(page).findByTestId('outliner-append-trigger')).toBeInTheDocument();

    await setSourceMode(true);
    const source = await within(page).findByLabelText('Page Markdown source');
    expect(source).toHaveValue(useAppStore.getState().activePage!.content);
  });

  it('leaves Reading alone when the setting changes', async () => {
    await startApp();
    const page = await openPage('page-nocny2');
    fireEvent.click(within(page).getByRole('tab', { name: 'Reading' }));
    await within(page).findByTestId('page-reading-view');

    await setSourceMode(true);
    expect(within(page).getByTestId('page-reading-view')).toBeInTheDocument();
    expect(within(page).queryByLabelText('Page Markdown source')).toBeNull();
  });

  it('writes what is typed into a note that opened as Source', async () => {
    const calls = await startApp();
    await setSourceMode(true);
    const page = await openPage('page-nocny2');
    const source = await within(page).findByLabelText('Page Markdown source');
    const typed = `${(source as HTMLTextAreaElement).value}\nZażółć gęślą jaźń: ąćęłńóśźż`;
    fireEvent.change(source, { target: { value: typed } });
    fireEvent.click(within(page).getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(calls).toContainEqual([
        'page.write',
        expect.objectContaining({ pageId: 'page-nocny2', content: typed }),
      ]),
    );
  });

  it('syncs the measured classic scrollbar width into --source-scrollbar-w on the highlight backdrop', async () => {
    await startApp();
    await setSourceMode(true);
    const page = await openPage('page-nocny2');
    const source = (await within(page).findByTestId('source-editor')) as HTMLTextAreaElement;
    const highlight = within(page).getByTestId('source-highlight');

    // Simulate a 15 px classic vertical scrollbar (offsetWidth 600, clientWidth 583, 1 px borders).
    Object.defineProperty(source, 'offsetWidth', { configurable: true, value: 600 });
    Object.defineProperty(source, 'clientWidth', { configurable: true, value: 583 });
    source.style.borderLeftWidth = '1px';
    source.style.borderRightWidth = '1px';
    fireEvent.change(source, { target: { value: `${source.value}\nnowy wiersz` } });

    await waitFor(() =>
      expect(highlight.style.getPropertyValue('--source-scrollbar-w')).toBe('15px'),
    );

    // Back to overlay/no scrollbar (offsetWidth 600, clientWidth 598, 1 px borders).
    Object.defineProperty(source, 'clientWidth', { configurable: true, value: 598 });
    fireEvent.change(source, { target: { value: `${source.value}\nkrótki` } });
    await waitFor(() =>
      expect(highlight.style.getPropertyValue('--source-scrollbar-w')).toBe('0px'),
    );
  });
});

describe('Source mode setting in the journal', () => {
  it('shows each day as the Markdown written in its file instead of blocks', async () => {
    await startApp();
    const day = await screen.findByTestId('journal-day-today');
    expect(within(day).queryByLabelText(/Page Markdown source/)).toBeNull();

    await setSourceMode(true);
    const days = useAppStore.getState().journalDays;
    expect(days.length).toBeGreaterThan(1);
    for (const d of days) {
      const section = await screen.findByTestId(
        d.isToday ? 'journal-day-today' : `journal-day-${d.date}`,
      );
      const source = await within(section).findByLabelText(/Page Markdown source/);
      expect(source.tagName).toBe('TEXTAREA');
      expect(within(section).queryByTestId('outliner-append-trigger')).toBeNull();
    }

    await setSourceMode(false);
    await waitFor(() => expect(screen.queryAllByLabelText(/Page Markdown source/)).toHaveLength(0));
    expect(
      within(screen.getByTestId('journal-day-today')).getByTestId('outliner-append-trigger'),
    ).toBeInTheDocument();
  });

  it('shows the file text of a day with a note and writes an edit back to that note', async () => {
    const calls = await startApp();
    await setSourceMode(true);
    const pageId = 'journal-2026-12-04';
    const source = (await screen.findByTestId(`journal-day-source-${pageId}`)) as HTMLTextAreaElement;
    await waitFor(() => expect(source).not.toBeDisabled());
    const onDisk = (await useAppStore.getState().client!.call('page.read', { pageId })).content;
    expect(source.value).toBe(onDisk);

    const typed = `${onDisk}\n- Zażółć gęślą jaźń ąćęłńóśźż`;
    fireEvent.change(source, { target: { value: typed } });
    fireEvent.blur(source);
    await waitFor(() =>
      expect(calls).toContainEqual([
        'page.write',
        expect.objectContaining({ pageId, content: typed, baseContent: onDisk }),
      ]),
    );
    const after = await useAppStore.getState().client!.call('page.read', { pageId });
    expect(after.content).toBe(typed);
  });

  it('Ctrl+J from another screen puts the caret at the end of today\'s source', async () => {
    const calls = await startApp();
    await setSourceMode(true);
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await screen.findByTestId('tasks-view');
    (document.activeElement as HTMLElement | null)?.blur?.();
    calls.length = 0;

    fireEvent.keyDown(window, { key: 'j', ctrlKey: true });
    const today = await screen.findByTestId('journal-day-today');
    const source = (await within(today).findByLabelText(/Page Markdown source/)) as HTMLTextAreaElement;
    await waitFor(() => expect(source).toHaveFocus());
    expect(source.value.length).toBeGreaterThan(0);
    expect(source.selectionStart).toBe(source.value.length);
    // Nothing is written until the text is left.
    expect(calls.filter(([m]) => m === 'page.write')).toEqual([]);
  });

  it('saves what is typed at once when the app quits or locks', async () => {
    const calls = await startApp();
    await setSourceMode(true);
    const pageId = 'journal-2026-12-04';
    const source = (await screen.findByTestId(`journal-day-source-${pageId}`)) as HTMLTextAreaElement;
    await waitFor(() => expect(source).not.toBeDisabled());
    const written = () => calls.flatMap(([m, p]) => (m === 'page.write' ? [p] : []));

    await act(async () => void (await Promise.all(flushActiveEdits())));
    expect(written()).toEqual([]);
    const typed = `${source.value}\n- przed wyjściem: żółw`;
    fireEvent.change(source, { target: { value: typed } });
    await act(async () => void (await Promise.all(flushActiveEdits())));
    expect(written()).toEqual([expect.objectContaining({ pageId, content: typed })]);
  });

  it('writes nothing for a day that was only looked at', async () => {
    const calls = await startApp();
    await setSourceMode(true);
    const source = await screen.findByTestId('journal-day-source-journal-2026-12-04');
    await waitFor(() => expect(source).not.toBeDisabled());
    fireEvent.focus(source);
    fireEvent.blur(source);
    expect(calls.filter(([m]) => m === 'page.write')).toEqual([]);
  });

  it('offers no image button for a day that has no blocks to put an image in', async () => {
    await startApp();
    expect(screen.getByTestId('journal-today-insert-image-btn')).toBeInTheDocument();
    await setSourceMode(true);
    expect(screen.queryByTestId('journal-today-insert-image-btn')).toBeNull();
  });

  it('reflects a JournalDaySource edit immediately in blocks when Source mode is turned off', async () => {
    await startApp();
    await setSourceMode(true);
    const pageId = 'journal-2026-12-04';
    const source = (await screen.findByTestId(`journal-day-source-${pageId}`)) as HTMLTextAreaElement;
    await waitFor(() => expect(source).not.toBeDisabled());
    const onDisk = (await useAppStore.getState().client!.call('page.read', { pageId })).content;

    const marker = 'Po powrocie do bloków ąćęłńóśźż';
    fireEvent.change(source, { target: { value: `${onDisk}\n- ${marker}` } });
    fireEvent.blur(source);
    await waitFor(async () => {
      const saved = await useAppStore.getState().client!.call('page.read', { pageId });
      expect(saved.content).toContain(marker);
    });

    await setSourceMode(false);
    const section = await screen.findByTestId('journal-day-2026-12-04');
    await waitFor(() => expect(within(section).getByText(marker)).toBeInTheDocument());
  });

  it('does not duplicate lines when revision updates while a JournalDaySource save is in flight', async () => {
    const base = createMockTransport({ language: 'en' });
    let startFirstWriteOnServer: (() => void) | null = null;
    let releaseFirstWriteResponse: (() => void) | null = null;
    let firstWriteIntercepted = false;
    const transport: RpcTransport = {
      kind: base.kind,
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'page.write' && !firstWriteIntercepted) {
          firstWriteIntercepted = true;
          await new Promise<void>((resolve) => {
            startFirstWriteOnServer = resolve;
          });
          const result = await base.call(method, params);
          await new Promise<void>((resolve) => {
            releaseFirstWriteResponse = resolve;
          });
          return result;
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
    };

    render(<App client={new BrulionClient(transport)} />);
    await screen.findByTestId('journal-view');
    await setSourceMode(true);

    const pageId = 'journal-2026-12-04';
    const source = (await screen.findByTestId(`journal-day-source-${pageId}`)) as HTMLTextAreaElement;
    await waitFor(() => expect(source).not.toBeDisabled());
    const onDisk = source.value;
    const firstEdit = `${onDisk}\n- wiersz pierwszy`;
    const secondEdit = `${onDisk}\n- wiersz pierwszy i drugi`;

    // Start save #1 (request leaves the renderer; not yet applied on backend).
    fireEvent.change(source, { target: { value: firstEdit } });
    fireEvent.blur(source);
    await waitFor(() => expect(startFirstWriteOnServer).not.toBeNull());

    // User keeps typing on the same line while save #1 is in flight.
    fireEvent.change(source, { target: { value: secondEdit } });

    // Now backend applies save #1 (disk has `firstEdit` and vault/journal revision updates)
    // BEFORE save #1's response finishes returning to `JournalDaySource`.
    act(() => {
      startFirstWriteOnServer?.();
    });
    await waitFor(() => expect(releaseFirstWriteResponse).not.toBeNull());
    act(() => {
      useAppStore.setState((state) => ({
        journalDays: state.journalDays.map((day) =>
          day.pageId === pageId
            ? {
                ...day,
                blocks: [...day.blocks, { id: 'rev-bump', text: 'wiersz pierwszy', indent: 0 }],
              }
            : day,
        ),
      }));
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 25));
    });

    // Must NOT merge our own in-flight save #1 back into `secondEdit` and duplicate the line!
    expect(source.value).toBe(secondEdit);

    act(() => {
      releaseFirstWriteResponse?.();
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 25));
    });

    fireEvent.blur(source);
    await waitFor(async () => {
      const saved = await useAppStore.getState().client!.call('page.read', { pageId });
      expect(saved.content).toBe(secondEdit);
    });
    expect(source.value).toBe(secondEdit);
    expect(
      useAppStore
        .getState()
        .toasts.filter((toast) => toast.id.startsWith('source-draft-')),
    ).toEqual([]);
  });

  it('replays a skipped external revision once an in-flight JournalDaySource save settles', async () => {
    const base = createMockTransport({ language: 'en' });
    let startFirstWriteOnServer: (() => void) | null = null;
    let releaseFirstWriteResponse: (() => void) | null = null;
    let firstWriteIntercepted = false;
    const transport: RpcTransport = {
      kind: base.kind,
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'page.write' && !firstWriteIntercepted) {
          firstWriteIntercepted = true;
          await new Promise<void>((resolve) => {
            startFirstWriteOnServer = resolve;
          });
          const result = await base.call(method, params);
          await new Promise<void>((resolve) => {
            releaseFirstWriteResponse = resolve;
          });
          return result;
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
    };

    render(<App client={new BrulionClient(transport)} />);
    await screen.findByTestId('journal-view');
    await setSourceMode(true);

    const pageId = 'journal-2026-12-04';
    const source = (await screen.findByTestId(`journal-day-source-${pageId}`)) as HTMLTextAreaElement;
    await waitFor(() => expect(source).not.toBeDisabled());
    const onDisk = source.value;
    const myEdit = `${onDisk}\n- mój wpis ąćęłńóśźż`;
    const externalEdit = `${myEdit}\n- dopisane przez synchronizację`;

    fireEvent.change(source, { target: { value: myEdit } });
    fireEvent.blur(source);
    await waitFor(() => expect(startFirstWriteOnServer).not.toBeNull());

    // Apply our save on the backend, then an external actor writes `externalEdit` and bumps
    // `revision` while our save response is still in flight.
    act(() => {
      startFirstWriteOnServer?.();
    });
    await waitFor(() => expect(releaseFirstWriteResponse).not.toBeNull());
    await base.call('page.write', { pageId, content: externalEdit });
    act(() => {
      useAppStore.setState((state) => ({
        journalDays: state.journalDays.map((day) =>
          day.pageId === pageId
            ? {
                ...day,
                blocks: [...day.blocks, { id: 'ext-sync', text: 'dopisane przez synchronizację', indent: 0 }],
              }
            : day,
        ),
      }));
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });

    // Release our save response: editor is now clean (`draft === saved`), so the skipped external
    // revision must be replayed automatically and show `externalEdit`.
    act(() => {
      releaseFirstWriteResponse?.();
    });
    await waitFor(() => expect(source.value).toBe(externalEdit));
  });

  it('savePageContent keeps newer journalDays blocks for the saved day while still updating if another day changed during followUps', async () => {
    const base = createMockTransport({ language: 'en' });
    let releaseBacklinks: (() => void) | null = null;
    let interceptBacklinks = false;
    const transport: RpcTransport = {
      kind: base.kind,
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'page.backlinks' && interceptBacklinks) {
          interceptBacklinks = false;
          const result = await base.call(method, params);
          await new Promise<void>((resolve) => {
            releaseBacklinks = resolve;
          });
          return result;
        }
        return base.call(method, params);
      },
      // Disable background vault-changed events so the test directly verifies `savePageContent`'s
      // own `journalDays` patch rather than an async `refreshCoreData()` reload masking it.
      subscribe: () => () => {},
    };

    render(<App client={new BrulionClient(transport)} />);
    await screen.findByTestId('journal-view');

    const savedDayId = 'journal-2026-12-04';
    const otherDayId = useAppStore
      .getState()
      .journalDays.find((d) => d.pageId !== savedDayId)!.pageId;

    // Open the journal day as activePage so `savePageContent` takes the `stillMain()` followUps path.
    await openPage(savedDayId);

    // Case 1: another day changes in `journalDays` during `followUps` -> saved day must STILL update.
    interceptBacklinks = true;
    const save1 = useAppStore
      .getState()
      .savePageContent(savedDayId, '- Zaktualizowany wpis ąćęłńóśźż');
    await waitFor(() => expect(releaseBacklinks).not.toBeNull());
    act(() => {
      useAppStore.setState((state) => ({
        journalDays: state.journalDays.map((day) =>
          day.pageId === otherDayId
            ? { ...day, blocks: [...day.blocks, { id: 'other-day-edit', text: 'inny dzień', indent: 0 }] }
            : day,
        ),
      }));
    });
    act(() => {
      releaseBacklinks?.();
      releaseBacklinks = null;
    });
    await save1;
    const dayAfterCase1 = useAppStore
      .getState()
      .journalDays.find((d) => d.pageId === savedDayId)!;
    expect(dayAfterCase1.blocks.some((b) => b.text.includes('Zaktualizowany wpis ąćęłńóśźż'))).toBe(
      true,
    );

    // Case 2: the saved day itself gets newer blocks in `journalDays` during `followUps` -> must NOT overwrite.
    interceptBacklinks = true;
    const save2 = useAppStore.getState().savePageContent(savedDayId, '- Starsza odpowiedź');
    await waitFor(() => expect(releaseBacklinks).not.toBeNull());
    const newerBlocks = [{ id: 'newer-event-block', text: 'Nowszy blok ze zdarzenia', indent: 0 }];
    act(() => {
      useAppStore.setState((state) => ({
        journalDays: state.journalDays.map((day) =>
          day.pageId === savedDayId ? { ...day, blocks: newerBlocks } : day,
        ),
      }));
    });
    act(() => {
      releaseBacklinks?.();
      releaseBacklinks = null;
    });
    await save2;
    const dayAfterCase2 = useAppStore
      .getState()
      .journalDays.find((d) => d.pageId === savedDayId)!;
    expect(dayAfterCase2.blocks).toEqual(newerBlocks);
  });
});
