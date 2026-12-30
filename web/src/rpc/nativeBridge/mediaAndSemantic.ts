import { loadBrowserParity } from '../browserClient';
import { isTauriRuntime } from '../transports/tauri';
import { getGlobalWasmBridge, isWasmRuntime } from '../transports/wasm';
import { bytesToBase64 } from '../wasmVaultAssets';
import type { LocalModelProgressDto } from './aiAndSpeech';
import {
  extractNativeErrorMessage,
  invoke,
  MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
  normalizeDialogExtensions,
} from './internal';
import type { PickImportFileOptions } from './runtime';

// Wave 12C: PDF Outline & Annotations, Media #t= & Transcripts, Web Picture Download,
// Document Scan to PDF & Local Hybrid Semantic Search DTOs
export interface PdfOutlineEntryDto {
  title: string;
  level: number;
  page: number;
  top: number;
}

export interface PdfAnnotationDto {
  page: number;
  index: number;
  kind: string;
  text: string;
  author: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface PdfInspectResultDto {
  path: string;
  sizeBytes: number;
  outline: PdfOutlineEntryDto[];
  annotations: PdfAnnotationDto[];
}

export interface PdfAddAnnotationOptions {
  relativePath: string;
  page: number;
  text: string;
  author?: string;
}

export interface PdfAddAnnotationResultDto {
  ok: boolean;
  annotationsCount: number;
  error?: string;
}

export type MediaAssetKind = 'audio' | 'video' | 'other';

export interface MediaInspectResultDto {
  path: string;
  kind: MediaAssetKind;
  startSeconds?: number;
  endSeconds?: number;
  formattedTime: string;
  markdownSnippet: string;
  existingTranscript?: string;
}

export interface MediaSaveTranscriptOptions {
  relativePath: string;
  pageId: string;
  transcriptText: string;
  timestampSeconds?: number;
}

export interface MediaSaveTranscriptResultDto {
  ok: boolean;
  pageId: string;
  error?: string;
}

export interface WebPictureDownloadOptions {
  url: string;
  targetName?: string;
  insertIntoPageId?: string;
}

export interface WebPictureDownloadResultDto {
  ok: boolean;
  savedPath: string;
  sizeBytes: number;
  mimeType: string;
  markdownEmbed: string;
  error?: string;
}

export interface DocScanToPdfOptions {
  sourceImagePaths: string[];
  outputName?: string;
  insertIntoPageId?: string;
}

export interface DocScanToPdfResultDto {
  ok: boolean;
  savedPath: string;
  pageCount: number;
  sizeBytes: number;
  markdownEmbed: string;
  error?: string;
}

export interface SemanticStatusDto {
  indexedNotes: number;
  indexedChunks: number;
  lastIndexedAt?: string;
  vectorDim: number;
  available: boolean;
  engine?: 'llama-gguf-e5' | 'openai-embeddings' | 'local-fallback' | string;
  modelId?: string;
  calibrated?: boolean;
  modelDownloaded?: boolean;
  runtimeAvailable?: boolean;
  downloadStatus?: string;
  downloadPercent?: number;
  modelBytes?: number;
  receivedBytes?: number;
}

export interface SemanticReindexResultDto {
  ok: boolean;
  indexedNotes: number;
  indexedChunks: number;
  elapsedMs: number;
  error?: string;
}

export interface SemanticHitDto {
  pageId: string;
  path: string;
  title: string;
  snippet: string;
  score: number;
  semanticScore: number;
  lexicalScore: number;
}

export interface SemanticSearchResultDto {
  query: string;
  hits: SemanticHitDto[];
  indexedChunks: number;
  error?: string;
}

export const DEFAULT_SEMANTIC_STATUS: SemanticStatusDto = {
  indexedNotes: 0,
  indexedChunks: 0,
  vectorDim: 0,
  available: false,
};

export async function pickScanImageFiles(
  options?: PickImportFileOptions,
): Promise<string[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const normalizedExts = normalizeDialogExtensions(options?.extensions ?? ['jpg', 'jpeg']);
  const dialogOptions: {
    directory: false;
    multiple: true;
    defaultPath?: string;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: true,
  };
  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (normalizedExts.length > 0) {
    dialogOptions.filters = [
      {
        name: options?.filterName?.trim() || 'JPEG images',
        extensions: normalizedExts,
      },
    ];
  }
  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? [trimmed] : [];
    }
    if (Array.isArray(selected)) {
      return selected
        .filter((entry): entry is string => typeof entry === 'string')
        .map((entry) => entry.trim())
        .filter((entry) => entry.length > 0);
    }
    return [];
  } catch {
    return [];
  }
}

