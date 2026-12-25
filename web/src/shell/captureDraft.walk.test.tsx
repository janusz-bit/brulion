import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { useAppStore } from '@/store/appStore';
import { encryptedToday, OTHER_NOTEBOOK } from '@/test/encryptedToday';
import { captureText, type CaptureDay } from './captureDraft';
import { clearAllSessionDrafts, unsavedDrafts } from './sessionDrafts';

/**
 * Seeded random walks over the draft of the quick capture: what is typed is made of marked pieces,
 * and after every step each of them is where it may be. `CAPTURE_WALKS` runs more of them.
 *
 * The first walks go over two windows with one storage, as the main window's dialog and the
 * capture's own window are: each has a module, and so a memory, of its own.
 */

const WALKS = Number(process.env.CAPTURE_WALKS ?? 20);
const seeds = (count: number) => Array.from({ length: count }, (_, index) => index + 1);

/** Mulberry32. */
function random(seed: number) {
  let state = seed;
  const next = () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = <T,>(from: readonly T[]): T => from[Math.floor(next() * from.length)]!;
  return { next, pick };
}

/** A window as the walk sees it: what it shows, and what it has in memory alone. */
interface WindowView {
  id: string;
  /** What the capture shows, or would show, in this notebook. */
  text: (vault: string) => string;
  unsaved: () => Array<{ vaultPath: string; hidden: boolean; text: string }>;
}

/** What a window knows of the text it holds. */
interface Holding {
  /** The encrypted page the text is for: typed for it, or into a text that is. */
  page: string | null;
  /** Typed while it was not known what today's page is, which it still is not. */
  isUnsettled: boolean;
  /** That page was open with the text here, and some of it was typed: it goes with its lock. */
  isSecret: boolean;
  /** Typed, or typed on, since it was stored: what is not outlives a lock by hand. */
  isTyped: boolean;
}

const NEW: Holding = { page: null, isUnsettled: false, isSecret: false, isTyped: true };

/** One piece of typed text. */
interface Piece {
  mark: string;
  /** The notebook it was typed in; `null`: none was open, or an older version did not say. */
  vault: string | null;
  in: Map<string, Holding>;
  /** The windows that had it for a plain day, or for a page of its own: they may have stored it. */
  plainIn: Set<string>;
  /** Cleared, saved, or dropped by a lock by hand in a window: it may be gone. */
  isEnded: boolean;
  /** Ended, and nowhere any more. */
  isGone: boolean;
}

const MARK = /«[^«»]+»/g;
const marksIn = (text: string): string[] => text.match(MARK) ?? [];
const storage = () => Object.values({ ...window.localStorage }).join('\n');

/**
 * What was typed where, as the walk itself knows it, and what has to hold of it after every step. It
 * asks the drafts only for what they show and hold, never for why.
 */
class Typed {
  private pieces: Piece[] = [];

  constructor(private readonly windows: WindowView[]) {}

  add(vault: string | null, win: WindowView, isUnsettled: boolean): string {
    const mark = `«${this.pieces.length} żółć»`;
    const holding = { ...NEW, isUnsettled };
    this.pieces.push({ mark, vault, in: new Map([[win.id, holding]]), plainIn: new Set(), isEnded: false, isGone: false });
    return mark;
  }

  /** The piece of an older version, whose notebook nobody knows. */
  addOld(): string {
    const mark = `«${this.pieces.length} dawna żółć»`;
    this.pieces.push({ mark, vault: null, in: new Map(), plainIn: new Set(), isEnded: false, isGone: false });
    return mark;
  }

  private of(text: string): Piece[] {
    const marks = marksIn(text);
    return this.pieces.filter((piece) => marks.includes(piece.mark));
  }

  private isHeld(piece: Piece, by: WindowView): boolean {
    return by.unsaved().some(({ text }) => text.includes(piece.mark));
  }

  isAlsoElsewhere(text: string): boolean {
    return this.of(text).some((piece) => this.isShared(piece));
  }

  /** `text` of `win` is a stored one, or would be if the storage took it. */
  isPlain(text: string, win: WindowView): boolean {
    return this.of(text).every((piece) => {
      const now = piece.in.get(win.id);
      return !now || (now.page === null && !now.isUnsettled);
    });
  }

  private isShared(piece: Piece): boolean {
    return new Set([...piece.plainIn, ...piece.in.keys()]).size > 1;
  }

