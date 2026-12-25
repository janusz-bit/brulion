import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { QUIT_REQUESTED_EVENT } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';
import { installShell } from '@/test/desktopShell';

/**
 * App Lock in the windows beside the main one: each is a page of its own with a store of its own,
 * and hears from the shell alone that another window locked or unlocked the app.
 */

const PIN = '4829';
/** The one draft of the older versions, and what a notebook's own begins with. */
const OLD_DRAFT_KEY = 'brulion.quickCapture.draft.v1';
const DRAFT_KEY = 'brulion.quickCapture.draft.v2:';
const stored = () => {
  const key = Object.keys(window.localStorage).find((it) => it.startsWith(DRAFT_KEY));
  return key ? window.localStorage.getItem(key) : null;
};

/** The shell that every window asks; what this window asks of it is noted in `calls`. */
let shell: RpcTransport;
let calls: Array<{ method: RpcMethodName; params: unknown }>;
/** Runs before the shell answers this window's request. */
let before: Partial<Record<RpcMethodName, () => Promise<unknown>>>;
/** Keeps an event of the shell from this window for now. */
let hold: ((deliver: () => void) => void) | null;
/** The request that locks the app also finds that the encrypted notes' time was over. */
let timeOver: boolean;

const lockElsewhere = () => act(async () => void (await shell.call('lock.lock', {})));
const unlockElsewhere = () =>
  act(async () => void (await shell.call('lock.unlock', { passphrase: PIN })));
const asked = (method: RpcMethodName) => calls.filter((c) => c.method === method);
const lockScreen = () => screen.queryByTestId('lock-screen-overlay');

function open(
  kind: 'page' | 'quick-capture' | 'tray-calendar' | null,
  pageId?: string,
  givenText?: string,
) {
  const transport: RpcTransport = {
    ...shell,
    call: async (method, params) => {
      calls.push({ method, params });
      const hold = before[method];
      delete before[method];
      await hold?.();
      return shell.call(method, params);
    },
    subscribe: (listener) =>
      shell.subscribe((event) => {
        if (timeOver && event.type === 'encryption.locked') listener({ ...event, timeOver: true });
        if (hold) hold(() => listener(event));
        else listener(event);
      }),
  };
  return render(
    <App
      client={new BrulionClient(transport)}
      windowKindOverride={kind}
      windowPageIdOverride={pageId ?? null}
      windowInitialTextOverride={givenText}
    />,
  );
}

function enterPin(pin: string) {
  const field = lockScreen()!.querySelector('input')!;
  fireEvent.change(field, { target: { value: pin } });
  fireEvent.submit(field.closest('form')!);
}

beforeEach(async () => {
  window.localStorage.clear();
  useAppStore.setState(useAppStore.getInitialState(), true);
  calls = [];
  before = {};
  hold = null;
  timeOver = false;
  shell = createMockTransport({ language: 'pl', platform: 'linux' });
  await shell.call('lock.configure', {
    currentPassphrase: 'brulion',
    newPassphrase: PIN,
    hint: 'Cztery cyfry żółwia',
  });
});

afterEach(() => {
  cleanup();
  window.history.replaceState(null, '', window.location.pathname);
  useAppStore.getState().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
});

