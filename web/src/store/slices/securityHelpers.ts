import type { ToastItem } from '@/components';
import type {
  BrulionClient,
  EncryptionNoteTransformResult,
  EncryptionStatusResult,
  JournalDay,
  LockStatus,
  PageDetail,
  PagePropertiesResult,
} from '@/rpc';
import { flushActiveEdits, settleWithin } from '@/shell/draftFlush';
import { encryptedTextOnScreen } from '@/shell/encryptedTextOnScreen';
import { forgetSecretSessionDrafts, hideSecretSessionDrafts, showSecretSessionDrafts } from '@/shell/sessionDrafts';
import { clearExtensionNotifyToasts, clearExtensionTimersPatch } from './extensionsHelpers';
import {
  cancelPendingDerivedRefresh,
  CLOSED_DRAWING_BOARD,
  extTimersGuard,
  getBoundStore,
  orNull,
  rt,
} from './shared';
import type { AppState, SecretDrafts, StoreSetter, SuspendedDrawingBoard } from './types';

/**
 * What is typed and not saved yet goes to the shell while it still has the keys. The lock waits for
 * the answers (the shell takes its calls in no fixed order), but not for long.
 */
export async function flushActiveEditsBeforeLock(): Promise<void> {
  await settleWithin(flushActiveEdits(), 1000);
}

/** The user typed or moved in this window while it shows an encrypted text (told with each tick). */
export function markEncryptedTextUsed(): void {
  rt.encryptedTextUsedAt = { wall: Date.now(), mono: performance.now() };
}

export function encryptedTextUse(): { encryptedNotesIdleMs?: number } {
  if (!rt.encryptedTextUsedAt) return {};
  const { wall, mono } = rt.encryptedTextUsedAt;
  const ago = Math.max(0, Date.now() - wall, performance.now() - mono);
  return { encryptedNotesIdleMs: Math.round(ago) };
}

/** Whether an encrypted note is shown with its text (`unlocked` is absent on older answers). */
export function isOpenEncryptedPage(page: PageDetail | null): boolean {
  return Boolean(page?.encrypted) && page?.unlocked !== false;
}

/** A page that shows a locked note: no answer that was on its way puts the text back. */
export function isLockedEncryptedPage(page: PageDetail): boolean {
  return Boolean(page.encrypted) && page.unlocked === false;
}

/** The properties a change answered with, on the page if it is shown and was not locked since. */
export function shownProperties(
  state: AppState,
  pageId: string,
  { properties, locked }: PagePropertiesResult,
): Partial<AppState> {
  if (locked) return {};
  const shown = (page: PageDetail | null) =>
    page?.id === pageId && !isLockedEncryptedPage(page) ? { ...page, properties } : page;
  return { activePage: shown(state.activePage), splitPage: shown(state.splitPage) };
}

/** Whether the store holds decrypted text: of an encrypted note, or of a passage. */
export function showsEncryptedText(state: AppState): boolean {
  return (
    isOpenEncryptedPage(state.activePage) ||
    isOpenEncryptedPage(state.splitPage) ||
    state.stackedPages.some((card) => card.encrypted && card.content !== '') ||
    Boolean(state.activePageEncryption?.inlineSpans.some((s) => s.decryptedText !== undefined))
  );
}

/** A day of the journal after a change; the text of an encrypted one is on its page alone. */
export function dayWithBlocks(day: JournalDay, blocks: JournalDay['blocks']): JournalDay {
  return day.encrypted ? day : { ...day, blocks };
}

/** An encrypted note's page with all of its decrypted text taken out. */
export function blankLockedPage(page: PageDetail): PageDetail {
  return { ...page, unlocked: false, content: '', blocks: [], properties: [], tags: [] };
}

/** The encryption of a page whose passages are locked. */
export function lockedEncryption(
  encryption: EncryptionStatusResult,
  keyringCount: number,
): EncryptionStatusResult {
  return {
    ...encryption,
    isUnlocked: false,
    keyringCount,
    inlineSpans: encryption.inlineSpans.map((span) => ({ ...span, decryptedText: undefined })),
  };
}