export async function pdfInspect(relativePath: string): Promise<PdfInspectResultDto | null> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      const trimmedPath = relativePath.trim();
      return trimmedPath ? (await loadBrowserParity()).browserPdfInspect(trimmedPath) : null;
    }
    return null;
  }
  const trimmed = relativePath.trim();
  if (!trimmed) {
    return null;
  }
  try {
    const res = await invoke<Partial<PdfInspectResultDto>>('pdf_inspect', {
      relativePath: trimmed,
    });
    const outline: PdfOutlineEntryDto[] = Array.isArray(res?.outline)
      ? res.outline
          .filter((item): item is PdfOutlineEntryDto => Boolean(item && typeof item.title === 'string'))
          .map((item) => ({
            title: item.title,
            level: typeof item.level === 'number' ? item.level : 0,
            page: typeof item.page === 'number' ? item.page : 0,
            top: typeof item.top === 'number' ? item.top : -1,
          }))
      : [];
    const annotations: PdfAnnotationDto[] = Array.isArray(res?.annotations)
      ? res.annotations
          .filter((item): item is PdfAnnotationDto => Boolean(item && typeof item.kind === 'string'))
          .map((item) => ({
            page: typeof item.page === 'number' ? item.page : 1,
            index: typeof item.index === 'number' ? item.index : 0,
            kind: item.kind,
            text: typeof item.text === 'string' ? item.text : '',
            author: typeof item.author === 'string' ? item.author : '',
            left: typeof item.left === 'number' ? item.left : 0,
            top: typeof item.top === 'number' ? item.top : 0,
            width: typeof item.width === 'number' ? item.width : 0,
            height: typeof item.height === 'number' ? item.height : 0,
          }))
      : [];
    return {
      path: typeof res?.path === 'string' ? res.path : trimmed,
      sizeBytes: typeof res?.sizeBytes === 'number' ? res.sizeBytes : 0,
      outline,
      annotations,
    };
  } catch {
    return null;
  }
}