  /** `text` of no known notebook is this one's now. */
  give(text: string, vault: string, win: WindowView): void {
    for (const piece of this.of(text)) {
      piece.vault ??= vault;
      if (storage().includes(piece.mark)) piece.plainIn.add(win.id);
    }
  }

  /** `text` was stored before a notebook was open, and is typed on: it is for the next one again. */
  takeBack(text: string, win: WindowView): void {
    for (const piece of this.of(text)) {
      // (Its field had it all the time, also when the notebook it was stored for was deleted.)
      piece.vault = null;
      piece.isGone = false;
      piece.in.set(win.id, { ...NEW, isUnsettled: true });
    }
  }

  /** `text` was on the screen of `win`, and is cleared or saved: gone, but for another window's. */
  end(text: string, win: WindowView): void {
    for (const piece of this.of(text)) this.leave(piece, win);
  }

  private leave(piece: Piece, win: WindowView): void {
    piece.in.delete(win.id);
    expect(this.isHeld(piece, win), `${piece.mark} left ${win.id}`).toBe(false);
    // (It can still be stored, until it is known what is, or be held by the other window.)
    piece.isEnded = true;
  }

  /** `text` of `win` is one now, typed on or not: what is in the text of an encrypted page is of it. */
  join(text: string, win: WindowView, isTyped = true): void {
    const pieces = this.of(text);
    const now = this.holding(pieces, win);
    for (const piece of pieces) {
      const before = piece.in.get(win.id);
      if (!isTyped && now.page === null) continue;
      const own = now.page === null ? (before ?? NEW) : now;
      piece.in.set(win.id, { ...own, isTyped: isTyped || Boolean(before?.isTyped) });
    }
  }

  /** The piece `mark` was typed over all of `text`: it is the same draft. */
  replace(text: string, mark: string, win: WindowView): void {
    const before = this.holding(this.of(text), win);
    for (const piece of this.of(mark)) {
      const now = piece.in.get(win.id)!;
      const isUnsettled = before.isUnsettled || now.isUnsettled;
      piece.in.set(win.id, { ...before, isUnsettled, isTyped: true });
    }
    this.end(text, win);
  }

  forget(vault: string): void {
    for (const piece of this.pieces) {
      if (piece.vault !== vault) continue;
      piece.isGone = true;
      piece.in.clear();
      expect(storage(), `${piece.mark} of a deleted notebook`).not.toContain(piece.mark);
    }
  }

  /** The text of a draft is one: what holds of a piece of it holds of all. */
  private holding(pieces: Piece[], win: WindowView): Holding {
    const all = pieces.flatMap((piece) => piece.in.get(win.id) ?? []);
    return {
      page: all.find(({ page }) => page !== null)?.page ?? null,
      isUnsettled: all.some(({ isUnsettled }) => isUnsettled),
      isSecret: all.some(({ isSecret }) => isSecret),
      isTyped: all.some(({ isTyped }) => isTyped),
    };
  }

  /** Today is known in `win`, which shows `text`. */
  settle(text: string, win: WindowView, day: Omit<CaptureDay, 'isKnown'>, isInMemory = true): void {
    const pieces = this.of(text);
    // (A copy of what is hidden here can be stored by the other window: that one is no secret.)
    const before = this.holding(isInMemory ? pieces : [], win);
    const page = day.isForNewPage
      ? (before.page ?? (before.isUnsettled ? day.encryptedPage : null))
      : (day.encryptedPage ?? before.page);
    const isOpen = page !== null && page === day.encryptedPage && day.isOpen;
    const isSecret = page !== null && (before.isSecret || (isOpen && before.isTyped));
    for (const piece of pieces) {
      // (What is stored now was typed before that.)
      const isTyped = page !== null && isInMemory && Boolean(piece.in.get(win.id)?.isTyped);
      piece.in.set(win.id, { page, isUnsettled: false, isSecret, isTyped });
      if (page === null) piece.plainIn.add(win.id);
    }
  }

  /** What holds in `win` of the pieces for `page` of the notebook, or for any page. */
  private held(win: WindowView, vault?: string, page?: string): Array<[Piece, Holding]> {
    return this.pieces.flatMap((piece): Array<[Piece, Holding]> => {
      const now = piece.in.get(win.id);
      const isOf = page === undefined ? now?.page : now?.page === page && piece.vault === vault;
      return now && isOf ? [[piece, now]] : [];
    });
  }

