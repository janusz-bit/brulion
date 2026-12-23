import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, RpcCallError, type RpcTransport } from '@/rpc';
import { flushActiveEdits } from '@/shell/draftFlush';
import { SOURCE_RETRY_FIRST_MS } from '@/shell/sourceSaves';
import { useAppStore } from '@/store/appStore';

/**
 * A Source editor saves by itself. When its note cannot be written, that is told once and stays
 * told until a save succeeds; the text stays, is tried again by the clock, and goes nowhere without
 * a question. And no save nor outside change cuts a composition (an input method, a dead key).
 */

type Field = HTMLTextAreaElement;

const PAGE = 'page-nocny2';
const OTHER = 'page-tauri';
const TYPED = 'Dopisane: źdźbło, ąćęłńóśźż';

const state = () => useAppStore.getState();

async function startApp({ sourceMode = true } = {}) {
  const base = createMockTransport({ language: 'en' });
  const writes: Array<{ pageId: string; content: string }> = [];
  const renames: unknown[] = [];
  const created: unknown[] = [];
  const commands: unknown[] = [];
  /** The next `page.write` is answered by `answerWrite`. */
  const slow = { isNext: false, answer: () => {} };
  /** Set: the notes named (all without a name) cannot be written. */
  const file = { refusal: null as RpcCallError | null, only: null as string | null };
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: { pageId: string; content: string }) => {
      if (method === 'page.rename') renames.push(params);
      if (['page.create', 'page.followLink', 'templates.createPage'].includes(method)) {
        created.push(params);
      }
      if (method === 'editor.command') {
        commands.push(params);
        if (file.refusal) throw file.refusal;
      }
      if (method === 'page.write') {
        writes.push({ pageId: params.pageId, content: params.content });
        if (slow.isNext) {
          slow.isNext = false;
          await new Promise<void>((resolve) => (slow.answer = resolve));
        }
        if (file.refusal && (!file.only || file.only === params.pageId)) throw file.refusal;
      }
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  const client = new BrulionClient(transport);
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  if (sourceMode) {
    await act(async () => {
      await state().updateSettings({ editorSourceMode: true });
    });
  }
  const onDisk = async (pageId: string) =>
    (await base.call('page.read', { pageId })).content ?? '';
  const refuse = (code = 'io_error', only: string | null = null) => {
    file.refusal = new RpcCallError('No space left on device', code);
    file.only = only;
  };
  const allow = () => {
    file.refusal = null;
  };
  /** Another program changes the file, and the app hears of it. */
  const changeOutside = async (pageId: string, content: string) => {
    await act(async () => {
      await base.call('page.write', { pageId, content });
      await state().refreshCoreData();
    });
  };
  const holdNextWrite = () => {
    slow.isNext = true;
  };
  const answerWrite = () => slow.answer();
  /** Another window opens the notebook at `path`, where the note reads `content`. */
  const openElsewhere = (path: string, pageId: string, content: string) =>
    act(async () => {
      await base.call('vault.open', { path });
      await base.call('page.write', { pageId, content });
    });
  return {
    allow,
    answerWrite,
    changeOutside,
    client,
    commands,
    created,
    holdNextWrite,
    onDisk,
    openElsewhere,
    refuse,
    renames,
    writes,
  };
}

async function openPage(): Promise<{ field: Field; pageId: string; name: string }> {
  await act(async () => {
    await state().openPage(PAGE);
  });
  const field = (await screen.findByLabelText('Page Markdown source')) as Field;
  return { field, pageId: PAGE, name: state().activePage!.title };
}

async function openDay(): Promise<{ field: Field; pageId: string; name: string }> {
  const field = await waitFor(() => {
    const day = document.querySelector('.journal-day__source') as Field | null;
    expect(day).not.toBeNull();
    expect(day).toBeEnabled();
    return day!;
  });
  return {
    field,
    pageId: field.dataset.testid!.replace('journal-day-source-', ''),
    name: field.getAttribute('aria-label')!.replace('Page Markdown source: ', ''),
  };
}

const typeIn = (field: Field, text: string) =>
  fireEvent.change(field, { target: { value: `${field.value}\n${text}` } });

/** Lets the app's timers run on by `ms`. */
const pass = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
/** Longer than either editor waits for a pause in the typing. */
const PAUSE_MS = 1_000;

const messages = () =>
  state()
    .toasts.filter((toast) => /could not (save|be saved)|locked before/i.test(toast.message))
    .map((toast) => toast.message);

/** Does it without waiting for its end: it may wait for the user's answer. */
const begin = (run: () => unknown) =>
  act(async () => {
    void run();
    await vi.advanceTimersByTimeAsync(0);
  });

