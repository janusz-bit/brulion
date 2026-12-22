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
  elements: DrawingElementDto[];
  elementsJson: string;
  paper: InkPaper;
  paperSpacing: number;
  backdropKey: string;
  /** `null` on an unsaved blank board whose backing still follows the app theme. */
  darkBacking: boolean | null;
}

export interface DrawingBoardSessionDraft {
  vaultPath: string;
  activeDrawingPath: string | null;
  insertTargetPageId: string | null;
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

const NEW_DRAWING_KEY = '__new__';

const commentDrafts = new Map<string, PageCommentDraft>();
const pdfNoteCardDrafts = new Map<string, PdfNoteCardDraft>();
const pdfCiteDrafts = new Map<string, string>();
const pdfAttachmentDrafts = new Map<string, PdfAttachmentAnnotationDraft>();
const drawingBoardDrafts = new Map<string, DrawingBoardSessionDraft>();
const lastInterruptedDrawingKeyByVault = new Map<string, string>();

function scopedKey(vaultPath: string | null | undefined, targetId: string): string {
  return `${vaultPath ?? ''}\u0000${targetId}`;
}

function drawingTargetKey(activeDrawingPath: string | null | undefined): string {
  return activeDrawingPath && activeDrawingPath.length > 0 ? activeDrawingPath : NEW_DRAWING_KEY;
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
  commentDrafts.set(key, draft);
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

// ---- PDF sticky-note card (`PdfViewer`) ---------------------------------------------------------

export function getPdfNoteCardDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
): PdfNoteCardDraft | null {
  if (!filePath) return null;
  return pdfNoteCardDrafts.get(scopedKey(vaultPath, filePath)) ?? null;
}

export function setPdfNoteCardDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
  draft: PdfNoteCardDraft | null,
): void {
  if (!filePath) return;
  const key = scopedKey(vaultPath, filePath);
  if (!draft || draft.text.trim().length === 0) {
    pdfNoteCardDrafts.delete(key);
    return;
  }
  pdfNoteCardDrafts.set(key, draft);
}

export function clearPdfNoteCardDraft(
  vaultPath: string | null | undefined,
  filePath: string | null | undefined,
): void {
  if (!filePath) return;
  pdfNoteCardDrafts.delete(scopedKey(vaultPath, filePath));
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

// ---- Drawing board involuntary-close session drafts ---------------------------------------------

export function getDrawingBoardDraft(
  vaultPath: string | null | undefined,
  activeDrawingPath: string | null | undefined,
): DrawingBoardSessionDraft | null {
  const key = scopedKey(vaultPath, drawingTargetKey(activeDrawingPath));
  return drawingBoardDrafts.get(key) ?? null;
}

export function getLastInterruptedDrawingDraft(
  vaultPath: string | null | undefined,
): DrawingBoardSessionDraft | null {
  const vault = vaultPath ?? '';
  const targetKey = lastInterruptedDrawingKeyByVault.get(vault);
  if (!targetKey) return null;
  return drawingBoardDrafts.get(scopedKey(vault, targetKey)) ?? null;
}

export function saveDrawingBoardDraft(
  vaultPath: string | null | undefined,
  activeDrawingPath: string | null | undefined,
  draft: DrawingBoardSessionDraft,
): void {
  const vault = vaultPath ?? '';
  const targetKey = drawingTargetKey(activeDrawingPath);
  drawingBoardDrafts.set(scopedKey(vault, targetKey), draft);
  lastInterruptedDrawingKeyByVault.set(vault, targetKey);
}

export function clearDrawingBoardDraft(
  vaultPath: string | null | undefined,
  activeDrawingPath: string | null | undefined,
): void {
  const vault = vaultPath ?? '';
  const targetKey = drawingTargetKey(activeDrawingPath);
  drawingBoardDrafts.delete(scopedKey(vault, targetKey));
  if (lastInterruptedDrawingKeyByVault.get(vault) === targetKey) {
    lastInterruptedDrawingKeyByVault.delete(vault);
  }
}

export function clearAllSessionDrafts(): void {
  commentDrafts.clear();
  pdfNoteCardDrafts.clear();
  pdfCiteDrafts.clear();
  pdfAttachmentDrafts.clear();
  drawingBoardDrafts.clear();
  lastInterruptedDrawingKeyByVault.clear();
}
