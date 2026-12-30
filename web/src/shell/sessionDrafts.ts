import type { CanvasDocument, DrawingElementDto } from '@/rpc';
import type { InkBackdrop, InkPaper } from '@/views/m10a/ink/InkControls';
import {
  dropCaptureDrafts,
  forgetAllCaptureDrafts,
  forgetCaptureDrafts,
  hideCaptureDrafts,
  moveCaptureDraftPage,
  showCaptureDrafts,
  unsavedCaptureDrafts,
  watchCaptureDrafts,
} from './captureDraft';
import type { ComposerPicture } from '@/views/remotePictures';

export interface CommentTargetDraft {
  editorBlockId: string | null;
  blockId: string | null;
}

export interface PageCommentDraft {
  author: string;
  quote: string;
  body: string;
  selectionTarget: CommentTargetDraft | null;
  filterTargetDismissed: boolean;
  replyingToId: string | null;
  replyBody: string;
  /**
   * True only when decrypted secret content of this note (an unlocked encrypted note or unlocked
   * inline encrypted spans) was present in memory while the draft existed (R5).
   */
  touchedUnlockedSecret?: boolean;
}

export interface PdfNoteCardDraft {
  id?: string;
  page: number;
  anchor: { x: number; y: number };
  quote?: string;
  text: string;
  color: 'yellow' | 'green' | 'blue' | 'pink';
  open: boolean;
}

export interface PdfAttachmentAnnotationDraft {
  author: string;
  text: string;
}

/** What is typed into the table editor, for the page it was opened on (`TableEditorModal`). */
export interface TableDraft {
  headers: string[];
  rows: string[][];
  /** Typed for an encrypted note: a lock by hand drops it. */
  secret: boolean;
  /** Its note is locked. (The editor is not drawn over it, so the draft itself stays in place.) */
  hidden?: boolean;
}

export interface DrawingBaselineSnapshot {
  width: number;
  height: number;
  elements: DrawingElementDto[];
  paper: InkPaper;
  paperSpacing: number;
  backdropKey: string;
  /** `null` on an unsaved blank board whose backing still follows the app theme. */
  darkBacking: boolean | null;
}

/**
 * A drawing board's unsaved work, kept while the app runs. The open board writes its entry on
 * every change that leaves it unsaved and deletes it when it is clean again, so putting a board
 * aside is no act at all; Save (once it answered) and Discard are the only two acts that end it,
 * and a lock drops or hides it while it holds a secret ("Locks and notebooks").
 */
export interface DrawingDraft {
  draftId: string;
  vaultPath: string;
  /** The sketch of the Canvas view (`sketchDraftId`): it is on that board only, and named as one. */
  sketch?: boolean;
  /** When the work last changed. */
  changedAtMs: number;
  /** The drawing file the board is on: the one it was opened on or its work was saved to (`null`
   * for a new drawing). */
  activeDrawingPath: string | null;
  /** The board was opened for a new drawing, also when that has a file by now. */
  startedNew: boolean;
  /** The note the board was opened for, and whether the user ticked that saving puts the drawing
   * into it (`null`: neither ticked nor unticked, the format decides). */
  insertTargetPageId: string | null;
  insertChoice: boolean | null;
  /** Drawn for a note whose secret was unlocked: it goes with a lock of that note. */
  secret: boolean;
  /** Hidden, as the note is locked: it is as good as not there until the note is unlocked. */
  hidden?: boolean;
  filePath: string;
  format: 'svg' | 'excalidraw';
  width: number;
  height: number;
  darkBacking: boolean;
  paper: InkPaper;
  paperSpacing: number;
  backdrop: InkBackdrop | null;
  history: DrawingElementDto[][];
  historyIndex: number;
  textDraft: string;
  zoom: number;
  pan: { x: number; y: number };
  /** The pictures the drawing shows, by their file ids, as its file had them. */
  pictures?: Record<string, string>;
  /** The drawing was made on a slide, as its file says. */
  onSlide?: boolean;
  /** What the work is compared with to tell whether it is unsaved. */
  baseline: DrawingBaselineSnapshot;
  /** The file the baseline came from or went to (`null` before any read or save), and the
   * baseline as that file holds it, to notice a change made to it elsewhere. */
  diskPath: string | null;
  diskBaseline: DrawingBaselineSnapshot | null;
  /** The version of that file the work was made from (`null` until it was read or saved): the one
   * version a save may replace. */
  diskHash: string | null;
}

/** What was changed on a board since its last save (`canvasSaves.ts`). */
export interface CanvasDraft {
  vaultPath: string;
  /** The board as the user has it. */
  canvas: CanvasDocument;
  /** The board it was made from: as it was read, or as it was last sent. */
  base: CanvasDocument;
}

/** An open dialog/form holding unsaved changes (`useDiscardConfirm`). */
export interface FormDraft {
  vaultPath: string;
  /** Safe dialog label shown in the quit question (never private field values). */
  name?: string;
  /** Fresh object per dirty revision so editing again after `letGoOfDrafts()` asks anew. */
  token: object;
}

const PDF_ANCHOR_TOLERANCE = 0.03;

const watchers = new Set<() => void>();
let isTellingSoon = false;

/** Tells the watchers once whatever changes the drafts now is through with all of them. */
function tellWatchers(): void {
  if (isTellingSoon || watchers.size === 0) return;
  isTellingSoon = true;
  queueMicrotask(() => {
    isTellingSoon = false;
    for (const watcher of watchers) watcher();
  });
}

/** `watcher` is called after the drafts changed, until the function answered here is. */
export function watchSessionDrafts(watcher: () => void): () => void {
  watchers.add(watcher);
  const stopWatchingCapture = watchCaptureDrafts(tellWatchers);
  return () => {
    watchers.delete(watcher);
    stopWatchingCapture();
  };
}

/** Drafts of one kind. A draft that changes is another object, never the same one changed. */
class Drafts<D extends object> extends Map<string, D> {
  override set(key: string, draft: D): this {
    super.set(key, draft);
    tellWatchers();
    return this;
  }

  override delete(key: string): boolean {
    const isGone = super.delete(key);
    if (isGone) tellWatchers();
    return isGone;
  }

  override clear(): void {
    super.clear();
    tellWatchers();
  }
}

/**
 * Where a message to an agent is typed: a thread's composer, the start field before there is a
 * thread (one for each project the threads are filtered by, `project` empty: all of them), another
 * computer's thread or start field, the command line of its terminal, a new chat of the pane beside
 * the page (`newPaneChat`), or the task being written to hand over from a thread.
 */
