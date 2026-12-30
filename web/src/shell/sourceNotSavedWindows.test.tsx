import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, RpcCallError, type RpcTransport } from '@/rpc';
import { flushActiveEdits } from '@/shell/draftFlush';
import { SOURCE_RETRY_FIRST_MS } from '@/shell/sourceSaves';
import { useAppStore } from '@/store/appStore';
import { installShell, removeShell } from '@/test/desktopShell';

/**
 * A window of the desktop app that closes, and the app that quits, with a text of the Source editor
 * that cannot be saved: the shell waits for the user's answer, and nothing typed goes unasked.
 */

const PAGE = 'page-nocny2';
const TYPED = 'Dopisane: źdźbło, ąćęłńóśźż';

async function open(kind: 'page' | null, label: string) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const file = { isWritable: true, code: 'io_error' };
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: unknown) => {
      if (method === 'page.write' && !file.isWritable) {
        throw new RpcCallError('No space left on device', file.code);
      }
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  const shell = installShell(label);
  render(
    <App
      client={new BrulionClient(transport)}
      windowKindOverride={kind}
      windowPageIdOverride={kind ? PAGE : null}
    />,
  );
  await screen.findByTestId(kind ? 'page-window-shell' : 'journal-view');
  await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
  await act(async () => {
    await useAppStore.getState().updateSettings({ editorSourceMode: true });
    await useAppStore.getState().openPage(PAGE);
  });
  const field = (await screen.findByLabelText('Page Markdown source')) as HTMLTextAreaElement;
  const type = () =>
    fireEvent.change(field, { target: { value: `${field.value}\n${TYPED}` } });
  const onDisk = async () => (await base.call('page.read', { pageId: PAGE })).content;
  return { base, field, file, onDisk, shell, type };
}

const question = () => screen.findByRole('alertdialog', { name: 'Unsaved changes' });
const answer = async (name: 'Discard' | 'Keep editing') => {
  fireEvent.click(within(await question()).getByRole('button', { name }));
  await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
};
const lock = (locked: boolean) =>
  act(async () => {
    if (locked) await useAppStore.getState().lockVault();
    else await useAppStore.getState().unlockVault('brulion');
  });
/** Longer than an answer of the shell takes here. */
const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
  removeShell();
  vi.restoreAllMocks();
});

