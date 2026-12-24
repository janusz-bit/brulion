/**
 * The draft of the quick capture: everything about it is kept here, and the capture shows what is
 * here for the notebook that is open.
 *
 * There is one stored draft for all notebooks, in the browser's storage: a file on the disk, which
 * outlives the app. A text for a today whose page is encrypted, or not known yet to be plain, never
 * gets there. It is a draft of the notebook it was typed in, in the memory of this window alone, and
 * once it was for an encrypted page it stays in memory, whatever it is for by now. While a notebook
 * has a draft of its own, that one is shown in it, and the stored one is left alone.
 *
 * What was in memory while its encrypted page was open is treated at a lock as every draft of an
 * encrypted note is (`sessionDrafts.ts`): hidden when the time was over, dropped by a lock by hand.
 * The app's lock and another notebook, which nobody meant for it, hide it too.
 */

/** What the capture knows of the day its text is for. */
export interface CaptureDay {
  /** Whether today's page is known at all: the journal was read. */
  isKnown: boolean;
  /** Today's page, when it is an encrypted one. */
  encryptedPage: string | null;
  /** That page is unlocked. */
  isOpen: boolean;
  /** The text goes into a new page, not into today's. */
  isForNewPage: boolean;
}

/** A draft in memory. */
interface OwnDraft {
  text: string;
  /** The encrypted page it was for; `null` while it is not known what today's page is. */
  pageId: string | null;
  /** It was here while that page was open. */
  secret: boolean;
  /** The stored draft it was typed on from: saving or emptying it is the end of that one, too. */
  from: string;
}

/** A note in its notebook, or every one. */
type Note = { vaultPath: string; pageId: string } | undefined;

const STORAGE_KEY = 'brulion.quickCapture.draft.v1';
/** The notebook of what is typed while none is open yet. */
const NO_NOTEBOOK = '';
const UNKNOWN_DAY: CaptureDay = {
  isKnown: false,
  encryptedPage: null,
  isOpen: false,
  isForNewPage: false,
};

const drafts = new Map<string, OwnDraft>();
/** Those a lock hid, until their page is unlocked. */
const hiddenDrafts = new Map<string, OwnDraft>();
/** The stored draft where the browser's storage takes none. */
let notStored: { text: string } | null = null;
/** The notebook the stored draft was last typed in, when that was in this window. */
let storedFrom: string | null = null;

const watchers = new Set<() => void>();

function changed(): void {
  for (const watcher of watchers) watcher();
}

/** `watcher` is called after a draft changed, also the stored one in another window. */
export function watchCaptureDrafts(watcher: () => void): () => void {
  const onStorage = (event: StorageEvent) => {
    if (event.key === STORAGE_KEY || event.key === null) watcher();
  };
  watchers.add(watcher);
  window.addEventListener('storage', onStorage);
  return () => {
    watchers.delete(watcher);
    window.removeEventListener('storage', onStorage);
  };
}

function storedDraft(): string {
  if (notStored) return notStored.text;
  try {
    return localStorage.getItem(STORAGE_KEY) ?? '';
  } catch {
    return '';
  }
}

function store(text: string, vaultPath: string | null): void {
  storedFrom = vaultPath;
  notStored = null;
  try {
    if (text.trim()) localStorage.setItem(STORAGE_KEY, text);
    else localStorage.removeItem(STORAGE_KEY);
  } catch {
    // (A full or forbidden storage: the draft lasts as long as the window.)
    notStored = { text };
  }
}

function lines(...texts: string[]): string {
  return texts.filter((text) => text.trim()).join('\n');
}

/** The text of the capture while the notebook is open. */
export function captureText(vaultPath: string): string {
  return drafts.get(vaultPath)?.text ?? storedDraft();
}

/** The encrypted page whose text the draft that is shown is, by the rules of its locks. */
export function secretCaptureDraftPage(vaultPath: string): string | null {
  const draft = drafts.get(vaultPath);
  return draft?.secret ? draft.pageId : null;
}

/** The page whose unlock brings the notebook's hidden draft back. */
export function hiddenCaptureDraftPage(vaultPath: string): string | null {
  return hiddenDrafts.get(vaultPath)?.pageId ?? null;
}

/**
 * The capture is opened, or shows another notebook now. What was typed while none was open is for
 * this one. Answers whether there was a draft before it.
 */
