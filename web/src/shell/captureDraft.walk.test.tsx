import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { useAppStore } from '@/store/appStore';
import { encryptedToday, OTHER_NOTEBOOK } from '@/test/encryptedToday';
import {
  addCaptureText,
  captureText,
  dropCaptureDrafts,
  endCaptureDraft,
  forgetCaptureDrafts,
  hideCaptureDrafts,
  openCaptureDraft,
  releaseCaptureDrafts,
  secretCaptureDraftPage,
  setCaptureText,
  settleCaptureDraft,
  showCaptureDrafts,
  type CaptureDay,
} from './captureDraft';
import { clearAllSessionDrafts, unsavedDrafts } from './sessionDrafts';

/**
 * Seeded random walks over the draft of the quick capture: what is typed is made of marked pieces,
 * and after every step each of them is where it may be. `CAPTURE_WALKS` runs more of them.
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

/** One piece of typed text, and what it was typed for. */
interface Piece {
  mark: string;
  vault: string;
  /** The encrypted page it is for: typed for it, or into a text that is. */
  page: string | null;
  /** Typed while it was not known what today's page is, which it still is not. */
  isUnsettled: boolean;
  /** Here while its encrypted page was open: a lock by hand may drop it. */
  wasOpen: boolean;
  /** Cleared, saved, or dropped by a lock by hand. */
  isGone: boolean;
}

const MARK = /«[^«»]+»/g;
const marksIn = (text: string): string[] => text.match(MARK) ?? [];
const storage = () => Object.values({ ...window.localStorage }).join('\n');

/** What was typed, and the four things that hold of it after every step. */
class Typed {
  private pieces: Piece[] = [];

  add(vault: string, about: Pick<Piece, 'page' | 'isUnsettled'>): string {
    const mark = `«${vault}:${this.pieces.length} żółć»`;
    this.pieces.push({ mark, vault, wasOpen: false, isGone: false, ...about });
    return mark;
  }

  in(text: string): Piece[] {
    const marks = marksIn(text);
    return this.pieces.filter((piece) => marks.includes(piece.mark));
  }

  /** The text on the screen is cleared, or saved. */
  end(text: string): void {
    for (const piece of this.in(text)) piece.isGone = true;
  }

  /** The piece `mark` is typed over all of `text`: it is the same draft. */
  replace(text: string, mark: string): void {
    const before = this.in(text);
    this.end(text);
    for (const piece of this.in(mark)) {
      piece.page ??= before.find(({ page }) => page !== null)?.page ?? null;
      piece.isUnsettled ||= before.some(({ isUnsettled }) => isUnsettled);
      piece.wasOpen = before.some(({ wasOpen }) => wasOpen);
    }
  }

  forget(vault: string): void {
    for (const piece of this.pieces) if (piece.vault === vault) piece.isGone = true;
  }

  /** Today is known where `text` is shown. */
  settle(text: string, day: Pick<CaptureDay, 'encryptedPage' | 'isOpen' | 'isForNewPage'>): void {
    const shown = this.in(text);
    const wasFor = shown.find((piece) => piece.page !== null)?.page ?? null;
    const isUnsettled = shown.some((piece) => piece.isUnsettled);
    const page = day.isForNewPage
      ? (wasFor ?? (isUnsettled ? day.encryptedPage : null))
      : (day.encryptedPage ?? wasFor);
    for (const piece of shown) {
      piece.isUnsettled = false;
      piece.page = page;
      piece.wasOpen ||= page !== null && page === day.encryptedPage && day.isOpen;
    }
  }

  /** The text of a draft is one: what holds of a piece of it holds of all. */
  private joinDrafts(texts: string[]): void {
    for (const text of texts) {
      const pieces = this.in(text);
      const wasOpen = pieces.some((piece) => piece.wasOpen);
      for (const piece of pieces) piece.wasOpen = wasOpen;
    }
  }

  /** Its page was decrypted for good: no lock has it any more. */
  release(text: string): void {
    for (const piece of this.in(text)) piece.wasOpen = false;
  }

  /** A lock by hand: what may go is gone if it is nowhere, and nothing else may. */
  drop(isHere: (piece: Piece) => boolean): void {
    for (const piece of this.pieces) if (piece.wasOpen && !isHere(piece)) piece.isGone = true;
  }