export type PromptPlace =
  | { of: 'thread'; vaultPath: string; threadId: string }
  | { of: 'start'; vaultPath: string; project: string }
  | { of: 'paneChat'; vaultPath: string; chat: string }
  | { of: 'delegate'; vaultPath: string; threadId: string; dialog: number }
  | { of: 'remoteThread'; deviceId: string; path: string }
  | { of: 'remoteStart'; deviceId: string; project: string }
  | { of: 'remoteTerminal'; deviceId: string; project: string; worktree: string };

/** What is typed there and not sent yet. */
export interface PromptDraft {
  text: string;
  /** Attached to a message for another computer's thread. */
  pictures: ComposerPicture[];
  /** What the question before a quit names it by: the thread's title, or the device's name. */
  name: string;
  /** The message as it was last sent to another computer, which may have it: `messageIdFor`. */
  attempt?: MessageAttempt;
}

interface MessageAttempt {
  id: string;
  text: string;
  pictures: readonly ComposerPicture[];
  /** What was chosen with it: a new thread's project, agent and worktree. */
  choices: string;
}

/** What is typed into the field for a new task, with the day and the reminder chosen for it. */
export interface NewTaskDraft {
  text: string;
  due: 'today' | 'tomorrow';
  reminder: string | null;
}

/** Drafts a field on the screen is drawn from: it hears of a change at once, or its caret jumps. */
const fieldWatchers = new Set<() => void>();

/** As `watchSessionDrafts`, for the fields of the prompts and of the new task, and at once. */
export function watchFieldDrafts(watcher: () => void): () => void {
  fieldWatchers.add(watcher);
  return () => fieldWatchers.delete(watcher);
}

function tellFields(): void {
  for (const watcher of fieldWatchers) watcher();
}

class FieldDrafts<D extends object> extends Drafts<D> {
  override set(key: string, draft: D): this {
    super.set(key, draft);
    tellFields();
    return this;
  }

  override delete(key: string): boolean {
    const isGone = super.delete(key);
    if (isGone) tellFields();
    return isGone;
  }

  override clear(): void {
    super.clear();
    tellFields();
  }
}

const promptDrafts = new FieldDrafts<PromptDraft & { place: PromptPlace }>();
/** The places whose text is being sent right now (and is still in the field). */
const promptsOnTheirWay = new FieldDrafts<object>();
const newTaskDrafts = new FieldDrafts<NewTaskDraft>();
/** The notebooks whose new task is being added. */
const newTasksOnTheirWay = new Set<string>();

/**
 * One message that waits for the agent. `onThread`: it is in the thread of this id, while the answer
 * may still be coming; not `isTaken`: it is still on its way to the agent, on a paired computer.
 */
export interface OutgoingMessage {
  text: string;
  deliver: (onThread: (threadId: string, isTaken: boolean) => void) => Promise<void>;
}

/**
 * The messages sent from one composer that the agent does not have all of yet, in the order they
 * were written. It lives beside the drafts, not in the view: one opened again knows of them.
 */
export interface OutgoingLine {
  place: PromptPlace;
  name: string;
  /** The first is the one being delivered. */
  readonly messages: OutgoingMessage[];
  /** The agent has the first: it is as good as sent. */
  isFirstTaken: boolean;
  /** Its thread was deleted: nothing of it comes back. */
  isDropped: boolean;
}

const outgoingLines = new FieldDrafts<OutgoingLine>();
const commentDrafts = new Drafts<PageCommentDraft>();
/** Those written while a note was open that is locked now, until it is unlocked. */
const hiddenCommentDrafts = new Drafts<PageCommentDraft>();
const tableDrafts = new Drafts<TableDraft>();
const pdfNoteCardDrafts = new Drafts<PdfNoteCardDraft[]>();
const pdfCiteDrafts = new Drafts<{ text: string }>();
const pdfAttachmentDrafts = new Drafts<PdfAttachmentAnnotationDraft>();
/** Every drawing board's unsaved work, by draft id. */
const drawingDrafts = new Drafts<DrawingDraft>();
/** The boards whose last changes are in no file yet, by `canvasDraftKey`. */
const canvasDrafts = new Drafts<CanvasDraft>();
/** Open dirty forms/dialogs registered by `useDiscardConfirm`. */
const formDrafts = new Drafts<FormDraft>();
let drawingDraftSeq = 0;

function scopedKey(vaultPath: string | null | undefined, targetId: string): string {
  return `${vaultPath ?? ''}\u0000${targetId}`;
}

function splitScopedKey(fullKey: string): { vaultPath: string; targetId: string } {
  const sep = fullKey.indexOf('\u0000');
  if (sep < 0) return { vaultPath: '', targetId: fullKey };
  return {
    vaultPath: fullKey.slice(0, sep),
    targetId: fullKey.slice(sep + 1),
  };
}

// ---- Fast reference-first drawing scene equality (N7 & disk-change detection) -------------------

export function areDrawingElementsEqual(a: DrawingElementDto, b: DrawingElementDto): boolean {
  if (a === b) return true;
  if (
    a.id !== b.id ||
    a.kind !== b.kind ||
    a.x !== b.x ||
    a.y !== b.y ||
    a.width !== b.width ||
    a.height !== b.height ||
    (a.rotation ?? 0) !== (b.rotation ?? 0) ||
    (a.roundness ?? 0) !== (b.roundness ?? 0) ||
    a.strokeColor !== b.strokeColor ||
    (a.fillColor ?? '') !== (b.fillColor ?? '') ||
    a.strokeWidth !== b.strokeWidth ||
    (a.strokeDash ?? 'solid') !== (b.strokeDash ?? 'solid') ||
    (a.opacity ?? 100) !== (b.opacity ?? 100) ||
    Boolean(a.highlighter) !== Boolean(b.highlighter) ||
    (a.text ?? '') !== (b.text ?? '') ||
    (a.fontSize ?? 0) !== (b.fontSize ?? 0) ||
    (a.groupId ?? '') !== (b.groupId ?? '') ||
    (a.fileId ?? '') !== (b.fileId ?? '') ||
    (a.svgPath ?? '') !== (b.svgPath ?? '') ||
    (a.startArrowhead ?? '') !== (b.startArrowhead ?? '') ||
    (a.endArrowhead ?? '') !== (b.endArrowhead ?? '')
  ) {
    return false;
  }
  const ag = a.groupIds;
  const bg = b.groupIds;
  if (ag !== bg) {
    const agLen = ag?.length ?? 0;
    const bgLen = bg?.length ?? 0;
    if (agLen !== bgLen) return false;
    for (let i = 0; i < agLen; i++) {
      if (ag![i] !== bg![i]) return false;
    }
  }
  const ap = a.points;
  const bp = b.points;
  if (ap === bp) return true;
  if (ap.length !== bp.length) return false;
  for (let i = 0; i < ap.length; i++) {
    const pa = ap[i]!;
    const pb = bp[i]!;
    if (pa === pb) continue;
    if (pa.x !== pb.x || pa.y !== pb.y || (pa.pressure ?? 0.5) !== (pb.pressure ?? 0.5)) {
      return false;
    }
  }
  return true;
}