export function openCaptureDraft(vaultPath: string): boolean {
  if (!drafts.get(vaultPath)?.text.trim()) drafts.delete(vaultPath);
  const early = drafts.get(NO_NOTEBOOK);
  const isEarly = vaultPath !== NO_NOTEBOOK && Boolean(early?.text.trim());
  const isOneWithStored = Boolean(early?.from) && early?.from === storedDraft();
  const hadDraft =
    isEarly && isOneWithStored && !drafts.has(vaultPath)
      ? true
      : captureText(vaultPath).trim() !== '';
  if (isEarly && early) {
    drafts.delete(NO_NOTEBOOK);
    if (isOneWithStored && !drafts.has(vaultPath)) drafts.set(vaultPath, early);
    else addCaptureText(vaultPath, early.text, UNKNOWN_DAY);
  }
  changed();
  return hadDraft;
}

/** What is typed while no notebook is open yet, for the one that opens next. */
export function setEarlyCaptureText(text: string): void {
  if (text.trim()) drafts.set(NO_NOTEBOOK, { text, pageId: null, secret: false, from: '' });
  else drafts.delete(NO_NOTEBOOK);
  changed();
}

/**
 * The app is locked, and today's page is known to be plain: what was typed early is stored after the
 * draft that is there, as the app may be quit without an unlock.
 */
export function storeEarlyCaptureText(): void {
  const early = drafts.get(NO_NOTEBOOK);
  if (!early) return;
  drafts.delete(NO_NOTEBOOK);
  store(lines(storedDraft(), early.text), null);
  changed();
}

/** The user typed: `text` is the draft of this notebook now. */
export function setCaptureText(vaultPath: string, text: string, day: CaptureDay): void {
  const before = drafts.get(vaultPath);
  const stored = storedDraft();
  // Whether the stored draft is in this text; if not, it is another notebook's and stays.
  const hasStored = !before || (before.from !== '' && before.from === stored);
  if (!text.trim()) {
    if (hasStored) store('', vaultPath);
    if (text || storedDraft()) {
      drafts.set(vaultPath, { text, pageId: null, secret: false, from: '' });
    } else {
      drafts.delete(vaultPath);
    }
    changed();
    return;
  }
  // (What was typed before today was known may have been for its page, whatever it is for by now.)
  const pageId = day.isForNewPage
    ? (before?.pageId ?? (before?.text.trim() ? day.encryptedPage : null))
    : (day.encryptedPage ?? before?.pageId ?? null);
  if (pageId === null && day.isKnown && (hasStored || !stored)) {
    drafts.delete(vaultPath);
    store(text, vaultPath);
  } else {
    let from = before ? before.from : stored;
    if (pageId !== null && hasStored && stored && storedFrom === vaultPath) {
      // Typed here for something else, and for the encrypted page now: it leaves the disk.
      store('', null);
      from = '';
    }
    const isOpen = pageId !== null && day.isOpen && pageId === day.encryptedPage;
    drafts.set(vaultPath, { text, pageId, secret: isOpen || Boolean(before?.secret), from });
  }
  changed();
}

/** A text that another program, a link or the start of the window brought, after what is there. */
export function addCaptureText(vaultPath: string, text: string, day: CaptureDay): void {
  const before = captureText(vaultPath).trim();
  setCaptureText(vaultPath, before === text.trim() ? text : lines(before, text), day);
}

/**
 * More is known of today, or the user chose another place for the text. (The stored draft is moved
 * only if it was typed here: showing one moves nothing.)
 */
export function settleCaptureDraft(vaultPath: string, day: CaptureDay): void {
  const draft = drafts.get(vaultPath);
  if (!draft) {
    const isForEncrypted = day.encryptedPage !== null && !day.isForNewPage;
    const text = storedDraft();
    if (isForEncrypted && storedFrom === vaultPath && text.trim()) {
      setCaptureText(vaultPath, text, day);
    }
    return;
  }
  if (!draft.text.trim()) return;
  if (draft.pageId === null) {
    if (day.isKnown) setCaptureText(vaultPath, draft.text, day);
  } else if (day.isOpen && draft.pageId === day.encryptedPage && !draft.secret) {
    drafts.set(vaultPath, { ...draft, secret: true });
    changed();
  }
}

/** `text` is saved, or the user threw it away. (What was typed since then stays.) */
export function endCaptureDraft(vaultPath: string, text: string): void {
  if (hiddenDrafts.get(vaultPath)?.text === text) hiddenDrafts.delete(vaultPath);
  if (captureText(vaultPath) === text) {
    const draft = drafts.get(vaultPath);
    if (!draft || (draft.from !== '' && draft.from === storedDraft())) store('', null);
    drafts.delete(vaultPath);
  }
  changed();
}

