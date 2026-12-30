/**
 * The draft of the quick capture: everything about it is kept here, and the capture shows what is
 * here for the notebook that is open. A draft is of the notebook it was typed in, and of no other.
 *
 * A notebook's draft is stored in the browser's storage, a file on the disk, and outlives the app. A
 * text for a today whose page is encrypted, or not known yet to be plain, never gets there: it is in
 * the memory of this window alone, and once it was for an encrypted page it stays there, whatever it
 * is for by now. The main window's dialog and the capture's own window share what is stored, not what
 * is in memory: a draft in memory removes or replaces only the stored text it was made from. A stored
 * text leaves the disk for the memory only where the user is (`isInUse`): the capture's own window is
 * hidden, never closed, and must not take what is typed in the other one.
 *
 * What was in memory while its encrypted page was open is treated at a lock as every draft of an
 * encrypted note is (`sessionDrafts.ts`): hidden when the time was over, dropped by a lock by hand.
 * The app's lock and another notebook, which nobody meant for it, hide it too. A stored text that was
 * only looked at while the page was open is no secret of it: a lock by hand leaves it (`kept`), until it
 * is typed on. After midnight a draft
 * is of today's page, not of yesterday's any more: that is where it goes when it is saved.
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
  /** The stored text it was made from and still holds; empty once that was removed. */
  taken: string;
  /** What was stored, not typed on since: nobody typed it for the page, and no lock drops it. */
  kept: string;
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
/** In-memory page title draft per notebook (`target === 'page'`). Never written to disk. */
interface TitleDraft {
  title: string;
}
const titles = new Map<string, TitleDraft>();
/** Those a lock hid, until their page is unlocked. */
const hiddenDrafts = new Set<HiddenDraft>();
/** By notebook: the stored draft, where the browser's storage took none, and what it has instead. */
const notStored = new Map<string, { text: string; instead: string }>();

/** What was typed before a notebook was open and is stored for this one already. */
let storedEarly: { vaultPath: string; text: string } | null = null;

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

function store(vaultPath: string, draft: string): void {
  if (tryToStore(vaultPath, draft)) return;
  // (A full or forbidden storage: the draft lasts as long as the window.)
  const instead = notStored.get(vaultPath)?.instead ?? readStorage(KEY_PREFIX + vaultPath);
  notStored.set(vaultPath, { text: draft, instead });
}

/** Answers whether the storage took it. */
function tryToStore(vaultPath: string, draft: string): boolean {
  const key = KEY_PREFIX + vaultPath;
  const before = notStored.get(vaultPath);
  const now = readStorage(key);
  // While the storage took nothing here, another window may have stored a draft of its own.
  const isOfAnother = before !== undefined && before.instead !== now && now !== '';
  const text = isOfAnother ? lines(now, draft) : draft;
  const isDone = text === now || writeStorage(key, text);
  if (isDone) notStored.delete(vaultPath);
  return isDone;
}

function lines(...texts: string[]): string {
  return texts.filter((text) => text.trim()).join('\n');
}

/** The text of the capture while the notebook is open. */
export function captureText(vaultPath: string): string {
  return drafts.get(vaultPath)?.text ?? storedDraft(vaultPath);
}

/** The page title typed in the capture for this notebook (kept in memory only). */
export function captureTitle(vaultPath: string): string {
  return titles.get(vaultPath)?.title ?? '';
}

/** Updates the in-memory page title draft for this notebook. */
export function setCaptureTitle(vaultPath: string, title: string): void {
  if (!title) {
    if (!titles.delete(vaultPath)) return;
  } else {
    titles.set(vaultPath, { title });
  }
  changed();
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
  // (A storage that does not take it, or does not let go of it, keeps it for another time.)
  if (draft) {
    if (!writeStorage(OLD_KEY, '')) return;
    drafts.set(vaultPath, { ...draft, text: lines(old, draft.text), kept: lines(old, draft.kept) });
    return;
  }
  if (tryToStore(vaultPath, lines(old, storedDraft(vaultPath)))) writeStorage(OLD_KEY, '');
}

/**
 * The capture is opened, or shows another notebook now. What was typed while none was open is for
 * this one. Answers whether there was a draft before it.
 */