export function areDrawingElementListsEqual(
  a: readonly DrawingElementDto[],
  b: readonly DrawingElementDto[],
): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (!areDrawingElementsEqual(a[i]!, b[i]!)) return false;
  }
  return true;
}

export function areDrawingBaselinesEqual(
  a: DrawingBaselineSnapshot,
  b: DrawingBaselineSnapshot,
): boolean {
  if (a === b) return true;
  return (
    a.width === b.width &&
    a.height === b.height &&
    a.paper === b.paper &&
    a.paperSpacing === b.paperSpacing &&
    a.backdropKey === b.backdropKey &&
    a.darkBacking === b.darkBacking &&
    areDrawingElementListsEqual(a.elements, b.elements)
  );
}

// ---- Messages to agents and a new task, not sent or added yet -----------------------------------

const NO_PROMPT: PromptDraft = { text: '', pictures: [], name: '' };
const NO_NEW_TASK: NewTaskDraft = { text: '', due: 'today', reminder: null };

/** One string for one place. Another computer's thread is the same from every notebook. */
export function promptKey(place: PromptPlace): string {
  const id = (...parts: string[]) => [place.of, ...parts].join('\u0000');
  switch (place.of) {
    case 'thread':
      return scopedKey(place.vaultPath, id(place.threadId));
    case 'delegate':
      return scopedKey(place.vaultPath, id(place.threadId, String(place.dialog)));
    case 'paneChat':
      return scopedKey(place.vaultPath, id(place.chat));
    case 'start':
      return scopedKey(place.vaultPath, id(place.project));
    case 'remoteThread':
      return scopedKey('', id(place.deviceId, place.path));
    case 'remoteStart':
      return scopedKey('', id(place.deviceId, place.project));
    case 'remoteTerminal':
      return scopedKey('', id(place.deviceId, place.project, place.worktree));
  }
}

export function getPromptDraft(place: PromptPlace): PromptDraft {
  return promptDrafts.get(promptKey(place)) ?? NO_PROMPT;
}

/** Changes what `change` names; a field with no text and no picture has no draft. */
export function updatePromptDraft(
  place: PromptPlace,
  change: (now: PromptDraft) => Partial<PromptDraft>,
): void {
  const key = promptKey(place);
  const now = getPromptDraft(place);
  const next = { ...now, ...change(now), place };
  if (next.text === '' && next.pictures.length === 0) promptDrafts.delete(key);
  else promptDrafts.set(key, next);
}

export function forgetPromptDraft(place: PromptPlace): void {
  promptDrafts.delete(promptKey(place));
}

/** What is typed at `from` goes to `to`, below what is there. `name`: what `to` is called. */
export function movePromptDraft(from: PromptPlace, to: PromptPlace, name: string): void {
  const moved = promptDrafts.get(promptKey(from));
  if (!moved) return;
  forgetPromptDraft(from);
  updatePromptDraft(to, (there) => ({
    text: [there.text, moved.text].filter((text) => text !== '').join('\n\n'),
    pictures: [...there.pictures, ...moved.pictures],
    name,
  }));
}

/** What came back into a field and stands at its beginning, in the order it was written. */
const givenBack = new Map<string, { order: number; text: string }[]>();
const joinTexts = (texts: string[]) => texts.filter((text) => text.trim()).join('\n\n');

/**
 * A message that waited for its turn could not be sent: it goes back into the field at `place`,
 * before what was typed since. Several come one by one, in any order; `order` puts them right.
 */
export function giveBackPrompt(
  place: PromptPlace,
  name: string,
  message: { order: number; text: string },
): void {
  const key = promptKey(place);
  const { text } = getPromptDraft(place);
  const before = givenBack.get(key) ?? [];
  const beforeText = joinTexts(before.map((back) => back.text));
  // (Edited or sent since: what is there now is the user's own text.)
  const stands =
    beforeText !== '' && (text === beforeText || text.startsWith(`${beforeText}\n\n`));
  const back = [...(stands ? before : []), message].sort((a, b) => a.order - b.order);
  const typed = stands ? text.slice(beforeText.length + 2) : text;
  givenBack.set(key, back);
  updatePromptDraft(place, () => ({
    text: joinTexts([...back.map((one) => one.text), typed]),
    name,
  }));
}

function isSamePicture(a: ComposerPicture, b: ComposerPicture | undefined): boolean {
  return a.name === b?.name && a.data === b.data;
}

function newMessageId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/**
 * The id a message leaves `place` for another computer under. Sent again unchanged it has the same
 * one, by which that computer knows a message it took already; `messageTaken` ends it.
 */
export function messageIdFor(
  place: PromptPlace,
  text: string,
  pictures: readonly ComposerPicture[],
  choices = '',
): string {
  const last = getPromptDraft(place).attempt;
  if (
    last &&
    last.text === text &&
    last.choices === choices &&
    last.pictures.length === pictures.length &&
    last.pictures.every((picture, i) => isSamePicture(picture, pictures[i]))
  ) {
    return last.id;
  }
  const id = newMessageId();
  updatePromptDraft(place, () => ({ attempt: { id, text, pictures, choices } }));
  return id;
}

/** The message last sent from `place` arrived: the next one is another, also in the same words. */
export function messageTaken(place: PromptPlace): void {
  if (getPromptDraft(place).attempt) updatePromptDraft(place, () => ({ attempt: undefined }));
}

export function isPromptOnItsWay(place: PromptPlace): boolean {
  return promptsOnTheirWay.has(promptKey(place));
}

export function setPromptOnItsWay(place: PromptPlace, isOnItsWay: boolean): void {
  if (isOnItsWay) promptsOnTheirWay.set(promptKey(place), {});
  else promptsOnTheirWay.delete(promptKey(place));
}

/**
 * The thread was deleted: what is written to it goes with it, and so does what was on its way,
 * which a refusal would bring back.
 */
export function forgetThreadPrompts(vaultPath: string, threadId: string): void {
  const place: PromptPlace = { of: 'thread', vaultPath, threadId };
  forgetPromptDraft(place);
  for (const { place: task } of promptDrafts.values()) {
    if (task.of === 'delegate' && task.vaultPath === vaultPath && task.threadId === threadId) {
      forgetPromptDraft(task);
    }
  }
  const line = getOutgoingLine(place);
  if (!line) return;
  line.isDropped = true;
  outgoingLines.delete(promptKey(place));
}

