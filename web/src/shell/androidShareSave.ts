import type { BrulionClient, PageAppendUndo } from '@/rpc';
import { normalizeRpcError, RpcCallError } from '@/rpc';
import { createNewPage } from '@/rpc/createNewPage';
import type { AndroidShareSaveRequest } from './AndroidShareSheet';

export function formatLocalIsoDate(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

export interface ShareSaved {
  /** The note the shared content went into. */
  pageId: string;
  /** Its title, for the toast ("" for the journal). */
  title: string;
  /** What `page.unappend` takes to remove exactly the shared content again. */
  undo: PageAppendUndo;
}

export interface ShareSaveDeps {
  /** The note shown now, for the "current page" target (only its id is used: the note is read
   * by the backend, never from the store's copy, which may be stale). */
  currentPage: { id: string; title: string } | null;
  /** The shared text and files as Markdown; it copies the files into the notebook, but none when
   * the page `forPageId` can take no link. */
  formatBody: (forPageId?: string) => Promise<string>;
  /** Why the encrypted page `page` takes nothing while it is locked. */
  lockedMessage: (page: string) => string;
  /** The title of a new note when the share has none. */
  fallbackTitle: string;
  /** Today's date in the journal (`YYYY-MM-DD`). */
  today?: string;
}

/** The shared content was empty or unsupported. */
export class ShareEmptyError extends Error {
  constructor() {
    super('Nothing to save');
    this.name = 'ShareEmptyError';
  }
}

/** A page encrypted as a whole, by the name of its file. */
export function isEncryptedPageId(pageId: string): boolean {
  return /\.(mdenc|encrypted)$/i.test(pageId);
}

/**
 * An encrypted page that is locked takes no share (`page.append` refuses it); asked before the
 * shared files are copied into the notebook, where nothing would lead to them.
 */
export async function refuseLockedPage(
  client: BrulionClient,
  pageId: string,
  page: string,
  { lockedMessage }: Pick<ShareSaveDeps, 'lockedMessage'>,
): Promise<void> {
  if (!isEncryptedPageId(pageId)) return;
  const { isUnlocked } = await client.call('encryption.status', { pageId });
  if (!isUnlocked) throw new RpcCallError(lockedMessage(page), 'note_locked');
}

/** A note made for the shared content: written over its fresh text, undone by deleting it. */
async function writeIntoNewPage(
  client: BrulionClient,
  created: { id: string; title: string; content: string },
  body: string,
  title?: string,
): Promise<ShareSaved> {
  await client.call('page.write', {
    pageId: created.id,
    content: body,
    baseContent: created.content,
    ...(title !== undefined ? { title } : {}),
  });
  return {
    pageId: created.id,
    title: created.title,
    undo: {
      pageId: created.id,
      appended: body,
      replaced: created.content,
      deleteIfRestoredTo: created.content,
    },
  };
}

/**
 * Saves a share into a new note, the current note or today's journal. The current note and the
 * journal get the content appended by the backend (`page.append`), which reads and writes the
 * note in one step: nothing typed in the meantime is lost, and a note that cannot be read is
 * never written.
 */
export async function saveShareToVault(
  client: BrulionClient,
  req: AndroidShareSaveRequest,
  deps: ShareSaveDeps,
): Promise<ShareSaved> {
  if (req.target === 'newPage') {
    const body = await deps.formatBody();
    if (!body) throw new ShareEmptyError();
    const created = await createNewPage(client, req.title.trim() || deps.fallbackTitle);
    return writeIntoNewPage(client, created, body, created.title);
  }

  if (req.target === 'currentPage' && deps.currentPage) {
    const page = deps.currentPage;
    await refuseLockedPage(client, page.id, page.title, deps);
    const body = await deps.formatBody(page.id);
    if (!body) throw new ShareEmptyError();
    const res = await client.call('page.append', {
      pageId: page.id,
      text: body,
      separator: 'blankLine',
    });
    return { pageId: res.page.id, title: res.page.title || page.title, undo: res.undo };
  }

  const today = deps.today ?? formatLocalIsoDate(new Date());
  let todayPageId: string | undefined;
  try {
    const dayPage = await client.call('journal.dayPage', { date: today });
    todayPageId = dayPage?.pageId || undefined;
  } catch {
    // Fall back to journal.list below.
  }
  if (!todayPageId) {
    const journal = await client.call('journal.list', { limit: 1 });
    todayPageId = journal.days.find((d) => d.isToday || d.date === today)?.pageId;
  }

  if (todayPageId) await refuseLockedPage(client, todayPageId, today, deps);
  const body = await deps.formatBody(todayPageId);
  if (!body) throw new ShareEmptyError();
  const bullet = `- ${body.replace(/\n/g, '\n  ')}`;

  if (todayPageId) {
    // The backend starts a day without a note from its template, and fails (writing nothing)
    // when the day's note is there but cannot be read.
    const res = await client.call('page.append', {
      pageId: todayPageId,
      text: bullet,
      separator: 'line',
    });
    return { pageId: res.page.id, title: '', undo: res.undo };
  }
  const created = await createNewPage(client, today);
  const saved = await writeIntoNewPage(client, created, `${bullet}\n`);
  return { ...saved, title: '' };
}

export type ShareUndoOutcome = 'undone' | 'changed' | 'failed';

/**
 * Takes a saved share out again: only the shared content, keeping whatever was typed into the
 * note since. A note made for the share is deleted when nothing else is in it. When the shared
 * content itself was changed or removed since, nothing is written (`'changed'`).
 */
export async function undoShareSave(
  client: BrulionClient,
  saved: ShareSaved,
): Promise<ShareUndoOutcome> {
  try {
    await client.call('page.unappend', saved.undo);
    return 'undone';
  } catch (err) {
    return normalizeRpcError(err).code === 'conflict' ? 'changed' : 'failed';
  }
}