export function openCaptureDraft(vaultPath: string): boolean {
  if (!drafts.get(vaultPath)?.text.trim()) drafts.delete(vaultPath);
  if (vaultPath !== NO_NOTEBOOK) takeOldDraft(vaultPath);
  const hadDraft = captureText(vaultPath).trim() !== '' || captureTitle(vaultPath).trim() !== '';
  const early = drafts.get(NO_NOTEBOOK);
  if (vaultPath !== NO_NOTEBOOK) storedEarly = null;
  if (early && vaultPath !== NO_NOTEBOOK) {
    drafts.delete(NO_NOTEBOOK);
    addCaptureText(vaultPath, early.text, UNKNOWN_DAY);
  }
  changed();
  return hadDraft;
}

/** What is typed while no notebook is open yet, for the one that opens next. */
export function setEarlyCaptureText(text: string): void {
  if (storedEarly && storedEarly.text !== text) {
    // (Typed on since it was stored: `text` holds all of it.)
    const { vaultPath, text: before } = storedEarly;
    storedEarly = null;
    const stored = storedDraft(vaultPath);
    if (stored === before) store(vaultPath, '');
    else if (stored.endsWith(`\n${before}`)) {
      store(vaultPath, stored.slice(0, -before.length - 1));
    }
  }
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
  storedEarly = { vaultPath, text: early.text };
  changed();
}

/** The user typed: `text` is the draft of this notebook now. */
export function setCaptureText(vaultPath: string, text: string, day: CaptureDay): void {
  const draft = drafts.get(vaultPath);
  const stored = storedDraft(vaultPath);
  const taken = draft ? draft.taken : stored;
  // (Blanks were for nothing yet.)
  const before = draft?.text.trim() ? draft : undefined;
  if (!text) {
    drafts.delete(vaultPath);
    removeTaken(vaultPath, taken);
  } else if (!day.isKnown && !before?.pageId) {
    // (The stored one stays until it is known where this one goes.)
    drafts.set(vaultPath, { text, pageId: null, secret: false, taken, kept: '' });
  } else {
    const pageId = encryptedPageOf(before, day);
    if (pageId === null) {
      drafts.delete(vaultPath);
      store(vaultPath, taken === stored ? text : lines(stored, withoutTaken(text, taken, stored)));
    } else {
      const secret = (day.isOpen && pageId === day.encryptedPage) || Boolean(before?.secret);
      drafts.set(vaultPath, { text, pageId, secret, taken: '', kept: '' });
      removeTaken(vaultPath, taken);
    }
  }
  changed();
}

/** What is new in `text` where another window typed on below the same `taken` text. */
function withoutTaken(text: string, taken: string, stored: string): string {
  const base = `${taken.trimEnd()}\n`;
  const isInBoth = base !== '\n' && [text, stored].every((it) => `${it}\n`.startsWith(base));
  return isInBoth ? text.slice(base.length) : text;
}