/** The threads of the notebook that something is written to and not sent. */
export function writtenThreadIds(vaultPath: string): string[] {
  return [...promptDrafts.values()].flatMap(({ place }) =>
    place.of === 'thread' && place.vaultPath === vaultPath ? [place.threadId] : [],
  );
}

/** The computer was removed: what is typed for it has no field any more, and nowhere to go. */
export function forgetDevicePrompts(deviceId: string): void {
  for (const { place } of promptDrafts.values()) {
    if ('deviceId' in place && place.deviceId === deviceId) forgetPromptDraft(place);
  }
}

/** The thread has another title: what is written to it is named by that one. */
export function renameThreadPrompts(vaultPath: string, threadId: string, name: string): void {
  const place: PromptPlace = { of: 'thread', vaultPath, threadId };
  if (promptDrafts.has(promptKey(place))) updatePromptDraft(place, () => ({ name }));
  const line = getOutgoingLine(place);
  if (line) line.name = name;
}

export function getOutgoingLine(place: PromptPlace): OutgoingLine | undefined {
  return outgoingLines.get(promptKey(place));
}

/** Something is written there, or on its way from there. */
export function isPromptInUse(place: PromptPlace): boolean {
  return getPromptDraft(place).text.trim() !== '' || getOutgoingLine(place) !== undefined;
}

const PANE_CHAT = 'new-chat-';
let paneChatSeq = 0;

/** Whether what is chosen in the pane beside the page is a new chat, and no thread's id. */
export function isPaneChat(id: string | null): id is string {
  return id !== null && id.startsWith(PANE_CHAT);
}

/** The new chats of the pane that are written and not sent. */
function writtenPaneChats(vaultPath: string): string[] {
  return [...promptDrafts.values()].flatMap(({ place, text }) =>
    place.of === 'paneChat' &&
    place.vaultPath === vaultPath &&
    text.trim() !== '' &&
    getOutgoingLine(place) === undefined
      ? [place.chat]
      : [],
  );
}

/** The one of them the pane shows first. */
export function writtenPaneChat(vaultPath: string): string | null {
  return writtenPaneChats(vaultPath)[0] ?? null;
}

/**
 * A new chat for the pane: the one that is written and not sent, or an empty one. Where there are
 * more (one was refused while the next was being written), the one after `shown`.
 */
export function newPaneChat(vaultPath: string, shown: string | null = null): string {
  const written = writtenPaneChats(vaultPath);
  const chat = written[written.findIndex((one) => one === shown) + 1] ?? written[0];
  if (chat !== undefined) return chat;
  paneChatSeq += 1;
  return `${PANE_CHAT}${paneChatSeq}`;
}

/** Tells those who ask about unsent messages that the line is another now. */
function outgoingChanged(line: OutgoingLine): void {
  const key = promptKey(line.place);
  if (outgoingLines.get(key) === line) outgoingLines.set(key, line);
}

export function startOutgoingLine(
  place: PromptPlace,
  name: string,
  first: OutgoingMessage,
): OutgoingLine {
  const line: OutgoingLine = {
    place,
    name,
    messages: [first],
    isFirstTaken: false,
    isDropped: false,
  };
  outgoingLines.set(promptKey(place), line);
  return line;
}

export function queueOutgoing(line: OutgoingLine, message: OutgoingMessage): void {
  line.messages.push(message);
  outgoingChanged(line);
}

/** The agent has the first message of the line, which may answer it for a while yet. */
export function takeOutgoing(line: OutgoingLine): void {
  line.isFirstTaken = true;
  outgoingChanged(line);
}

/**
 * Takes the first `count` messages out of the line, for them to go back into the field. The line
 * stays: one sent since is still to be delivered, and a deletion of its thread still marks it.
 */
export function withdrawOutgoing(line: OutgoingLine, count: number): OutgoingMessage[] {
  const messages = line.messages.splice(0, count);
  line.isFirstTaken = false;
  outgoingChanged(line);
  return messages;
}

/** The first message is done with; the next one's turn. */
export function passOutgoing(line: OutgoingLine): void {
  line.messages.shift();
  line.isFirstTaken = false;
  outgoingChanged(line);
}

/**
 * The first message of the line made the thread at `place`, and is still on its way: what is written
 * there now stands behind it, and all of it comes back there.
 */
export function moveOutgoingLine(line: OutgoingLine, place: PromptPlace, name: string): void {
  if (outgoingLines.get(promptKey(line.place)) !== line) return;
  outgoingLines.delete(promptKey(line.place));
  line.place = place;
  line.name = name;
  outgoingLines.set(promptKey(place), line);
}

export function endOutgoingLine(line: OutgoingLine): void {
  const key = promptKey(line.place);
  if (outgoingLines.get(key) === line) outgoingLines.delete(key);
}

export function isNewTaskOnItsWay(vaultPath: string): boolean {
  return newTasksOnTheirWay.has(vaultPath);
}

export function setNewTaskOnItsWay(vaultPath: string, isOnItsWay: boolean): void {
  if (isOnItsWay) newTasksOnTheirWay.add(vaultPath);
  else newTasksOnTheirWay.delete(vaultPath);
}

export function getNewTaskDraft(vaultPath: string): NewTaskDraft {
  return newTaskDrafts.get(vaultPath) ?? NO_NEW_TASK;
}

export function updateNewTaskDraft(
  vaultPath: string,
  change: (now: NewTaskDraft) => Partial<NewTaskDraft>,
): void {
  const now = getNewTaskDraft(vaultPath);
  const next = { ...now, ...change(now) };
  if (next.text === '' && next.due === 'today' && next.reminder === null) {
    newTaskDrafts.delete(vaultPath);
  } else {
    newTaskDrafts.set(vaultPath, next);
  }
}

export function forgetNewTaskDraft(vaultPath: string): void {
  newTaskDrafts.delete(vaultPath);
}

// ---- Inspector page / block comments ------------------------------------------------------------

export function hasNonEmptyCommentDraft(draft: PageCommentDraft | null | undefined): boolean {
  if (!draft) return false;
  return (
    draft.body.trim().length > 0 ||
    draft.quote.trim().length > 0 ||
    draft.replyBody.trim().length > 0
  );
}

export function getPageCommentDraft(
  vaultPath: string | null | undefined,
  pageId: string | null | undefined,
): PageCommentDraft | null {
  if (!pageId) return null;
  return commentDrafts.get(scopedKey(vaultPath, pageId)) ?? null;
}

export function setPageCommentDraft(
  vaultPath: string | null | undefined,
  pageId: string | null | undefined,
  draft: PageCommentDraft,
): void {
  if (!pageId) return;
  const key = scopedKey(vaultPath, pageId);
  if (
    !draft.author.trim() &&
    !draft.quote.trim() &&
    !draft.body.trim() &&
    !draft.replyBody.trim() &&
    !draft.selectionTarget
  ) {
    commentDrafts.delete(key);
    return;
  }
  const prev = commentDrafts.get(key);
  commentDrafts.set(key, {
    ...draft,
    touchedUnlockedSecret: Boolean(draft.touchedUnlockedSecret || prev?.touchedUnlockedSecret),
  });
}