/** Clears any half-typed Vim Ex/search command line or pending Normal operator from the store. */
export function clearVimCommandPatch(state: AppState): Partial<AppState> {
  if (state.vimCommandBuffer.length === 0) return {};
  return {
    vimCommandBuffer: '',
    ...(state.vimStatusText === state.vimCommandBuffer
      ? { vimMode: 'normal', vimStatusText: 'NORMAL' }
      : state.vimStatusText === `NORMAL (${state.vimCommandBuffer})`
        ? { vimStatusText: 'NORMAL' }
        : {}),
  };
}

/**
 * What locking encrypted notes takes out of the store, so no decrypted text stays on screen or in
 * memory: for every page `locks` names, the active page and everything derived from it (outline,
 * rich blocks, backlinks' snippets, stats, comments, history, QR), the split pane and the sidebar
 * stack's card; and, when `spansLocked`, the active page's inline encrypted spans' text
 * (`keyringCount`: how many keys stay unlocked). What a component keeps for itself goes with
 * `encryptionLockRevision`.
 */
export function scrubLockedNotes(
  state: AppState,
  locks: (pageId: string, encrypted: boolean) => boolean,
  spansLocked: boolean,
  keyringCount: number,
): Partial<AppState> {
  const active = state.activePage;
  const activeLocked = !!active && locks(active.id, !!active.encrypted);
  const split = state.splitPage;
  const splitLocked = !!split && locks(split.id, !!split.encrypted);
  const encryption = state.activePageEncryption;
  const ofLocked = (pageId: string | undefined) =>
    pageId !== undefined &&
    ((activeLocked && active?.id === pageId) || (splitLocked && split?.id === pageId));
  const hasEncryptedText = activeLocked || splitLocked || showsEncryptedText(state);
  return {
    encryptionLockRevision: state.encryptionLockRevision + 1,
    vimMessage: null,
    ...(hasEncryptedText ? clearVimCommandPatch(state) : {}),
    // (These wait here only until the comments panel or a chat takes them, so whose text it is is
    // not kept. One that a chat took is the chat's.)
    ...(showsEncryptedText(state)
      ? { pendingCommentQuote: null, pendingCommentBlock: null, pendingAgentPrompt: null }
      : {}),
    ...(ofLocked(state.writingDialog?.pageId) ? { writingDialog: null } : {}),
    ...(ofLocked(state.pendingInlineEncrypt?.pageId) ? { pendingInlineEncrypt: null } : {}),
    ...(activeLocked && active
      ? {
          activePage: blankLockedPage(active),
          activePageOutline: [],
          activePageRichBlocks: null,
          activePageBacklinks: { linked: [], unlinked: [], outgoing: [], outgoingUnlinked: [] },
          activePageStats: null,
          activePageComments: null,
          activeHistoryRead: null,
          ...(state.pageQr?.pageId === active.id ? { pageQr: null } : {}),
        }
      : {}),
    ...(splitLocked && split ? { splitPage: blankLockedPage(split) } : {}),
    stackedPages: state.stackedPages.map((card) =>
      locks(card.id, !!card.encrypted) ? { ...card, content: '', tags: [] } : card,
    ),
    journalDays: state.journalDays.map((day) =>
      day.blocks.length > 0 && locks(day.pageId, !!day.encrypted) ? { ...day, blocks: [] } : day,
    ),
    ...(encryption && (spansLocked || activeLocked)
      ? { activePageEncryption: lockedEncryption(encryption, keyringCount) }
      : {}),
  };
}

/** Locking the vault or the whole keyring locks every encrypted note. */
export function locksEveryEncryptedNote(_pageId: string, encrypted: boolean): boolean {
  return encrypted;
}

/**
 * Whether text of this note is a secret: the note is encrypted, or its encrypted passages are
 * unlocked now (a passage never unlocked shows nothing secret).
 */
