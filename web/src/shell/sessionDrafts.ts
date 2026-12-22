import type { DrawingElementDto } from '@/rpc';
import type { InkBackdrop, InkPaper } from '@/views/m10a/ink/InkControls';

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
  /** True when the note is encrypted or had inline encrypted spans when the draft was written. */
  hasEncryptedContent?: boolean;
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

export interface DrawingBoardSessionDraft {
  stashKey: string;
  savedAtMs: number;
  vaultPath: string;
  activeDrawingPath: string | null;
  insertTargetPageId: string | null;
  targetEncrypted?: boolean;
  insertIntoNote: boolean;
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
  baseline: DrawingBaselineSnapshot;
  textDraft: string;
  zoom: number;
  pan: { x: number; y: number };
}

const PDF_ANCHOR_TOLERANCE = 0.03;

const commentDrafts = new Map<string, PageCommentDraft>();
const pdfNoteCardDrafts = new Map<string, PdfNoteCardDraft[]>();
const pdfCiteDrafts = new Map<string, string>();
const pdfAttachmentDrafts = new Map<string, PdfAttachmentAnnotationDraft>();
const drawingBoardDrafts = new Map<string, DrawingBoardSessionDraft>();
let looseStashCounter = 0;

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

// ---- Fast reference-first drawing scene equality (N7 & Later #2) --------------------------------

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
    hasEncryptedContent: Boolean(draft.hasEncryptedContent || prev?.hasEncryptedContent),
  });
}

export function clearPageCommentDraft(
  vaultPath: string | null | undefined,
  pageId: string | null | undefined,
): void {
  if (!pageId) return;
  commentDrafts.delete(scopedKey(vaultPath, pageId));
}

export function renamePageCommentDraft(
  vaultPath: string | null | undefined,
  fromPageId: string,
  toPageId: string,
): void {
  if (!fromPageId || !toPageId || fromPageId === toPageId) return;
  const fromKey = scopedKey(vaultPath, fromPageId);
  const existing = commentDrafts.get(fromKey);
  if (!existing) return;
  commentDrafts.delete(fromKey);
  commentDrafts.set(scopedKey(vaultPath, toPageId), existing);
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
  return pdfCiteDrafts.get(scopedKey(vaultPath, filePath)) ?? '';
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
  pdfCiteDrafts.set(key, text);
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

// ---- Drawing board involuntary-close session stashes (N1, N3, Later #2) -------------------------

export function naturalDrawingStashKey(
  activeDrawingPath: string | null | undefined,
  insertTargetPageId: string | null | undefined,
): string | null {
  if (activeDrawingPath && activeDrawingPath.length > 0) {
    return `path:${activeDrawingPath}`;
  }
  if (insertTargetPageId && insertTargetPageId.length > 0) {
    return `note:${insertTargetPageId}`;
  }
  return null;
}

export function allocateLooseDrawingStashKey(): string {
  looseStashCounter += 1;
  return `loose:${looseStashCounter}`;
}

export function getDrawingBoardDraftByKey(
  vaultPath: string | null | undefined,
  stashKey: string | null | undefined,
): DrawingBoardSessionDraft | null {
  if (!stashKey) return null;
  return drawingBoardDrafts.get(scopedKey(vaultPath, stashKey)) ?? null;
}

export function getMatchingDrawingBoardDraft(
  vaultPath: string | null | undefined,
  activeDrawingPath: string | null | undefined,
  insertTargetPageId: string | null | undefined,
  requestedStashKey?: string | null,
): DrawingBoardSessionDraft | null {
  if (requestedStashKey) {
    return getDrawingBoardDraftByKey(vaultPath, requestedStashKey);
  }
  const slot = naturalDrawingStashKey(activeDrawingPath, insertTargetPageId);
  if (!slot) return null;
  return drawingBoardDrafts.get(scopedKey(vaultPath, slot)) ?? null;
}

export function listDrawingBoardDrafts(
  vaultPath: string | null | undefined,
  excludeStashKey?: string | null,
): DrawingBoardSessionDraft[] {
  const vault = vaultPath ?? '';
  const items: DrawingBoardSessionDraft[] = [];
  for (const [fullKey, draft] of drawingBoardDrafts.entries()) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault) continue;
    if (excludeStashKey && draft.stashKey === excludeStashKey) continue;
    items.push(draft);
  }
  items.sort((a, b) => b.savedAtMs - a.savedAtMs);
  return items;
}