const question = () => screen.findByRole('alertdialog', { name: 'Unsaved changes' });
const noQuestion = () =>
  expect(screen.queryByRole('alertdialog', { name: 'Unsaved changes' })).toBeNull();
const answer = async (name: 'Discard' | 'Keep editing') => {
  fireEvent.click(within(await question()).getByRole('button', { name }));
  await pass(0);
  noQuestion();
};

const unhandled: unknown[] = [];
const noteUnhandled = (reason: unknown) => unhandled.push(reason);

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  unhandled.length = 0;
  process.on('unhandledRejection', noteUnhandled);
  window.localStorage.clear();
  state().dispose();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
});

afterEach(() => {
  process.off('unhandledRejection', noteUnhandled);
  state().dispose();
  vi.restoreAllMocks();
  vi.useRealTimers();
  expect(unhandled).toEqual([]);
});

describe.each([
  ['the Source of a page', openPage],
  ['a day of the journal in Source mode', openDay],
])('%s that cannot be saved', (_name, open) => {
  it('says so once until it is saved, keeps the text and tries again by the clock', async () => {
    const { allow, onDisk, refuse, writes } = await startApp();
    const { field, pageId, name } = await open();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    const told = `Could not save “${name}” (No space left on device). Your text stays in the editor, and saving is tried again.`;
    expect(messages()).toEqual([told]);
    expect(await screen.findByText(told)).toBeVisible();
    expect(writes).toHaveLength(1);

    // Typing on starts no try of its own, nor does leaving the field; each try is told no more.
    typeIn(field, 'raz');
    await pass(PAUSE_MS);
    typeIn(field, 'dwa');
    fireEvent.blur(field);
    await pass(PAUSE_MS);
    expect(writes).toHaveLength(1);
    await pass(SOURCE_RETRY_FIRST_MS);
    expect(writes).toHaveLength(2);
    await pass(2 * SOURCE_RETRY_FIRST_MS);
    expect(writes).toHaveLength(3);
    expect(messages()).toEqual([told]);
    expect(field.value).toContain(`${TYPED}\nraz\ndwa`);

    allow();
    await pass(60_000);
    expect(messages()).toEqual([]);
    expect(await onDisk(pageId)).toBe(field.value);
    expect(field.value).toContain(`${TYPED}\nraz\ndwa`);
    const after = writes.length;

    // Saved again: the typing saves as ever, and a new failure is told anew.
    typeIn(field, 'trzy');
    await pass(PAUSE_MS);
    expect(writes).toHaveLength(after + 1);
    refuse();
    typeIn(field, 'cztery');
    await pass(PAUSE_MS);
    expect(messages()).toEqual([told]);
  });

  it('is saved at once with “Try again”, and what is typed meanwhile right after it', async () => {
    const { allow, onDisk, refuse } = await startApp();
    const { field, pageId } = await open();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await pass(0);
    expect(messages()).toHaveLength(1);

    allow();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    typeIn(field, 'i jeszcze: żółw');
    await pass(PAUSE_MS);
    expect(messages()).toEqual([]);
    expect(await onDisk(pageId)).toContain(`${TYPED}\ni jeszcze: żółw`);
  });

  it('takes the message back when the text is what the note reads again', async () => {
    const { refuse, writes } = await startApp();
    const { field } = await open();
    const before = field.value;
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    expect(messages()).toHaveLength(1);
    fireEvent.change(field, { target: { value: before } });
    await pass(60_000);
    expect(messages()).toEqual([]);
    expect(writes).toHaveLength(1);
    expect(state().toasts).toEqual([]);
  });

  it('is saved as ever after the typing was taken back during a refused try', async () => {
    const { allow, answerWrite, holdNextWrite, onDisk, refuse } = await startApp();
    // (No idle lock: its flush would save the text in the end.)
    act(() =>
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, idleTimeoutMinutes: 0 } })),
    );
    const { field, pageId } = await open();
    const before = field.value;
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    holdNextWrite();
    await pass(SOURCE_RETRY_FIRST_MS);
    fireEvent.change(field, { target: { value: before } });
    await pass(PAUSE_MS);
    answerWrite();
    await pass(PAUSE_MS);
    expect(messages()).toEqual([]);

    allow();
    typeIn(field, 'nowy tekst: żółw');
    await pass(PAUSE_MS);
    expect(await onDisk(pageId)).toBe(`${before}\nnowy tekst: żółw`);
  });

  it('asks before another page, a tab or the way back takes it away', async () => {
    const { onDisk, refuse } = await startApp();
    await act(async () => {
      await state().openPage(OTHER);
      await state().openPage(PAGE);
      await state().navigate({ destination: 'journal' });
    });
    const { field, pageId, name } = await open();
    const place = () => [state().activeDestination, state().activePage?.id, state().activeTabId];
    const here = place();
    const history = [state().historyBack.length, state().historyForward.length];
    const otherTab = state().tabs.find((tab) => tab.id !== state().activeTabId)!;
    expect(otherTab).toBeDefined();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);

    const ways: Array<[string, () => unknown]> = [
      ['a page', () => state().openPage(OTHER)],
      ['a view', () => state().navigate({ destination: 'search' })],
      ['back', () => state().goBack()],
      ['its tab closed', () => state().closeTab(state().activeTabId!)],
      ['a tab', () => state().selectTab(otherTab.id)],
    ];
    for (const [way, go] of ways) {
      await begin(go);
      expect(within(await question()).getByText(
        `Could not save your text in “${name}”: No space left on device`,
      ), way).toBeVisible();
      await answer('Keep editing');
      await pass(PAUSE_MS);
      expect(place(), way).toEqual(here);
      expect([state().historyBack.length, state().historyForward.length], way).toEqual(history);
      expect(field.isConnected, way).toBe(true);
      expect(field.value, way).toContain(TYPED);
    }
    expect(messages()).toHaveLength(1);

    // Let go of: the note is as its file is, and nothing is said of it any more.
    await begin(() => state().openPage(OTHER));
    await answer('Discard');
    await waitFor(() => expect(state().activePage?.id).toBe(OTHER));
    await pass(60_000);
    expect(state().toasts).toEqual([]);
    expect(await onDisk(pageId)).not.toContain(TYPED);
  });

  it('asks nothing on the way out when the last try saves it', async () => {
    const { allow, onDisk, refuse } = await startApp();
    const { field, pageId } = await open();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    allow();
    await act(async () => {
      await state().openPage(OTHER);
    });
    noQuestion();
    expect(state().activePage?.id).toBe(OTHER);
    expect(messages()).toEqual([]);
    expect(await onDisk(pageId)).toContain(TYPED);
  });

  it('asks before the switch to blocks', async () => {
    const { refuse } = await startApp();
    const { field } = await open();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    const switchOff = () => state().updateSettings({ editorSourceMode: false });
    await begin(switchOff);
    await answer('Keep editing');
    expect(field.isConnected).toBe(true);
    expect(field.value).toContain(TYPED);

    await act(async () => {
      await state().updateSettings({ editorSourceMode: true });
    });
    await begin(switchOff);
    await answer('Discard');
    await waitFor(() => expect(field.isConnected).toBe(false));
    expect(messages()).toEqual([]);
    expect(document.body.textContent).not.toContain(TYPED);
  });

  it('asks before another notebook is opened, and opens none when the user stays', async () => {
    const { client, refuse } = await startApp();
    const { field } = await open();
    const call = vi.spyOn(client, 'call');
    const opened = () => call.mock.calls.filter(([method]) => method === 'vault.open');
    refuse();
    // (Nothing was tried yet: the text goes to its own notebook first.)
    typeIn(field, TYPED);
    let result: Promise<boolean> | undefined;
    await begin(() => (result = state().openVault('/home/jan/Żółty notatnik')));
    await answer('Keep editing');
    await expect(result).resolves.toBe(false);
    expect(opened()).toEqual([]);

    await begin(() => (result = state().openVault('/home/jan/Żółty notatnik')));
    await answer('Discard');
    await expect(result).resolves.toBe(true);
    expect(opened()).toHaveLength(1);
  });

  it('asks before a new page is made, and makes none when the user stays', async () => {
    const { created, refuse } = await startApp();
    const { field } = await open();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    await begin(() => fireEvent.keyDown(window, { key: 'n', ctrlKey: true }));
    await answer('Keep editing');
    await begin(() => state().createPageFromTemplate('templates/spotkanie.md', 'Narada: żółw'));
    await answer('Keep editing');
    await begin(() => state().followLink('Strona, której nie ma'));
    await answer('Keep editing');
    expect(created).toEqual([]);
    expect(field.isConnected).toBe(true);
    expect(field.value).toContain(TYPED);

    await begin(() => fireEvent.keyDown(window, { key: 'n', ctrlKey: true }));
    await answer('Discard');
    await waitFor(() => expect(state().activePage?.title).toBe('Untitled'));
    expect(created).toHaveLength(1);
  });

  it('goes into no note of the same name when another window opens another notebook', async () => {
    const { allow, onDisk, openElsewhere, refuse } = await startApp();
    const { field, pageId } = await open();
    const before = field.value;
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    allow();
    const other = '# Drugi\n\nTekst z drugiego notatnika: żółw';
    await openElsewhere('/home/jan/Drugi', pageId, other);
    await pass(60_000);
    expect(await onDisk(pageId)).toBe(other);
    expect(field.value).toBe(`${before}\n${TYPED}`);
    expect(messages()).toEqual([
      expect.stringMatching(/could not be saved: its notebook is not open now/),
    ]);

    await openElsewhere('~/Brulion', pageId, before);
    await pass(60_000);
    expect(await onDisk(pageId)).toBe(`${before}\n${TYPED}`);
    expect(messages()).toEqual([]);
  });

  it('goes with its note when that is deleted', async () => {
    const { refuse } = await startApp();
    const { field, pageId } = await open();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    await act(async () => {
      await state().deletePage(pageId);
    });
    await pass(60_000);
    noQuestion();
    expect(messages()).toEqual([]);
  });

  it('is handed over when it could not be tried before the page was left', async () => {
    const { refuse } = await startApp();
    const { field, name } = await open();
    refuse();
    typeIn(field, TYPED);
    await act(async () => {
      await state().openPage(OTHER);
    });
    await pass(PAUSE_MS);
    noQuestion();
    expect(messages()).toEqual([
      `Could not save your text in “${name}”: No space left on device`,
    ]);
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await pass(0);
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining(TYPED));
  });

  it('tells why when the note was locked meanwhile, without quoting it', async () => {
    const { allow, onDisk, refuse } = await startApp();
    const { field, pageId, name } = await open();
    refuse('note_locked');
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    expect(messages()).toEqual([
      `“${name}” was locked before your last changes were saved. They are saved once you unlock it.`,
    ]);
    // The unlock (or the typing after it) does not wait for the clock.
    allow();
    typeIn(field, 'i po odblokowaniu');
    await pass(PAUSE_MS);
    expect(messages()).toEqual([]);
    expect(await onDisk(pageId)).toContain(`${TYPED}\ni po odblokowaniu`);
  });

  it('tells the new reason when the unlocked note cannot be saved either', async () => {
    const { refuse } = await startApp();
    const { field, name } = await open();
    refuse('note_locked');
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    refuse();
    typeIn(field, 'i po odblokowaniu');
    await pass(PAUSE_MS);
    expect(messages()).toEqual([
      `Could not save “${name}” (No space left on device). Your text stays in the editor, and saving is tried again.`,
    ]);
    expect(screen.getByRole('button', { name: 'Try again' })).toBeVisible();
  });

  it('keeps the browser’s tab from closing with it', async () => {
    const { allow, refuse } = await startApp();
    const { field } = await open();
    const closing = () => {
      const event = new Event('beforeunload', { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(closing()).toBe(false);
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    expect(closing()).toBe(true);
    allow();
    await pass(SOURCE_RETRY_FIRST_MS);
    expect(closing()).toBe(false);
  });
});

describe.each([
  ['the Source of a page', openPage],
  ['a day of the journal in Source mode', openDay],
])('a composition in %s', (_name, open) => {
  /** The writes of the field's text and caret by the app, as the browser would see them. */
  function watch(field: Field) {
    const carets = vi.spyOn(field, 'setSelectionRange');
    const texts: string[] = [];
    const value = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!;
    Object.defineProperty(field, 'value', {
      configurable: true,
      get: () => value.get!.call(field) as string,
      set: (text: string) => {
        texts.push(text);
        value.set!.call(field, text);
      },
    });
    return { carets, texts };
  }
  /** A key of the composition: the browser changes the text itself, with the event to follow. */
  const compose = (field: Field, text: string) => {
    const value = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!;
    value.set!.call(field, text);
    fireEvent.input(field);
  };

  it('is not cut by an outside change: both changes are saved, and shown after it', async () => {
    const { changeOutside, onDisk, writes } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => {
      field.focus();
      field.setSelectionRange(note.length, note.length);
    });
    fireEvent.compositionStart(field);
    const { carets, texts } = watch(field);
    compose(field, `${note}\nz`);
    await changeOutside(pageId, `Z telefonu: żółw\n${note}`);
    compose(field, `${note}\nzażó`);
    field.selectionStart = field.selectionEnd = `${note}\nzażó`.length;
    carets.mockClear();
    texts.length = 0;
    await pass(PAUSE_MS);
    // Saved during the composition, with the outside change, and the field is left alone.
    expect(await onDisk(pageId)).toBe(`Z telefonu: żółw\n${note}\nzażó`);
    expect(field.value).toBe(`${note}\nzażó`);
    expect(carets).not.toHaveBeenCalled();
    expect(texts).toEqual([]);

    // The next save of the same composition has the outside change once.
    compose(field, `${note}\nzażółć`);
    field.selectionStart = field.selectionEnd = `${note}\nzażółć`.length;
    carets.mockClear();
    await pass(PAUSE_MS);
    expect(await onDisk(pageId)).toBe(`Z telefonu: żółw\n${note}\nzażółć`);
    expect(field.value).toBe(`${note}\nzażółć`);
    expect(carets).not.toHaveBeenCalled();
    expect(texts).toEqual([]);

    fireEvent.compositionEnd(field, { data: 'zażółć' });
    await pass(PAUSE_MS);
    expect(field.value).toBe(`Z telefonu: żółw\n${note}\nzażółć`);
    expect(field.selectionStart).toBe(field.value.length);
    expect(await onDisk(pageId)).toBe(field.value);
    const { length } = writes;
    typeIn(field, 'gęślą');
    await pass(PAUSE_MS);
    expect(writes).toHaveLength(length + 1);
    expect(await onDisk(pageId)).toBe(`Z telefonu: żółw\n${note}\nzażółć\ngęślą`);
  });

  it('goes in once however many outside changes come during it', async () => {
    const { changeOutside, onDisk } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => {
      field.focus();
      field.setSelectionRange(note.length, note.length);
    });
    fireEvent.compositionStart(field);
    compose(field, `${note}\nzażó`);
    await changeOutside(pageId, `Z telefonu: jeden\n${note}`);
    await pass(PAUSE_MS);
    const first = await onDisk(pageId);
    expect(first).toBe(`Z telefonu: jeden\n${note}\nzażó`);

    compose(field, `${note}\nzażółć`);
    await changeOutside(pageId, `Z telefonu: dwa\n${first}`);
    await pass(PAUSE_MS);
    const both = `Z telefonu: dwa\nZ telefonu: jeden\n${note}\nzażółć`;
    expect(await onDisk(pageId)).toBe(both);
    fireEvent.compositionEnd(field, { data: 'zażółć' });
    await pass(PAUSE_MS);
    expect(field.value).toBe(both);
    expect(await onDisk(pageId)).toBe(both);
  });

  it('shows after it what changed outside since its last save', async () => {
    const { changeOutside, onDisk } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => field.focus());
    fireEvent.compositionStart(field);
    compose(field, `${note}\nzażółć`);
    await changeOutside(pageId, `Z telefonu: jeden\n${note}`);
    await pass(PAUSE_MS);
    const later = `Z telefonu: dwa\n${await onDisk(pageId)}`;
    await changeOutside(pageId, later);
    fireEvent.compositionEnd(field, { data: 'zażółć' });
    await pass(PAUSE_MS);
    expect(field.value).toBe(later);
    expect(await onDisk(pageId)).toBe(later);
  });

  it('is not cut by an outside change that comes before its first letter', async () => {
    const { changeOutside, onDisk } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => field.focus());
    fireEvent.compositionStart(field);
    const { carets, texts } = watch(field);
    await changeOutside(pageId, `Z telefonu: żółw\n${note}`);
    await pass(PAUSE_MS);
    expect(field.value).toBe(note);
    expect(texts).toEqual([]);
    expect(carets).not.toHaveBeenCalled();

    compose(field, `${note}\nź`);
    fireEvent.compositionEnd(field, { data: 'ź' });
    await pass(PAUSE_MS);
    expect(field.value).toBe(`Z telefonu: żółw\n${note}\nź`);
    expect(await onDisk(pageId)).toBe(field.value);
  });

  it('shows the outside change after a composition that was given up', async () => {
    const { changeOutside, onDisk, writes } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => field.focus());
    fireEvent.compositionStart(field);
    await changeOutside(pageId, `Z telefonu: żółw\n${note}`);
    expect(field.value).toBe(note);
    fireEvent.compositionEnd(field, { data: '' });
    await pass(PAUSE_MS);
    expect(field.value).toBe(`Z telefonu: żółw\n${note}`);
    expect(await onDisk(pageId)).toBe(`Z telefonu: żółw\n${note}`);
    expect(writes).toEqual([]);
  });
});

