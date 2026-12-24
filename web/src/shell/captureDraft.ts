/**
 * The draft of a quick capture that is kept in memory only: for a today whose page is encrypted, or
 * not known yet to be plain. (A draft for a plain day is in the browser's storage, which is a file
 * on the disk, and outlives the app.)
 *
 * One per notebook, and never shown in another. What was typed while the page was open is treated
 * at a lock as every draft of an encrypted note is (`sessionDrafts.ts`): hidden when the time was
 * over, dropped by a lock by hand. The app's lock and another notebook, which nobody meant for it,
 * hide it too.
 */
export interface CaptureDraft {
  text: string;
  /** The encrypted page it is for; `null` while it is not known what today's page is. */
  pageId: string | null;
  /** Typed while that page was open. */
  secret: boolean;
}

const drafts = new Map<string, CaptureDraft>();
/** Those a lock hid, until their page is unlocked. */
const hiddenDrafts = new Map<string, CaptureDraft>();
const watchers = new Set<() => void>();

function changed(): void {
  for (const watcher of [...watchers]) watcher();
}

export function watchCaptureDrafts(watcher: () => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

export function getCaptureDraft(vaultPath: string): CaptureDraft | null {
  return drafts.get(vaultPath) ?? null;
}

/** The page whose unlock brings the notebook's hidden draft back. */
export function hiddenCaptureDraftPage(vaultPath: string): string | null {
  return hiddenDrafts.get(vaultPath)?.pageId ?? null;
}

/** Keeps `draft`; an empty text, or `null`, is none. What a lock hid stays as it is. */
export function putCaptureDraft(vaultPath: string, draft: CaptureDraft | null): void {
  if (draft?.text.trim()) drafts.set(vaultPath, draft);
  else drafts.delete(vaultPath);
}

/** A note in its notebook, or every one. */
type Note = { vaultPath: string; pageId: string } | undefined;

function isOf(note: Note, vaultPath: string, draft: CaptureDraft): boolean {
  return !note || (note.vaultPath === vaultPath && note.pageId === draft.pageId);
}

export function hideCaptureDrafts(note?: Note): void {
  let isChanged = false;
  for (const [vaultPath, draft] of drafts) {
    if (!draft.secret || !isOf(note, vaultPath, draft)) continue;
    drafts.delete(vaultPath);
    hiddenDrafts.set(vaultPath, joined(hiddenDrafts.get(vaultPath), draft));
    isChanged = true;
  }
  if (isChanged) changed();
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
  let isChanged = false;
  for (const kept of [drafts, hiddenDrafts]) {
    for (const [vaultPath, draft] of kept) {
      if (!draft.secret || !isOf(note, vaultPath, draft)) continue;
      kept.delete(vaultPath);
      isChanged = true;
    }
  }
  if (isChanged) changed();
}

/** Drops all of a notebook that was deleted; of every one without a name. */
export function forgetCaptureDrafts(vaultPath?: string): void {
  for (const kept of [drafts, hiddenDrafts]) {
    if (vaultPath === undefined) kept.clear();
    else kept.delete(vaultPath);
  }
  changed();
}

function joined(before: CaptureDraft | undefined, after: CaptureDraft | undefined): CaptureDraft {
  const [first, last] = [before ?? after!, after ?? before!];
  if (first === last) return first;
  return {
    text: `${first.text}\n${last.text}`,
    pageId: first.pageId ?? last.pageId,
    secret: first.secret || last.secret,
  };
}
