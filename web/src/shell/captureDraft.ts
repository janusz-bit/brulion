/**
 * The draft of the quick capture: everything about it is kept here, and the capture shows what is
 * here for the notebook that is open. A draft is of the notebook it was typed in, and of no other.
 *
 * A notebook's draft is stored in the browser's storage, a file on the disk, and outlives the app. A
 * text for a today whose page is encrypted, or not known yet to be plain, never gets there: it is in
 * the memory of this window alone, and once it was for an encrypted page it stays there, whatever it
 * is for by now.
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
interface MemoryDraft {
  text: string;
  /** The encrypted page it was for; `null`: it is not known yet what today's page is. */
  pageId: string | null;
  /** It was here while that page was open. */
  secret: boolean;
}

interface HiddenDraft extends MemoryDraft {
  vaultPath: string;
  pageId: string;
}

/** A note in its notebook, or every one. */
type Note = { vaultPath: string; pageId: string } | undefined;

const KEY_PREFIX = 'brulion.quickCapture.draft.v2:';
/** The one draft for all notebooks of the versions up to 0.54: the next notebook takes it. */
const OLD_KEY = 'brulion.quickCapture.draft.v1';
/** The notebook of what is typed while none is open yet. */
const NO_NOTEBOOK = '';
const UNKNOWN_DAY: CaptureDay = {
  isKnown: false,
  encryptedPage: null,
  isOpen: false,
  isForNewPage: false,
};

/** By notebook. */
const drafts = new Map<string, MemoryDraft>();
/** Those a lock hid, until their page is unlocked. */
const hiddenDrafts = new Set<HiddenDraft>();
/** By notebook: the stored draft, where the browser's storage took none. */
const notStored = new Map<string, { text: string }>();

const watchers = new Set<() => void>();

function changed(): void {
  for (const watcher of watchers) watcher();
}

/** `watcher` is called after a draft changed, also a stored one in another window. */
export function watchCaptureDrafts(watcher: () => void): () => void {
  // (One of its own for each who asks: the same function may be given twice.)
  const tell = () => watcher();
  const onStorage = ({ key }: StorageEvent) => {
    if (key === null || key === OLD_KEY || key.startsWith(KEY_PREFIX)) tell();
  };
  watchers.add(tell);
  window.addEventListener('storage', onStorage);
  return () => {
    watchers.delete(tell);
    window.removeEventListener('storage', onStorage);
  };
}

function readStorage(key: string): string {
  try {
    return localStorage.getItem(key) ?? '';
  } catch {
    return '';
  }
}