describe.each([
  ['the Source of a page', openPage],
  ['a day of the journal in Source mode', openDay],
])('an outside change under a typing that is taken back in %s', (_name, open) => {
  const setText = (field: Field, value: string) => fireEvent.change(field, { target: { value } });

  it('is shown, and typing goes on from it', async () => {
    const { changeOutside, onDisk, writes } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => {
      field.focus();
      field.setSelectionRange(note.length, note.length);
    });
    typeIn(field, 'ź');
    const changed = `Z telefonu: żółw\n${note}`;
    await changeOutside(pageId, changed);
    setText(field, note);
    await pass(PAUSE_MS);
    expect(field.value).toBe(changed);
    expect(await onDisk(pageId)).toBe(changed);
    expect(writes).toEqual([]);

    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    expect(writes).toHaveLength(1);
    expect(await onDisk(pageId)).toBe(`${changed}\n${TYPED}`);
    expect(state().toasts).toEqual([]);
  });

  it('is shown too when it is taken back while a refused save is on its way', async () => {
    const { allow, answerWrite, changeOutside, holdNextWrite, onDisk, refuse } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    refuse();
    holdNextWrite();
    typeIn(field, 'ź');
    await pass(PAUSE_MS);
    const changed = `Z telefonu: żółw\n${note}`;
    await changeOutside(pageId, changed);
    setText(field, note);
    await act(async () => answerWrite());
    await pass(0);
    expect(field.value).toBe(changed);
    allow();
    await pass(PAUSE_MS);
    expect(messages()).toEqual([]);
    expect(await onDisk(pageId)).toBe(changed);
  });

  it('waits for the end of the composition it is taken back in', async () => {
    const { changeOutside, onDisk, writes } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => field.focus());
    fireEvent.compositionStart(field);
    typeIn(field, 'ź');
    const changed = `Z telefonu: żółw\n${note}`;
    await changeOutside(pageId, changed);
    setText(field, note);
    await pass(PAUSE_MS);
    expect(field.value).toBe(note);
    fireEvent.compositionEnd(field, { data: '' });
    await pass(PAUSE_MS);
    expect(field.value).toBe(changed);
    expect(await onDisk(pageId)).toBe(changed);
    expect(writes).toEqual([]);
  });

  it('does not come back over the changes after it', async () => {
    const { changeOutside, onDisk } = await startApp();
    const { field, pageId } = await open();
    const note = field.value;
    act(() => field.focus());
    typeIn(field, 'ź');
    const first = `Z telefonu: jeden\n${note}`;
    await changeOutside(pageId, first);
    setText(field, note);
    const second = `Z telefonu: dwa\n${first}`;
    await changeOutside(pageId, second);
    await pass(PAUSE_MS);
    expect(field.value).toBe(second);

    // A composition given up, with one more change during it.
    fireEvent.compositionStart(field);
    const third = `Z telefonu: trzy\n${second}`;
    await changeOutside(pageId, third);
    expect(field.value).toBe(second);
    fireEvent.compositionEnd(field, { data: '' });
    await pass(PAUSE_MS);
    expect(await onDisk(pageId)).toBe(third);
    expect(field.value).toBe(third);
  });
});