describe('the app asked to quit', () => {
  const QUIT = 'brulion://quit-requested';
  const quits = (commands: string[]) => commands.filter((command) => command.startsWith('quit_'));
  /** How often the other windows were told that the app stays. */
  const calledOff = (commands: string[]) =>
    commands.filter((command) => command === 'plugin:event|emit').length;

  it('saves what is typed and quits', async () => {
    const { onDisk, shell, type } = await open(null, 'main');
    type();
    await shell.emit(QUIT);
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_app']));
    expect(await onDisk()).toContain(TYPED);
  });

  it('stays and asks when the text cannot be saved, and quits when the user lets go of it', async () => {
    const { field, file, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    await shell.emit(QUIT);
    expect(await question()).toHaveTextContent('No space left on device');
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    await answer('Keep editing');
    await settle();
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    expect(calledOff(shell.commands)).toBe(1);
    expect(field.value).toContain(TYPED);

    await shell.emit(QUIT);
    await answer('Discard');
    await waitFor(() =>
      expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_hold', 'quit_request']),
    );
    expect(calledOff(shell.commands)).toBe(1);
    // The shell asks once more, and nothing is left to save.
    await shell.emit(QUIT);
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_app'));
  });

  it('asks once in a quit that another window has go on, and not after one called it off', async () => {
    const { field, file, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    await shell.emit(QUIT);
    const asked = await question();
    // "Discard" in the window of a note: the shell asks every window once more.
    await shell.emit(QUIT);
    await settle();
    expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_hold']);
    expect(await question()).toBe(asked);
    expect(calledOff(shell.commands)).toBe(0);

    // "Keep editing" there: the app stays, and the text with it.
    await shell.emit('brulion://quit-called-off');
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await settle();
    expect(calledOff(shell.commands)).toBe(0);
    expect(field.value).toContain(TYPED);
    await screen.findByText(/^Could not save “.+” \(No space left on device\)\./);
    expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_hold']);
  });

  it('preserves open-notebook Source text when Discard is followed by quit-called-off, re-shows toast, and asks again on the next quit', async () => {
    const { field, file, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    await shell.emit(QUIT);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    expect(field.value).toContain(TYPED);

    // Rust's second round-trip while another window is still answering does not re-ask.
    await shell.emit(QUIT);
    await waitFor(() =>
      expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request', 'quit_app']),
    );
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(field.value).toContain(TYPED);

    // The other window chooses "Keep editing": text stays intact and the error toast returns.
    await shell.emit('brulion://quit-called-off');
    await settle();
    expect(field.value).toContain(TYPED);
    await screen.findByText(/^Could not save “.+” \(No space left on device\)\./);

    // A later quit MUST ask again instead of silently calling quit_app.
    await shell.emit(QUIT);
    expect(await question()).toHaveTextContent('No space left on device');
    await answer('Keep editing');
    await settle();
    expect(field.value).toContain(TYPED);
  });

  it('preserves open-notebook Source text and resets quit Discard when quit_request fails', async () => {
    const { field, file, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    shell.answers.set('quit_request', () => Promise.reject(new Error('IPC quit_request failed')));

    await shell.emit(QUIT);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    await settle();

    // Text stays intact and the error toast is restored.
    expect(field.value).toContain(TYPED);
    await screen.findByText(/^Could not save “.+” \(No space left on device\)\./);

    // The next quit asks again.
    await shell.emit(QUIT);
    expect(await question()).toHaveTextContent('No space left on device');
    await answer('Keep editing');
  });

  it('preserves open-notebook Source text and resets quit Discard when a peer asking window dies', async () => {
    const origBC = globalThis.BroadcastChannel;
    Object.defineProperty(globalThis, 'BroadcastChannel', {
      value: undefined,
      configurable: true,
      writable: true,
    });
    try {
      const { field, file, shell, type } = await open(null, 'main');
      file.isWritable = false;
      type();

      await shell.emit(QUIT);
      // A peer window announces via storage event that it is asking about the same quit.
      await act(async () => {
        window.dispatchEvent(
          new StorageEvent('storage', {
            key: 'brulion:quit-liveness',
            newValue: JSON.stringify({
              message: { type: 'asking', from: 'dead-peer-window' },
              n: 'dead-peer-window:1',
            }),
          }),
        );
      });
      await answer('Discard');
      await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
      expect(field.value).toContain(TYPED);

      // Wait for the real liveness watchdog (2s interval + 350ms ping timeout).
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 2_600));
      });

      expect(field.value).toContain(TYPED);
      await screen.findByText(/^Could not save “.+” \(No space left on device\)\./);

      // After the peer died, the next quit asks again.
      await shell.emit(QUIT);
      expect(await question()).toHaveTextContent('No space left on device');
      await answer('Keep editing');
    } finally {
      Object.defineProperty(globalThis, 'BroadcastChannel', {
        value: origBC,
        configurable: true,
        writable: true,
      });
    }
  });

  it('stays when the text gets saved while the question is open: only an answer quits', async () => {
    const { file, onDisk, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    await shell.emit(QUIT);
    await question();
    file.isWritable = true;
    // (One of the tries that go on by the clock; `sourceSaves.test.ts` has them.)
    await act(async () => {
      await Promise.allSettled(flushActiveEdits());
    });
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await settle();
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    expect(calledOff(shell.commands)).toBe(1);
    expect(await onDisk()).toContain(TYPED);

    // Nothing holds up the next one.
    await shell.emit(QUIT);
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_app']));
  });

  it('behind the lock stays when the unlock has the text saved', async () => {
    const { file, onDisk, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    await lock(true);
    await shell.emit(QUIT);
    await screen.findByTestId('lock-unsaved-text');
    file.isWritable = true;
    await lock(false);
    // (The unlock has it saved, not the next try by the clock.)
    await waitFor(async () => expect(await onDisk()).toContain(TYPED), {
      timeout: SOURCE_RETRY_FIRST_MS / 2,
    });
    await settle();
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it.each(['io_error', 'locked'])(
    'behind the lock stays, says so without a name, and asks after the unlock (%s)',
    async (code) => {
      const { field, file, onDisk, shell, type } = await open(null, 'main');
      const name = useAppStore.getState().activePage!.title;
      file.isWritable = false;
      file.code = code;
      type();
      await lock(true);
      await shell.emit(QUIT);
      const notice = await screen.findByTestId('lock-unsaved-text');
      expect(notice).toHaveTextContent(
        'Some of your work is not saved. Unlock Brulion to keep it.',
      );
      expect(quits(shell.commands)).toEqual(['quit_hold']);
      expect(screen.queryByRole('alertdialog')).toBeNull();
      expect(screen.getByTestId('lock-screen-overlay')).not.toHaveTextContent(name);

      file.code = 'io_error';
      await lock(false);
      await question();
      await answer('Keep editing');
      await settle();
      expect(quits(shell.commands)).toEqual(['quit_hold']);
      expect(field.value).toContain(TYPED);
      expect(await onDisk()).not.toContain(TYPED);
    },
  );

  it('behind the lock goes when the user lets go of the text there', async () => {
    const { file, shell, type } = await open(null, 'main');
    file.isWritable = false;
    type();
    await lock(true);
    await shell.emit(QUIT);
    fireEvent.click(await screen.findByRole('button', { name: 'Discard unsaved work' }));
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    expect(screen.queryByTestId('lock-unsaved-text')).toBeNull();
  });
});

describe('a note in a window of its own', () => {
  const CLOSE = 'tauri://close-requested';
  const closed = (commands: string[]) =>
    commands.filter((command) => command === 'plugin:window|destroy').length;
  /** How often the shell was told to wait for the user's answer. */
  const held = (commands: string[]) =>
    commands.filter((command) => command === 'window_hold').length;

  it('saves what is typed before it closes', async () => {
    const { onDisk, shell, type } = await open('page', 'page-1');
    type();
    await shell.emit(CLOSE);
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
    expect(await onDisk()).toContain(TYPED);
    expect(held(shell.commands)).toBe(0);
  });

  it('says that the text cannot be saved, and asks before it closes with it', async () => {
    const { field, file, shell, type } = await open('page', 'page-1');
    file.isWritable = false;
    type();
    await screen.findByText(/^Could not save “.+” \(No space left on device\)\./, undefined, {
      timeout: 3000,
    });
    await shell.emit(CLOSE);
    await question();
    // The shell ends a window that says nothing: it hears that the user is asked.
    expect(held(shell.commands)).toBe(1);
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    expect(field.value).toContain(TYPED);

    await shell.emit(CLOSE);
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
    expect(held(shell.commands)).toBe(2);
  });

  it('asks again on its own close button after Discard to a quit that waits on another window (notebook away)', async () => {
    const QUIT = 'brulion://quit-requested';
    const quits = (commands: string[]) => commands.filter((command) => command.startsWith('quit_'));
    const { base, field, file, shell, type } = await open('page', 'page-1');
    file.isWritable = false;
    type();
    await act(async () => {
      await Promise.allSettled(flushActiveEdits());
    });
    // Another notebook opens in the main window while this window keeps its unsaved Polish text.
    await act(async () => {
      await base.call('vault.open', { path: '/home/jan/Drugi żółty' });
    });
    await screen.findByTestId('page-window-away');

    // Window A answers "Discard" to the quit; Window B is still answering.
    await shell.emit(QUIT);
    expect(await question()).toHaveTextContent('The notebook it belongs to is not open now');
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));

    // The second quit round-trip from Rust does NOT ask Window A again.
    await shell.emit(QUIT);
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request', 'quit_app']));
    expect(screen.queryByRole('alertdialog')).toBeNull();

    // Closing Window A by its own button while Window B still waits MUST ask again.
    await shell.emit(CLOSE);
    expect(await question()).toHaveTextContent('The notebook it belongs to is not open now');
    expect(held(shell.commands)).toBe(1);
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    expect(field.value).toContain(TYPED);

    // Calling off the quit resets the remembered quit discard so the next quit asks again.
    await shell.emit('brulion://quit-called-off');
    await shell.emit(QUIT);
    expect(await question()).toHaveTextContent('The notebook it belongs to is not open now');
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_request'));

    // Explicitly answering "Discard" on the window's own close button closes cleanly without double-prompting.
    await shell.emit(CLOSE);
    await question();
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
  });

  it('asks again on its own close button when new Source text is typed after Discard to a waiting quit (open notebook)', async () => {
    const QUIT = 'brulion://quit-requested';
    const quits = (commands: string[]) => commands.filter((command) => command.startsWith('quit_'));
    const { field, file, shell, type } = await open('page', 'page-1');
    file.isWritable = false;
    type();
    await shell.emit(QUIT);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    await shell.emit(QUIT);
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_app'));

    // New unsaved Source text (with Polish diacritics) typed before the window closes.
    const next = 'Nowy wpis: gęślą jaźń ąćęłńóśźż';
    fireEvent.change(field, { target: { value: `${field.value}\n${next}` } });
    await shell.emit(CLOSE);
    await question();
    expect(held(shell.commands)).toBe(1);
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    expect(field.value).toContain(next);

    await shell.emit(CLOSE);
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
  });

  it('keeps open-notebook Source text on Discard to a waiting quit, still asks on own close without new edits, and re-arms quit when edited', async () => {
    const QUIT = 'brulion://quit-requested';
    const quits = (commands: string[]) => commands.filter((command) => command.startsWith('quit_'));
    const { field, file, shell, type } = await open('page', 'page-1');
    file.isWritable = false;
    type();
    await shell.emit(QUIT);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    expect(field.value).toContain(TYPED);

    // Rust's second quit round-trip does not ask again.
    await shell.emit(QUIT);
    await waitFor(() =>
      expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request', 'quit_app']),
    );
    expect(screen.queryByRole('alertdialog')).toBeNull();

    // Closing Window A by its own button STILL asks even without typing new text.
    await shell.emit(CLOSE);
    await question();
    expect(held(shell.commands)).toBe(1);
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    expect(field.value).toContain(TYPED);

    // Editing the text after Discard to a waiting quit re-arms the quit prompt too.
    const edited = 'Poprawiony wpis: ąćęłńóśźż';
    fireEvent.change(field, { target: { value: `${field.value}\n${edited}` } });
    await shell.emit(QUIT);
    await question();
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_request'));
    expect(field.value).toContain(edited);

    // Explicit Discard on the window's own close button drops the text and closes.
    await shell.emit(CLOSE);
    await question();
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
  });

  it('stays behind the lock too, until the text is let go of', async () => {
    const { file, shell, type } = await open('page', 'page-1');
    file.isWritable = false;
    type();
    await lock(true);
    await shell.emit(CLOSE);
    await screen.findByTestId('lock-unsaved-text');
    await settle();
    expect(held(shell.commands)).toBe(1);
    expect(closed(shell.commands)).toBe(0);
    fireEvent.click(screen.getByRole('button', { name: 'Discard unsaved work' }));
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
  });

  it('writes nothing into the note of the same name in the notebook the main window opened', async () => {
    const { base, field, file, onDisk, type } = await open('page', 'page-1');
    const path = '~/Brulion';
    const before = await onDisk();
    /** The main window opens the notebook at `vault`, where the note reads `content`. */
    const openedInMain = (vault: string, content: string) =>
      act(async () => {
        await base.call('vault.open', { path: vault });
        await base.call('page.write', { pageId: PAGE, content });
      });
    const save = () =>
      act(async () => {
        await Promise.allSettled(flushActiveEdits());
      });
    file.isWritable = false;
    type();
    await save();
    file.isWritable = true;
    const other = '# Drugi\n\nTekst z drugiego notatnika: żółw';
    await openedInMain('/home/jan/Drugi', other);
    const banner = await screen.findByTestId('page-window-away');
    expect(banner).toHaveTextContent('which is not open now. Your unsaved text stays in this window');
    await save();
    expect(await onDisk()).toBe(other);
    expect(useAppStore.getState().activePage?.content).toBe(before);
    expect(field.value).toBe(`${before}\n${TYPED}`);
    // (The window says it once.)
    expect(screen.queryByText(/its notebook is not open now/)).toBeNull();

    await openedInMain(path, before);
    await save();
    expect(await onDisk()).toBe(`${before}\n${TYPED}`);
    expect(screen.queryByTestId('page-window-away')).toBeNull();
  });

  it('does not return to a main window that opened another notebook while it asked', async () => {
    const { base, file, shell } = await open('page', 'page-1');
    const field = (await screen.findByLabelText('Page Markdown source')) as HTMLTextAreaElement;
    file.isWritable = false;
    fireEvent.change(field, { target: { value: `${field.value}\n${TYPED}` } });
    await screen.findByText(/^Could not save “/, undefined, { timeout: 3000 });
    fireEvent.click(screen.getByTestId('page-window-return-btn'));
    await screen.findByRole('button', { name: 'Discard' });
    await act(async () => {
      await base.call('vault.open', { path: '/home/jan/Drugi' });
    });
    await answer('Discard');
    await settle();
    expect(shell.commands).not.toContain('desktop_return_to_main');
  });

  it('asks before its way back and forward, and before the return to the main window', async () => {
    const { file, shell } = await open('page', 'page-1');
    await act(async () => {
      await useAppStore.getState().openPage('page-tauri');
    });
    const title = () => screen.getByTestId('page-window-title').textContent;
    await waitFor(() => expect(screen.getByTestId('page-window-back-btn')).toBeEnabled());
    const here = title();
    const field = (await screen.findByLabelText('Page Markdown source')) as HTMLTextAreaElement;
    file.isWritable = false;
    fireEvent.change(field, { target: { value: `${field.value}\n${TYPED}` } });
    await screen.findByText(/^Could not save “/, undefined, { timeout: 3000 });

    fireEvent.click(screen.getByTestId('page-window-return-btn'));
    await answer('Keep editing');
    await settle();
    expect(shell.commands).not.toContain('desktop_return_to_main');

    fireEvent.click(screen.getByTestId('page-window-back-btn'));
    await answer('Keep editing');
    await settle();
    expect(title()).toBe(here);
    expect(field.value).toContain(TYPED);

    fireEvent.click(screen.getByTestId('page-window-back-btn'));
    await answer('Discard');
    await waitFor(() => expect(title()).not.toBe(here));
    expect(useAppStore.getState().toasts).toEqual([]);
  });
});