  private secrets(win: WindowView, vault?: string, page?: string): Piece[] {
    const held = this.held(win, vault, page);
    return held.flatMap(([piece, now]) => (now.isSecret && now.isTyped ? [piece] : []));
  }

  /** The page has another name now. */
  renamed(vault: string, page: string, to: string): void {
    for (const win of this.windows) {
      for (const [, now] of this.held(win, vault, page)) now.page = to;
    }
  }

  /** The page is deleted: what is hidden for it is gone, what is on the screen is nobody's secret. */
  deleted(vault: string, page: string, wasHidden: (win: WindowView, piece: Piece) => boolean): void {
    for (const win of this.windows) {
      const secrets = this.secrets(win, vault, page);
      for (const [, now] of this.held(win, vault, page)) now.isSecret = false;
      for (const piece of secrets) if (wasHidden(win, piece)) this.leave(piece, win);
    }
  }

  /** The pages of the notebook that have a secret somewhere. */
  secretPages(vault: string): string[] {
    const all = this.windows.flatMap((win) =>
      this.secrets(win).flatMap((piece) => (piece.vault === vault ? piece.in.get(win.id)!.page! : [])),
    );
    return [...new Set(all)];
  }

  /** A lock by hand, of `page` or of all: what was open of it is nowhere in any window. */
  dropped(vault?: string, page?: string): void {
    for (const win of this.windows) {
      const secrets = this.secrets(win, vault, page);
      // (What was stored before stays, alone.)
      for (const [, now] of this.held(win, vault, page)) now.isSecret = false;
      for (const piece of secrets) this.leave(piece, win);
    }
  }

  /** Any other lock: what was open is on no screen, and is there, hidden. */
  hidden(): void {
    for (const win of this.windows) {
      for (const { mark, vault } of this.secrets(win)) {
        // (What another window stored for a plain day is no secret.)
        const isStored = storage().includes(mark);
        expect(!isStored && win.text(vault!).includes(mark), `${mark} behind the lock`).toBe(false);
        const isHidden = win.unsaved().some(({ hidden, text }) => hidden && text.includes(mark));
        expect(isHidden, `${mark} is hidden`).toBe(true);
      }
    }
  }

  /** The page was unlocked, or decrypted for good (`isForGood`): what was hidden for it is shown. */
  shown(vault: string, page: string, isForGood = false): void {
    for (const win of this.windows) {
      const pieces = this.secrets(win, vault, page);
      for (const { mark } of pieces) {
        expect(win.text(vault), `${mark} is back`).toContain(mark);
      }
      if (pieces.length === 0) continue;
      // (With the text of another page that is open it goes and comes as that one does.)
      const together = this.of(win.text(vault));
      const other = together
        .flatMap((piece) => piece.in.get(win.id) ?? [])
        .find((now) => now.isSecret && now.page !== page);
      const now = other ?? { page, isUnsettled: false, isSecret: !isForGood };
      for (const piece of together) {
        piece.in.set(win.id, { ...now, isTyped: Boolean(piece.in.get(win.id)?.isTyped) });
      }
    }
  }

  check(vault: string, shownIn: WindowView[]): void {
    const stored = storage();
    for (const win of shownIn) {
      for (const mark of marksIn(win.text(vault))) {
        const piece = this.pieces.find((it) => it.mark === mark)!;
        expect(piece.vault, `(a) ${mark} is shown in ${vault}`).toBe(vault);
        expect(piece.isGone, `(c) ${mark} is back`).toBe(false);
      }
    }
    const unsaved = this.windows.flatMap((win) => win.unsaved());
    for (const piece of this.pieces) {
      if (piece.isGone) continue;
      const isStored = stored.includes(piece.mark);
      const holdings = [...piece.in.values()];
      // (Another window can have a copy of a stored text, and have it for a plain day.)
      const isPlain = holdings.every((it) => it.page === null && !it.isUnsettled);
      const mayBeStored = isPlain || (this.isShared(piece) && piece.plainIn.size > 0);
      if (!mayBeStored) expect(isStored, `(b) ${piece.mark} is in the storage`).toBe(false);
      const isNamed = unsaved.some(({ text }) => text.includes(piece.mark));
      piece.isGone = piece.isEnded && !isStored && !isNamed;
      if (!piece.isGone) expect(isStored || isNamed, `(c, d) ${piece.mark} is stored, or named`).toBe(true);
    }
    for (const { text } of unsaved) {
      // (Or the other window has a copy, and stored that.)
      const isOnlyHere = this.of(text).some(
        (piece) => !stored.includes(piece.mark) || this.isShared(piece),
      );
      expect(isOnlyHere, `(d) “${text}” is only in memory`).toBe(true);
    }
  }
}