export function noteIsSecret(state: AppState, pageId: string): boolean {
  if (state.lockStatus.locked) return false;
  const encryption = state.activePageEncryption;
  return (
    (state.activePage?.id === pageId && Boolean(state.activePage.encrypted)) ||
    (state.splitPage?.id === pageId && Boolean(state.splitPage.encrypted)) ||
    state.pagesMeta.some((e) => e.id === pageId && e.encrypted) ||
    Boolean(state.tree?.folders.some((f) => f.pages.some((p) => p.id === pageId && p.encrypted))) ||
    (state.activePageId === pageId &&
      encryption?.pageId === pageId &&
      (encryption.isUnlocked || encryption.inlineSpans.some((s) => s.decryptedText !== undefined)))
  );
}

/** Whether this window has the note open and unlocked, or its passages. */
export function secretIsOpen(state: AppState, pageId: string): boolean {
  return openSecretPages(state).has(pageId);
}

export function suspendDrawingBoard(state: AppState, until: SuspendedDrawingBoard['until']): void {
  rt.suspendedDrawingBoard = {
    vaultPath: state.vaultPath,
    draftId: state.drawingDraftId,
    activeDrawingPath: state.activeDrawingPath,
    drawingInsertTargetPageId: state.drawingInsertTargetPageId,
    until,
  };
}

/** The work of draft `draftId` was saved to `path`: its board is on that file now, also one a lock
 * hid. */
export function moveDrawingBoard(draftId: string, path: string): void {
  if (rt.suspendedDrawingBoard?.draftId === draftId) {
    rt.suspendedDrawingBoard = { ...rt.suspendedDrawingBoard, activeDrawingPath: path };
  }
  if (getBoundStore().getState().drawingDraftId === draftId) {
    getBoundStore().setState({ activeDrawingPath: path });
  }
}

export function resumeDrawingBoard(get: () => AppState, until: SuspendedDrawingBoard['until']): void {
  const board = rt.suspendedDrawingBoard;
  if (board?.until !== until) return;
  rt.suspendedDrawingBoard = null;
  if (board.vaultPath !== get().vaultPath) return;
  get().openDrawingBoard({
    draftId: board.draftId,
    path: board.activeDrawingPath,
    insertIntoPageId: board.drawingInsertTargetPageId,
  });
}

/**
 * Keys were taken away — all of them, or one note's (`pageId`): the drafts holding such a secret
 * leave the screen, and so does the drawing board of such a note, saved or not.
 * `before`: the state in which the secret was open, when the lock is in `state` already.
 */
export function lockSecretDrafts(
  drafts: SecretDrafts,
  state: AppState,
  pageId?: string,
  before: AppState = state,
): Partial<AppState> {
  const note = pageId === undefined ? undefined : { vaultPath: state.vaultPath, pageId };
  const taken =
    drafts === 'hide'
      ? hideSecretSessionDrafts(note)
      : forgetSecretSessionDrafts(note, { byHand: drafts === 'drop by hand' });
  const holdsSecret = (draftId: string | null, target: string | null) =>
    (draftId !== null && taken.has(draftId)) ||
    (target !== null &&
      (pageId === undefined
        ? noteIsSecret(state, target) || noteIsSecret(before, target)
        : target === pageId));
  const suspended = rt.suspendedDrawingBoard;
  if (
    drafts !== 'hide' &&
    suspended &&
    ((suspended.until === 'note' && pageId === undefined) ||
      holdsSecret(suspended.draftId, suspended.drawingInsertTargetPageId))
  ) {
    rt.suspendedDrawingBoard = null;
  }
  const closesBoard =
    state.drawingBoardOpen && holdsSecret(state.drawingDraftId, state.drawingInsertTargetPageId);
  if (closesBoard && drafts === 'hide') suspendDrawingBoard(state, 'note');
  return {
    ...(closesBoard ? CLOSED_DRAWING_BOARD : {}),
    ...(state.toasts.some((toast) => toast.secret)
      ? { toasts: state.toasts.map((toast) => lockedToast(toast, drafts, pageId)) }
      : {}),
  };
}

