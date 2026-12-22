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
  /** Immutable unique ID assigned when the board opened (`drawingDraftId` in `appStore`). */
  draftId: string;
  savedAtMs: number;
  vaultPath: string;
  /** Path the board was opened for (`null` when opened as a new drawing). */
  activeDrawingPath: string | null;
  /**
   * Path on disk matching `baseline` (`activeDrawingPath` on open, or `res.path` once a new
   * drawing has been saved at least once). `null` only before any disk read or save.
   */
  diskPath: string | null;
  insertTargetPageId: string | null;
  /**
   * True only when saving this draft would really put it into a note whose encrypted content was
   * unlocked while the draft was edited (`insertIntoNote && insertTargetPageId !== null`, R4/R5).
   */
  targetEncrypted: boolean;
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
  /** Baseline normalized as written to / read from `diskPath`, for exact disk-change checks. */
  diskBaseline: DrawingBaselineSnapshot | null;
  textDraft: string;
  zoom: number;
  pan: { x: number; y: number };
}

export interface ActiveDrawingDraftSecurity {
  insertTargetPageId: string | null;
  targetEncrypted: boolean;
}

const PDF_ANCHOR_TOLERANCE = 0.03;

const commentDrafts = new Map<string, PageCommentDraft>();
const pdfNoteCardDrafts = new Map<string, PdfNoteCardDraft[]>();
const pdfCiteDrafts = new Map<string, string>();
const pdfAttachmentDrafts = new Map<string, PdfAttachmentAnnotationDraft>();
const drawingBoardDrafts = new Map<string, DrawingBoardSessionDraft>();
const activeDrawingSecurity = new Map<string, ActiveDrawingDraftSecurity>();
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

// ---- Drawing board draft-ID lifecycle (N1, N3, R1–R4, Later #1 & #2) ----------------------------

export function allocateDrawingDraftId(): string {
  drawingDraftSeq += 1;
  return `drawing-draft-${drawingDraftSeq}`;
}

export function setActiveDrawingDraftSecurity(
  vaultPath: string | null | undefined,
  draftId: string | null | undefined,
  security: ActiveDrawingDraftSecurity | null,
): void {
  if (!draftId) return;
  const key = scopedKey(vaultPath, draftId);
  if (!security) {
    activeDrawingSecurity.delete(key);
    return;
  }
  activeDrawingSecurity.set(key, security);
}

export function getActiveDrawingDraftSecurity(
  vaultPath: string | null | undefined,
  draftId: string | null | undefined,
): ActiveDrawingDraftSecurity | null {
  if (!draftId) return null;
  return activeDrawingSecurity.get(scopedKey(vaultPath, draftId)) ?? null;
}

export function getDrawingBoardDraft(
  vaultPath: string | null | undefined,
  draftId: string | null | undefined,
): DrawingBoardSessionDraft | null {
  if (!draftId) return null;
  return drawingBoardDrafts.get(scopedKey(vaultPath, draftId)) ?? null;
}

export function findMatchingDrawingBoardDraft(
  vaultPath: string | null | undefined,
  activeDrawingPath: string | null | undefined,
  insertTargetPageId: string | null | undefined,
): DrawingBoardSessionDraft | null {
  const path = activeDrawingPath && activeDrawingPath.length > 0 ? activeDrawingPath : null;
  const targetPage =
    insertTargetPageId && insertTargetPageId.length > 0 ? insertTargetPageId : null;
  if (!path && !targetPage) return null;

  const all = listDrawingBoardDrafts(vaultPath);
  for (const draft of all) {
    if (path) {
      if (draft.activeDrawingPath === path || draft.diskPath === path) {
        return draft;
      }
    } else if (draft.activeDrawingPath === null && draft.insertTargetPageId === targetPage) {
      return draft;
    }
  }
  return null;
}