/** Answers whether the storage took it. */
function writeStorage(key: string, text: string): boolean {
  try {
    if (text) localStorage.setItem(key, text);
    else localStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}

function storedDraft(vaultPath: string): string {
  return notStored.get(vaultPath)?.text ?? readStorage(KEY_PREFIX + vaultPath);
}

function store(vaultPath: string, text: string): void {
  notStored.delete(vaultPath);
  if (writeStorage(KEY_PREFIX + vaultPath, text)) return;
  // (A full or forbidden storage: the draft lasts as long as the window.)
  notStored.set(vaultPath, { text });
}

function lines(...texts: string[]): string {
  return texts.filter((text) => text.trim()).join('\n');
}

/** The text of the capture while the notebook is open. */
export function captureText(vaultPath: string): string {
  return drafts.get(vaultPath)?.text ?? storedDraft(vaultPath);
}

/** The encrypted page whose text the draft that is shown is, by the rules of its locks. */
export function secretCaptureDraftPage(vaultPath: string): string | null {
  const draft = drafts.get(vaultPath);
  return draft?.secret ? draft.pageId : null;
}

/** The pages whose unlock brings a hidden draft of the notebook back, one after another. */
export function hiddenCaptureDraftPages(vaultPath: string): string {
  const pages = [...hiddenDrafts].filter((draft) => draft.vaultPath === vaultPath);
  return pages.map(({ pageId }) => pageId).join('\u0000');
}

/** Nobody knows the notebook of the draft of an older version: the first one opened takes it. */
function takeOldDraft(vaultPath: string): void {
  const old = readStorage(OLD_KEY);
  if (!old.trim()) return;
  const draft = drafts.get(vaultPath);
  if (draft) drafts.set(vaultPath, { ...draft, text: lines(old, draft.text) });
  else if (!writeStorage(KEY_PREFIX + vaultPath, lines(old, storedDraft(vaultPath)))) return;
  writeStorage(OLD_KEY, '');
}

/**
 * The capture is opened, or shows another notebook now. What was typed while none was open is for
 * this one. Answers whether there was a draft before it.
 */
export function openCaptureDraft(vaultPath: string): boolean {
  if (!drafts.get(vaultPath)?.text.trim()) drafts.delete(vaultPath);
  if (vaultPath !== NO_NOTEBOOK) takeOldDraft(vaultPath);
  const hadDraft = captureText(vaultPath).trim() !== '';
  const early = drafts.get(NO_NOTEBOOK);
  if (early && vaultPath !== NO_NOTEBOOK) {
    drafts.delete(NO_NOTEBOOK);
    addCaptureText(vaultPath, early.text, UNKNOWN_DAY);
  }
  changed();
  return hadDraft;
}

/** What is typed while no notebook is open yet, for the one that opens next. */
export function setEarlyCaptureText(text: string): void {
  setCaptureText(NO_NOTEBOOK, text, UNKNOWN_DAY);
}

/**
 * The app is locked, and today's page in its notebook is known to be plain: what was typed early is
 * stored after the draft that is there, as the app may be quit without an unlock.
 */
export function storeEarlyCaptureText(vaultPath: string): void {
  const early = drafts.get(NO_NOTEBOOK);
  if (!early) return;
  drafts.delete(NO_NOTEBOOK);
  store(vaultPath, lines(storedDraft(vaultPath), early.text));
  changed();
}

/** The user typed: `text` is the draft of this notebook now. */
export function setCaptureText(vaultPath: string, text: string, day: CaptureDay): void {
  const before = drafts.get(vaultPath);
  if (!text) {
    drafts.delete(vaultPath);
    store(vaultPath, '');
  } else if (!day.isKnown && !before?.pageId) {
    // (The stored one stays until it is known where this one goes.)
    drafts.set(vaultPath, { text, pageId: null, secret: false });
  } else {
    const pageId = encryptedPageOf(before, day);
    if (pageId === null) {
      drafts.delete(vaultPath);
      store(vaultPath, text);
    } else {
      const isOpen = day.isOpen && pageId === day.encryptedPage;
      drafts.set(vaultPath, { text, pageId, secret: isOpen || Boolean(before?.secret) });
      store(vaultPath, '');
    }
  }
  changed();
}

/** The encrypted page that keeps the text in memory; `null`: there is none. */
function encryptedPageOf(before: MemoryDraft | undefined, day: CaptureDay): string | null {
  if (!day.isForNewPage) return day.encryptedPage ?? before?.pageId ?? null;
  // (What was typed before today was known may have been for its page, whatever it is for by now.)
  return before ? (before.pageId ?? day.encryptedPage) : null;
}

/** A text that another program, a link or the start of the window brought, after what is there. */
export function addCaptureText(vaultPath: string, text: string, day: CaptureDay): void {
  const before = captureText(vaultPath).trim();
  setCaptureText(vaultPath, before === text.trim() ? text : lines(before, text), day);
}

/** More is known of today, or the user chose another place for the text that is shown. */
export function settleCaptureDraft(vaultPath: string, day: CaptureDay): void {
  if (!day.isKnown) return;
  const draft = drafts.get(vaultPath);
  const pageId = encryptedPageOf(draft, day);
  const isUnsettled =
    pageId !== (draft?.pageId ?? null) ||
    draft?.pageId === null ||
    (draft?.secret === false && day.isOpen && pageId === day.encryptedPage);
  const text = captureText(vaultPath);
  if (isUnsettled && text) setCaptureText(vaultPath, text, day);
}

/** `text` is saved, or the user threw it away. (What was typed since then stays.) */
export function endCaptureDraft(vaultPath: string, text: string): void {
  for (const hidden of hiddenDrafts) {
    // (A lock came before the answer.)
    if (hidden.vaultPath === vaultPath && hidden.text === text) hiddenDrafts.delete(hidden);
  }
  if (captureText(vaultPath) === text) {
    drafts.delete(vaultPath);
    store(vaultPath, '');
  }
  changed();
}

/** A draft that is in no file: it is lost with the window. */
export interface UnsavedCaptureDraft {
  key: string;
  vaultPath: string;
  draft: object;
  pageId: string | null;
  secret: boolean;
  hidden: boolean;
}

export function unsavedCaptureDrafts(): UnsavedCaptureDraft[] {
  const found: UnsavedCaptureDraft[] = [];
  const add = (
    place: string,
    vaultPath: string,
    draft: Partial<MemoryDraft> & { text: string },
    hidden = false,
  ) => {
    if (!draft.text.trim()) return;
    const { pageId = null, secret = false } = draft;
    found.push({ key: `${vaultPath}\u0000${place}`, vaultPath, draft, pageId, secret, hidden });
  };
  for (const [vaultPath, draft] of drafts) add('in memory', vaultPath, draft);
  for (const draft of hiddenDrafts) add(`hidden ${draft.pageId}`, draft.vaultPath, draft, true);
  for (const [vaultPath, draft] of notStored) add('not stored', vaultPath, draft);
  return found;
}

/** The encrypted page has another id (`to`), or was deleted (`null`). */
export function moveCaptureDraftPage(note: NonNullable<Note>, to: string | null): void {
  for (const hidden of hiddenDrafts) {
    if (!isOf(note, hidden.vaultPath, hidden)) continue;
    // (Nothing brings back what was hidden for a page that is gone.)
    hiddenDrafts.delete(hidden);
    if (to !== null) hide(hidden.vaultPath, { ...hidden, pageId: to });
  }
  const draft = drafts.get(note.vaultPath);
  if (draft && isOf(note, note.vaultPath, draft)) {
    // (What is on the screen is a text of its own, and stays in memory.)
    drafts.set(note.vaultPath, to === null ? { ...draft, secret: false } : { ...draft, pageId: to });
  }
  changed();
}

function isOf(note: Note, vaultPath: string, draft: MemoryDraft): boolean {
  return !note || (note.vaultPath === vaultPath && note.pageId === draft.pageId);
}

/** One draft for each page: what was hidden for it before comes first. */
function hide(vaultPath: string, { text, pageId }: MemoryDraft & { pageId: string }): void {
  const before = [...hiddenDrafts].find((it) => it.vaultPath === vaultPath && it.pageId === pageId);
  if (before) hiddenDrafts.delete(before);
  hiddenDrafts.add({ vaultPath, pageId, secret: true, text: lines(before?.text ?? '', text) });
}

/** The time was over, or the app's lock or another notebook took the keys. */
export function hideCaptureDrafts(note?: Note): void {
  for (const [vaultPath, draft] of drafts) {
    const { pageId, secret } = draft;
    if (!secret || pageId === null || !isOf(note, vaultPath, draft)) continue;
    drafts.delete(vaultPath);
    hide(vaultPath, { ...draft, pageId });
  }
  changed();
}

/** The page was unlocked: its draft is there again, before what was typed since. */
export function showCaptureDrafts({ vaultPath, pageId }: NonNullable<Note>): void {
  for (const hidden of hiddenDrafts) {
    if (hidden.vaultPath !== vaultPath || hidden.pageId !== pageId) continue;
    hiddenDrafts.delete(hidden);
    const text = lines(hidden.text, captureText(vaultPath));
    const now = drafts.get(vaultPath);
    store(vaultPath, '');
    // (With the text of another page that is open it goes and comes as that one does.)
    drafts.set(vaultPath, { text, pageId: now?.secret ? now.pageId : pageId, secret: true });
    changed();
  }
}

/** A lock by hand: of the note, or of every one. */
export function dropCaptureDrafts(note?: Note): void {
  for (const [vaultPath, draft] of drafts) {
    if (draft.secret && isOf(note, vaultPath, draft)) drafts.delete(vaultPath);
  }
  for (const hidden of hiddenDrafts) {
    if (isOf(note, hidden.vaultPath, hidden)) hiddenDrafts.delete(hidden);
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

/** The notebook was deleted: its drafts go with it, the stored one too. */
export function forgetCaptureDrafts(vaultPath: string): void {
  drafts.delete(vaultPath);
  for (const hidden of hiddenDrafts) {
    if (hidden.vaultPath === vaultPath) hiddenDrafts.delete(hidden);
  }
  store(vaultPath, '');
  changed();
}

/** The window ends: what is in memory goes, what is stored stays. */
export function forgetAllCaptureDrafts(): void {
  for (const kept of [drafts, hiddenDrafts, notStored]) kept.clear();
  changed();
}