export function clearPageCommentDraft(
  vaultPath: string | null | undefined,
  pageId: string | null | undefined,
): void {
  if (!pageId) return;
  commentDrafts.delete(scopedKey(vaultPath, pageId));
}

function renameDraft<D extends object>(drafts: Drafts<D>, fromKey: string, toKey: string): void {
  const existing = drafts.get(fromKey);
  if (existing === undefined) return;
  drafts.delete(fromKey);
  drafts.set(toKey, existing);
}

/** The page has another id: what is written about it, or for it, goes with it. */
export function renamePageDrafts(
  vaultPath: string | null | undefined,
  fromPageId: string,
  toPageId: string,
): void {
  if (!fromPageId || !toPageId || fromPageId === toPageId) return;
  const keys = [scopedKey(vaultPath, fromPageId), scopedKey(vaultPath, toPageId)] as const;
  renameDraft(commentDrafts, ...keys);
  renameDraft(hiddenCommentDrafts, ...keys);
  renameDraft(tableDrafts, ...keys);
  moveCaptureDraftPage({ vaultPath: vaultPath ?? '', pageId: fromPageId }, toPageId);
}

/**
 * The page was deleted: what is written about it, or for it, goes with it, also what a lock hid. A
 * drawing is a work of its own, and is for no note from now on; so is a quick capture on the screen.
 */
export function forgetPageDrafts(vaultPath: string | null | undefined, pageId: string): void {
  const key = scopedKey(vaultPath, pageId);
  for (const drafts of [commentDrafts, hiddenCommentDrafts, tableDrafts]) drafts.delete(key);
  renameDrawingDraftTarget(vaultPath, pageId, null);
  moveCaptureDraftPage({ vaultPath: vaultPath ?? '', pageId }, null);
}

// ---- The table editor of a page -----------------------------------------------------------------

export function getTableDraft(
  vaultPath: string | null | undefined,
  pageId: string | null | undefined,
): TableDraft | null {
  return (pageId && tableDrafts.get(scopedKey(vaultPath, pageId))) || null;
}

export function setTableDraft(
  vaultPath: string | null | undefined,
  pageId: string,
  draft: TableDraft,
): void {
  tableDrafts.set(scopedKey(vaultPath, pageId), draft);
}

export function clearTableDraft(vaultPath: string | null | undefined, pageId: string): void {
  tableDrafts.delete(scopedKey(vaultPath, pageId));
}

// ---- PDF sticky-note cards (`PdfViewer`, per page + anchor) -------------------------------------

function pdfAnchorsMatch(a: { x: number; y: number }, b: { x: number; y: number }): boolean {
  return Math.hypot(a.x - b.x, a.y - b.y) <= PDF_ANCHOR_TOLERANCE;
}

export function getOpenPdfNoteCardDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
): PdfNoteCardDraft | null {
  if (!filePath) return null;
  const list = pdfNoteCardDrafts.get(scopedKey(vaultPath, filePath));
  if (!list) return null;
  return list.find((d) => d.open && d.text.trim().length > 0) ?? null;
}

export function findPdfNoteCardDraftAt(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
  page: number,
  anchor: { x: number; y: number },
  quote?: string,
): PdfNoteCardDraft | null {
  if (!filePath) return null;
  const list = pdfNoteCardDrafts.get(scopedKey(vaultPath, filePath));
  if (!list) return null;
  for (const draft of list) {
    if (draft.id || draft.text.trim().length === 0) continue;
    if (draft.page !== page || !pdfAnchorsMatch(draft.anchor, anchor)) continue;
    // A draft tied to passage X never leaks into passage Y, nor attaches its quote unseen to a plain page click.
    if (quote !== undefined) {
      if ((draft.quote ?? '') !== quote) continue;
    } else if (draft.quote) {
      continue;
    }
    return draft;
  }
  return null;
}

export function upsertPdfNoteCardDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
  draft: PdfNoteCardDraft,
): void {
  if (!filePath) return;
  const key = scopedKey(vaultPath, filePath);
  const existing = pdfNoteCardDrafts.get(key) ?? [];
  const matchesSlot = (d: PdfNoteCardDraft) =>
    d.page === draft.page &&
    pdfAnchorsMatch(d.anchor, draft.anchor) &&
    (d.quote ?? '') === (draft.quote ?? '');

  if (draft.text.trim().length === 0) {
    const filtered = existing.filter((d) => !matchesSlot(d));
    if (filtered.length === 0) {
      pdfNoteCardDrafts.delete(key);
    } else {
      pdfNoteCardDrafts.set(key, filtered);
    }
    return;
  }

  let replaced = false;
  const next = existing.map((d) => {
    if (matchesSlot(d)) {
      replaced = true;
      return draft;
    }
    return draft.open ? { ...d, open: false } : d;
  });
  if (!replaced) {
    next.push(draft);
  }
  pdfNoteCardDrafts.set(key, next);
}

export function removePdfNoteCardDraftAt(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
  target: Pick<PdfNoteCardDraft, 'page' | 'anchor' | 'quote'>,
): void {
  if (!filePath) return;
  const key = scopedKey(vaultPath, filePath);
  const existing = pdfNoteCardDrafts.get(key);
  if (!existing) return;
  const filtered = existing.filter(
    (d) =>
      !(
        d.page === target.page &&
        pdfAnchorsMatch(d.anchor, target.anchor) &&
        (d.quote ?? '') === (target.quote ?? '')
      ),
  );
  if (filtered.length === 0) {
    pdfNoteCardDrafts.delete(key);
  } else {
    pdfNoteCardDrafts.set(key, filtered);
  }
}

// ---- PDF cite / note bar (`PdfTabView`) ---------------------------------------------------------

export function getPdfCiteDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
): string {
  if (!filePath) return '';
  return pdfCiteDrafts.get(scopedKey(vaultPath, filePath))?.text ?? '';
}

export function setPdfCiteDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
  text: string,
): void {
  if (!filePath) return;
  const key = scopedKey(vaultPath, filePath);
  if (!text.trim()) {
    pdfCiteDrafts.delete(key);
    return;
  }
  pdfCiteDrafts.set(key, { text });
}

// ---- PDF annotation note form (`AttachmentsView`) -----------------------------------------------

export function getPdfAttachmentAnnotationDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
): PdfAttachmentAnnotationDraft | null {
  if (!filePath) return null;
  return pdfAttachmentDrafts.get(scopedKey(vaultPath, filePath)) ?? null;
}

export function setPdfAttachmentAnnotationDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
  draft: PdfAttachmentAnnotationDraft,
): void {
  if (!filePath) return;
  const key = scopedKey(vaultPath, filePath);
  if (!draft.author.trim() && !draft.text.trim()) {
    pdfAttachmentDrafts.delete(key);
    return;
  }
  pdfAttachmentDrafts.set(key, draft);
}

export function clearPdfAttachmentAnnotationDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
): void {
  if (!filePath) return;
  pdfAttachmentDrafts.delete(scopedKey(vaultPath, filePath));
}

// ---- Drawing boards: one map of drafts by id ----------------------------------------------------

export function allocateDrawingDraftId(): string {
  drawingDraftSeq += 1;
  return `drawing-draft-${drawingDraftSeq}`;
}

/** The draft of a notebook's sketch in the Canvas view: it has one. */
export function sketchDraftId(vaultPath: string): string {
  return `sketch\u0000${vaultPath}`;
}

export function drawingBackdropKey(backdrop: InkBackdrop | null): string {
  return backdrop
    ? `${backdrop.path}\u0000${backdrop.page}\u0000${backdrop.opacity}\u0000${backdrop.visible}`
    : '';
}

/** Whether a board's work differs from its baseline (the canvas size is not the user's to change). */
export function isDrawingWorkDirty(
  work: {
    elements: readonly DrawingElementDto[];
    textDraft: string;
    paper: InkPaper;
    paperSpacing: number;
    backdrop: InkBackdrop | null;
    darkBacking: boolean;
  },
  baseline: DrawingBaselineSnapshot,
): boolean {
  if (work.textDraft.trim().length > 0) return true;
  if (work.paper !== baseline.paper || work.paperSpacing !== baseline.paperSpacing) return true;
  if (drawingBackdropKey(work.backdrop) !== baseline.backdropKey) return true;
  if (baseline.darkBacking !== null && work.darkBacking !== baseline.darkBacking) return true;
  return !areDrawingElementListsEqual(work.elements, baseline.elements);
}

export function getDrawingDraft(draftId: string | null | undefined): DrawingDraft | null {
  const draft = draftId ? drawingDrafts.get(draftId) : undefined;
  return draft && !draft.hidden ? draft : null;
}

/** Whether the draft is there, hidden or not. */
export function hasDrawingDraft(draftId: string): boolean {
  return drawingDrafts.has(draftId);
}

/**
 * Writes a board's unsaved work, stamped with the time of this change. What was once drawn for a
 * note whose secret was open stays a secret, also after "Insert into note" is unticked; a hidden one
 * stays hidden.
 */
export function putDrawingDraft(draft: Omit<DrawingDraft, 'changedAtMs'>): void {
  const prev = drawingDrafts.get(draft.draftId);
  drawingDrafts.set(draft.draftId, {
    ...draft,
    secret: draft.secret || Boolean(prev?.secret),
    ...(prev?.hidden ? { hidden: true } : {}),
    changedAtMs: Date.now(),
  });
}

export function deleteDrawingDraft(draftId: string | null | undefined): void {
  if (draftId) drawingDrafts.delete(draftId);
}

/** The drafts of a notebook's drawing board, the last changed first. */
export function listDrawingDrafts(vaultPath: string | null | undefined): DrawingDraft[] {
  const vault = vaultPath ?? '';
  return [...drawingDrafts.values()]
    .filter((draft) => draft.vaultPath === vault && !draft.hidden && !draft.sketch)
    .sort((a, b) => b.changedAtMs - a.changedAtMs);
}

/** The draft a board opened on this file, or for this note as a new drawing. */
export function findDrawingDraftFor(
  vaultPath: string | null | undefined,
  path: string | null,
  pageId: string | null,
): DrawingDraft | null {
  if (!path && !pageId) return null;
  return (
    listDrawingDrafts(vaultPath).find((draft) =>
      path
        ? draft.activeDrawingPath === path || draft.diskPath === path
        : draft.startedNew && draft.insertTargetPageId === pageId,
    ) ?? null
  );
}

/** What a save wrote, as its board and draft take it over. */
export interface SavedDrawing {
  /** The name and the format on the board when it was saved. */
  target: Pick<DrawingDraft, 'filePath' | 'format'>;
  baseline: DrawingBaselineSnapshot;
  diskPath: string;
  diskBaseline: DrawingBaselineSnapshot;
  diskHash: string;
}

/** The board's name and format after a save: the file's, unless others were chosen meanwhile. */
export function targetAfterSave(
  now: SavedDrawing['target'],
  { target, diskPath }: SavedDrawing,
): SavedDrawing['target'] {
  const isAsSaved = now.filePath === target.filePath && now.format === target.format;
  return isAsSaved ? { filePath: diskPath, format: now.format } : now;
}

/**
 * A save of `draftId` answered with what it wrote. A draft that holds just that is done; one that
 * changed while the save ran keeps its work and takes what was saved as its baseline.
 */
export function settleSavedDrawingDraft(draftId: string, saved: SavedDrawing): void {
  const draft = drawingDrafts.get(draftId);
  if (!draft) return;
  const { baseline, diskPath, diskBaseline, diskHash } = saved;
  const next: DrawingDraft = {
    ...draft,
    ...targetAfterSave({ filePath: draft.filePath, format: draft.format }, saved),
    baseline,
    diskPath,
    diskBaseline,
    diskHash,
    activeDrawingPath: diskPath,
  };
  const elements = next.history[next.historyIndex] ?? [];
  if (isDrawingWorkDirty({ ...next, elements }, next.baseline)) {
    drawingDrafts.set(draftId, next);
  } else {
    drawingDrafts.delete(draftId);
  }
}

/** The version `draftId` was made from is known to nobody any more. */
export function forgetDrawingDraftBase(draftId: string): void {
  const draft = drawingDrafts.get(draftId);
  if (draft) drawingDrafts.set(draftId, { ...draft, diskHash: null });
}

/** `toPageId`: `null` when the note is gone; the drawing is for none then. */
export function renameDrawingDraftTarget(
  vaultPath: string | null | undefined,
  fromPageId: string,
  toPageId: string | null,
): void {
  if (!fromPageId || toPageId === '' || fromPageId === toPageId) return;
  for (const draft of drawingDrafts.values()) {
    if (draft.vaultPath === (vaultPath ?? '') && draft.insertTargetPageId === fromPageId) {
      drawingDrafts.set(draft.draftId, { ...draft, insertTargetPageId: toPageId });
    }
  }
}

// ---- Boards (`CanvasView`) ----------------------------------------------------------------------