  check(vault: string, shown: string): void {
    const unsaved = unsavedDrafts().map(({ work }) =>
      work.map((draft) => (draft as { text: string }).text).join('\n'),
    );
    this.joinDrafts(unsaved);
    const stored = storage();
    for (const mark of marksIn(shown)) {
      const piece = this.pieces.find((it) => it.mark === mark);
      expect(piece?.vault, `(a) ${mark} is shown in ${vault}`).toBe(vault);
    }
    for (const piece of this.pieces) {
      const { mark } = piece;
      const isStored = stored.includes(mark);
      const isUnsaved = unsaved.some((text) => text.includes(mark));
      if (piece.isGone) {
        expect(shown, `(c) ${mark} is back`).not.toContain(mark);
        continue;
      }
      if (piece.page !== null || piece.isUnsettled) {
        expect(isStored, `(b) ${mark} is in the storage`).toBe(false);
      }
      expect(isStored || isUnsaved, `(c) ${mark} is still there`).toBe(true);
      if (!isStored) expect(isUnsaved, `(d) ${mark} is named`).toBe(true);
    }
    for (const text of unsaved) {
      const isOnlyHere = marksIn(text).some((mark) => !stored.includes(mark));
      expect(isOnlyHere, `(d) “${text}” is only in memory`).toBe(true);
    }
  }
}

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
  it.each(seeds(WALKS))('in its module (seed %i)', (seed) => {
    const { next, pick } = random(seed);
    const typed = new Typed();
    // One notebook begins with an encrypted today, the other with a plain one.
    const today = new Map([
      ['A', { page: 'dni/A-0.mdenc' as string | null, isKnown: true }],
      ['B', { page: null as string | null, isKnown: true }],
    ]);
    const openPages = new Set<string>();
    const pages = new Map([
      ['A', ['dni/A-0.mdenc']],
      ['B', [] as string[]],
    ]);
    let vault = 'A';
    let isShown = false;
    let isForNewPage = false;
    let nights = 0;
    const day = (): CaptureDay => {
      const { page, isKnown } = today.get(vault)!;
      return {
        isKnown,
        encryptedPage: isKnown ? page : null,
        isOpen: isKnown && page !== null && openPages.has(page),
        isForNewPage,
      };
    };
    /** What the component does whenever something it shows or knows has changed. */
    const settle = () => {
      if (!isShown || !day().isKnown) return;
      typed.settle(captureText(vault), day());
      settleCaptureDraft(vault, day());
    };
    const type = (write: (mark: string) => void) => {
      if (!isShown) return;
      const { isKnown, encryptedPage } = day();
      const page = isForNewPage ? null : encryptedPage;
      write(typed.add(vault, { page, isUnsettled: !isKnown }));
    };
    const steps: Record<string, () => void> = {
      type: () => type((mark) => setCaptureText(vault, `${captureText(vault)} ${mark}`, day())),
      'type more': () => steps.type!(),
      'type over': () =>
        type((mark) => {
          typed.replace(captureText(vault), mark);
          setCaptureText(vault, mark, day());
        }),
      'hand over': () => type((mark) => addCaptureText(vault, mark, day())),
      clear: () => {
        if (!isShown) return;
        typed.end(captureText(vault));
        setCaptureText(vault, '', day());
      },
      close: () => (isShown = false),
      open: () => {
        isShown = true;
        openCaptureDraft(vault);
      },
      'another notebook': () => {
        hideCaptureDrafts();
        openPages.clear();
        vault = vault === 'A' ? 'B' : 'A';
        today.get(vault)!.isKnown = next() < 0.5;
        if (isShown) openCaptureDraft(vault);
      },
      'today is asked anew': () => (today.get(vault)!.isKnown = false),
      'today is known': () => (today.get(vault)!.isKnown = true),
      'another target': () => (isForNewPage = !isForNewPage),
      'lock by hand': () => {
        openPages.clear();
        dropCaptureDrafts();
        const kept = () => unsavedDrafts().flatMap(({ work }) => work as Array<{ text: string }>);
        typed.drop(({ mark }) => kept().some(({ text }) => text.includes(mark)));
      },
      'lock this page': () => {
        const { page } = today.get(vault)!;
        if (page === null) return;
        openPages.delete(page);
        dropCaptureDrafts({ vaultPath: vault, pageId: page });
        const kept = () => unsavedDrafts().flatMap(({ work }) => work as Array<{ text: string }>);
        typed.drop(({ mark }) => kept().some(({ text }) => text.includes(mark)));
      },
      'the time is over': () => {
        const wasShown = typed.in(captureText(vault)).filter((piece) => piece.wasOpen);
        openPages.clear();
        hideCaptureDrafts();
        for (const { mark } of wasShown) {
          expect(captureText(vault), `${mark} is shown behind the lock`).not.toContain(mark);
        }
      },
      "the app's lock": () => {
        openPages.clear();
        hideCaptureDrafts();
      },
      unlock: () => {
        const page = pick(pages.get(vault)!);
        if (!page) return;
        openPages.add(page);
        showCaptureDrafts({ vaultPath: vault, pageId: page });
      },
      'decrypt for good': () => {
        const now = today.get(vault)!;
        if (now.page === null) return;
        releaseCaptureDrafts({ vaultPath: vault, pageId: now.page });
        if (secretCaptureDraftPage(vault) === null) typed.release(captureText(vault));
        openPages.delete(now.page);
        pages.set(vault, pages.get(vault)!.filter((page) => page !== now.page));
        now.page = null;
        const hidden = unsavedDrafts().filter((it) => it.hidden && it.vaultPath === vault);
        expect(hidden.length).toBeLessThanOrEqual(pages.get(vault)!.length);
      },
      midnight: () => {
        nights += 1;
        for (const [path, now] of today) {
          now.page = next() < 0.5 ? null : `dni/${path}-${nights}.mdenc`;
          if (now.page) pages.get(path)!.push(now.page);
        }
      },
      save: () => {
        const { isKnown, encryptedPage, isOpen } = day();
        const text = captureText(vault);
        // (Refused: the page is locked.)
        if (!isShown || !isKnown || !text.trim()) return;
        if (encryptedPage !== null && !isForNewPage && !isOpen) return;
        typed.end(text);
        endCaptureDraft(vault, text);
      },
      'delete the other notebook': () => {
        if (next() < 0.8) return;
        const other = vault === 'A' ? 'B' : 'A';
        typed.forget(other);
        forgetCaptureDrafts(other);
      },
    };
    const done: string[] = [];
    for (let i = 0; i < 120; i += 1) {
      const name = pick(Object.keys(steps));
      done.push(name);
      try {
        steps[name]!();
        settle();
        typed.check(vault, isShown ? captureText(vault) : '');
      } catch (err) {
        throw new Error(`${(err as Error).message}\nafter: ${done.slice(-12).join(', ')}`);
      }
    }
  });

  it.each(seeds(Math.ceil(WALKS / 5)))('in the dialog (seed %i)', async (seed) => {
    const { next, pick } = random(seed);
    const typed = new Typed();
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
      screen.getByTestId('capture-target-page').getAttribute('aria-checked') === 'true';
    const day = (): CaptureDay => {
      const now = state().journalDays.find((it) => it.isToday);
      const encryptedPage = now?.encrypted ? now.pageId : null;
      const isOpen = encryptedPage !== null && server.open;
      return { isKnown: Boolean(now), encryptedPage, isOpen, isForNewPage: target() };
    };
    const type = (send: (mark: string) => void) => {
      if (!field()) return;
      const { isKnown, encryptedPage, isForNewPage } = day();
      const page = isForNewPage ? null : encryptedPage;
      send(typed.add(state().vaultPath, { page, isUnsettled: !isKnown }));
    };
    const lock = async (event: { pageId?: string; timeOver?: boolean; byHand?: boolean }) => {
      server.open = false;
      await server.emit({ type: 'encryption.locked', ...event });
      const kept = unsavedDrafts().flatMap(({ work }) => work as Array<{ text: string }>);
      if (event.byHand) {
        typed.drop(({ mark }) => kept.some(({ text }) => text.includes(mark)));
      }
    };
    const steps: Record<string, () => Promise<void> | void> = {
      type: () => type((mark) => write(`${field()!.value} ${mark}`)),
      'type more': () => type((mark) => write(`${field()!.value} ${mark}`)),
      'type over': () =>
        type((mark) => {
          typed.replace(field()!.value, mark);
          write(mark);
        }),
      clear: () => {
        if (!field()) return;
        typed.end(field()!.value);
        write('');
      },
      close: async () => {
        act(() => state().closeQuickCapture());
        await waitFor(() => expect(field()).toBeNull());
      },
      open: async () => {
        act(() => state().openQuickCapture(''));
        await screen.findByTestId('quick-capture');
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
      },
      'today is asked anew': () => act(() => useAppStore.setState({ journalDays: [] })),
      'today is known': () => act(async () => void (await state().refreshCoreData())),
      'another target': () => {
        if (field()) fireEvent.click(screen.getByTestId(`capture-target-${target() ? 'task' : 'page'}`));
      },
      'lock by hand': () => lock({ byHand: true }),
      'lock this page': () => lock({ pageId: server.todayId, byHand: true }),
      'the time is over': () => lock({ timeOver: true }),
      "the app's lock": () => lock({}),
      unlock: () => {
        server.open = state().vaultPath === home && !server.isPlain;
        fireEvent.focus(window);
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
        typed.end(text);
        await waitFor(() => expect(field()).toBeNull());
      },
    };
    const done: string[] = [];
    for (let i = 0; i < 30; i += 1) {
      const name = pick(Object.keys(steps));
      done.push(name);
      try {
        await steps[name]!();
        await flush();
        if (field() && day().isKnown) typed.settle(field()!.value, day());
        typed.check(state().vaultPath, field()?.value ?? '');
      } catch (err) {
        throw new Error(`${(err as Error).message.slice(0, 400)}\nafter: ${done.slice(-12).join(', ')}`);
      }
    }
  }, 60_000);
});
