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
    dialog.settleCaptureDraft(VAULT, PLAIN);
    expect(stored()).toBe('Lista lektur\nKupić żółty ser');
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
    capture.settleCaptureDraft(VAULT, tomorrow);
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