export function saveDrawingBoardDraft(
  vaultPath: string | null | undefined,
  draft: Omit<DrawingBoardSessionDraft, 'stashKey' | 'savedAtMs'> & {
    stashKey?: string | null;
    savedAtMs?: number;
  },
): string {
  const vault = vaultPath ?? '';
  const natural = naturalDrawingStashKey(draft.activeDrawingPath, draft.insertTargetPageId);
  let chosenKey = draft.stashKey && draft.stashKey.length > 0 ? draft.stashKey : natural;
  if (!chosenKey) {
    chosenKey = allocateLooseDrawingStashKey();
  } else if (!draft.stashKey && drawingBoardDrafts.has(scopedKey(vault, chosenKey))) {
    // Another stash already occupies this slot (e.g. a fresh board was opened on the same note):
    // allocate a distinct key so the earlier stash is never overwritten silently.
    looseStashCounter += 1;
    chosenKey = `${chosenKey}#${looseStashCounter}`;
  }
  const stored: DrawingBoardSessionDraft = {
    ...draft,
    vaultPath: vault,
    stashKey: chosenKey,
    savedAtMs: draft.savedAtMs ?? Date.now(),
  };
  drawingBoardDrafts.set(scopedKey(vault, chosenKey), stored);
  return chosenKey;
}

export function clearDrawingBoardDraft(
  vaultPath: string | null | undefined,
  stashKey: string | null | undefined,
): void {
  if (!stashKey) return;
  drawingBoardDrafts.delete(scopedKey(vaultPath, stashKey));
}

export function renameDrawingBoardDraftTarget(
  vaultPath: string | null | undefined,
  fromPageId: string,
  toPageId: string,
): void {
  if (!fromPageId || !toPageId || fromPageId === toPageId) return;
  const vault = vaultPath ?? '';
  const updates: Array<[string, string, DrawingBoardSessionDraft]> = [];
  for (const [fullKey, draft] of drawingBoardDrafts.entries()) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault || draft.insertTargetPageId !== fromPageId) continue;
    const nextStashKey =
      draft.stashKey === `note:${fromPageId}` ? `note:${toPageId}` : draft.stashKey;
    updates.push([
      fullKey,
      scopedKey(vault, nextStashKey),
      { ...draft, stashKey: nextStashKey, insertTargetPageId: toPageId },
    ]);
  }
  for (const [oldKey, newKey, updated] of updates) {
    drawingBoardDrafts.delete(oldKey);
    drawingBoardDrafts.set(newKey, updated);
  }
}

// ---- Privacy scrubbing at note or vault lock (N3) -----------------------------------------------

export function scrubLockedSessionDrafts(
  vaultPath: string | null | undefined,
  options: {
    entireVault?: boolean;
    isPageLocked: (pageId: string, recordedEncrypted: boolean) => boolean;
  },
): void {
  const vault = vaultPath ?? '';

  for (const [fullKey, draft] of Array.from(commentDrafts.entries())) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault) continue;
    if (options.entireVault || options.isPageLocked(parsed.targetId, Boolean(draft.hasEncryptedContent))) {
      commentDrafts.delete(fullKey);
    }
  }

  for (const [fullKey, draft] of Array.from(drawingBoardDrafts.entries())) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault) continue;
    const targetLocked =
      draft.insertTargetPageId !== null
        ? options.isPageLocked(draft.insertTargetPageId, Boolean(draft.targetEncrypted))
        : Boolean(draft.targetEncrypted);
    if (options.entireVault || targetLocked) {
      drawingBoardDrafts.delete(fullKey);
    }
  }

  if (options.entireVault) {
    for (const map of [pdfNoteCardDrafts, pdfCiteDrafts, pdfAttachmentDrafts]) {
      for (const fullKey of Array.from(map.keys())) {
        if (splitScopedKey(fullKey).vaultPath === vault) {
          map.delete(fullKey);
        }
      }
    }
  }
}

export function clearAllSessionDrafts(): void {
  commentDrafts.clear();
  pdfNoteCardDrafts.clear();
  pdfCiteDrafts.clear();
  pdfAttachmentDrafts.clear();
  drawingBoardDrafts.clear();
  looseStashCounter = 0;
}
