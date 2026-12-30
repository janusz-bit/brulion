import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CaptureDay } from './captureDraft';

/** `captureDraft.ts` with a memory of its own, as every window has, over the one storage. */
async function newWindow() {
  vi.resetModules();
  return import('./captureDraft');
}

const VAULT = '/dom/Notatnik';
const KEY = `brulion.quickCapture.draft.v2:${VAULT}`;
const OLD_KEY = 'brulion.quickCapture.draft.v1';
const TODAY = 'journals/2026-12-24.mdenc';
const UNKNOWN: CaptureDay = {
  isKnown: false,
  encryptedPage: null,
  isOpen: false,
  isForNewPage: false,
};
const PLAIN: CaptureDay = { ...UNKNOWN, isKnown: true };
const ENCRYPTED: CaptureDay = { ...PLAIN, encryptedPage: TODAY };
const OPEN: CaptureDay = { ...ENCRYPTED, isOpen: true };
const NEW_PAGE: CaptureDay = { ...ENCRYPTED, isForNewPage: true };

const stored = () => window.localStorage.getItem(KEY);
const refuse = () =>
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new DOMException('pełny', 'QuotaExceededError');
  });

beforeEach(() => window.localStorage.clear());
afterEach(() => {
  vi.restoreAllMocks();
  window.localStorage.clear();
});

describe('the drafts of two windows of one notebook', () => {
  it('leave what the other one stored since alone', async () => {
    const dialog = await newWindow();
    const capture = await newWindow();
    dialog.setCaptureText(VAULT, 'Prezent dla Łucji', ENCRYPTED);
    capture.setCaptureText(VAULT, 'Lista lektur', NEW_PAGE);
    expect(stored()).toBe('Lista lektur');

    dialog.setCaptureText(VAULT, 'Prezent dla Łucji i Zosi', OPEN);
    expect(stored()).toBe('Lista lektur');
    dialog.hideCaptureDrafts();
    dialog.showCaptureDrafts({ vaultPath: VAULT, pageId: TODAY });
    expect(dialog.captureText(VAULT)).toBe('Prezent dla Łucji i Zosi');
    expect(stored()).toBe('Lista lektur');
    dialog.endCaptureDraft(VAULT, 'Prezent dla Łucji i Zosi');
    expect(stored()).toBe('Lista lektur');
    expect(dialog.captureText(VAULT)).toBe('Lista lektur');
  });

  it('come one after the other when both are for a plain day', async () => {
    const dialog = await newWindow();
    const capture = await newWindow();
    dialog.setCaptureText(VAULT, 'Kupić żółty ser', UNKNOWN);
    capture.setCaptureText(VAULT, 'Lista lektur', PLAIN);
    dialog.settleCaptureDraft(VAULT, PLAIN, true);
    expect(stored()).toBe('Lista lektur\nKupić żółty ser');
  });

  it('hold a stored text once that both typed on while the day was unknown', async () => {
    const dialog = await newWindow();
    const capture = await newWindow();
    dialog.setCaptureText(VAULT, 'Żółta lista\n', PLAIN);
    capture.setCaptureText(VAULT, 'Żółta lista\nser', UNKNOWN);
    dialog.setCaptureText(VAULT, 'Żółta lista\nchleb', UNKNOWN);
    capture.settleCaptureDraft(VAULT, PLAIN, true);
    dialog.settleCaptureDraft(VAULT, PLAIN, true);
    expect(stored()).toBe('Żółta lista\nser\nchleb');
  });

  it('are both there when the storage took nothing for a while', async () => {
    const dialog = await newWindow();
    const capture = await newWindow();
    const full = refuse();
    dialog.setCaptureText(VAULT, 'Kupić żółty ser', PLAIN);
    full.mockRestore();
    capture.setCaptureText(VAULT, 'Lista lektur', PLAIN);
    dialog.setCaptureText(VAULT, 'Kupić żółty ser i chleb', PLAIN);
    expect(stored()).toBe('Lista lektur\nKupić żółty ser i chleb');
  });
});