export async function pdfAddAnnotation(
  options: PdfAddAnnotationOptions,
): Promise<PdfAddAnnotationResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserPdfAddAnnotation(options);
    }
    return { ok: false, annotationsCount: 0, error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG };
  }
  try {
    const args: Record<string, unknown> = {
      relativePath: options.relativePath.trim(),
      page: Math.max(1, Math.floor(options.page)),
      text: options.text,
    };
    if (typeof options.author === 'string' && options.author.trim().length > 0) {
      args.author = options.author.trim();
    }
    const res = await invoke<Partial<PdfAddAnnotationResultDto>>('pdf_add_annotation', args);
    return {
      ok: Boolean(res?.ok),
      annotationsCount: typeof res?.annotationsCount === 'number' ? res.annotationsCount : 0,
    };
  } catch (err) {
    return {
      ok: false,
      annotationsCount: 0,
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function mediaInspect(
  relativePath: string,
  fragment?: string,
): Promise<MediaInspectResultDto | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  const trimmed = relativePath.trim();
  if (!trimmed) {
    return null;
  }
  try {
    const args: Record<string, unknown> = { relativePath: trimmed };
    if (typeof fragment === 'string' && fragment.trim().length > 0) {
      args.fragment = fragment.trim();
    }
    const res = await invoke<Partial<MediaInspectResultDto>>('media_inspect', args);
    const kind: MediaAssetKind =
      res?.kind === 'audio' || res?.kind === 'video' ? res.kind : 'other';
    return {
      path: typeof res?.path === 'string' ? res.path : trimmed,
      kind,
      ...(typeof res?.startSeconds === 'number' ? { startSeconds: res.startSeconds } : {}),
      ...(typeof res?.endSeconds === 'number' ? { endSeconds: res.endSeconds } : {}),
      formattedTime: typeof res?.formattedTime === 'string' ? res.formattedTime : '0:00',
      markdownSnippet:
        typeof res?.markdownSnippet === 'string' ? res.markdownSnippet : `![[${trimmed}]]`,
      ...(typeof res?.existingTranscript === 'string' && res.existingTranscript.length > 0
        ? { existingTranscript: res.existingTranscript }
        : {}),
    };
  } catch {
    return null;
  }
}

export async function mediaSaveTranscript(
  options: MediaSaveTranscriptOptions,
): Promise<MediaSaveTranscriptResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, pageId: options.pageId, error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG };
  }
  try {
    const args: Record<string, unknown> = {
      relativePath: options.relativePath.trim(),
      pageId: options.pageId.trim(),
      transcriptText: options.transcriptText,
    };
    if (
      typeof options.timestampSeconds === 'number' &&
      Number.isFinite(options.timestampSeconds) &&
      options.timestampSeconds >= 0
    ) {
      args.timestampSeconds = options.timestampSeconds;
    }
    const res = await invoke<Partial<MediaSaveTranscriptResultDto>>(
      'media_save_transcript',
      args,
    );
    return {
      ok: Boolean(res?.ok),
      pageId: typeof res?.pageId === 'string' ? res.pageId : options.pageId,
    };
  } catch (err) {
    return {
      ok: false,
      pageId: options.pageId,
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function webpictureDownload(
  options: WebPictureDownloadOptions,
): Promise<WebPictureDownloadResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedPath: '',
      sizeBytes: 0,
      mimeType: '',
      markdownEmbed: '',
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = { url: options.url.trim() };
    if (typeof options.targetName === 'string' && options.targetName.trim().length > 0) {
      args.targetName = options.targetName.trim();
    }
    if (
      typeof options.insertIntoPageId === 'string' &&
      options.insertIntoPageId.trim().length > 0
    ) {
      args.insertIntoPageId = options.insertIntoPageId.trim();
    }
    const res = await invoke<Partial<WebPictureDownloadResultDto>>('webpicture_download', args);
    return {
      ok: Boolean(res?.ok),
      savedPath: typeof res?.savedPath === 'string' ? res.savedPath : '',
      sizeBytes: typeof res?.sizeBytes === 'number' ? res.sizeBytes : 0,
      mimeType: typeof res?.mimeType === 'string' ? res.mimeType : '',
      markdownEmbed: typeof res?.markdownEmbed === 'string' ? res.markdownEmbed : '',
    };
  } catch (err) {
    return {
      ok: false,
      savedPath: '',
      sizeBytes: 0,
      mimeType: '',
      markdownEmbed: '',
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function docscanToPdf(
  options: DocScanToPdfOptions,
): Promise<DocScanToPdfResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedPath: '',
      pageCount: 0,
      sizeBytes: 0,
      markdownEmbed: '',
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = {
      sourceImagePaths: options.sourceImagePaths
        .map((p) => p.trim())
        .filter((p) => p.length > 0),
    };
    if (typeof options.outputName === 'string' && options.outputName.trim().length > 0) {
      args.outputName = options.outputName.trim();
    }
    if (
      typeof options.insertIntoPageId === 'string' &&
      options.insertIntoPageId.trim().length > 0
    ) {
      args.insertIntoPageId = options.insertIntoPageId.trim();
    }
    const res = await invoke<Partial<DocScanToPdfResultDto>>('docscan_to_pdf', args);
    return {
      ok: Boolean(res?.ok),
      savedPath: typeof res?.savedPath === 'string' ? res.savedPath : '',
      pageCount: typeof res?.pageCount === 'number' ? res.pageCount : 0,
      sizeBytes: typeof res?.sizeBytes === 'number' ? res.sizeBytes : 0,
      markdownEmbed: typeof res?.markdownEmbed === 'string' ? res.markdownEmbed : '',
    };
  } catch (err) {
    return {
      ok: false,
      savedPath: '',
      pageCount: 0,
      sizeBytes: 0,
      markdownEmbed: '',
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function semanticStatus(): Promise<SemanticStatusDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSemanticStatus();
    }
    return { ...DEFAULT_SEMANTIC_STATUS };
  }
  try {
    const res = await invoke<Partial<SemanticStatusDto>>('semantic_status');
    return {
      indexedNotes: typeof res?.indexedNotes === 'number' ? res.indexedNotes : 0,
      indexedChunks: typeof res?.indexedChunks === 'number' ? res.indexedChunks : 0,
      ...(typeof res?.lastIndexedAt === 'string' && res.lastIndexedAt.length > 0
        ? { lastIndexedAt: res.lastIndexedAt }
        : {}),
      vectorDim: typeof res?.vectorDim === 'number' ? res.vectorDim : 0,
      available: res?.available !== false,
      ...(typeof res?.engine === 'string' ? { engine: res.engine } : {}),
      ...(typeof res?.modelId === 'string' ? { modelId: res.modelId } : {}),
      ...(typeof res?.calibrated === 'boolean' ? { calibrated: res.calibrated } : {}),
      ...(typeof res?.modelDownloaded === 'boolean'
        ? { modelDownloaded: res.modelDownloaded }
        : {}),
      ...(typeof res?.runtimeAvailable === 'boolean'
        ? { runtimeAvailable: res.runtimeAvailable }
        : {}),
      ...(typeof res?.downloadStatus === 'string' ? { downloadStatus: res.downloadStatus } : {}),
      ...(typeof res?.downloadPercent === 'number'
        ? { downloadPercent: res.downloadPercent }
        : {}),
      ...(typeof res?.modelBytes === 'number' ? { modelBytes: res.modelBytes } : {}),
      ...(typeof res?.receivedBytes === 'number' ? { receivedBytes: res.receivedBytes } : {}),
    };
  } catch {
    return { ...DEFAULT_SEMANTIC_STATUS };
  }
}

export async function semanticReindex(): Promise<SemanticReindexResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSemanticReindex();
    }
    return {
      ok: false,
      indexedNotes: 0,
      indexedChunks: 0,
      elapsedMs: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const res = await invoke<Partial<SemanticReindexResultDto>>('semantic_reindex');
    return {
      ok: Boolean(res?.ok),
      indexedNotes: typeof res?.indexedNotes === 'number' ? res.indexedNotes : 0,
      indexedChunks: typeof res?.indexedChunks === 'number' ? res.indexedChunks : 0,
      elapsedMs: typeof res?.elapsedMs === 'number' ? res.elapsedMs : 0,
    };
  } catch (err) {
    return {
      ok: false,
      indexedNotes: 0,
      indexedChunks: 0,
      elapsedMs: 0,
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function semanticSearch(
  query: string,
  limit?: number,
): Promise<SemanticSearchResultDto> {
  const trimmed = query.trim();
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSemanticSearch(trimmed, limit);
    }
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = { query: trimmed };
    if (typeof limit === 'number' && limit > 0) {
      args.limit = Math.floor(limit);
    }
    const res = await invoke<Partial<SemanticSearchResultDto>>('semantic_search', args);
    const hits: SemanticHitDto[] = Array.isArray(res?.hits)
      ? res.hits
          .filter((item): item is SemanticHitDto => Boolean(item && typeof item.pageId === 'string'))
          .map((item) => ({
            pageId: item.pageId,
            path: typeof item.path === 'string' ? item.path : item.pageId,
            title: typeof item.title === 'string' ? item.title : item.pageId,
            snippet: typeof item.snippet === 'string' ? item.snippet : '',
            score: typeof item.score === 'number' ? item.score : 0,
            semanticScore: typeof item.semanticScore === 'number' ? item.semanticScore : 0,
            lexicalScore: typeof item.lexicalScore === 'number' ? item.lexicalScore : 0,
          }))
      : [];
    return {
      query: typeof res?.query === 'string' ? res.query : trimmed,
      hits,
      indexedChunks: typeof res?.indexedChunks === 'number' ? res.indexedChunks : 0,
    };
  } catch (err) {
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
      error: extractNativeErrorMessage(err),
    };
  }
}