/** A message that hands over a text of a locked note cannot do so, and then says so. */
export function lockedToast(toast: ToastItem, drafts: SecretDrafts, pageId?: string): ToastItem {
  const { secret, actionLabel: _, onAction: __, ...rest } = toast;
  if (!secret || (pageId !== undefined && secret.pageId !== pageId)) return toast;
  return drafts === 'hide' ? { ...rest, secret } : { ...rest, message: secret.goneMessage };
}

/** The note was unlocked: what its lock hid is there again (`lockSecretDrafts`). */
export function showSecretDrafts(get: () => AppState, set: StoreSetter, pageId: string): void {
  showSecretSessionDrafts({ vaultPath: get().vaultPath, pageId });
  if (get().toasts.some((toast) => toast.secret?.pageId === pageId)) {
    set((state) => ({
      toasts: state.toasts.map((toast) =>
        toast.secret?.pageId === pageId
          ? { ...toast, actionLabel: toast.secret.actionLabel, onAction: toast.secret.onAction }
          : toast,
      ),
    }));
  }
  if (rt.suspendedDrawingBoard?.drawingInsertTargetPageId === pageId && !get().drawingBoardOpen) {
    resumeDrawingBoard(get, 'note');
  }
}

/** The notes whose decrypted text the store holds: the open pages, and one with open passages. */
export function openSecretPages(state: AppState): Set<string> {
  const open = new Set<string>();
  for (const page of [state.activePage, state.splitPage]) {
    if (page && isOpenEncryptedPage(page)) open.add(page.id);
  }
  const passages = state.activePageEncryption;
  if (passages?.inlineSpans.some((span) => span.decryptedText !== undefined)) {
    open.add(passages.pageId);
  }
  return open;
}

/** The app locks: the secrets go, and an open board without one is hidden until the unlock. */
export function lockDrawingBoard(state: AppState): Partial<AppState> {
  const closed = lockSecretDrafts('drop', state);
  if (state.drawingBoardOpen && !('drawingBoardOpen' in closed)) suspendDrawingBoard(state, 'app');
  return { ...closed, ...CLOSED_DRAWING_BOARD };
}

/** Numbers a question whose answer goes through `answeredLock`; called as the question is sent. */
export function askLock(): number {
  rt.lockOrder.asked += 1;
  return rt.lockOrder.asked;
}

/** `read`, asked for with question `asked`, says locked of a note that was unlocked since then. */
export function unlockedSince(shown: PageDetail | null, read: PageDetail, asked: number): boolean {
  return (
    shown?.id === read.id &&
    isOpenEncryptedPage(shown) &&
    isLockedEncryptedPage(read) &&
    asked < rt.lockOrder.opened
  );
}

/** Encrypted notes lock now: all, or the one with `pageId`. */
export function textLocked(pageId?: string): void {
  if (pageId) rt.textLocks.notes.set(pageId, rt.lockOrder.asked);
  else rt.textLocks.every = rt.lockOrder.asked;
}

/** Whether `pageId`, or passages in it, locked after question `asked` was sent. */
export function lockedSince(pageId: string, asked: number): boolean {
  return Math.max(rt.textLocks.every, rt.textLocks.notes.get(pageId) ?? 0) >= asked;
}

/**
 * `read`, asked for with question `asked`, as it may be shown: without its text when the note locked
 * while the answer was on its way, unless the user opened it again since.
 */
export function withoutLockedText(state: AppState, read: PageDetail, asked: number): PageDetail {
  if (!isOpenEncryptedPage(read)) return read;
  const isOpenAgain = [state.activePage, state.splitPage].some(
    (shown) => shown?.id === read.id && isOpenEncryptedPage(shown),
  );
  const lockedByApp = state.lockStatus.locked;
  const lockedByKeyring = asked <= rt.lockOrder.keys && state.lockStatus.keyringCount === 0;
  const isStale = lockedByApp || (!isOpenAgain && (lockedSince(read.id, asked) || lockedByKeyring));
  return isStale ? blankLockedPage(read) : read;
}