describe('a stored draft on an encrypted day', () => {
  it('is gone once it was saved with a secret, also after a lock by hand before the answer', async () => {
    const dialog = await newWindow();
    dialog.setCaptureText(VAULT, 'Prezent', OPEN);
    dialog.hideCaptureDrafts();
    window.localStorage.setItem(KEY, 'Żółta lista');
    dialog.settleCaptureDraft(VAULT, ENCRYPTED, true);
    dialog.showCaptureDrafts({ vaultPath: VAULT, pageId: TODAY });
    const text = dialog.captureText(VAULT);
    expect(text).toBe('Prezent\nŻółta lista');
    const save = dialog.startCaptureSave();
    dialog.dropCaptureDrafts();
    dialog.endCaptureDraft(VAULT, 'Prezent', save);
    expect(dialog.captureText(VAULT)).toBe('Żółta lista');
    dialog.endCaptureDraft(VAULT, text, save);
    expect(dialog.captureText(VAULT)).toBe('');
  });

  it('stays when another window stored the same line while a save with it went on', async () => {
    const dialog = await newWindow();
    dialog.setCaptureText(VAULT, 'Prezent\nser', OPEN);
    const save = dialog.startCaptureSave();
    dialog.dropCaptureDrafts();
    window.localStorage.setItem(KEY, 'ser');
    dialog.settleCaptureDraft(VAULT, ENCRYPTED, true);
    dialog.endCaptureDraft(VAULT, 'Prezent\nser', save);
    expect(dialog.captureText(VAULT)).toBe('ser');
  });

  it('leaves the disk only in the window that the user is in', async () => {
    const hidden = await newWindow();
    const dialog = await newWindow();
    dialog.setCaptureText(VAULT, 'Lista lektur', NEW_PAGE);
    hidden.settleCaptureDraft(VAULT, OPEN, false);
    expect(stored()).toBe('Lista lektur');
    expect(hidden.unsavedCaptureDrafts()).toEqual([]);
    hidden.settleCaptureDraft(VAULT, OPEN, true);
    expect(stored()).toBeNull();
    expect(hidden.captureText(VAULT)).toBe('Lista lektur');
  });

  it('is no secret of the page until it is typed on', async () => {
    const capture = await newWindow();
    capture.setCaptureText(VAULT, 'Lista lektur', PLAIN);
    capture.settleCaptureDraft(VAULT, OPEN, true);
    capture.settleCaptureDraft(VAULT, OPEN, true);
    capture.dropCaptureDrafts();
    expect(capture.captureText(VAULT)).toBe('Lista lektur');

    capture.setCaptureText(VAULT, 'Lista lektur i zakupów', OPEN);
    capture.dropCaptureDrafts();
    expect(capture.captureText(VAULT)).toBe('');
  });

  it('is left when a secret it is shown with is dropped, hidden or not', async () => {
    const note = { vaultPath: VAULT, pageId: TODAY };
    for (const isHidden of [false, true]) {
      const capture = await newWindow();
      capture.setCaptureText(VAULT, 'Prezent dla Łucji', OPEN);
      capture.hideCaptureDrafts();
      window.localStorage.setItem(KEY, 'Lista lektur');
      capture.settleCaptureDraft(VAULT, ENCRYPTED, true);
      capture.showCaptureDrafts(note);
      expect(capture.captureText(VAULT)).toBe('Prezent dla Łucji\nLista lektur');
      if (isHidden) capture.hideCaptureDrafts();
      capture.dropCaptureDrafts(note);
      expect(capture.captureText(VAULT)).toBe('Lista lektur');
      expect(capture.hiddenCaptureDraftPages(VAULT)).toBe('');
    }
  });

  it('is left when the page a secret was hidden for is deleted', async () => {
    const note = { vaultPath: VAULT, pageId: TODAY };
    const capture = await newWindow();
    capture.setCaptureText(VAULT, 'Prezent dla Łucji', OPEN);
    capture.hideCaptureDrafts();
    window.localStorage.setItem(KEY, 'Lista lektur');
    capture.settleCaptureDraft(VAULT, ENCRYPTED, true);
    capture.showCaptureDrafts(note);
    capture.hideCaptureDrafts();
    capture.moveCaptureDraftPage(note, null);
    expect(capture.captureText(VAULT)).toBe('Lista lektur');
  });
});

