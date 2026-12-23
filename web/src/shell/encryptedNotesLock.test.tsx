import { act, cleanup, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { showsEncryptedText, useAppStore } from '@/store/appStore';
import {
  LAST_SAVES_MS,
  MINUTE,
  NOTE,
  NOTE_PHRASE,
  openNote,
  pageText,
  pass,
  PASSAGE_PAGE,
  PASSWORD,
  PLAIN_PAGE,
  run,
  show,
  startTimedShell,
  state,
  type TimedShell,
  unlockNote,
  Watcher,
} from '@/test/timedShell';
import { PageView } from '@/views/PageView';
import { FLUSH_ACTIVE_EDIT_EVENT } from './draftFlush';
import { clearLinkPreviewCache } from './LinkHoverPreview';
import { PageWindowShell } from './PageWindowShell';

/**
 * Encrypted notes that lock because their time is over: the window asks the shell on time, with
 * nothing being touched, and tells of a use only while their text is on its screen.
 */

let shell: TimedShell;
const flushed = vi.fn();

beforeEach(async () => {
  vi.useFakeTimers({ now: new Date('2026-12-23T10:00:00') });
  window.localStorage.clear();
  clearLinkPreviewCache();
  window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, flushed);
  shell = await startTimedShell();
});

afterEach(() => {
  cleanup();
  state().dispose();
  window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, flushed);
  flushed.mockClear();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const showNote = () =>
  show(
    <>
      <Watcher />
      <PageView />
    </>,
  );

describe('the time of an open encrypted note', () => {
  it('locks it when it is over, with nothing touched and no PIN', async () => {
    await show(<Watcher />);
    await openNote();
    expect(state().lockStatus.pinConfigured).toBe(false);
    await pass(5 * MINUTE - 1000);
    expect(pageText()).toContain(NOTE_PHRASE);

    await pass(1000);
    expect(state().activePage?.unlocked).toBe(false);
    expect(pageText()).not.toContain(NOTE_PHRASE);
    expect(showsEncryptedText(state())).toBe(false);
  });

  it('is kept by a window of its own page', async () => {
    const view = await show(<PageWindowShell initialPageId={NOTE} />);
    await unlockNote();
    expect(view.container).toHaveTextContent(NOTE_PHRASE);
    await pass(5 * MINUTE);
    expect(view.container).not.toHaveTextContent(NOTE_PHRASE);
  });

  it('is over for a window of its own page that was still reading it', async () => {
    await openNote();
    const open = state().activePage;
    let answerLate = () => {};
    let reads = 0;
    shell.answers.set('page.read', () => {
      reads += 1;
      return reads === 2
        ? new Promise((resolve) => {
            answerLate = () => resolve(open);
          })
        : open;
    });
    const view = await show(<PageWindowShell initialPageId={NOTE} />);
    expect(reads).toBe(2);
    shell.answers.delete('page.read');
    await run(() => shell.lock());
    await run(answerLate);
    expect(view.container).toHaveTextContent('Sejf haseł');
    expect(view.container).not.toHaveTextContent(NOTE_PHRASE);
  });

  it('is for its card in the side panel too', async () => {
    await show(<Watcher />);
    await openNote();
    await run(() => state().openPage(PLAIN_PAGE));
    await run(() => state().pushToSidebarStack(NOTE));
    expect(JSON.stringify(state().stackedPages)).toContain(NOTE_PHRASE);
    await pass(5 * MINUTE);
    expect(JSON.stringify(state().stackedPages)).not.toContain(NOTE_PHRASE);
  });

  it('counts typing and moving as a use', async () => {
    await openNote();
    await showNote();
    for (const use of [
      () => fireEvent.keyDown(document.body, { key: 'a' }),
      () => fireEvent.wheel(document.body),
      () => fireEvent.pointerDown(document.body),
    ]) {
      await pass(4 * MINUTE);
      use();
    }
    await pass(5 * MINUTE - 1000);
    expect(pageText()).toContain(NOTE_PHRASE);
    await pass(1000);
    expect(pageText()).not.toContain(NOTE_PHRASE);
  });

  it('counts no typing in another page', async () => {
    await openNote();
    await showNote();
    await run(() => state().openPage(PLAIN_PAGE));
    for (let minute = 0; minute < 5; minute += 1) {
      fireEvent.keyDown(document.body, { key: 'a' });
      await pass(MINUTE);
    }
    expect(shell.asked().filter((ago) => ago !== undefined)).toEqual([]);
    await run(() => state().openPage(NOTE));
    expect(state().activePage?.unlocked).toBe(false);
    expect(pageText()).not.toContain(NOTE_PHRASE);
  });

  it('hears of a use at once, as another window may ask before this one does again', async () => {
    await openNote();
    await showNote();
    await pass(20_000);
    const before = shell.asked().length;
    fireEvent.keyDown(document.body, { key: 'a' });
    await pass(0);
    expect(shell.asked().slice(before)).toEqual([0]);
    // The keys after it are told with the next question.
    fireEvent.keyDown(document.body, { key: 'b' });
    await pass(4000);
    expect(shell.asked()).toHaveLength(before + 1);
  });

  it('is told of the last use before it is over, whatever window asks when it is', async () => {
    await openNote();
    await showNote();
    // (The last question before the time is over, and a use right after it.)
    await pass(4 * MINUTE + 30_000);
    const before = shell.asked().length;
    await pass(1000);
    fireEvent.wheel(document.body);
    await pass(4000);
    expect(shell.asked().slice(before)).toEqual([4000]);
    await pass(25_000);
    // Another window's question, at the moment every window has for it.
    await run(() => state().client!.call('lock.status', {}));
    expect(pageText()).toContain(NOTE_PHRASE);
  });

  it('is asked for once more after the lock, when the last keys go, and then no more', async () => {
    await show(<Watcher />);
    await openNote();
    await pass(5 * MINUTE);
    expect(state().activePage?.unlocked).toBe(false);
    const asked = shell.asked().length;
    await pass(LAST_SAVES_MS - 1000);
    expect(shell.asked()).toHaveLength(asked);
    await pass(1000);
    expect(shell.asked()).toHaveLength(asked + 1);
    await pass(60 * MINUTE);
    expect(shell.asked()).toHaveLength(asked + 1);
  });

  it('is asked for at once when the window comes back to the front', async () => {
    await show(<Watcher />);
    await openNote();
    // Asleep: no timer ran, the clock went on.
    vi.setSystemTime(Date.now() + 60 * MINUTE);
    expect(pageText()).toContain(NOTE_PHRASE);
    await act(async () => {
      fireEvent.focus(window);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(pageText()).not.toContain(NOTE_PHRASE);
  });

  it('is not longer when the clock is set back', async () => {
    await openNote();
    await showNote();
    await pass(5000);
    fireEvent.keyDown(document.body, { key: 'a' });
    vi.setSystemTime(Date.now() - 60 * MINUTE);
    await pass(MINUTE);
    expect(shell.asked().at(-1)).toBe(MINUTE);
  });

  it('starts when one is set while the note is open', async () => {
    shell.limit = null;
    await openNote();
    await showNote();
    await pass(10 * MINUTE);
    expect(pageText()).toContain(NOTE_PHRASE);

    shell.limit = 15 * MINUTE;
    await run(() => state().updateSettings({ encryptionKeyTimeoutMinutes: 15 }));
    await pass(5 * MINUTE);
    expect(pageText()).not.toContain(NOTE_PHRASE);
  });

  it('is asked for only while a note is open', async () => {
    await show(<Watcher />);
    await pass(10 * MINUTE);
    expect(shell.asked()).toHaveLength(0);

    await openNote();
    await pass(10 * MINUTE);
    const asked = shell.asked().length;
    expect(asked).toBeGreaterThan(9);
    await pass(10 * MINUTE);
    expect(shell.asked()).toHaveLength(asked);
  });

  it('is not asked for again and again when notes stay open until the notebook is locked', async () => {
    shell.limit = null;
    await show(<Watcher />);
    await openNote();
    const asked = shell.asked().length;
    await pass(60 * MINUTE);
    expect(shell.asked()).toHaveLength(asked);
    expect(pageText()).toContain(NOTE_PHRASE);
  });

  it('is a question of its own: nothing is saved for it, and App Lock hears nothing', async () => {
    await show(<PageWindowShell initialPageId={NOTE} />);
    shell.hasPin = true;
    await run(() => state().configureAppLock({ newPassphrase: '1234', idleTimeoutMinutes: 1 }));
    await unlockNote();
    await pass(4 * MINUTE);
    expect(shell.asked().length).toBeGreaterThan(3);
    expect(flushed).not.toHaveBeenCalled();
    expect(
      shell.calls.filter(
        ({ method, params }) =>
          method === 'lock.activity' && (params as { event: string }).event !== 'encryptedNotes',
      ),
    ).toEqual([]);
  });

  it('is kept by the split pane too, which drops the passages it shows', async () => {
    await show(<Watcher />);
    await run(() => state().openInSplitPane(PASSAGE_PAGE));
    await show(<PageView pageOverride={state().splitPage!} isSplitPane />);
    await pass(100);
    fireEvent.change(screen.getByTestId('inline-span-password-0'), { target: { value: PASSWORD } });
    await act(async () => {
      fireEvent.click(screen.getByTestId('inline-span-reveal-0'));
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(screen.getByTestId('inline-span-revealed-0').textContent).toBeTruthy();
    // The main page shows nothing encrypted, and typing beside the passage is a use.
    expect(showsEncryptedText(state())).toBe(false);
    await pass(4 * MINUTE);
    fireEvent.keyDown(document.body, { key: 'a' });
    await pass(4 * MINUTE);
    expect(screen.getByTestId('inline-span-revealed-0')).toBeInTheDocument();

    await pass(MINUTE + 1000);
    expect(screen.queryByTestId('inline-span-revealed-0')).toBeNull();
    expect(screen.getByTestId('inline-span-password-0')).toBeInTheDocument();
  });

  it('is for a note open in the split pane alone, which is unlocked there', async () => {
    await show(<Watcher />);
    await run(() => state().openInSplitPane(NOTE));
    const split = () => JSON.stringify(useAppStore.getState().splitPage);
    expect(split()).not.toContain(NOTE_PHRASE);
    await run(() => state().unlockEncryptedNote(NOTE, PASSWORD));
    expect(split()).toContain(NOTE_PHRASE);
    await pass(5 * MINUTE);
    expect(split()).not.toContain(NOTE_PHRASE);

    // Read for a refresh before the unlock, answered after it: the note stays open.
    shell.hold('page.read');
    void state().refreshCoreData();
    await pass(1000);
    await run(() => state().unlockEncryptedNote(NOTE, PASSWORD));
    await run(() => shell.release('page.read'));
    expect(split()).toContain(NOTE_PHRASE);
  });
});