export interface SemanticModelInfoDto {
  id: string;
  name: string;
  label: string;
  fileName: string;
  bytes: number;
  receivedBytes: number;
  installed: boolean;
  status: string;
  percent: number;
  license: string;
  error?: string;
}

export interface SemanticModelsStatusDto {
  runtimeAvailable: boolean;
  runtimePath?: string;
  modelsDir: string;
  models: SemanticModelInfoDto[];
}

export async function semanticModelsStatus(): Promise<SemanticModelsStatusDto> {
  if (!isTauriRuntime()) {
    return { runtimeAvailable: false, modelsDir: '', models: [] };
  }
  try {
    const res = await invoke<Partial<SemanticModelsStatusDto>>('semantic_models_status');
    return {
      runtimeAvailable: Boolean(res?.runtimeAvailable),
      ...(typeof res?.runtimePath === 'string' ? { runtimePath: res.runtimePath } : {}),
      modelsDir: typeof res?.modelsDir === 'string' ? res.modelsDir : '',
      models: Array.isArray(res?.models) ? res.models : [],
    };
  } catch {
    return { runtimeAvailable: false, modelsDir: '', models: [] };
  }
}

export async function semanticModelDownload(modelId?: string): Promise<LocalModelProgressDto> {
  if (!isTauriRuntime()) {
    return {
      kind: 'semantic',
      modelId: modelId ?? 'multilingual-e5-small',
      status: 'error',
      receivedBytes: 0,
      totalBytes: 0,
      percent: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<LocalModelProgressDto>('semantic_model_download', modelId ? { modelId } : {});
}

export async function semanticModelPause(modelId?: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('semantic_model_pause', modelId ? { modelId } : {});
}

export async function semanticModelDelete(modelId?: string): Promise<SemanticModelsStatusDto> {
  if (!isTauriRuntime()) return { runtimeAvailable: false, modelsDir: '', models: [] };
  return invoke<SemanticModelsStatusDto>('semantic_model_delete', modelId ? { modelId } : {});
}

export interface NormalizedCornerDto {
  x: number;
  y: number;
}

export interface DocScanCornersDto {
  detected: boolean;
  corners: [NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto];
}

export interface DocScanProcessedPageDto {
  width: number;
  height: number;
  jpegDataUrl: string;
}

/** What a person set for a scanned page; what is left out is as the photo is. */
export interface DocScanPageOptions {
  /** Shares of the photo: top left, top right, bottom right, bottom left. */
  corners?: DocScanCornersDto['corners'];
  look?: 'original' | 'color' | 'document' | 'bw';
  /** Quarter turns clockwise. */
  rotationSteps?: number;
  brightness?: number;
  contrast?: number;
  /** The longest side of the result. */
  maxSide?: number;
}

export interface PdfTextSpanDto {
  text: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PdfRenderedPageDto {
  path: string;
  page: number;
  totalPages: number;
  width: number;
  height: number;
  imageDataUrl?: string | null;
  textSpans: PdfTextSpanDto[];
  plainText: string;
  outline: PdfOutlineEntryDto[];
  annotations: PdfAnnotationDto[];
}

export interface PdfSearchHitDto {
  page: number;
  index: number;
  snippet: string;
  matchStart: number;
  matchEnd: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PdfSearchResultDto {
  path: string;
  query: string;
  totalHits: number;
  hits: PdfSearchHitDto[];
}

function dataUrlBytes(dataUrl: string): Uint8Array {
  const binary = atob(dataUrl.slice(dataUrl.indexOf(',') + 1));
  // (A loop: `Uint8Array.from` with a function takes thirty times as long, a quarter of a second.)
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** The corners of the page on an upright photo. The browser has the same Rust code for it. */
export async function docscanDetectCorners(jpegDataUrl: string): Promise<DocScanCornersDto> {
  if (isTauriRuntime()) {
    return invoke<DocScanCornersDto>('docscan_detect_corners', { jpegDataUrl });
  }
  const bridge = getGlobalWasmBridge();
  if (bridge?.scanFindCorners) {
    return JSON.parse(bridge.scanFindCorners(dataUrlBytes(jpegDataUrl))) as DocScanCornersDto;
  }
  return {
    detected: false,
    corners: [
      { x: 0.06, y: 0.06 },
      { x: 0.94, y: 0.06 },
      { x: 0.94, y: 0.94 },
      { x: 0.06, y: 0.94 },
    ],
  };
}

/** A scanned page: straightened, in its look, turned. The thumbnail and the PDF are both made here. */
export async function docscanProcessPage(
  jpegDataUrl: string,
  options: DocScanPageOptions,
): Promise<{ jpegDataUrl: string }> {
  if (isTauriRuntime()) {
    return invoke<DocScanProcessedPageDto>('docscan_process_page', { jpegDataUrl, options });
  }
  const bridge = getGlobalWasmBridge();
  if (!bridge?.scanRenderPage) throw new Error(MEDIA_SEMANTIC_NATIVE_ONLY_MSG);
  const page = bridge.scanRenderPage(dataUrlBytes(jpegDataUrl), JSON.stringify(options));
  return { jpegDataUrl: `data:image/jpeg;base64,${bytesToBase64(page)}` };
}

/** The browser edition's PDF of the scanned pages, for a download. */
export async function docscanPagesPdf(jpegDataUrls: string[]): Promise<Uint8Array<ArrayBuffer>> {
  const bridge = getGlobalWasmBridge();
  if (!bridge?.scanPagesPdf) throw new Error(MEDIA_SEMANTIC_NATIVE_ONLY_MSG);
  return new Uint8Array(bridge.scanPagesPdf(jpegDataUrls.map(dataUrlBytes)));
}

export async function docscanSavePagesPdf(params: {
  jpegDataUrls: string[];
  outputName?: string;
  insertIntoPageId?: string;
}): Promise<DocScanToPdfResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedPath: '',
      pageCount: 0,
      sizeBytes: 0,
      markdownEmbed: '',
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<DocScanToPdfResultDto>('docscan_save_pages_pdf', params);
}

export async function pdfRenderPage(
  relativePath: string,
  page: number,
  scale = 1.25,
): Promise<PdfRenderedPageDto> {
  if (!isTauriRuntime()) {
    return {
      path: relativePath,
      page,
      totalPages: 0,
      width: 0,
      height: 0,
      imageDataUrl: null,
      textSpans: [],
      plainText: '',
      outline: [],
      annotations: [],
    };
  }
  return invoke<PdfRenderedPageDto>('pdf_render_page', { relativePath, page, scale });
}

export async function pdfSearchText(
  relativePath: string,
  query: string,
  caseSensitive = false,
): Promise<PdfSearchResultDto> {
  if (!isTauriRuntime()) {
    return {
      path: relativePath,
      query,
      totalHits: 0,
      hits: [],
    };
  }
  return invoke<PdfSearchResultDto>('pdf_search_text', { relativePath, query, caseSensitive });
}

export async function pdfAddVisualAnnotation(params: {
  relativePath: string;
  page: number;
  kind: 'highlight' | 'note';
  text: string;
  author?: string;
  left: number;
  top: number;
  width: number;
  height: number;
  color?: 'yellow' | 'green' | 'blue' | 'pink';
}): Promise<PdfAddAnnotationResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      annotationsCount: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<PdfAddAnnotationResultDto>('pdf_add_visual_annotation', params);
}