export function listDrawingBoardDrafts(
  vaultPath: string | null | undefined,
  excludeDraftId?: string | null,
): DrawingBoardSessionDraft[] {
  const vault = vaultPath ?? '';
  const items: DrawingBoardSessionDraft[] = [];
  for (const [fullKey, draft] of drawingBoardDrafts.entries()) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault) continue;
    if (excludeDraftId && draft.draftId === excludeDraftId) continue;
    items.push(draft);
  }
  items.sort((a, b) => b.savedAtMs - a.savedAtMs);
  return items;
}

export function putAsideDrawingBoardDraft(
  vaultPath: string | null | undefined,
  draft: Omit<DrawingBoardSessionDraft, 'savedAtMs'> & { savedAtMs?: number },
): void {
  const vault = vaultPath ?? '';
  const key = scopedKey(vault, draft.draftId);
  const prev = drawingBoardDrafts.get(key);
  drawingBoardDrafts.set(key, {
    ...draft,
    vaultPath: vault,
    targetEncrypted: Boolean(draft.targetEncrypted && draft.insertIntoNote && draft.insertTargetPageId),
    savedAtMs: draft.savedAtMs ?? prev?.savedAtMs ?? Date.now(),
  });
}

export function clearDrawingBoardDraft(
  vaultPath: string | null | undefined,
  draftId: string | null | undefined,
): void {
  if (!draftId) return;
  const key = scopedKey(vaultPath, draftId);
  drawingBoardDrafts.delete(key);
  activeDrawingSecurity.delete(key);
}

export function renameDrawingBoardDraftTarget(
  vaultPath: string | null | undefined,
  fromPageId: string,
  toPageId: string,
): void {
  if (!fromPageId || !toPageId || fromPageId === toPageId) return;
  const vault = vaultPath ?? '';
  for (const [fullKey, draft] of drawingBoardDrafts.entries()) {
    if (splitScopedKey(fullKey).vaultPath !== vault) continue;
    if (draft.insertTargetPageId === fromPageId) {
      drawingBoardDrafts.set(fullKey, { ...draft, insertTargetPageId: toPageId });
    }
  }
  for (const [fullKey, sec] of activeDrawingSecurity.entries()) {
    if (splitScopedKey(fullKey).vaultPath !== vault) continue;
    if (sec.insertTargetPageId === fromPageId) {
      activeDrawingSecurity.set(fullKey, { ...sec, insertTargetPageId: toPageId });
    }
  }
}

// ---- Privacy scrubbing at note or vault lock (N3, R4, R5) ---------------------------------------

export function scrubLockedSessionDrafts(
  vaultPath: string | null | undefined,
  options: {
    entireVault?: boolean;
    /** True when `pageId` was just locked by this lock transition. */
    locksTargetPage: (pageId: string) => boolean;
  },
): void {
  const vault = vaultPath ?? '';

  for (const [fullKey, draft] of Array.from(commentDrafts.entries())) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault) continue;
    if (
      options.entireVault ||
      (Boolean(draft.touchedUnlockedSecret) && options.locksTargetPage(parsed.targetId))
    ) {
      commentDrafts.delete(fullKey);
    }
  }

  for (const [fullKey, draft] of Array.from(drawingBoardDrafts.entries())) {
    const parsed = splitScopedKey(fullKey);
    if (parsed.vaultPath !== vault) continue;
    const wouldInsertIntoLockedNote =
      Boolean(draft.targetEncrypted) &&
      draft.insertIntoNote &&
      draft.insertTargetPageId !== null &&
      options.locksTargetPage(draft.insertTargetPageId);
    if (options.entireVault || wouldInsertIntoLockedNote) {
      drawingBoardDrafts.delete(fullKey);
    }
  }

  if (options.entireVault) {
    for (const map of [pdfNoteCardDrafts, pdfCiteDrafts, pdfAttachmentDrafts, activeDrawingSecurity]) {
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
  activeDrawingSecurity.clear();
  drawingDraftSeq = 0;
}