describe('a note in a window of its own', () => {
  const BLOCK = 'Zażółć gęślą jaźń';
  let pageId: string;
  let title: string;

  beforeEach(async () => {
    const page = await shell.call('page.create', { title: 'Żółty notes' });
    await shell.call('page.write', { pageId: page.id, content: `- ${BLOCK}\n` });
    ({ id: pageId, title } = page);
  });

  const openedPage = async () => {
    open('page', pageId);
    await screen.findByText(BLOCK);
  };

  it('shows the lock taken in another window and opens with the unlock there', async () => {
    await openedPage();
    expect(document.title).toContain(title);

    await lockElsewhere();
    expect(lockScreen()).toHaveTextContent('Cztery cyfry żółwia');
    expect(document.title).toBe('Brulion');

    await unlockElsewhere();
    expect(lockScreen()).toBeNull();
    expect(screen.getByText(BLOCK)).toBeInTheDocument();
    expect(document.title).toContain(title);
  });

  it('is not named by its title in the list of windows while the app is locked', async () => {
    const titles: unknown[] = [];
    await openedPage();
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'page-1' }, currentWebview: { label: 'page-1' } },
      invoke: async (command: string, args: { value?: unknown }) => {
        if (command === 'plugin:window|set_title') titles.push(args.value);
        return null;
      },
    };
    await lockElsewhere();
    await waitFor(() => expect(titles).toEqual(['Brulion']));
    await unlockElsewhere();
    await waitFor(() => expect(titles).toEqual(['Brulion', `${title} — Brulion`]));
  });

  it('takes no shortcut behind the lock', async () => {
    const other = await shell.call('page.create', { title: 'Druga strona' });
    await openedPage();
    await act(async () => void (await useAppStore.getState().openPage(other.id)));
    await waitFor(() => expect(screen.getByTestId('page-window-back-btn')).toBeEnabled());
    const returned = vi.fn(async () => null);
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = { invoke: returned };

    await lockElsewhere();
    const pinField = lockScreen()!.querySelector('input')!;
    for (const target of [window, pinField]) {
      fireEvent.keyDown(target, { key: 'ArrowLeft', altKey: true });
      fireEvent.keyDown(target, { key: 'M', ctrlKey: true, shiftKey: true });
      fireEvent.keyDown(target, { key: 'w', ctrlKey: true });
    }
    // The note's own, which its view listens for, and with it the WebView's.
    expect(fireEvent.keyDown(pinField, { key: 'f', ctrlKey: true })).toBe(false);
    expect(fireEvent.keyDown(pinField, { key: 'F3' })).toBe(false);
    // The field's own stay.
    expect(fireEvent.keyDown(pinField, { key: 'v', ctrlKey: true })).toBe(true);
    await act(async () => {});
    expect(screen.getByTestId('page-window-title')).toHaveTextContent('Druga strona');
    expect(screen.queryByTestId('in-file-find-bar')).toBeNull();
    const commands = (returned.mock.calls as unknown as Array<[string]>).map(([c]) => c);
    expect(commands).not.toContain('desktop_return_to_main');
    expect(commands).not.toContain('plugin:window|close');

    await unlockElsewhere();
    fireEvent.keyDown(window, { key: 'ArrowLeft', altKey: true });
    await waitFor(() => expect(screen.getByTestId('page-window-title')).toHaveTextContent(title));
  });

  // No blur of the test's own: the lock screen takes the focus from the field, as in the app.
  it.each([
    {
      where: 'a block',
      open: () => fireEvent.click(screen.getByText(BLOCK)),
      field: () => document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]'),
      typed: `${BLOCK} i źdźbło`,
      saved: `- ${BLOCK} i źdźbło`,
    },
    {
      where: 'the "add a block" row',
      open: () => fireEvent.click(screen.getByTestId('outliner-append-trigger')),
      field: () => screen.queryByTestId<HTMLTextAreaElement>('outliner-append-input'),
      typed: 'źdźbło trawy',
      saved: `- ${BLOCK}\n- źdźbło trawy`,
    },
  ])('saves after the unlock what was typed into $where when the lock came', async (c) => {
    await openedPage();
    c.open();
    await waitFor(() => expect(c.field()).toHaveFocus());
    fireEvent.change(c.field()!, { target: { value: c.typed } });

    await lockElsewhere();
    expect(lockScreen()).toContainElement(document.activeElement as HTMLElement);
    await unlockElsewhere();
    const content = async () => (await shell.call('page.read', { pageId })).content.trimEnd();
    await waitFor(async () => expect(await content()).toBe(c.saved));
    // It is left then, as by any other way out of it, and nothing is saved twice.
    await waitFor(() => expect(c.field()).toBeNull());
    await act(async () => {});
    expect(await content()).toBe(c.saved);
    // (Not by its text alone: the spelling check splits it.)
    expect(screen.getByTestId('page-window-shell')).toHaveTextContent(c.typed);
    const saves = asked('editor.command').filter((call) =>
      JSON.stringify(call.params).includes(c.typed),
    );
    expect(saves).toHaveLength(1);
  });

  it('renames the note after the unlock as its title was being typed when the lock came', async () => {
    await openedPage();
    const field = document.querySelector<HTMLInputElement>('.page-title-input')!;
    field.focus();
    fireEvent.change(field, { target: { value: 'Żółty notes Łucji' } });

    await lockElsewhere();
    expect(field).not.toHaveFocus();
    await unlockElsewhere();
    await waitFor(() =>
      expect(screen.getByTestId('page-window-title')).toHaveTextContent('Żółty notes Łucji'),
    );
    expect(asked('page.rename')).toHaveLength(1);
  });

  it.each([
    ['before the refusal', false],
    ['after it', true],
  ])('reads its note after the unlock when the lock came first and is told %s', async (_, late) => {
    let refused = () => {};
    const answered = new Promise<void>((resolve) => (refused = resolve));
    const events: Array<() => void> = [];
    if (late) hold = (deliver) => events.push(deliver);
    before['page.read'] = async () => {
      await shell.call('lock.lock', {});
      setTimeout(refused, 20);
    };
    open('page', pageId);
    await act(() => answered);
    hold = null;
    act(() => events.forEach((deliver) => deliver()));
    expect(lockScreen()).not.toBeNull();

    await unlockElsewhere();
    await screen.findByText(BLOCK);
    expect(screen.getByTestId('page-window-title')).toHaveTextContent(title);
  });

  it('opens its note once the app that was started locked is unlocked in the main window', async () => {
    await shell.call('lock.lock', {});
    open('page', pageId);
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    expect(asked('page.read')).toEqual([]);

    await unlockElsewhere();
    await screen.findByText(BLOCK);
    expect(lockScreen()).toBeNull();
  });

  it('reads the notebook once after an unlock of its own, which it also hears of', async () => {
    await shell.call('lock.lock', {});
    open('page', pageId);
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    enterPin(PIN);
    await screen.findByText(BLOCK);
    expect(asked('app.bootstrap')).toHaveLength(2);

    await lockElsewhere();
    const read = asked('tree.list').length;
    enterPin(PIN);
    await waitFor(() => expect(lockScreen()).toBeNull());
    await waitFor(() => expect(asked('tree.list')).toHaveLength(read + 1));
    await act(async () => {});
    expect(asked('tree.list')).toHaveLength(read + 1);
    expect(asked('app.bootstrap')).toHaveLength(2);
  });

  it('does not miss an unlock that comes while it is starting', async () => {
    await shell.call('lock.lock', {});
    before['settings.get'] = () => shell.call('lock.unlock', { passphrase: PIN });
    open('page', pageId);
    await screen.findByText(BLOCK);
    expect(lockScreen()).toBeNull();
  });

  it('keeps the app open while the user writes in it', async () => {
    await openedPage();
    fireEvent.keyDown(document.body, { key: 'ż' });
    expect(asked('lock.activity').map((c) => c.params)).toContainEqual({ event: 'activity' });
  });
});