describe('a save', () => {
  it('takes the saved part alone from what was typed on meanwhile', async () => {
    const capture = await newWindow();
    for (const day of [PLAIN, OPEN]) {
      capture.setCaptureText(VAULT, 'Kupić chleb\nOddać książkę', day);
      capture.endCaptureDraft(VAULT, 'Kupić chleb');
      expect(capture.captureText(VAULT)).toBe('Oddać książkę');
      expect(stored()).toBe(day === PLAIN ? 'Oddać książkę' : null);
      capture.endCaptureDraft(VAULT, 'Oddać książkę');
      expect(capture.captureText(VAULT)).toBe('');
      expect(stored()).toBeNull();
    }
    // One of a recording alone had no text.
    capture.setCaptureText(VAULT, ' Oddać książkę', PLAIN);
    capture.endCaptureDraft(VAULT, '');
    expect(capture.captureText(VAULT)).toBe(' Oddać książkę');
  });

  it('that is answered after a lock takes the saved part from what was hidden', async () => {
    const note = { vaultPath: VAULT, pageId: TODAY };
    const capture = await newWindow();
    capture.setCaptureText(VAULT, 'Kupić chleb', OPEN);
    let save = capture.startCaptureSave();
    capture.hideCaptureDrafts();
    capture.endCaptureDraft(VAULT, 'Kupić chleb', save);
    expect(capture.hiddenCaptureDraftPages(VAULT)).toBe('');

    save = capture.startCaptureSave();
    capture.setCaptureText(VAULT, 'Kupić chleb\nKupić chleb żytni', OPEN);
    capture.hideCaptureDrafts();
    capture.endCaptureDraft(VAULT, 'Kupić chleb', save);
    capture.showCaptureDrafts(note);
    expect(capture.captureText(VAULT)).toBe('Kupić chleb żytni');
  });
});

it('a save or "Clear" leaves a draft alone that was hidden before and begins alike', async () => {
  const capture = await newWindow();
  capture.setCaptureText(VAULT, 'Zadzwonić do Ani o wyniki badań', OPEN);
  capture.hideCaptureDrafts();
  capture.setCaptureText(VAULT, 'Zadzwonić do Ani', NEW_PAGE);
  capture.endCaptureDraft(VAULT, 'Zadzwonić do Ani', capture.startCaptureSave());
  capture.setCaptureText(VAULT, 'Zadzwonić do Ani', NEW_PAGE);
  capture.endCaptureDraft(VAULT, 'Zadzwonić do Ani');
  capture.showCaptureDrafts({ vaultPath: VAULT, pageId: TODAY });
  expect(capture.captureText(VAULT)).toBe('Zadzwonić do Ani o wyniki badań');
});

it('a window is told of what the other one stored or removed', async () => {
  const capture = await newWindow();
  const heard = vi.fn();
  const stop = capture.watchCaptureDrafts(heard);
  const tell = (key: string | null) => window.dispatchEvent(new StorageEvent('storage', { key }));
  for (const key of [KEY, OLD_KEY, null]) tell(key);
  expect(heard).toHaveBeenCalledTimes(3);
  tell('brulion.quickCapture.target.v1');
  stop();
  tell(KEY);
  expect(heard).toHaveBeenCalledTimes(3);
});

describe('what is typed before a notebook is open', () => {
  it('goes after the draft that is stored', async () => {
    window.localStorage.setItem(KEY, 'Lista lektur');
    const capture = await newWindow();
    capture.setEarlyCaptureText('Kupić chleb');
    expect(capture.openCaptureDraft(VAULT)).toBe(true);
    capture.settleCaptureDraft(VAULT, PLAIN, true);
    expect(stored()).toBe('Lista lektur\nKupić chleb');
    expect(capture.unsavedCaptureDrafts()).toEqual([]);
  });

  it.each([null, 'Lista lektur'])('is there once when it is typed on after it was stored (after %s)', async (before) => {
    if (before) window.localStorage.setItem(KEY, before);
    const all = (text: string) => [before, text].filter(Boolean).join('\n');
    const capture = await newWindow();
    capture.setEarlyCaptureText('Kupić chleb');
    capture.storeEarlyCaptureText(VAULT);
    expect(stored()).toBe(all('Kupić chleb'));
    capture.setEarlyCaptureText('Kupić chleb żytni');
    capture.openCaptureDraft(VAULT);
    capture.settleCaptureDraft(VAULT, PLAIN, true);
    expect(stored()).toBe(all('Kupić chleb żytni'));
  });
});