/** `encryption` of `pageId`, asked for with question `asked`: no passage that locked since is open. */
export function passagesAsShown(
  encryption: EncryptionStatusResult | null,
  pageId: string,
  asked: number,
  state?: AppState,
): EncryptionStatusResult | null {
  if (encryption === null) return null;
  const lockedByApp = state?.lockStatus.locked === true;
  const lockedByKeyring =
    state !== undefined &&
    asked <= rt.lockOrder.keys &&
    state.lockStatus.keyringCount === 0 &&
    asked >= rt.lockOrder.opened;
  const isStale =
    lockedByApp ||
    lockedByKeyring ||
    (lockedSince(pageId, asked) && asked >= rt.lockOrder.opened);
  return isStale ? lockedEncryption(encryption, 0) : encryption;
}

/** What the user did with question `asked` opened the app, or a note's key: see `lockOrder`. */
export function openedLock(part: 'unlocked' | 'opened', asked: number): void {
  rt.lockOrder[part] = Math.max(rt.lockOrder[part], asked);
}

/**
 * The user opened an encrypted passage with question `asked`. It may be shown by the split pane
 * alone, so the time it stays open is asked for here (`useEncryptedNotesLock` goes on with it).
 */
export function openedPassage(get: () => AppState, asked: number): void {
  openedLock('opened', asked);
  void get().askEncryptedNotesLock();
}

/**
 * `lockStatus` after the answer to question `asked`: a whole status, or the count of keys that the
 * encryption calls carry. The shell takes its calls in no fixed order, and an answer can arrive
 * long after it was given (with the slowest of the calls it was asked with). So a lock, or keys
 * that are gone, count whatever was answered before them, unless the user opened them since the
 * question; and from then on no answer still on its way can say that they are open. Any other
 * answer counts if none to a later question has. The state and the keys are ordered apart: a note
 * unlocked meanwhile does not void what the answer says of the app lock.
 */
export function answeredLock(
  state: AppState,
  asked: number,
  answer: LockStatus | { keyringCount: number } | null,
): LockStatus {
  let next = state.lockStatus;
  if (!answer) return next;
  if (
    'locked' in answer &&
    asked > (answer.locked ? rt.lockOrder.unlocked : rt.lockOrder.status)
  ) {
    rt.lockOrder.status = answer.locked ? rt.lockOrder.asked : asked;
    next = { ...answer, keyringCount: next.keyringCount };
  }
  const noKeys = answer.keyringCount === 0;
  if (asked > (noKeys ? rt.lockOrder.opened : rt.lockOrder.keys)) {
    rt.lockOrder.keys = noKeys ? rt.lockOrder.asked : asked;
    next = { ...next, keyringCount: answer.keyringCount };
  }
  return next;
}

/** The answer to question `asked` about the app's lock, and what a lock takes off the screen. */
export function shownLockStatus(state: AppState, asked: number, answer: LockStatus): Partial<AppState> {
  const lockStatus = answeredLock(state, asked, answer);
  const locking = lockStatus.locked && !state.lockStatus.locked;
  if (locking) {
    textLocked();
    extTimersGuard.invalidate();
  }
  const boardPatch = locking ? lockDrawingBoard(state) : null;
  const nextToasts = boardPatch
    ? clearExtensionNotifyToasts(boardPatch.toasts ?? state.toasts)
    : undefined;
  return {
    lockStatus,
    ...(locking
      ? {
          ...scrubLockedNotes(state, locksEveryEncryptedNote, true, 0),
          ...boardPatch,
          ...(nextToasts !== undefined ? { toasts: nextToasts } : {}),
          ...clearExtensionTimersPatch(state),
          ...clearVimCommandPatch(state),
          appLockModalOpen: false,
        }
      : {}),
  };
}

/**
 * What is typed and not saved yet goes to the shell before its notes lock (`pageId`: this one
 * alone). A window that shows none of their text has nothing to save for them: an unfinished text
 * of another note is left as it is.
 */