describe('the title of a page', () => {
  it.each([
    ['isComposing', { key: 'Enter', isComposing: true }],
    ['keyCode 229', { key: 'Enter', keyCode: 229 }],
  ])('is not renamed by the Enter that ends a composition (%s)', async (_label, init) => {
    const { renames } = await startApp({ sourceMode: false });
    await act(async () => {
      await state().openPage(PAGE);
    });
    const title = screen.getByLabelText('Page title') as HTMLInputElement;
    act(() => title.focus());
    fireEvent.change(title, { target: { value: 'Zażółć gęśl' } });
    fireEvent.keyDown(title, init);
    await pass(PAUSE_MS);
    expect(renames).toEqual([]);
    expect(document.activeElement).toBe(title);
    expect(title).toHaveValue('Zażółć gęśl');

    fireEvent.change(title, { target: { value: 'Zażółć gęślą jaźń' } });
    fireEvent.keyDown(title, { key: 'Enter' });
    await waitFor(() =>
      expect(renames).toEqual([expect.objectContaining({ title: 'Zażółć gęślą jaźń' })]),
    );
  });

  it('is not renamed while the text of the page cannot be saved, and says why', async () => {
    const { refuse, renames } = await startApp();
    const { field } = await openPage();
    const title = screen.getByLabelText('Page title') as HTMLInputElement;
    const before = title.value;
    refuse();
    typeIn(field, TYPED);
    fireEvent.change(title, { target: { value: 'Zażółć gęślą jaźń' } });
    fireEvent.blur(title);
    await pass(PAUSE_MS);
    expect(renames).toEqual([]);
    expect(state().activePage?.title).toBe(before);
    expect(field.value).toContain(TYPED);
    expect(title).toHaveValue(before);
    expect(state().toasts.map((toast) => toast.message)).toContain(
      'Could not rename the page: No space left on device',
    );
  });

  it('is not renamed either when the save on its way is refused', async () => {
    const { answerWrite, holdNextWrite, refuse, renames } = await startApp();
    const { field } = await openPage();
    const title = screen.getByLabelText('Page title') as HTMLInputElement;
    refuse();
    holdNextWrite();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    fireEvent.change(title, { target: { value: 'Zażółć gęślą jaźń' } });
    fireEvent.blur(title);
    await pass(0);
    answerWrite();
    await pass(PAUSE_MS);
    expect(renames).toEqual([]);
    expect(messages()).toHaveLength(1);
    expect(state().toasts.map((toast) => toast.message)).toContain(
      'Could not rename the page: No space left on device',
    );
  });
});