// The lock of the encrypted notes is told apart from the app's and before it (`encryption.locked`),
// and when their time was over the window saves at once what is typed — into a shell that is locked.
describe('a window that shows an encrypted note, locked with the app by another window', () => {
  const SECRET = 'page-secret.mdenc';
  const SECRET_PHRASE = 'BRULION-VAULT-2026';
  const BLOCK = 'Zażółć gęślą jaźń';
  const state = () => useAppStore.getState();

  const places = {
    'a block': async (typed: string) => {
      fireEvent.click(document.querySelector('[data-block-id] .block-content')!);
      const field = await waitFor(() => {
        const found = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
        expect(found).toHaveFocus();
        return found!;
      });
      expect(field.value).toBe(BLOCK);
      fireEvent.change(field, { target: { value: `${BLOCK} ${typed}` } });
      return `- ${BLOCK} ${typed}`;
    },
    'the row': async (typed: string) => {
      fireEvent.click(screen.getAllByTestId('outliner-append-trigger')[0]!);
      const field = await screen.findByTestId('outliner-append-input');
      fireEvent.change(field, { target: { value: typed } });
      return `- ${BLOCK}\n- ${typed}`;
    },
    'the Source editor': async (typed: string) => {
      const [field] = (await screen.findAllByTestId('source-editor')) as [HTMLTextAreaElement];
      expect(field.value).toContain(BLOCK);
      fireEvent.change(field, { target: { value: `${field.value.trimEnd()}\n- ${typed}\n` } });
      return `- ${BLOCK}\n- ${typed}`;
    },
  };

  it.each([
    { place: 'a block', over: false },
    { place: 'a block', over: true },
    { place: 'the row', over: false },
    { place: 'the row', over: true },
    { place: 'the Source editor', over: false },
    { place: 'the Source editor', over: true },
  ] as const)('keeps what is typed into $place of the plain note beside it (time over: $over)', async ({ place, over }) => {
    const { id: pageId } = await shell.call('page.create', { title: 'Żółty notes' });
    await shell.call('page.write', { pageId, content: `- ${BLOCK}\n` });
    if (place === 'the Source editor') {
      await shell.call('settings.set', { patch: { editorSourceMode: true } });
    }
    open(null);
    await waitFor(() => expect(state().ready).toBe(true));
    await act(async () => {
      await state().openPage(pageId);
      await state().openInSplitPane(SECRET);
      await state().unlockEncryptedNote(SECRET, 'brulion');
    });
    await waitFor(() => expect(document.body.innerHTML).toContain(SECRET_PHRASE));
    const saved = await places[place]('i źdźbło');
    const content = async () => (await shell.call('page.read', { pageId })).content.trimEnd();
    /** A text that no field holds any more is handed over in a message (`useSayNotSaved`). */
    const notSaved = () => state().toasts.filter((toast) => toast.message.includes('źdźbło'));
    timeOver = over;

    await lockElsewhere();
    expect(lockScreen()).not.toBeNull();
    await waitFor(() => expect(document.body.innerHTML).not.toContain(SECRET_PHRASE));
    expect(notSaved()).toEqual([]);

    await unlockElsewhere();
    await waitFor(async () => expect(await content()).toBe(saved));
    await act(async () => {});
    expect(await content()).toBe(saved);
    expect(notSaved()).toEqual([]);
    expect(JSON.stringify(state().splitPage)).not.toContain(SECRET_PHRASE);
  });

  it.each([
    { kind: null, over: false },
    { kind: null, over: true },
    { kind: 'page', over: false },
    { kind: 'page', over: true },
  ] as const)('says that a block of the note itself is not saved (window: $kind, time over: $over)', async ({ kind, over }) => {
    open(kind, SECRET);
    await waitFor(() => expect(state().ready).toBe(true));
    await act(async () => {
      await state().openPage(SECRET);
      await state().unlockEncryptedNote(SECRET, 'brulion');
    });
    await waitFor(() => expect(document.body.innerHTML).toContain(SECRET_PHRASE));
    await places['the row']('źdźbło');
    timeOver = over;

    await lockElsewhere();
    await unlockElsewhere();
    expect(lockScreen()).toBeNull();
    // Its key went with the lock: the text cannot be saved, nor handed over any more.
    await waitFor(() => expect(state().toasts.filter((toast) => toast.durationMs === 0)).toHaveLength(1));
    const [toast] = state().toasts.filter((item) => item.durationMs === 0);
    expect(toast!.message).toContain('page-secret');
    expect(screen.getByText(toast!.message)).toBeVisible();
    expect(toast!.onAction).toBeUndefined();
    expect(JSON.stringify(state().toasts)).not.toContain('źdźbło');
    expect(document.body.innerHTML).not.toContain('źdźbło');
  });
});