/** A draft that is in no file: it is lost with the window. */
export interface UnsavedCaptureDraft {
  vaultPath: string;
  draft: object;
  pageId: string | null;
  secret: boolean;
  hidden: boolean;
}

export function unsavedCaptureDrafts(): UnsavedCaptureDraft[] {
  const found: UnsavedCaptureDraft[] = [];
  for (const kept of [drafts, hiddenDrafts]) {
    for (const [vaultPath, draft] of kept) {
      if (!draft.text.trim()) continue;
      const { pageId, secret } = draft;
      found.push({ vaultPath, draft, pageId, secret, hidden: kept === hiddenDrafts });
    }
  }
  if (notStored?.text.trim()) {
    const vaultPath = storedFrom ?? NO_NOTEBOOK;
    found.push({ vaultPath, draft: notStored, pageId: null, secret: false, hidden: false });
  }
  return found;
}

/** The encrypted page has another id (`to`), or was deleted (`null`). */
export function moveCaptureDraftPage(note: NonNullable<Note>, to: string | null): void {
  const { vaultPath } = note;
  const hidden = hiddenDrafts.get(vaultPath);
  if (hidden && isOf(note, vaultPath, hidden)) {
    // (Nothing brings back what was hidden for a page that is gone.)
    if (to === null) hiddenDrafts.delete(vaultPath);
    else hiddenDrafts.set(vaultPath, { ...hidden, pageId: to });
  }
  const draft = drafts.get(vaultPath);
  if (draft && isOf(note, vaultPath, draft)) {
    // (What is on the screen is a text of its own, and stays in memory.)
    drafts.set(vaultPath, to === null ? { ...draft, secret: false } : { ...draft, pageId: to });
  }
  changed();
}

function isOf(note: Note, vaultPath: string, draft: OwnDraft): boolean {
  return !note || (note.vaultPath === vaultPath && note.pageId === draft.pageId);
}

/** The time was over, or the app's lock or another notebook took the keys. */
export function hideCaptureDrafts(note?: Note): void {
  for (const [vaultPath, draft] of drafts) {
    if (!draft.secret || !isOf(note, vaultPath, draft)) continue;
    drafts.delete(vaultPath);
    hiddenDrafts.set(vaultPath, joined(hiddenDrafts.get(vaultPath), draft));
  }
  changed();
}

/** The page was unlocked: its draft is there again, before what was typed since. */
export function showCaptureDrafts(note: NonNullable<Note>): void {
  const hidden = hiddenDrafts.get(note.vaultPath);
  if (!hidden || !isOf(note, note.vaultPath, hidden)) return;
  hiddenDrafts.delete(note.vaultPath);
  drafts.set(note.vaultPath, joined(hidden, drafts.get(note.vaultPath)));
  changed();
}

/** A lock by hand: of the note, or of every one. */
export function dropCaptureDrafts(note?: Note): void {
  for (const kept of [drafts, hiddenDrafts]) {
    for (const [vaultPath, draft] of kept) {
      if (draft.secret && isOf(note, vaultPath, draft)) kept.delete(vaultPath);
    }
  }
  changed();
}

/**
 * The note was decrypted for good, with its password: its draft is there again, and no lock takes it
 * any more. (It stays in memory: it was typed for an encrypted page.)
 */
export function releaseCaptureDrafts(note: NonNullable<Note>): void {
  showCaptureDrafts(note);
  const draft = drafts.get(note.vaultPath);
  if (!draft || !isOf(note, note.vaultPath, draft)) return;
  drafts.set(note.vaultPath, { ...draft, secret: false });
  changed();
}

/** Drops all of a notebook that was deleted; of every one without a name. */
export function forgetCaptureDrafts(vaultPath?: string): void {
  for (const kept of [drafts, hiddenDrafts]) {
    if (vaultPath === undefined) kept.clear();
    else kept.delete(vaultPath);
  }
  if (vaultPath === undefined) [notStored, storedFrom] = [null, null];
  changed();
}

function joined(before: OwnDraft | undefined, after: OwnDraft | undefined): OwnDraft {
  const [first, last] = [before ?? after!, after ?? before!];
  if (first === last || !last.text.trim()) return first;
  return {
    text: lines(first.text, last.text),
    pageId: first.pageId ?? last.pageId,
    secret: first.secret || last.secret,
    from: last.from || first.from,
  };
}