describe('a page that gets another name or folder', () => {
  const NEW = 'page-nocny2-nowa';
  /** As in the real shell: a page renamed or moved has another id, and the old one is gone. */
  function followPath(client: BrulionClient) {
    const real = client.call.bind(client) as (m: string, p: unknown) => Promise<object>;
    vi.spyOn(client, 'call').mockImplementation((async (m: string, p: { pageId?: string }) => {
      if (m === 'page.rename' || m === 'page.move') {
        const page = await real('page.read', { pageId: PAGE });
        return { ...page, id: NEW, title: 'Nowa nazwa' };
      }
      if (p?.pageId === PAGE && m === 'page.write') {
        throw new RpcCallError('Page not found', 'not_found');
      }
      if (p?.pageId !== NEW) return real(m, p);
      const answered = await real(m, { ...p, pageId: PAGE });
      return m === 'page.read' || m === 'page.write'
        ? { ...answered, id: NEW, title: 'Nowa nazwa' }
        : answered;
    }) as never);
  }

  it.each([
    ['renamed', () => state().renamePage(PAGE, 'Nowa nazwa')],
    ['moved', () => state().movePage(PAGE, 'folder-projects')],
  ] as const)('keeps the text that cannot be saved, and saves it there (%s)', async (_way, go) => {
    const { allow, client, onDisk, refuse } = await startApp();
    const { field } = await openPage();
    followPath(client);
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    const told = messages();
    expect(told).toHaveLength(1);

    await begin(go);
    await pass(PAUSE_MS);
    expect(state().activePage?.id).toBe(NEW);
    noQuestion();
    expect(field.isConnected).toBe(true);
    expect(field.value).toContain(TYPED);
    expect(messages()).toEqual(told);
    typeIn(field, 'i dalej: żółw');
    allow();
    await pass(60_000);
    expect(messages()).toEqual([]);
    expect(await onDisk(PAGE)).toBe(field.value);
    expect(field.value).toContain(`${TYPED}\ni dalej: żółw`);
  });

  it('is asked about first when it is a day of the journal', async () => {
    const { client, refuse } = await startApp();
    const { field, pageId } = await openDay();
    const call = vi.spyOn(client, 'call');
    const moves = () =>
      call.mock.calls.filter(([method]) => method === 'page.rename' || method === 'page.move');
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    await begin(() => state().renamePage(pageId, 'Nowa nazwa'));
    await answer('Keep editing');
    await begin(() => state().movePage(pageId, 'folder-projects'));
    await answer('Keep editing');
    expect(moves()).toEqual([]);
    expect(field.value).toContain(TYPED);
    // Another page is nothing to it.
    await begin(() => state().renamePage(OTHER, 'Nowa nazwa'));
    noQuestion();
    expect(moves()).toHaveLength(1);
  });
});

