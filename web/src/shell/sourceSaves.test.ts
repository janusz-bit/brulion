import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcCallError } from '@/rpc';
import {
  dropSources,
  leaveSources,
  openSourceSaves,
  SOURCE_RETRY_FIRST_MS,
  SOURCE_RETRY_LONGEST_MS,
  useUnsavedSources,
  type SourceEditor,
  type SourcePlace,
  type SourceSaves,
} from './sourceSaves';

const REFUSED = new RpcCallError('dysk pełny', 'io_error');
const opened: SourceSaves[] = [];

/** An editor with an unsaved text, whose saves are refused until `isWritable`. */
function openEditor(place: SourcePlace = 'page', id = 'Zażółć.md') {
  const state = { isWritable: false, isLocked: false, isUnsaved: true };
  const editor = {
    place,
    note: () => ({ id, title: 'Zażółć gęślą jaźń' }),
    isLocked: () => state.isLocked,
    save: vi.fn(async () => {
      if (!state.isUnsaved) return;
      if (state.isWritable) {
        state.isUnsaved = false;
        saves.saved();
      } else {
        saves.refused(REFUSED);
      }
    }),
    drop: vi.fn(() => {
      state.isUnsaved = false;
    }),
    tell: vi.fn(),
  } satisfies SourceEditor;
  const saves = openSourceSaves(editor);
  opened.push(saves);
  return { editor, saves, state };
}

const question = () => useUnsavedSources.getState();

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  question().answer(false);
  opened.splice(0).forEach((saves) => saves.close());
  vi.useRealTimers();
});