/** One board has one draft, whether it was opened with its path or without the `.canvas`. */
export function canvasDraftKey(vaultPath: string | null | undefined, canvasId: string): string {
  return scopedKey(vaultPath, canvasId.trim().replace(/\.canvas$/i, ''));
}

export function getCanvasDraft(key: string): CanvasDraft | null {
  return canvasDrafts.get(key) ?? null;
}

export function listCanvasDrafts(): CanvasDraft[] {
  return [...canvasDrafts.values()];
}

export function putCanvasDraft(draft: CanvasDraft): void {
  canvasDrafts.set(canvasDraftKey(draft.vaultPath, draft.canvas.id), draft);
}

export function deleteCanvasDraft(key: string): void {
  canvasDrafts.delete(key);
}

// ---- Open dirty forms (`useDiscardConfirm`) -----------------------------------------------------

export function putFormDraft(draftId: string, draft: Omit<FormDraft, 'token'>): void {
  formDrafts.set(draftId, { ...draft, token: {} });
}

export function deleteFormDraft(draftId: string | null | undefined): void {
  if (draftId) formDrafts.delete(draftId);
}

// ---- Locks and notebooks ------------------------------------------------------------------------

/** A note in its notebook. */
export interface DraftNote {
  vaultPath: string;
  pageId: string;
}

function isOf(note: DraftNote | undefined, vaultPath: string, pageId: string | null): boolean {
  return !note || (note.vaultPath === vaultPath && note.pageId === pageId);
}

/**
 * Takes the work that holds an unlocked secret out of reach until its note is unlocked
 * (`showSecretSessionDrafts`): every such draft, or one note's. Answers the ids of the drawing
 * drafts that are hidden now. Plain notes and files keep theirs.
 */
export function hideSecretSessionDrafts(note?: DraftNote): Set<string> {
  hideCaptureDrafts(note);
  for (const [key, draft] of commentDrafts) {
    const { vaultPath, targetId } = splitScopedKey(key);
    if (!draft.touchedUnlockedSecret || !isOf(note, vaultPath, targetId)) continue;
    commentDrafts.delete(key);
    hiddenCommentDrafts.set(key, draft);
  }
  for (const [key, draft] of tableDrafts) {
    const { vaultPath, targetId } = splitScopedKey(key);
    if (!draft.secret || !isOf(note, vaultPath, targetId)) continue;
    tableDrafts.set(key, { ...draft, hidden: true });
  }
  const hidden = new Set<string>();
  for (const draft of drawingDrafts.values()) {
    if (!draft.secret || !isOf(note, draft.vaultPath, draft.insertTargetPageId)) continue;
    drawingDrafts.set(draft.draftId, { ...draft, hidden: true });
    hidden.add(draft.draftId);
  }
  return hidden;
}

/** The note was unlocked: what a lock hid is there again. */
export function showSecretSessionDrafts(note: DraftNote): void {
  showCaptureDrafts(note);
  const key = scopedKey(note.vaultPath, note.pageId);
  const draft = hiddenCommentDrafts.get(key);
  if (draft) {
    hiddenCommentDrafts.delete(key);
    const since = commentDrafts.get(key);
    // What was written about the locked note goes below what was written before.
    const both = (before: string, after = '') =>
      [before, after].filter((text) => text.trim() !== '').join('\n');
    commentDrafts.set(key, {
      ...draft,
      author: since?.author || draft.author,
      quote: draft.quote || (since?.quote ?? ''),
      body: both(draft.body, since?.body),
      replyBody: both(draft.replyBody, since?.replyBody),
    });
  }
  const table = tableDrafts.get(key);
  if (table?.hidden) tableDrafts.set(key, { ...table, hidden: false });
  for (const drawing of drawingDrafts.values()) {
    if (drawing.hidden && isOf(note, drawing.vaultPath, drawing.insertTargetPageId)) {
      drawingDrafts.set(drawing.draftId, { ...drawing, hidden: false });
    }
  }
}

/**
 * Drops the work that holds an unlocked secret, hidden or not: every such draft in every notebook
 * when the session's keys are gone (`note` omitted), or one note's in its notebook. Answers the ids
 * of the drawing drafts dropped. Plain notes and files keep theirs.
 */
export function forgetSecretSessionDrafts(
  note?: DraftNote,
  { byHand = false } = {},
): Set<string> {
  if (byHand) dropCaptureDrafts(note);
  else hideCaptureDrafts(note);
  const applies = (vaultPath: string, pageId: string | null) => isOf(note, vaultPath, pageId);
  for (const drafts of [commentDrafts, hiddenCommentDrafts]) {
    for (const [key, draft] of drafts) {
      const { vaultPath, targetId } = splitScopedKey(key);
      if (draft.touchedUnlockedSecret && applies(vaultPath, targetId)) drafts.delete(key);
    }
  }
  for (const [key, draft] of tableDrafts) {
    const { vaultPath, targetId } = splitScopedKey(key);
    if (draft.secret && applies(vaultPath, targetId)) tableDrafts.delete(key);
  }
  const dropped = new Set<string>();
  for (const draft of drawingDrafts.values()) {
    if (draft.secret && applies(draft.vaultPath, draft.insertTargetPageId)) {
      drawingDrafts.delete(draft.draftId);
      dropped.add(draft.draftId);
    }
  }
  return dropped;
}

/** Drops everything kept for a notebook that was deleted, or made anew at its path. */
export function forgetNotebookSessionDrafts(vaultPath: string): void {
  forgetCaptureDrafts(vaultPath);
  for (const map of [
    commentDrafts,
    hiddenCommentDrafts,
    tableDrafts,
    pdfNoteCardDrafts,
    pdfCiteDrafts,
    pdfAttachmentDrafts,
    canvasDrafts,
  ]) {
    for (const key of map.keys()) {
      if (splitScopedKey(key).vaultPath === vaultPath) map.delete(key);
    }
  }
  for (const draft of drawingDrafts.values()) {
    if (draft.vaultPath === vaultPath) drawingDrafts.delete(draft.draftId);
  }
  for (const [key, draft] of formDrafts) {
    if (draft.vaultPath === vaultPath) formDrafts.delete(key);
  }
  for (const line of outgoingLines.values()) {
    if (splitScopedKey(promptKey(line.place)).vaultPath === vaultPath) line.isDropped = true;
  }
  for (const map of [promptDrafts, promptsOnTheirWay, outgoingLines]) {
    for (const key of map.keys()) {
      if (splitScopedKey(key).vaultPath === vaultPath) map.delete(key);
    }
  }
  newTaskDrafts.delete(vaultPath);
  newTasksOnTheirWay.delete(vaultPath);
}