describe('the journal in Source mode after the setting is turned off', () => {
  /** The setting is off, and the user stayed with the text of a day. */
  async function stayWithText() {
    const app = await startApp();
    const { field } = await openDay();
    app.refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    await begin(() => state().updateSettings({ editorSourceMode: false }));
    await answer('Keep editing');
    expect(field.isConnected).toBe(true);
    app.allow();
    return field;
  }

  it('shows blocks once the text is saved', async () => {
    const field = await stayWithText();
    await pass(60_000);
    expect(field.isConnected).toBe(false);
    expect(document.body).toHaveTextContent(TYPED);
  });

  it('shows them after the typing when a day is still typed in', async () => {
    const field = await stayWithText();
    act(() => field.focus());
    await pass(60_000);
    expect(messages()).toEqual([]);
    expect(field.isConnected).toBe(true);
    typeIn(field, 'i jeszcze: żółw');
    act(() => field.blur());
    await pass(PAUSE_MS);
    expect(field.isConnected).toBe(false);
    expect(document.body).toHaveTextContent('i jeszcze: żółw');
  });
});

describe('another view of the page (Outline, Reading, Ctrl+E)', () => {
  it('is shown once the user lets go of the text that cannot be saved', async () => {
    const { commands, onDisk, refuse } = await startApp();
    const { field } = await openPage();
    const page = screen.getByTestId('page-view');
    refuse();
    // (Nothing was tried yet: the switch tries.)
    typeIn(field, TYPED);
    for (const name of ['Reading', 'Outline', 'Document']) {
      await begin(() => fireEvent.click(within(page).getByRole('tab', { name })));
      await answer('Keep editing');
      expect(field.isConnected, name).toBe(true);
      expect(field.value, name).toContain(TYPED);
    }
    expect(messages()).toHaveLength(1);
    // Document and Outline are written in the note: not while the user stays in Source.
    expect(commands).toEqual([]);

    await begin(() => fireEvent.click(within(page).getByRole('tab', { name: 'Reading' })));
    await answer('Discard');
    expect(await within(page).findByTestId('page-reading-view')).not.toHaveTextContent(TYPED);
    expect(messages()).toEqual([]);
    expect(await onDisk(PAGE)).not.toContain(TYPED);
  });

  it('says why when the note cannot take the new view', async () => {
    const { commands, refuse } = await startApp();
    const { field } = await openPage();
    const page = screen.getByTestId('page-view');
    refuse();
    typeIn(field, TYPED);
    await begin(() => fireEvent.click(within(page).getByRole('tab', { name: 'Document' })));
    await answer('Discard');
    await waitFor(() =>
      expect(state().toasts.map((toast) => toast.message)).toEqual(['No space left on device']),
    );
    expect(commands).toEqual([
      expect.objectContaining({ command: { type: 'setMode', mode: 'document' } }),
    ]);
  });
});