describe('quick capture', () => {
  const captured = () =>
    asked('journal.capture').map((c) => (c.params as RpcParams<'journal.capture'>).text);
  const field = () => screen.findByTestId<HTMLTextAreaElement>('capture-textarea');

  it('of an app started locked shows the lock and keeps what was typed until the unlock', async () => {
    await shell.call('lock.lock', {});
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    open('quick-capture');
    const early = await screen.findByTestId<HTMLTextAreaElement>('capture-early-textarea');
    fireEvent.change(early, { target: { value: 'Kupić chleb żytni' } });
    await act(async () => answer());
    await waitFor(() => expect(lockScreen()).toHaveTextContent('Cztery cyfry żółwia'));
    expect(captured()).toEqual([]);

    await unlockElsewhere();
    expect((await field()).value).toBe('Kupić chleb żytni');
    expect(lockScreen()).toBeNull();
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(captured()).toEqual(['Kupić chleb żytni']));
    expect(stored()).toBeNull();
  });

  it('has the text again, after the earlier draft, when the app was quit without an unlock', async () => {
    window.localStorage.setItem(OLD_DRAFT_KEY, 'Wcześniejsza myśl');
    await shell.call('lock.lock', {});
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    const { unmount } = open('quick-capture', undefined, 'https://przykład.pl');
    fireEvent.change(await screen.findByTestId('capture-early-textarea'), {
      target: { value: 'Oddać książkę Łucji' },
    });
    await act(async () => answer());
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    unmount();
    useAppStore.getState().dispose();

    await shell.call('lock.unlock', { passphrase: PIN });
    open('quick-capture');
    expect((await field()).value).toBe(
      'Wcześniejsza myśl\nhttps://przykład.pl Oddać książkę Łucji',
    );
  });

  /** Today's page is encrypted, as the shell says it also behind the lock. */
  const encryptToday = (isPageOpen: () => boolean) => {
    const plain = shell;
    shell = {
      ...plain,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        const isAsked = (params as { pageId?: string }).pageId === 'journals/dzis.mdenc';
        if (method === 'encryption.status' && isAsked) {
          return { isEncryptedNote: true, isUnlocked: isPageOpen() } as unknown as RpcResult<M>;
        }
        const answer = await plain.call(method, params);
        if (method === 'app.bootstrap') return { ...answer, todayEncrypted: true };
        if (method !== 'journal.list') return answer;
        const list = answer as RpcResult<'journal.list'>;
        const days = list.days.map((day) =>
          day.isToday
            ? { ...day, pageId: 'journals/dzis.mdenc', blocks: [], encrypted: true }
            : day,
        );
        return { ...list, days } as RpcResult<M>;
      },
    };
  };

  it.each([
    { today: 'plain', kept: 'Prezent dla Łucji' },
    { today: 'encrypted', kept: null },
  ])('stores what is typed behind the lock only once today is known ($today)', async ({ today, kept }) => {
    if (today === 'encrypted') encryptToday(() => false);
    await shell.call('lock.lock', {});
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    open('quick-capture');
    fireEvent.change(await screen.findByTestId('capture-early-textarea'), {
      target: { value: 'Prezent dla Łucji' },
    });
    expect(stored()).toBeNull();
    await act(async () => answer());
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    await waitFor(() => expect(asked('app.bootstrap').length).toBeGreaterThan(1));
    await act(async () => {});
    expect(stored()).toBe(kept);

    await unlockElsewhere();
    expect((await field()).value).toBe('Prezent dla Łucji');
    expect(stored()).toBe(kept);
  });

  it('hides a draft for an open encrypted today at the lock of the app, until its page is open', async () => {
    let isPageOpen = true;
    encryptToday(() => isPageOpen);
    open('quick-capture');
    fireEvent.change(await field(), { target: { value: 'Prezent dla Łucji' } });
    await act(async () => {});

    isPageOpen = false;
    await lockElsewhere();
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    expect(document.body.innerHTML).not.toContain('Prezent');
    expect(screen.queryByDisplayValue('Prezent dla Łucji')).toBeNull();
    await unlockElsewhere();
    expect((await field()).value).toBe('');
    expect(stored()).toBeNull();

    isPageOpen = true;
    fireEvent.focus(window);
    await waitFor(async () => expect((await field()).value).toBe('Prezent dla Łucji'));
  });

  it('hears that the main window locked the notes by hand, and that it decrypted the page', async () => {
    let isPageOpen = true;
    encryptToday(() => isPageOpen);
    const tell: Array<(event: ShellEvent) => void> = [];
    const { subscribe } = shell;
    shell = {
      ...shell,
      subscribe: (listener) => {
        tell.push(listener);
        return subscribe(listener);
      },
    };
    open('quick-capture');
    const told = (event: ShellEvent) => act(async () => tell.forEach((listener) => listener(event)));
    const isBack = async () => {
      fireEvent.focus(window);
      await act(async () => {});
      return (await field()).value;
    };
    const write = async (value: string) => {
      fireEvent.change(await field(), { target: { value } });
      await act(async () => {});
    };
    await isBack();

    await write('Prezent dla Łucji');
    await told({ type: 'encryption.locked', byHand: true });
    expect(await isBack()).toBe('');

    // The keys went with another notebook, or the app's lock: nobody meant the draft.
    await write('Prezent dla Zosi');
    isPageOpen = false;
    await told({ type: 'encryption.locked' });
    expect(await isBack()).toBe('');
    await told({ type: 'encryption.decrypted', pageId: 'journals/dzis.mdenc' });
    expect((await field()).value).toBe('Prezent dla Zosi');
    expect(stored()).toBeNull();
  });

  it('is asked about before a quit when it is in no file, also behind the lock', async () => {
    encryptToday(() => false);
    const app = installShell('quick-capture');
    const quits = () => app.commands.filter((command) => command.startsWith('quit_'));
    open('quick-capture');
    fireEvent.change(await field(), { target: { value: 'Prezent dla Łucji' } });
    await app.emit(QUIT_REQUESTED_EVENT);
    const question = await screen.findByRole('alertdialog');
    expect(question).toHaveTextContent('Twoja szybka notatka nie jest zapisana.');
    expect(quits()).toEqual(['quit_hold']);
    fireEvent.click(within(question).getByTestId('unsaved-source-keep'));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    expect((await field()).value).toBe('Prezent dla Łucji');

    await lockElsewhere();
    await app.emit(QUIT_REQUESTED_EVENT);
    expect(await screen.findByTestId('lock-unsaved-text')).toBeVisible();
    expect(quits()).toEqual(['quit_hold', 'quit_hold']);
    fireEvent.click(screen.getByTestId('lock-unsaved-text-discard'));
    await waitFor(() => expect(quits()).toEqual(['quit_hold', 'quit_hold', 'quit_request']));
  });

  it('of an app started locked is asked about before a quit, too', async () => {
    encryptToday(() => false);
    const app = installShell('quick-capture');
    await shell.call('lock.lock', {});
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    open('quick-capture');
    fireEvent.change(await screen.findByTestId('capture-early-textarea'), {
      target: { value: 'Prezent dla Łucji' },
    });
    await act(async () => answer());
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    await app.emit(QUIT_REQUESTED_EVENT);
    expect(await screen.findByTestId('lock-unsaved-text')).toBeVisible();
    expect(app.commands).toContain('quit_hold');
    expect(app.commands).not.toContain('quit_app');
  });

  it('has a text once that is typed on between the unlock and the notebook', async () => {
    await shell.call('lock.lock', {});
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    open('quick-capture');
    fireEvent.change(await screen.findByTestId('capture-early-textarea'), {
      target: { value: 'Kupić chleb' },
    });
    await act(async () => answer());
    await waitFor(() => expect(stored()).toBe('Kupić chleb'));

    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    await unlockElsewhere();
    const early = await screen.findByTestId<HTMLTextAreaElement>('capture-early-textarea');
    expect(early.value).toBe('Kupić chleb');
    fireEvent.change(early, { target: { value: 'Kupić chleb żytni' } });
    await act(async () => answer());
    expect((await field()).value).toBe('Kupić chleb żytni');
    await waitFor(() => expect(stored()).toBe('Kupić chleb żytni'));
  });

  it.each([
    { what: 'typed', given: undefined, early: 'Kup mleko', text: 'Wcześniejsza myśl\nKup mleko' },
    {
      what: 'handed over',
      given: 'https://przykład.pl',
      early: '',
      text: 'Wcześniejsza myśl\nhttps://przykład.pl',
    },
  ])('says that an earlier draft stands before what was $what', async ({ given, early, text }) => {
    window.localStorage.setItem(OLD_DRAFT_KEY, 'Wcześniejsza myśl');
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    open('quick-capture', undefined, given);
    const typing = await screen.findByTestId('capture-early-textarea');
    if (early) fireEvent.change(typing, { target: { value: early } });
    await act(async () => answer());

    expect((await field()).value).toBe(text);
    const bar = screen.getByTestId('capture-draft-restored');
    fireEvent.click(within(bar).getByRole('button'));
    expect((await field()).value).toBe('');
  });

  it('made by the shell behind the lock has no field for a PIN typed before the lock screen', async () => {
    window.history.replaceState(null, '', '?locked=1');
    await shell.call('lock.lock', {});
    let answer = () => {};
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    open('quick-capture');
    await screen.findByTestId('window-root');
    expect(document.querySelector('textarea, input')).toBeNull();
    await act(async () => answer());
    await waitFor(() => expect(lockScreen()).not.toBeNull());
    expect(screen.queryByTestId('capture-early-textarea')).toBeNull();

    // The notebook takes its time after the unlock too: what is typed then is the capture's.
    before['app.bootstrap'] = () => new Promise<void>((resolve) => (answer = resolve));
    await unlockElsewhere();
    const early = await screen.findByTestId('capture-early-textarea');
    expect(early).toHaveFocus();
    fireEvent.change(early, { target: { value: 'mleko' } });
    await act(async () => answer());
    expect((await field()).value).toBe('mleko');
    expect(screen.queryByTestId('capture-draft-restored')).toBeNull();
  });

  it('locked in another window keeps its text, takes no key and saves it after the unlock', async () => {
    open('quick-capture');
    fireEvent.keyDown(await field(), { key: 'Z' });
    expect(asked('lock.activity').map((c) => c.params)).toEqual([{ event: 'activity' }]);
    fireEvent.change(await field(), { target: { value: 'Zadzwonić do Łucji' } });

    await lockElsewhere();
    const pinField = lockScreen()!.querySelector('input')!;
    fireEvent.keyDown(pinField, { key: 'Enter', ctrlKey: true });
    await act(async () => {});
    expect(captured()).toEqual([]);

    enterPin(PIN);
    await waitFor(() => expect(lockScreen()).toBeNull());
    expect((await field()).value).toBe('Zadzwonić do Łucji');
    await waitFor(async () => expect(await field()).toHaveFocus());
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(captured()).toEqual(['Zadzwonić do Łucji']));
  });
});

describe("the tray's calendar", () => {
  it('hides the days behind the lock and shows them after the unlock elsewhere', async () => {
    open('tray-calendar');
    const calendar = await screen.findByTestId('tray-popup');
    await waitFor(() => expect(within(calendar).getAllByRole('button').length).toBeGreaterThan(7));
    fireEvent.pointerDown(calendar);
    expect(asked('lock.activity').map((c) => c.params)).toEqual([{ event: 'activity' }]);

    await lockElsewhere();
    expect(within(screen.getByTestId('tray-popup')).getAllByRole('button')).toEqual([
      screen.getByTestId('tray-unlock-btn'),
    ]);
    await unlockElsewhere();
    expect(screen.queryByTestId('tray-unlock-btn')).toBeNull();
    expect(within(screen.getByTestId('tray-popup')).getAllByRole('button').length).toBeGreaterThan(7);
  });
});