describe('a refused save', () => {
  it('is told once, and taken back by the save that succeeds', async () => {
    const { editor, saves, state } = openEditor();
    for (let i = 0; i < 4; i += 1) await editor.save();
    expect(editor.tell.mock.calls).toEqual([[{ code: 'io_error', message: 'dysk pełny' }]]);
    expect(saves.refusal).toEqual({ code: 'io_error', message: 'dysk pełny' });

    state.isWritable = true;
    await editor.save();
    expect(editor.tell).toHaveBeenLastCalledWith(null);
    expect(editor.tell).toHaveBeenCalledTimes(2);
    expect(saves.refusal).toBeNull();

    // Another failure is another message.
    Object.assign(state, { isWritable: false, isUnsaved: true });
    await editor.save();
    expect(editor.tell).toHaveBeenCalledTimes(3);
  });

  it('is tried again at growing intervals, however often a save is asked for meanwhile', async () => {
    const { editor, state } = openEditor();
    const tries: number[] = [];
    const start = Date.now();
    editor.save.mockImplementation(async () => {
      tries.push(Math.round((Date.now() - start) / 1000));
      opened.at(-1)!.refused(REFUSED);
    });
    opened.at(-1)!.refused(REFUSED);
    // (Ctrl+S held down, each refused.)
    for (let i = 0; i < 20; i += 1) opened.at(-1)!.refused(REFUSED);
    await vi.advanceTimersByTimeAsync(300_000);
    expect(tries).toEqual([5, 15, 35, 75, 135, 195, 255]);
    expect(SOURCE_RETRY_FIRST_MS).toBe(5_000);
    expect(SOURCE_RETRY_LONGEST_MS).toBe(60_000);

    // Nothing is tried by itself behind a lock, and the clock goes on after it.
    state.isLocked = true;
    await vi.advanceTimersByTimeAsync(300_000);
    expect(tries).toHaveLength(7);
    state.isLocked = false;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(tries).toHaveLength(8);
  });

  it('stops being tried once it is saved, and starts from the first interval the next time', async () => {
    const { editor, state } = openEditor();
    await editor.save();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(editor.save).toHaveBeenCalledTimes(3);
    state.isWritable = true;
    await vi.advanceTimersByTimeAsync(20_000);
    // The save, and one for what was typed while it was on its way.
    expect(editor.save).toHaveBeenCalledTimes(5);
    await vi.advanceTimersByTimeAsync(300_000);
    expect(editor.save).toHaveBeenCalledTimes(5);

    Object.assign(state, { isWritable: false, isUnsaved: true });
    await editor.save();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(editor.save).toHaveBeenCalledTimes(7);
  });

  it('tells a reason without a code too, once', () => {
    const { editor, saves } = openEditor();
    saves.refused(new Error('dysk pełny'));
    saves.refused(new Error('dysk pełny'));
    expect(editor.tell.mock.calls).toEqual([[{ code: undefined, message: 'dysk pełny' }]]);
  });

  it('tells the reason again when it is another one, and once', async () => {
    const { editor, saves } = openEditor();
    const locked = new RpcCallError('The note is locked', 'note_locked');
    saves.refused(locked);
    saves.refused(locked);
    expect(editor.tell).toHaveBeenCalledTimes(1);
    saves.refused(REFUSED);
    saves.refused(REFUSED);
    expect(editor.tell).toHaveBeenCalledTimes(2);
    expect(editor.tell).toHaveBeenLastCalledWith({ code: 'io_error', message: 'dysk pełny' });
  });

  it('has a next try or a save on its way, whatever becomes of the tries', async () => {
    const { editor, saves, state } = openEditor();
    await editor.save();
    // A try that answers nothing at all, the app locked meanwhile, and a slow one.
    editor.save.mockImplementationOnce(async () => {});
    await vi.advanceTimersByTimeAsync(SOURCE_RETRY_FIRST_MS);
    expect(editor.save).toHaveBeenCalledTimes(2);
    editor.save.mockImplementationOnce(async () => {
      saves.refused(new RpcCallError('The app is locked', 'locked'));
    });
    await vi.advanceTimersByTimeAsync(2 * SOURCE_RETRY_FIRST_MS);
    expect(editor.save).toHaveBeenCalledTimes(3);
    let answer = () => {};
    editor.save.mockImplementationOnce(async () => {
      await new Promise<void>((resolve) => (answer = resolve));
      saves.refused(REFUSED);
    });
    await vi.advanceTimersByTimeAsync(4 * SOURCE_RETRY_FIRST_MS);
    expect(editor.save).toHaveBeenCalledTimes(4);
    await vi.advanceTimersByTimeAsync(300_000);
    expect(editor.save).toHaveBeenCalledTimes(4);
    answer();
    state.isWritable = true;
    await vi.advanceTimersByTimeAsync(SOURCE_RETRY_LONGEST_MS);
    expect(saves.refusal).toBeNull();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('behind the app lock is noted and told nowhere, and keeps an earlier reason', async () => {
    const { editor, saves, state } = openEditor();
    const locked = new RpcCallError('The app is locked', 'locked');
    saves.refused(locked);
    saves.tellAgain();
    expect(editor.tell).not.toHaveBeenCalled();
    expect(saves.refusal?.code).toBe('locked');
    // The unlock sends the text, not the clock alone.
    expect(saves.isByClock).toBe(false);
    state.isWritable = true;
    await vi.advanceTimersByTimeAsync(SOURCE_RETRY_FIRST_MS);
    expect(saves.refusal).toBeNull();

    saves.refused(REFUSED);
    saves.refused(locked);
    expect(saves.refusal).toEqual({ code: 'io_error', message: 'dysk pełny' });
  });

  it('says nothing once the editor is gone', async () => {
    const { editor, saves } = openEditor();
    saves.refused(REFUSED);
    saves.close();
    expect(editor.tell).toHaveBeenLastCalledWith(null);
    editor.tell.mockClear();
    saves.refused(REFUSED);
    await vi.advanceTimersByTimeAsync(300_000);
    expect(editor.tell).not.toHaveBeenCalled();
    expect(editor.save).not.toHaveBeenCalled();
  });
});

describe('leaving a text that could not be saved', () => {
  it('asks nothing when nothing was refused, and answers at once', () => {
    openEditor();
    expect(leaveSources()).toBe(true);
    expect(question().asked).toBeNull();
  });

  it('asks nothing about an editor that stays', async () => {
    const { editor } = openEditor('split');
    await editor.save();
    expect(leaveSources(({ place }) => place === 'page')).toBe(true);
  });

  it('tries once more first, and asks nothing when that is saved', async () => {
    const { editor, state } = openEditor();
    await editor.save();
    state.isWritable = true;
    await expect(leaveSources()).resolves.toBe(true);
    expect(question().asked).toBeNull();
    expect(editor.drop).not.toHaveBeenCalled();
  });

  it('asks, and stays with the text or lets go of it', async () => {
    const { editor, saves } = openEditor();
    await editor.save();
    const first = leaveSources() as Promise<boolean>;
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    expect(question().asked).toEqual([
      {
        id: 'Zażółć.md',
        title: 'Zażółć gęślą jaźń',
        refusal: { code: 'io_error', message: 'dysk pełny' },
      },
    ]);
    // The question says it meanwhile: on a phone the message would lie over it.
    expect(editor.tell).toHaveBeenLastCalledWith(null);
    question().answer(false);
    await expect(first).resolves.toBe(false);
    expect(question().asked).toBeNull();
    expect(editor.drop).not.toHaveBeenCalled();
    expect(saves.refusal).not.toBeNull();
    expect(editor.tell).toHaveBeenLastCalledWith(saves.refusal);

    const second = leaveSources(undefined, { isTried: true }) as Promise<boolean>;
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(true);
    await expect(second).resolves.toBe(true);
    expect(editor.drop).toHaveBeenCalledTimes(1);
    expect(saves.refusal).toBeNull();
    expect(leaveSources()).toBe(true);
  });

  it('puts one question at a time: who asked before stays', async () => {
    const { editor } = openEditor();
    await editor.save();
    const first = leaveSources(undefined, { isTried: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    const second = leaveSources(undefined, { isTried: true });
    await expect(first).resolves.toBe(false);
    question().answer(true);
    await expect(second).resolves.toBe(true);
  });

  it('takes the question back when the text gets saved meanwhile', async () => {
    const { editor, state } = openEditor();
    await editor.save();
    const leave = leaveSources(undefined, { isTried: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    state.isWritable = true;
    await vi.advanceTimersByTimeAsync(SOURCE_RETRY_FIRST_MS);
    await expect(leave).resolves.toBe(true);
    expect(question().asked).toBeNull();
    expect(editor.drop).not.toHaveBeenCalled();
  });

  it('may stay when the text gets saved meanwhile, and leaves on an answer alone', async () => {
    const { editor, state } = openEditor();
    await editor.save();
    const leave = leaveSources(undefined, { isTried: true, staysWhenSaved: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    state.isWritable = true;
    await vi.advanceTimersByTimeAsync(SOURCE_RETRY_FIRST_MS);
    await expect(leave).resolves.toBe(false);
    expect(question().asked).toBeNull();

    Object.assign(state, { isWritable: false, isUnsaved: true });
    await editor.save();
    const answered = leaveSources(undefined, { isTried: true, staysWhenSaved: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(true);
    await expect(answered).resolves.toBe(true);
  });

  it('keeps text intact on Discard during a waiting quit, skips re-asking until edited or changed, and drops on non-quit Discard', async () => {
    const content = { value: 'Wersja 1: ąćęłńóśźż' };
    const state = { isUnsaved: true };
    const editor: SourceEditor = {
      place: 'page',
      note: () => ({ id: 'Zażółć.md', title: 'Zażółć gęślą jaźń' }),
      text: () => content.value,
      isLocked: () => false,
      save: vi.fn(async () => {
        if (state.isUnsaved) saves.refused(REFUSED);
      }),
      drop: vi.fn(() => {
        state.isUnsaved = false;
        content.value = '';
      }),
      tell: vi.fn(),
    };
    const saves = openSourceSaves(editor);
    opened.push(saves);

    await editor.save();
    const quitLeave = leaveSources(undefined, { isTried: true, staysWhenSaved: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(true);
    await expect(quitLeave).resolves.toBe(true);

    // During a waiting quit, the text is NOT dropped and the refusal stays alive.
    expect(editor.drop).not.toHaveBeenCalled();
    expect(content.value).toBe('Wersja 1: ąćęłńóśźż');
    expect(saves.refusal).toEqual({ code: 'io_error', message: 'dysk pełny' });

    // A second quit round-trip does not ask again while the text and refusal are unchanged.
    expect(leaveSources(undefined, { isTried: true, staysWhenSaved: true })).toBe(true);
    expect(question().asked).toBeNull();

    // Closing the window by its own button (staysWhenSaved: false) still asks and drops on Discard.
    const closeLeave = leaveSources(undefined, { isTried: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(false);
    await expect(closeLeave).resolves.toBe(false);
    expect(editor.drop).not.toHaveBeenCalled();

    // Editing the text after Discard to a waiting quit re-arms the quit prompt.
    content.value = 'Wersja 2: źródło ąćęłńóśźż';
    const rearmedQuit = leaveSources(undefined, { isTried: true, staysWhenSaved: true });
    expect(rearmedQuit).toBeInstanceOf(Promise);
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(true);
    await expect(rearmedQuit).resolves.toBe(true);
    expect(editor.drop).not.toHaveBeenCalled();

    // Explicitly discarding on a non-quit close drops the text and clears the refusal.
    const finalClose = leaveSources(undefined, { isTried: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(true);
    await expect(finalClose).resolves.toBe(true);
    expect(editor.drop).toHaveBeenCalledTimes(1);
    expect(saves.refusal).toBeNull();
  });

  it('re-arms a waiting quit Discard when the refusal reason changes and survives identical retries', async () => {
    const content = { value: 'Notatka: gęślą jaźń ąćęłńóśźż' };
    const editor: SourceEditor = {
      place: 'day',
      note: () => ({ id: 'journal:2026-12-30', title: '2026-12-30' }),
      text: () => content.value,
      isLocked: () => false,
      save: vi.fn(async () => {
        saves.refused(REFUSED);
      }),
      drop: vi.fn(() => {
        content.value = '';
      }),
      tell: vi.fn(),
    };
    const saves = openSourceSaves(editor);
    opened.push(saves);

    await editor.save();
    const firstQuit = leaveSources(undefined, { isTried: true, staysWhenSaved: true });
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(true);
    await expect(firstQuit).resolves.toBe(true);

    // An identical retry refusal does not re-arm the waiting quit.
    saves.refused(new RpcCallError('dysk pełny', 'io_error'));
    expect(leaveSources(undefined, { isTried: true, staysWhenSaved: true })).toBe(true);

    // A different refusal reason re-arms the quit prompt (even if later changing back).
    saves.refused(new RpcCallError('The note is locked', 'note_locked'));
    saves.refused(new RpcCallError('dysk pełny', 'io_error'));
    const rearmed = leaveSources(undefined, { isTried: true, staysWhenSaved: true });
    expect(rearmed).toBeInstanceOf(Promise);
    await vi.waitFor(() => expect(question().asked).not.toBeNull());
    question().answer(false);
    await expect(rearmed).resolves.toBe(false);
    expect(editor.drop).not.toHaveBeenCalled();
  });

  it('says in the question why by now, and tells it nowhere else meanwhile', async () => {
    const { editor, saves } = openEditor();
    saves.refused(new RpcCallError('The note is locked', 'note_locked'));
    void leaveSources(undefined, { isTried: true });
    await vi.advanceTimersByTimeAsync(0);
    editor.tell.mockClear();
    saves.refused(REFUSED);
    expect(question().asked).toEqual([
      expect.objectContaining({ refusal: { code: 'io_error', message: 'dysk pełny' } }),
    ]);
    expect(editor.tell).not.toHaveBeenCalled();
  });

  it('waits for the last try for two seconds at the most', async () => {
    const { editor } = openEditor();
    await editor.save();
    editor.save.mockImplementation(() => new Promise(() => {}));
    void leaveSources();
    await vi.advanceTimersByTimeAsync(1_900);
    expect(question().asked).toBeNull();
    await vi.advanceTimersByTimeAsync(200);
    expect(question().asked).toHaveLength(1);
  });

  it('forgets the text of a note that was deleted, and of no other', async () => {
    const deleted = openEditor('page', 'Usunięta.md');
    const other = openEditor('split', 'Zażółć.md');
    await deleted.editor.save();
    await other.editor.save();
    dropSources('Usunięta.md');
    expect(deleted.saves.refusal).toBeNull();
    expect(deleted.editor.drop).toHaveBeenCalledTimes(1);
    expect(other.saves.refusal).not.toBeNull();
    expect(other.editor.drop).not.toHaveBeenCalled();
  });
});