describe('the Source of the split pane that cannot be saved', () => {
  it('stays in its pane until the user lets go of it, and lets the main view go', async () => {
    const { onDisk, refuse } = await startApp();
    await openPage();
    await act(async () => {
      await state().openInSplitPane(OTHER);
    });
    const pane = await screen.findByTestId('split-view-pane');
    const field = (await within(pane).findByLabelText('Page Markdown source')) as Field;
    refuse('io_error', OTHER);
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    expect(messages()).toHaveLength(1);

    // The main view goes where it likes.
    await act(async () => {
      await state().openPage('page-release');
    });
    noQuestion();
    expect(state().activePage?.id).toBe('page-release');

    for (const [way, go] of [
      ['closed', () => state().closeSplitPane()],
      ['another page', () => state().openInSplitPane(PAGE)],
      ['swapped', () => state().swapSplitPane()],
    ] as const) {
      await begin(go);
      await answer('Keep editing');
      expect(state().splitPageId, way).toBe(OTHER);
      expect(field.isConnected, way).toBe(true);
      expect(field.value, way).toContain(TYPED);
    }

    await begin(() => state().closeSplitPane());
    await answer('Discard');
    await waitFor(() => expect(state().splitPageId).toBeNull());
    expect(messages()).toEqual([]);
    expect(await onDisk(OTHER)).not.toContain(TYPED);
  });
});