describe('a notebook that is at another place now', () => {
  it('has its drafts there, after those that are', async () => {
    const other = '/dom/Przeniesiony';
    const capture = await newWindow();
    capture.setCaptureText(other, 'Lista lektur', PLAIN);
    capture.setCaptureText(VAULT, 'Prezent dla Łucji', OPEN);
    capture.hideCaptureDrafts();
    capture.setCaptureText(VAULT, 'Kupić chleb', PLAIN);
    capture.moveCaptureDrafts(VAULT, other);
    expect(stored()).toBeNull();
    expect(capture.captureText(VAULT)).toBe('');
    expect(capture.captureText(other)).toBe('Lista lektur\nKupić chleb');
    capture.showCaptureDrafts({ vaultPath: other, pageId: TODAY });
    expect(capture.captureText(other)).toBe('Prezent dla Łucji');
    expect(window.localStorage.getItem(KEY.replace(VAULT, other))).toBe('Lista lektur\nKupić chleb');
  });

  it('has what was typed on in memory once', async () => {
    const other = '/dom/Przeniesiony';
    const capture = await newWindow();
    capture.setCaptureText(VAULT, 'Kupić chleb', PLAIN);
    capture.setCaptureText(VAULT, 'Kupić chleb żytni', UNKNOWN);
    capture.moveCaptureDrafts(VAULT, other);
    capture.settleCaptureDraft(other, PLAIN, true);
    expect(capture.captureText(other)).toBe('Kupić chleb żytni');
    expect(stored()).toBeNull();
  });
});

describe('the draft of an older version', () => {
  it('is not lost behind one that the storage refused', async () => {
    const capture = await newWindow();
    const full = refuse();
    capture.setCaptureText(VAULT, 'Kupić żółty ser', PLAIN);
    full.mockRestore();
    window.localStorage.setItem(OLD_KEY, 'Dawna myśl');
    capture.openCaptureDraft(VAULT);
    expect(capture.captureText(VAULT)).toBe('Dawna myśl\nKupić żółty ser');
    expect(stored()).toBe('Dawna myśl\nKupić żółty ser');
    expect(window.localStorage.getItem(OLD_KEY)).toBeNull();
  });

  it('is taken once from a storage that can only be read', async () => {
    const capture = await newWindow();
    window.localStorage.setItem(OLD_KEY, 'Dawna myśl');
    refuse();
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => {
      throw new DOMException('tylko do odczytu', 'NoModificationAllowedError');
    });
    capture.setCaptureText(VAULT, 'Prezent dla Łucji', ENCRYPTED);
    for (let i = 0; i < 3; i += 1) capture.openCaptureDraft(VAULT);
    expect(capture.captureText(VAULT)).toBe('Prezent dla Łucji');
    expect(window.localStorage.getItem(OLD_KEY)).toBe('Dawna myśl');
  });
});

describe('a draft and the locks', () => {
  it('of blanks alone is nothing to hide, and makes no other one a secret', async () => {
    const capture = await newWindow();
    capture.setCaptureText(VAULT, '  ', OPEN);
    capture.hideCaptureDrafts();
    expect(capture.hiddenCaptureDraftPages(VAULT)).toBe('');
    capture.setCaptureText(VAULT, 'Lista lektur', NEW_PAGE);
    capture.showCaptureDrafts({ vaultPath: VAULT, pageId: TODAY });
    capture.dropCaptureDrafts();
    expect(capture.captureText(VAULT)).toBe('Lista lektur');
    expect(stored()).toBe('Lista lektur');
  });

  it('is of today’s page after midnight, not of yesterday’s any more', async () => {
    const tomorrow = { ...OPEN, encryptedPage: 'journals/2026-12-25.mdenc', isOpen: false };
    const capture = await newWindow();
    capture.setCaptureText(VAULT, 'Prezent dla Łucji', OPEN);
    capture.settleCaptureDraft(VAULT, tomorrow, true);
    capture.dropCaptureDrafts({ vaultPath: VAULT, pageId: TODAY });
    expect(capture.captureText(VAULT)).toBe('Prezent dla Łucji');
    capture.dropCaptureDrafts();
    expect(capture.captureText(VAULT)).toBe('');
  });
});