const unsavedTexts = (drafts: ReturnType<typeof unsavedDrafts>) =>
  drafts.map(({ vaultPath, hidden, work }) => ({
    vaultPath,
    hidden,
    text: (work[0] as { text: string }).text,
  }));

/** A window with modules of its own. */
async function newWindow(id: string) {
  vi.resetModules();
  const session = await import('./sessionDrafts');
  const capture = await import('./captureDraft');
  const view: WindowView = {
    id,
    text: capture.captureText,
    unsaved: () => unsavedTexts(session.unsavedDrafts()),
  };
  const now = { isShown: false, isKnown: true, isForNewPage: false, hasStarted: false };
  return { ...capture, ...now, early: '', isEarlyStored: false, view };
}

const OLD_KEY = 'brulion.quickCapture.draft.v1';
const KEY_PREFIX = 'brulion.quickCapture.draft.v2:';
const initialState = useAppStore.getState();

beforeEach(() => {
  window.localStorage.clear();
  clearAllSessionDrafts();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(initialState, true);
  clearAllSessionDrafts();
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe('the draft of the quick capture, over random steps', () => {
  it.each(seeds(Math.ceil(WALKS / 5)))('in the dialog (seed %i)', async (seed) => {
    const { next, pick } = random(seed);
    const view: WindowView = {
      id: 'dialog',
      text: captureText,
      unsaved: () => unsavedTexts(unsavedDrafts()),
    };
    const typed = new Typed([view]);
    await loadLanguage('en');
    const server = encryptedToday();
    render(<App client={server.client} />);
    await screen.findByTestId('app-shell');
    const state = useAppStore.getState;
    await waitFor(() => expect(state().journalDays.some((day) => day.encrypted)).toBe(true));
    const home = state().vaultPath;

    const flush = () => act(async () => {});
    const field = () => screen.queryByTestId<HTMLTextAreaElement>('capture-textarea');
    const write = (value: string) => fireEvent.change(field()!, { target: { value } });
    const target = () =>
      screen.queryByTestId('capture-target-page')?.getAttribute('aria-checked') === 'true';
    const day = (): CaptureDay => {
      const now = state().journalDays.find((it) => it.isToday);
      const encryptedPage = now?.encrypted ? now.pageId : null;
      const isOpen = encryptedPage !== null && server.open;
      return { isKnown: Boolean(now), encryptedPage, isOpen, isForNewPage: target() };
    };
    const type = (send: (mark: string) => void) => {
      if (!field()) return;
      send(typed.add(state().vaultPath, view, !day().isKnown));
      typed.join(captureText(state().vaultPath), view);
    };
    const lock = async (event: { pageId?: string; timeOver?: boolean; byHand?: boolean }) => {
      server.open = false;
      await server.emit({ type: 'encryption.locked', ...event });
      if (event.byHand) typed.dropped(home, event.pageId);
      else typed.hidden();
    };
    const steps: Record<string, () => unknown> = {
      type: () => type((mark) => write(`${field()!.value} ${mark}`)),
      'type more': () => type((mark) => write(`${field()!.value} ${mark}`)),
      'type over': () =>
        type((mark) => {
          const before = field()!.value;
          write(mark);
          typed.replace(before, mark, view);
        }),
      clear: () => {
        if (!field()) return;
        const before = field()!.value;
        write('');
        typed.end(before, view);
      },
      close: async () => {
        act(() => state().closeQuickCapture());
        await waitFor(() => expect(field()).toBeNull());
      },
      open: async () => {
        act(() => state().openQuickCapture(''));
        await screen.findByTestId('quick-capture');
        await flush();
        if (day().isOpen) typed.shown(home, server.todayId);
      },
      'hand over': async () => {
        if (field()) return;
        await steps.open!();
        type((mark) => act(() => state().openQuickCapture(mark)));
      },
      'another notebook': async () => {
        server.open = false;
        const path = state().vaultPath === home ? OTHER_NOTEBOOK : home;
        await act(async () => void (await state().openVault(path)));
        typed.hidden();
      },
      'today is asked anew': () => act(() => useAppStore.setState({ journalDays: [] })),
      'today is known': () => act(async () => void (await state().refreshCoreData())),
      'another target': () => {
        if (field()) fireEvent.click(screen.getByTestId(`capture-target-${target() ? 'task' : 'page'}`));
      },
      'lock by hand': () => lock({ byHand: true }),
      'lock this page': () => {
        const { encryptedPage } = day();
        return encryptedPage && lock({ pageId: encryptedPage, byHand: true });
      },
      'the time is over': () => lock({ timeOver: true }),
      "the app's lock": () => lock({}),
      unlock: async () => {
        server.open = state().vaultPath === home && !server.isPlain;
        fireEvent.focus(window);
        await flush();
        // (A closed dialog asks for it when it is opened.)
        if (server.open && field() && day().isKnown) typed.shown(home, server.todayId);
      },
      midnight: async () => {
        server.open = false;
        server.nights += 1;
        server.isPlain = next() < 0.5;
        await act(async () => void (await state().refreshCoreData()));
      },
      save: async () => {
        const text = field()?.value ?? '';
        if (!text.trim()) return;
        const isLocked = !server.isOther && !server.isPlain && !server.open;
        const { isForNewPage } = day();
        fireEvent.click(screen.getByTestId('capture-save-btn'));
        if (isLocked && !isForNewPage) {
          await screen.findByTestId('capture-error');
          return;
        }
        await waitFor(() => expect(field()).toBeNull());
        typed.end(text, view);
      },
    };
    const done: string[] = [];
    for (let i = 0; i < 30; i += 1) {
      const name = pick(Object.keys(steps));
      done.push(name);
      try {
        await steps[name]!();
        await flush();
        if (field() && day().isKnown) typed.settle(field()!.value, view, day());
        typed.check(state().vaultPath, field() ? [view] : []);
        if (field()) expect(field()!.value).toBe(captureText(state().vaultPath));
      } catch (err) {
        throw new Error(`${(err as Error).message.slice(0, 400)}\nafter: ${done.slice(-12).join(', ')}`);
      }
    }
  }, 60_000);

  // (Last: it gives each window modules of its own, and what the app of a test after it loads late
  // would come from another set of them, with a second store that is not there yet.)
  it.each(seeds(WALKS))('in two windows (seed %i)', async (seed) => {
    const { next, pick } = random(seed);
    const windows = [await newWindow('dialog'), await newWindow('capture')];
    const typed = new Typed(windows.map(({ view }) => view));
    // The storage of a real browser, which can be full.
    let isFull = false;
    const setItem = Storage.prototype.setItem;
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, ...item) {
      if (isFull) throw new DOMException('pełny', 'QuotaExceededError');
      setItem.apply(this, item);
    });
    // One notebook begins with an encrypted today, the other with a plain one. (The page of a day
    // has the same id in each.)
    const today = new Map<string, string | null>([
      ['A', 'dni/0.mdenc'],
      ['B', null],
    ]);
    const pages = new Map([
      ['A', ['dni/0.mdenc']],
      ['B', [] as string[]],
    ]);
    const openPages = new Set<string>();
    let vault = 'A';
    let nights = 0;
    let win = windows[0]!;
    const inEach = (tell: (one: typeof win) => void) => windows.forEach(tell);
    // The dialog is there while it is open; the capture's own window is hidden, and goes on.
    const isThere = (one: typeof win) =>
      one.isShown || (one.view.id === 'capture' && one.hasStarted);
    const day = (one = win): CaptureDay => {
      const page = one.isKnown ? today.get(vault)! : null;
      const isOpen = page !== null && openPages.has(page);
      return { isKnown: one.isKnown, encryptedPage: page, isOpen, isForNewPage: one.isForNewPage };
    };
    const shown = () => win.captureText(vault);
    const storedNow = () => window.localStorage.getItem(KEY_PREFIX + vault) ?? '';
    const type = (write: (mark: string) => void) => {
      if (!win.isShown) return;
      write(typed.add(vault, win.view, !win.isKnown));
      typed.join(shown(), win.view);
    };
    const open = (one: typeof win) => {
      const old = window.localStorage.getItem(OLD_KEY) ?? '';
      const before = one.captureText(vault);
      one.openCaptureDraft(vault);
      one.hasStarted = true;
      const early = one.isEarlyStored ? '' : one.early;
      typed.give(early, vault, one.view);
      one.early = '';
      if (!isFull) expect(window.localStorage.getItem(OLD_KEY)).toBeNull();
      if (window.localStorage.getItem(OLD_KEY) === null) {
        // (With what was stored: it is stored anew by this one.)
        typed.give(old + storedNow(), vault, one.view);
        for (const mark of marksIn(old + before)) expect(one.captureText(vault)).toContain(mark);
      }
      typed.join(one.captureText(vault), one.view, early !== '');
    };
    const early = (write: (mark: string) => void) => {
      if (win.hasStarted) return;
      // (Stored, and in the other window by now, or in a storage that takes nothing: that copy stays,
      // and the text is there twice. Nothing is lost.)
      if (win.isEarlyStored && (isFull || typed.isAlsoElsewhere(win.early))) return;
      write(typed.add(null, win.view, true));
    };
    const done: string[] = [];
    const steps: Record<string, () => unknown> = {
      'the window is made anew': async () => {
        if (win.view.unsaved().length > 0) return;
        const { id } = win.view;
        const { view, ...made } = await newWindow(id);
        Object.assign(win, made);
        Object.assign(win.view, view);
      },
      type: () => type((mark) => win.setCaptureText(vault, `${shown()} ${mark}`, day())),
      'type more': () => steps.type!(),
      'type over': () =>
        type((mark) => {
          const before = shown();
          win.setCaptureText(vault, mark, day());
          typed.replace(before, mark, win.view);
        }),
      blanks: () => {
        if (win.isShown && !shown()) win.setCaptureText(vault, '  ', day());
      },
      'hand over': () => type((mark) => win.addCaptureText(vault, mark, day())),
      clear: () => {
        if (!win.isShown) return;
        const before = shown();
        win.setCaptureText(vault, '', day());
        typed.end(before, win.view);
      },
      close: () => (win.isShown = false),
      open: () => {
        win.isShown = true;
        open(win);
      },
      'another notebook': () => {
        inEach((one) => one.hideCaptureDrafts());
        openPages.clear();
        vault = vault === 'A' ? 'B' : 'A';
        typed.hidden();
        inEach((one) => {
          one.isKnown = next() < 0.7;
          if (isThere(one)) open(one);
        });
      },
      'today is asked anew': () => (win.isKnown = false),
      'today is known': () => (win.isKnown = true),
      'the usual way to a draft': () => {
        win.isKnown = true;
        win.isForNewPage = false;
        steps.open!();
        steps.unlock!();
        steps.type!();
      },
      'another target': () => (win.isForNewPage = !win.isForNewPage),
      'lock by hand': () => {
        openPages.clear();
        inEach((one) => one.dropCaptureDrafts());
        typed.dropped();
      },
      'lock this page': () => {
        const pageId = today.get(vault);
        if (!pageId) return;
        openPages.delete(pageId);
        inEach((one) => one.dropCaptureDrafts({ vaultPath: vault, pageId }));
        typed.dropped(vault, pageId);
      },
      'the time is over': () => {
        openPages.clear();
        inEach((one) => one.hideCaptureDrafts());
        typed.hidden();
      },
      "the app's lock": () => steps['the time is over']!(),
      unlock: () => {
        // (One that a draft is hidden for, today's, or any.)
        const now = today.get(vault);
        const wanted = [...typed.secretPages(vault), ...(now ? [now] : []), pick(pages.get(vault)!)];
        const pageId = pick(wanted.filter((page) => pages.get(vault)!.includes(page)));
        if (!pageId) return;
        openPages.add(pageId);
        inEach((one) => one.showCaptureDrafts({ vaultPath: vault, pageId }));
        typed.shown(vault, pageId);
      },
      'the page gets another name': () => {
        const pageId = today.get(vault);
        if (!pageId) return;
        const to = `${pageId}.${done.length}.mdenc`;
        inEach((one) => one.moveCaptureDraftPage({ vaultPath: vault, pageId }, to));
        typed.renamed(vault, pageId, to);
        if (openPages.delete(pageId)) openPages.add(to);
        pages.set(vault, pages.get(vault)!.map((page) => (page === pageId ? to : page)));
        today.set(vault, to);
      },
      'the page is deleted': () => {
        const pageId = today.get(vault);
        if (!pageId) return;
        const hidden = new Map(
          windows.map(({ view }) => [
            view.id,
            view.unsaved().flatMap((it) => (it.hidden ? marksIn(it.text) : [])),
          ]),
        );
        inEach((one) => one.moveCaptureDraftPage({ vaultPath: vault, pageId }, null));
        typed.deleted(vault, pageId, ({ id }, { mark }) => hidden.get(id)!.includes(mark));
        openPages.delete(pageId);
        pages.set(vault, pages.get(vault)!.filter((page) => page !== pageId));
        today.set(vault, null);
      },
      'decrypt for good': () => {
        const pageId = today.get(vault);
        if (!pageId) return;
        inEach((one) => one.releaseCaptureDrafts({ vaultPath: vault, pageId }));
        typed.shown(vault, pageId, true);
        openPages.delete(pageId);
        pages.set(vault, pages.get(vault)!.filter((page) => page !== pageId));
        today.set(vault, null);
      },
      midnight: () => {
        nights += 1;
        for (const path of today.keys()) {
          const page = next() < 0.5 ? null : `dni/${nights}.mdenc`;
          today.set(path, page);
          if (page) pages.get(path)!.push(page);
        }
      },
      save: () => {
        const { isKnown, encryptedPage, isOpen, isForNewPage } = day();
        const text = shown();
        // (Refused: the page is locked.)
        if (!win.isShown || !isKnown || !text.trim()) return;
        if (encryptedPage !== null && !isForNewPage && !isOpen) return;
        win.endCaptureDraft(vault, text);
        typed.end(text, win.view);
      },
      'delete the other notebook': () => {
        if (next() < 0.8) return;
        const other = vault === 'A' ? 'B' : 'A';
        inEach((one) => one.forgetCaptureDrafts(other));
        typed.forget(other);
      },
      'type before a notebook is open': () =>
        early((mark) => {
          if (win.isEarlyStored) typed.takeBack(win.early, win.view);
          win.isEarlyStored = false;
          win.early = `${win.early} ${mark}`;
          win.setEarlyCaptureText(win.early);
        }),
      'the locked shell tells of a plain today': () => {
        if (today.get(vault) !== null || win.hasStarted || win.isEarlyStored) return;
        win.storeEarlyCaptureText(vault);
        typed.give(win.early + storedNow(), vault, win.view);
        typed.settle(win.early, win.view, { ...day(), encryptedPage: null, isForNewPage: false });
        win.isEarlyStored = true;
      },
      'an older version leaves a draft': () => {
        if (window.localStorage.getItem(OLD_KEY) !== null || isFull) return;
        window.localStorage.setItem(OLD_KEY, typed.addOld());
      },
      'the storage is full, or free again': () => (isFull = !isFull),
    };
    for (let i = 0; i < 200; i += 1) {
      win = pick(windows);
      const name = pick(Object.keys(steps));
      done.push(`${name} (${win.view.id})`);
      try {
        await steps[name]!();
        inEach((one) => {
          // What the component does whenever something it shows or knows has changed.
          if (!isThere(one) || !one.isKnown) return;
          const isInUse = one.isShown && one === win;
          const text = one.captureText(vault);
          const isInMemory = one.view.unsaved().some((it) => !it.hidden && it.text === text);
          const isLeft = !isInUse && (!isInMemory || typed.isPlain(text, one.view));
          const others = windows.filter((it) => it !== one);
          const before = others.map((it) => it.captureText(vault));
          one.settleCaptureDraft(vault, day(one), isInUse);
          if (!isLeft) typed.settle(text, one.view, day(one), isInMemory);
          // (Only where the user is a stored text goes into the memory.)
          const what = `the text of the other window, by ${one.view.id}`;
          if (isLeft) {
            expect(others.map((it) => it.captureText(vault)), what).toEqual(before);
          }
        });
        typed.check(vault, windows.filter(({ isShown }) => isShown).map(({ view }) => view));
      } catch (err) {
        throw new Error(`${(err as Error).message}\nafter: ${done.slice(-12).join(', ')}`);
      }
    }
  });
});