describe('a swap of the panes with nothing to swap', () => {
  it('asks nothing', async () => {
    const { refuse } = await startApp();
    const { field } = await openPage();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    await begin(() => state().swapSplitPane());
    noQuestion();
    expect(messages()).toHaveLength(1);
  });
});

describe('Save asked for (Ctrl+S)', () => {
  it('says it again, though the message was closed', async () => {
    const { refuse } = await startApp();
    const { field } = await openPage();
    refuse();
    typeIn(field, TYPED);
    await pass(PAUSE_MS);
    act(() => state().dismissToast(state().toasts[0]!.id));
    await pass(30_000);
    expect(messages()).toEqual([]);
    fireEvent.keyDown(field, { key: 's', ctrlKey: true });
    await pass(0);
    expect(messages()).toHaveLength(1);
  });
});

describe('two texts that cannot be saved', () => {
  it('are asked about in one question', async () => {
    const { refuse } = await startApp();
    const { field } = await openPage();
    await act(async () => {
      await state().openInSplitPane(OTHER);
    });
    const pane = await screen.findByTestId('split-view-pane');
    const beside = (await within(pane).findByLabelText('Page Markdown source')) as Field;
    refuse();
    typeIn(field, TYPED);
    typeIn(beside, TYPED);
    await act(async () => {
      await Promise.allSettled(flushActiveEdits());
    });
    expect(messages()).toHaveLength(2);
    await begin(() => state().swapSplitPane());
    expect(within(await question()).getAllByText(/^Could not save your text in/)).toHaveLength(2);
    await answer('Keep editing');
  });
});