export function flushEditsOfLockedNotes(pageId?: string): Promise<void> {
  return encryptedTextOnScreen(pageId) ? flushActiveEditsBeforeLock() : Promise.resolve();
}

/**
 * Encrypted notes were locked — all of them, or one (`pageId`): takes their text out of the window
 * at once and reads the locked pages back afterwards. A page that cannot be read stays blank rather
 * than keeping what it showed while unlocked. `keys`: the answer (to question `asked`) that says how
 * many keys are left.
 */
export async function showNotesLocked(
  get: () => AppState,
  set: StoreSetter,
  asked: number,
  keys: { keyringCount: number } | null,
  drafts: SecretDrafts,
  pageId?: string,
): Promise<void> {
  const before = get();
  const { client, activePageId: activeId } = before;
  const locks = pageId
    ? (id: string, encrypted: boolean) => encrypted && id === pageId
    : locksEveryEncryptedNote;
  const spansLocked = !pageId || pageId === activeId;
  const lockedId = (page: PageDetail | null) =>
    page && locks(page.id, !!page.encrypted) ? page.id : null;
  const activeReadId = lockedId(before.activePage);
  const splitReadId = lockedId(before.splitPage);
  if (!pageId) rt.encryptedTextUsedAt = null;
  cancelPendingDerivedRefresh(true);
  textLocked(pageId);
  set((state) => {
    const lockStatus = answeredLock(state, asked, keys);
    return {
      ...scrubLockedNotes(state, locks, spansLocked, lockStatus.keyringCount),
      ...lockSecretDrafts(drafts, state, pageId),
      lockStatus,
    };
  });
  if (!client || (!activeReadId && !splitReadId && !(spansLocked && activeId))) return;
  const statusAsked = askLock();
  const [page, encStatus, splitPage] = await Promise.all([
    activeReadId
      ? client.call('page.read', { pageId: activeReadId }).catch(orNull('page.read'))
      : Promise.resolve(null),
    spansLocked && activeId
      ? client.call('encryption.status', { pageId: activeId }).catch(orNull('encryption.status'))
      : Promise.resolve(null),
    splitReadId
      ? client.call('page.read', { pageId: splitReadId }).catch(orNull('page.read'))
      : Promise.resolve(null),
  ]);
  // (A note, or its passages, that the user opened again since then stay open.)
  const readsBack = (shown: PageDetail | null, read: PageDetail | null) =>
    read !== null && shown?.id === read.id && !unlockedSince(shown, read, statusAsked);
  const statusCounts = encStatus && statusAsked >= rt.lockOrder.opened;
  // (Another lock may have come since: what it took off the screen stays off.)
  set((state) => ({
    ...(page && readsBack(state.activePage, page)
      ? { activePage: withoutLockedText(state, page, statusAsked) }
      : {}),
    ...(statusCounts && state.activePageId === activeId
      ? { activePageEncryption: passagesAsShown(encStatus, activeId ?? '', statusAsked) }
      : {}),
    ...(splitPage && readsBack(state.splitPage, splitPage)
      ? { splitPage: withoutLockedText(state, splitPage, statusAsked) }
      : {}),
    lockStatus: answeredLock(state, statusAsked, encStatus),
  }));
}

/** Shows a note that was just encrypted, or decrypted for good, and the keys that are open now. */
export async function showConvertedNote(
  client: BrulionClient,
  res: EncryptionNoteTransformResult,
  get: () => AppState,
  set: StoreSetter,
): Promise<void> {
  const { page } = res;
  if (!res.ok || !page) return;
  const asked = askLock();
  const [encStatus, status] = await Promise.all([
    client.call('encryption.status', { pageId: res.pageId }).catch(orNull('encryption.status')),
    client.call('lock.status', {}).catch(orNull('lock.status')),
  ]);
  set((state) => ({
    activePageId: res.pageId,
    activePage: page,
    activePageEncryption: encStatus,
    lockStatus: answeredLock(state, asked, status),
  }));
  await get().refreshCoreData();
}