/** Removes the stored draft, unless another window has stored another one since it was `taken`. */
function removeTaken(vaultPath: string, taken: string): void {
  if (storedDraft(vaultPath) === taken) store(vaultPath, '');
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

/**
 * More is known of today, or the user chose another place for the text that is shown. `isInUse`: the
 * user is in this window, where a stored text is on the screen.
 */
export function settleCaptureDraft(vaultPath: string, day: CaptureDay, isInUse: boolean): void {
  if (!day.isKnown) return;
  const draft = drafts.get(vaultPath);
  const pageId = encryptedPageOf(draft, day);
  if (!draft) {
    const stored = storedDraft(vaultPath);
    if (pageId === null || !stored || !isInUse) return;
    drafts.set(vaultPath, { text: stored, pageId, secret: false, taken: '', kept: stored });
    store(vaultPath, '');
    changed();
    return;
  }
  const isNewSecret =
    !draft.secret && draft.kept !== draft.text && day.isOpen && pageId === day.encryptedPage;
  if (pageId === draft.pageId && pageId !== null && !isNewSecret) return;
  if (draft.kept && pageId !== null) {
    // (Not typed on: it moves with today, and what was stored stays nobody's secret.)
    const secret = draft.secret || isNewSecret;
    drafts.set(vaultPath, { ...draft, pageId, secret, taken: '' });
    if (draft.taken) removeTaken(vaultPath, draft.taken);
    changed();
  } else if (draft.text) setCaptureText(vaultPath, draft.text, day);
}

/** What was hidden when a save began, and by notebook what a lock by hand would keep. */
export interface CaptureSave {
  hidden: ReadonlySet<string>;
  kept: ReadonlyMap<string, string>;
}

const keyOf = ({ vaultPath, text }: HiddenDraft) => `${vaultPath}\u0000${text}`;

export function startCaptureSave(): CaptureSave {
  return {
    hidden: new Set([...hiddenDrafts].map(keyOf)),
    kept: new Map([...drafts].map(([vaultPath, { kept }]) => [vaultPath, kept])),
  };
}

/**
 * `text` is saved, or the user threw it away. What was typed since then stays, without it. `save`:
 * when the save began; a lock may have hidden the text before the answer.
 */
export function endCaptureDraft(vaultPath: string, text: string, save?: CaptureSave): void {
  if (!text) return;
  const hiddenSince = save ? [...hiddenDrafts].filter((hidden) => !save.hidden.has(keyOf(hidden))) : [];
  for (const hidden of hiddenSince) {
    if (hidden.vaultPath !== vaultPath || !hidden.text.startsWith(text)) continue;
    hiddenDrafts.delete(hidden);
    const rest = hidden.text.slice(text.length).trimStart();
    if (rest) hiddenDrafts.add({ ...hidden, text: rest, kept: '' });
  }
  const now = captureText(vaultPath);
  if (now.startsWith(text)) {
    const rest = now.slice(text.length).trimStart();
    const draft = drafts.get(vaultPath);
    if (!draft) store(vaultPath, rest);
    else {
      if (rest) drafts.set(vaultPath, { ...draft, text: rest, taken: '', kept: '' });
      else drafts.delete(vaultPath);
      removeTaken(vaultPath, draft.taken);
    }
  } else if (save) {
    // (A lock by hand before the answer left only what was kept of the saved text.)
    const kept = drafts.get(vaultPath)?.kept;
    const isSaved = kept === now && save.kept.get(vaultPath) === now;
    if (isSaved && `\n${text}\n`.includes(`\n${now}\n`)) drafts.delete(vaultPath);
  }
  changed();
}

/** A draft that is in no file: it is lost with the window. */
export interface UnsavedCaptureDraft {
  key: string;
  vaultPath: string;
  draft: object;
  /** Additional draft tokens (e.g. an unsaved page title merged with an in-memory body draft). */
  work?: object[];
  pageId: string | null;
  secret: boolean;
  hidden: boolean;
}

export function unsavedCaptureDrafts(): UnsavedCaptureDraft[] {
  const found: UnsavedCaptureDraft[] = [];
  const mergedTitleVaults = new Set<string>();
  const add = (
    place: string,
    vaultPath: string,
    draft: Partial<MemoryDraft> & { text: string },
    hidden = false,
  ) => {
    if (!draft.text.trim()) return;
    const { pageId = null, secret = false } = draft;
    const titleEntry = !hidden ? titles.get(vaultPath) : undefined;
    if (titleEntry?.title.trim() && !mergedTitleVaults.has(vaultPath)) {
      mergedTitleVaults.add(vaultPath);
      found.push({
        key: `${vaultPath}\u0000${place}`,
        vaultPath,
        draft,
        work: [draft, titleEntry],
        pageId,
        secret,
        hidden,
      });
      return;
    }
    found.push({ key: `${vaultPath}\u0000${place}`, vaultPath, draft, pageId, secret, hidden });
  };
  for (const [vaultPath, draft] of drafts) add('in memory', vaultPath, draft);
  for (const draft of hiddenDrafts) add(`hidden ${draft.pageId}`, draft.vaultPath, draft, true);
  for (const [vaultPath, draft] of notStored) {
    // (The one in memory that was made from it holds it.)
    if (drafts.get(vaultPath)?.taken !== draft.text) add('not stored', vaultPath, draft);
  }
  for (const [vaultPath, entry] of titles) {
    if (!entry.title.trim() || mergedTitleVaults.has(vaultPath)) continue;
    found.push({
      key: `${vaultPath}\u0000title`,
      vaultPath,
      draft: entry,
      pageId: null,
      secret: false,
      hidden: false,
    });
  }
  return found;
}

/** The encrypted page has another id (`to`), or was deleted (`null`). */
export function moveCaptureDraftPage(note: NonNullable<Note>, to: string | null): void {
  for (const hidden of hiddenDrafts) {
    if (!isOf(note, hidden.vaultPath, hidden)) continue;
    // (Nothing brings back what was hidden for a page that is gone.)
    hiddenDrafts.delete(hidden);
    if (to !== null) hide(hidden.vaultPath, { ...hidden, pageId: to });
    else keep(hidden.vaultPath, hidden);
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
function hide(vaultPath: string, { text, pageId, kept }: MemoryDraft & { pageId: string }): void {
  const before = [...hiddenDrafts].find((it) => it.vaultPath === vaultPath && it.pageId === pageId);
  if (before) hiddenDrafts.delete(before);
  const both = lines(before?.text ?? '', text);
  if (!both) return;
  const keeps = lines(before?.kept ?? '', kept);
  hiddenDrafts.add({ vaultPath, pageId, secret: true, text: both, taken: '', kept: keeps });
}

/** What was stored and only looked at stays when a secret it was shown with is dropped. */
function keep(vaultPath: string, { kept, pageId }: MemoryDraft): void {
  if (!kept) return;
  const now = drafts.get(vaultPath);
  if (now) {
    drafts.set(vaultPath, { ...now, text: lines(now.text, kept), kept: lines(now.kept, kept) });
  } else drafts.set(vaultPath, { text: kept, pageId, secret: false, taken: '', kept });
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

/**
 * The page was unlocked: its draft is there again, before what was typed since. (A stored one, which
 * is of no encrypted page, is left alone, and is shown again after it.)
 */
export function showCaptureDrafts({ vaultPath, pageId }: NonNullable<Note>): void {
  for (const hidden of hiddenDrafts) {
    if (hidden.vaultPath !== vaultPath || hidden.pageId !== pageId) continue;
    hiddenDrafts.delete(hidden);
    const now = drafts.get(vaultPath);
    const text = lines(hidden.text, now?.text ?? '');
    if (now) removeTaken(vaultPath, now.taken);
    // (With the text of another page that is open it goes and comes as that one does.)
    const page = now?.secret ? now.pageId : pageId;
    const kept = lines(hidden.kept, now?.kept ?? '');
    drafts.set(vaultPath, { text, pageId: page, secret: true, taken: '', kept });
    changed();
  }
}

/** A lock by hand: of the note, or of every one. */
export function dropCaptureDrafts(note?: Note): void {
  for (const [vaultPath, draft] of drafts) {
    if (!draft.secret || !isOf(note, vaultPath, draft)) continue;
    drafts.delete(vaultPath);
    keep(vaultPath, draft);
  }
  for (const hidden of hiddenDrafts) {
    if (!isOf(note, hidden.vaultPath, hidden)) continue;
    hiddenDrafts.delete(hidden);
    keep(hidden.vaultPath, hidden);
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
  titles.delete(vaultPath);
  for (const hidden of hiddenDrafts) {
    if (hidden.vaultPath === vaultPath) hiddenDrafts.delete(hidden);
  }
  notStored.delete(vaultPath);
  store(vaultPath, '');
  changed();
}

/** The notebook's folder is at another place now: its drafts go with it, after those there. */
export function moveCaptureDrafts(from: string, to: string): void {
  if (from === to) return;
  const stored = storedDraft(from);
  const draft = drafts.get(from);
  // (The one in memory that was made from it holds it.)
  if (stored && draft?.taken !== stored) store(to, lines(storedDraft(to), stored));
  store(from, '');
  if (draft) {
    drafts.delete(from);
    const there = drafts.get(to);
    drafts.set(to, {
      text: lines(there?.text ?? '', draft.text),
      pageId: there?.pageId ?? draft.pageId,
      secret: Boolean(there?.secret) || draft.secret,
      taken: there?.taken ?? '',
      kept: lines(there?.kept ?? '', draft.kept),
    });
  }
  const title = titles.get(from);
  if (title) {
    titles.delete(from);
    if (!titles.get(to)?.title.trim()) titles.set(to, title);
  }
  for (const hidden of hiddenDrafts) {
    if (hidden.vaultPath !== from) continue;
    hiddenDrafts.delete(hidden);
    hide(to, hidden);
  }
  changed();
}

/** The window ends: what is in memory goes, what is stored stays. */
export function forgetAllCaptureDrafts(): void {
  for (const kept of [drafts, titles, hiddenDrafts, notStored]) kept.clear();
  storedEarly = null;
  changed();
}