it('a draft that was not stored is named once, also when it is typed on in memory', async () => {
  const capture = await newWindow();
  refuse();
  capture.setCaptureText(VAULT, 'Lista lektur', PLAIN);
  expect(capture.unsavedCaptureDrafts()).toHaveLength(1);
  capture.setCaptureText(VAULT, 'Lista lektur i zakupów', UNKNOWN);
  const named = capture.unsavedCaptureDrafts().map(({ draft }) => draft);
  expect(named).toEqual([expect.objectContaining({ text: 'Lista lektur i zakupów' })]);
});

describe('the page title of a quick capture', () => {
  it('stays in memory, reports unsaved capture drafts with Polish diacritics, and ignores whitespace', async () => {
    const capture = await newWindow();
    const heard = vi.fn();
    const stop = capture.watchCaptureDrafts(heard);

    capture.setCaptureTitle(VAULT, '   ');
    expect(capture.unsavedCaptureDrafts()).toEqual([]);

    capture.setCaptureTitle(VAULT, 'Zażółć gęślą jaźń');
    expect(stored()).toBeNull();
    expect(capture.captureTitle(VAULT)).toBe('Zażółć gęślą jaźń');
    expect(capture.unsavedCaptureDrafts()).toEqual([
      expect.objectContaining({
        vaultPath: VAULT,
        pageId: null,
        secret: false,
        hidden: false,
        draft: { title: 'Zażółć gęślą jaźń' },
      }),
    ]);
    expect(heard).toHaveBeenCalled();

    capture.setCaptureTitle(VAULT, '');
    expect(capture.unsavedCaptureDrafts()).toEqual([]);
    stop();
  });

  it('is isolated per vault, merges with an in-memory body draft, moves, and clears on forget/reset', async () => {
    const other = '/dom/Drugi żółty';
    const capture = await newWindow();
    capture.setCaptureTitle(VAULT, 'Tytuł dla A');
    expect(capture.captureTitle(other)).toBe('');

    // When an un-hidden body draft is in memory for the same vault, only one capture draft is emitted
    // and both objects are in `work` so editing either one re-arms after letGoOfDrafts.
    capture.setCaptureText(VAULT, 'Treść dla A', OPEN);
    const merged = capture.unsavedCaptureDrafts();
    expect(merged).toHaveLength(1);
    expect(merged[0]!.work).toEqual([
      expect.objectContaining({ text: 'Treść dla A' }),
      { title: 'Tytuł dla A' },
    ]);

    // A hidden secret body draft stays separate from the plain page title draft.
    capture.hideCaptureDrafts();
    expect(capture.unsavedCaptureDrafts()).toHaveLength(2);
    expect(capture.unsavedCaptureDrafts().map(({ hidden }) => hidden)).toEqual([true, false]);

    // Moving and forgetting vaults move/clear the title draft too.
    capture.moveCaptureDrafts(VAULT, other);
    expect(capture.captureTitle(VAULT)).toBe('');
    expect(capture.captureTitle(other)).toBe('Tytuł dla A');
    capture.forgetCaptureDrafts(other);
    expect(capture.captureTitle(other)).toBe('');

    capture.setCaptureTitle(VAULT, 'Do wyczyszczenia ąćęłńóśźż');
    capture.forgetAllCaptureDrafts();
    expect(capture.captureTitle(VAULT)).toBe('');
    expect(capture.unsavedCaptureDrafts()).toEqual([]);
  });
});