export function clearAllSessionDrafts(): void {
  forgetAllCaptureDrafts();
  commentDrafts.clear();
  hiddenCommentDrafts.clear();
  tableDrafts.clear();
  pdfNoteCardDrafts.clear();
  pdfCiteDrafts.clear();
  pdfAttachmentDrafts.clear();
  drawingDrafts.clear();
  canvasDrafts.clear();
  formDrafts.clear();
  promptDrafts.clear();
  promptsOnTheirWay.clear();
  outgoingLines.clear();
  givenBack.clear();
  newTaskDrafts.clear();
  newTasksOnTheirWay.clear();
}

// ---- What is lost with the window ---------------------------------------------------------------

/** Work that is in no file yet: it is lost when the window or the app ends. */
export interface UnsavedDraft {
  key: string;
  kind:
    | 'drawing'
    | 'sketch'
    | 'comment'
    | 'table'
    | 'pdfNote'
    | 'capture'
    | 'canvas'
    | 'prompt'
    | 'newPrompt'
    | 'terminalCommand'
    | 'task'
    | 'form';
  /** Empty for what is typed for another computer: that belongs to no notebook here. */
  vaultPath: string;
  /** Of a prompt: the thread's title, or the device's name, as it was when typed. */
  name?: string;
  /** Of a prompt for a thread of this computer, to name it by the title it has now. */
  threadId?: string;
  /** Of the start of a new thread: the project it is for ('': none chosen). */
  project?: string;
  /** The drawing's own file (`null`: it has none yet), the PDF the note is on, or the board. */
  file: string | null;
  /** The note it is for. */
  pageId: string | null;
  /** It goes with the keys of the encrypted notes. */
  secret: boolean;
  /** Its note is locked, and nothing here names it. */
  hidden: boolean;
  /** The draft itself, to tell it from a later one; a PDF has up to three. */
  work: object[];
}

/** Every draft with something in it, over all notebooks, on the screen or not. */
export function unsavedDrafts(): UnsavedDraft[] {
  const found: UnsavedDraft[] = [];
  const add = (
    kind: UnsavedDraft['kind'],
    key: string,
    draft: object,
    about: Partial<UnsavedDraft>,
  ) => {
    const { vaultPath, targetId } = splitScopedKey(key);
    const unsaved = {
      key: `${kind}\u0000${key}`,
      kind,
      vaultPath,
      file: null,
      pageId: targetId,
      secret: false,
      hidden: false,
      work: [draft],
      ...about,
    };
    found.push(unsaved.hidden ? { ...unsaved, file: null, pageId: null } : unsaved);
  };

  for (const draft of drawingDrafts.values()) {
    add(draft.sketch ? 'sketch' : 'drawing', draft.draftId, draft, {
      vaultPath: draft.vaultPath,
      file: draft.activeDrawingPath ?? draft.diskPath,
      pageId: draft.insertTargetPageId,
      secret: draft.secret,
      hidden: Boolean(draft.hidden),
    });
  }
  for (const [key, draft] of commentDrafts) {
    if (!hasNonEmptyCommentDraft(draft)) continue;
    add('comment', key, draft, { secret: Boolean(draft.touchedUnlockedSecret) });
  }
  for (const [key, draft] of hiddenCommentDrafts) {
    if (!hasNonEmptyCommentDraft(draft)) continue;
    add('comment', `${key}\u0000hidden`, draft, { secret: true, hidden: true });
  }
  for (const [key, draft] of tableDrafts) {
    add('table', key, draft, { secret: draft.secret, hidden: Boolean(draft.hidden) });
  }
  for (const { key, draft, work, ...about } of unsavedCaptureDrafts()) {
    add('capture', key, draft, work ? { ...about, work } : about);
  }
  for (const [key, draft] of canvasDrafts) {
    add('canvas', key, draft, { file: draft.canvas.id, pageId: null });
  }
  for (const [draftId, draft] of formDrafts) {
    add('form', draftId, draft.token, {
      vaultPath: draft.vaultPath,
      pageId: null,
      ...(draft.name ? { name: draft.name } : {}),
    });
  }
  // A PDF's card, its cited passage and its form are one note to the user.
  const pdfs = new Map<string, object[]>();
  const addToPdf = (key: string, draft: object) =>
    pdfs.set(key, [...(pdfs.get(key) ?? []), draft]);
  for (const [key, cards] of pdfNoteCardDrafts) addToPdf(key, cards);
  for (const [key, cite] of pdfCiteDrafts) addToPdf(key, cite);
  for (const [key, form] of pdfAttachmentDrafts) if (form.text.trim()) addToPdf(key, form);
  for (const [key, work] of pdfs) {
    add('pdfNote', key, work, { file: splitScopedKey(key).targetId, pageId: null, work });
  }
  // What stands in a field and what is on its way from it are one message to the user.
  const prompts = new Map<string, { place: PromptPlace; name: string; work: object[] }>();
  for (const [key, draft] of promptDrafts) {
    if (!draft.text.trim() && draft.pictures.length === 0) continue;
    prompts.set(key, { place: draft.place, name: draft.name, work: [draft] });
  }
  for (const [key, line] of outgoingLines) {
    const waiting = line.messages.slice(line.isFirstTaken ? 1 : 0);
    if (waiting.length === 0) continue;
    const typed = prompts.get(key)?.work ?? [];
    prompts.set(key, { place: line.place, name: line.name, work: [...typed, ...waiting] });
  }
  for (const [key, { place, name, work }] of prompts) {
    const kind =
      place.of === 'remoteTerminal'
        ? 'terminalCommand'
        : place.of === 'start' || place.of === 'remoteStart' || place.of === 'paneChat'
          ? 'newPrompt'
          : 'prompt';
    add(kind, key, work, {
      pageId: null,
      name,
      threadId: 'threadId' in place ? place.threadId : undefined,
      project:
        place.of === 'start' || place.of === 'remoteStart' ? place.project : undefined,
      work,
    });
  }
  for (const [vaultPath, draft] of newTaskDrafts) {
    if (!draft.text.trim()) continue;
    add('task', scopedKey(vaultPath, ''), draft, { pageId: null });
  }
  return found;
}

/** The drafts the user said may go, as they were then: one that changed since is not among them. */
let letGo = new WeakSet<object>();

/** The unsaved drafts the user has not let go of. */
export function draftsToAskAbout(): UnsavedDraft[] {
  return unsavedDrafts().filter(({ work }) => !work.every((draft) => letGo.has(draft)));
}

/**
 * The user lets all of it go with the window. It stays where it is until the window ends, which
 * another window may still call off (`keepDraftsAgain`).
 */
export function letGoOfDrafts(): void {
  for (const { work } of unsavedDrafts()) work.forEach((draft) => letGo.add(draft));
}

/** The window stays after all: the next one who would end it asks anew. */
export function keepDraftsAgain(): void {
  letGo = new WeakSet();
}
