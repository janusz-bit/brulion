import { loadBrowserParity } from '../browserClient';
import type { CsvImportOptionsDto, IoCsvAnalysisResult } from '../protocol';
import { isTauriRuntime } from '../transports/tauri';
import { isWasmRuntime } from '../transports/wasm';
import type { GitHostKind } from './githubSync';
import { invokeTyped } from './internal';

export interface ImporterCapabilityDto {
  id: string;
  name: string;
  description: string;
  extensions: string[];
  acceptsDirectory: boolean;
  acceptsFile: boolean;
}

export interface ExporterCapabilityDto {
  id: string;
  name: string;
  description: string;
  defaultExtension: string;
  producesDirectory: boolean;
}

export interface IoCapabilitiesDto {
  importers: ImporterCapabilityDto[];
  exporters: ExporterCapabilityDto[];
}

export interface ImportRunRequest {
  importerId: string;
  sourcePath: string;
  targetFolder?: string;
  dryRun?: boolean;
  csvOptions?: CsvImportOptionsDto;
  files?: Array<{ name: string; content: string }>;
  content?: string;
}

export interface ImportRunResult {
  importerId: string;
  dryRun?: boolean;
  importedPages: number;
  importedAssets: number;
  skipped: number;
  samplePaths?: string[];
  warnings: string[];
  targetFolder: string;
}

export interface AnalyzeCsvFileRequest {
  sourcePath: string;
  flavor?: 'generic' | 'airtable';
  options?: CsvImportOptionsDto;
}

export interface ExportRunRequest {
  exporterId: string;
  destinationPath: string;
  pageIds?: string[];
  paperSize?: 'a4' | 'letter' | 'legal' | 'a5';
  marginMm?: number;
  includeToc?: boolean;
  pageNumbers?: boolean;
  password?: string;
  passwordHint?: string;
}

export interface ExportRunResult {
  exporterId: string;
  filesWritten: number;
  totalBytes: number;
  outputPath: string;
  warnings: string[];
}

export type PublishScopeKind = 'vault' | 'page' | 'tag';

export interface PublishRequest {
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
}

export interface PublishPreviewResult {
  pageCount: number;
  assetCount: number;
  totalBytes: number;
  excludedCount: number;
  samplePaths: string[];
}

export interface PublishFolderRequest {
  destinationDir: string;
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
  password?: string;
  passwordHint?: string;
}

export interface PublishFolderResult {
  filesWritten: number;
  totalBytes: number;
  protected: boolean;
  outputPath: string;
  indexPath: string;
  excludedCount: number;
}

/**
 * Lists all real `brulion-io` importers (19 formats) and exporters (12 formats) from Tauri
 * (`io_list_capabilities`). Returns empty lists outside a Tauri runtime.
 */
export async function ioListCapabilities(): Promise<IoCapabilitiesDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserListIoCapabilities();
    }
    return { importers: [], exporters: [] };
  }

  try {
    const res = await invokeTyped('io_list_capabilities');
    const importers: ImporterCapabilityDto[] = Array.isArray(res?.importers)
      ? res.importers
          .filter((item): item is ImporterCapabilityDto => Boolean(item && typeof item.id === 'string'))
          .map((item) => ({
            id: item.id,
            name: typeof item.name === 'string' ? item.name : item.id,
            description: typeof item.description === 'string' ? item.description : '',
            extensions: Array.isArray(item.extensions)
              ? item.extensions.filter((e): e is string => typeof e === 'string')
              : [],
            acceptsDirectory: Boolean(item.acceptsDirectory),
            acceptsFile: item.acceptsFile !== false,
          }))
      : [];
    const exporters: ExporterCapabilityDto[] = Array.isArray(res?.exporters)
      ? res.exporters
          .filter((item): item is ExporterCapabilityDto => Boolean(item && typeof item.id === 'string'))
          .map((item) => ({
            id: item.id,
            name: typeof item.name === 'string' ? item.name : item.id,
            description: typeof item.description === 'string' ? item.description : '',
            defaultExtension: typeof item.defaultExtension === 'string' ? item.defaultExtension : '',
            producesDirectory: Boolean(item.producesDirectory),
          }))
      : [];
    return { importers, exporters };
  } catch {
    return { importers: [], exporters: [] };
  }
}

/**
 * Runs a real `brulion-io` import into the active vault (`io_run_import`).
 */
export async function ioRunImport(request: ImportRunRequest): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserRunImport(request);
    }
    throw new Error('Native import is available only in the desktop or Android app.');
  }

  const res = await invokeTyped('io_run_import', { request });
  return {
    importerId: typeof res?.importerId === 'string' ? res.importerId : request.importerId,
    ...(res?.dryRun !== undefined ? { dryRun: Boolean(res.dryRun) } : {}),
    importedPages: typeof res?.importedPages === 'number' ? res.importedPages : 0,
    importedAssets: typeof res?.importedAssets === 'number' ? res.importedAssets : 0,
    skipped: typeof res?.skipped === 'number' ? res.skipped : 0,
    ...(Array.isArray(res?.samplePaths)
      ? { samplePaths: res.samplePaths.filter((p): p is string => typeof p === 'string') }
      : {}),
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
    targetFolder: typeof res?.targetFolder === 'string' ? res.targetFolder : '',
  };
}

/**
 * Analyzes a CSV/TSV file or folder on OS disk (`io_analyze_csv_file`).
 */
export async function ioAnalyzeCsvFile(
  request: AnalyzeCsvFileRequest,
): Promise<IoCsvAnalysisResult> {
  if (!isTauriRuntime()) {
    throw new Error('Disk CSV analysis is available only in the desktop or Android app.');
  }
  const res = await invokeTyped('io_analyze_csv_file', { request });
  return {
    files: Array.isArray(res?.files) ? res.files : [],
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
  };
}

/**
 * Runs a real `brulion-io` export from the active vault to disk (`io_run_export`).
 */
export async function ioRunExport(request: ExportRunRequest): Promise<ExportRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserRunExport(request);
    }
    throw new Error('Native export is available only in the desktop or Android app.');
  }

  const res = await invokeTyped('io_run_export', { request });
  return {
    exporterId: typeof res?.exporterId === 'string' ? res.exporterId : request.exporterId,
    filesWritten: typeof res?.filesWritten === 'number' ? res.filesWritten : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    outputPath: typeof res?.outputPath === 'string' ? res.outputPath : request.destinationPath,
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
  };
}

/**
 * Runs a dry-run static site publish preview via `brulion-publish` (`publish_preview`).
 */
export async function publishPreview(request: PublishRequest): Promise<PublishPreviewResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserPublishPreview(request);
    }
    throw new Error('Static site publishing is available only in the desktop or Android app.');
  }

  const res = await invokeTyped('publish_preview', { request });
  return {
    pageCount: typeof res?.pageCount === 'number' ? res.pageCount : 0,
    assetCount: typeof res?.assetCount === 'number' ? res.assetCount : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    excludedCount: typeof res?.excludedCount === 'number' ? res.excludedCount : 0,
    samplePaths: Array.isArray(res?.samplePaths)
      ? res.samplePaths.filter((p): p is string => typeof p === 'string')
      : [],
  };
}

/**
 * Publishes a static HTML site (optionally password-protected with PBKDF2 + AES-256-GCM `BRL1`)
 * to a local folder (`publish_to_folder`).
 */
export async function publishToFolder(request: PublishFolderRequest): Promise<PublishFolderResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserPublishStaticSite(request);
    }
    throw new Error('Static site publishing is available only in the desktop or Android app.');
  }

  const res = await invokeTyped('publish_to_folder', { request });
  return {
    filesWritten: typeof res?.filesWritten === 'number' ? res.filesWritten : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    protected: Boolean(res?.protected),
    outputPath: typeof res?.outputPath === 'string' ? res.outputPath : request.destinationDir,
    indexPath: typeof res?.indexPath === 'string' ? res.indexPath : '',
    excludedCount: typeof res?.excludedCount === 'number' ? res.excludedCount : 0,
  };
}

// ---------------------------------------------------------------------------
// Milestone 4B: Remote Publish Targets, Cloud Importers & Web Clipper
// ---------------------------------------------------------------------------

export type SavedPublishTargetKind = 'local' | 'git' | 'webdav';

export interface PublishTargetDto {
  id: string;
  name: string;
  kind: SavedPublishTargetKind;
  hostKind: GitHostKind;
  apiBase: string;
  owner: string;
  repo: string;
  branch: string;
  subpath: string;
  hasToken: boolean;
  customUrl: string;
  davUrl: string;
  remotePath: string;
  username: string;
  hasPassword: boolean;
  nextcloudShare: boolean;
  hasSharePassword: boolean;
  shareExpiry: string;
  localPath: string;
  lastPublishedAt?: string | null;
  lastUrl?: string | null;
  lastShareUrl?: string | null;
  lastStatus: string;
  lastError?: string | null;
}

export interface PublishTargetSaveRequest {
  id?: string;
  name?: string;
  kind: SavedPublishTargetKind;
  hostKind?: GitHostKind;
  apiBase?: string;
  owner?: string;
  repo?: string;
  branch?: string;
  subpath?: string;
  token?: string;
  customUrl?: string;
  davUrl?: string;
  remotePath?: string;
  username?: string;
  password?: string;
  nextcloudShare?: boolean;
  sharePassword?: string;
  shareExpiry?: string;
  localPath?: string;
}

export interface PublishTargetTestResult {
  ok: boolean;
  message: string;
  isNextcloud: boolean;
}

export interface PublishTargetRunRequest {
  targetId: string;
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
  password?: string;
  passwordHint?: string;
  force?: boolean;
}

export interface PublishTargetRunResult {
  ok: boolean;
  targetId: string;
  url: string;
  shareUrl?: string;
  filesWritten: number;
  uploaded: number;
  updated: number;
  deleted: number;
  unchanged: number;
  conflicts: number;
  protected: boolean;
  excludedCount: number;
  warnings: string[];
  error?: string;
}

export interface MsAuthStartRequest {
  clientId: string;
  authority?: string;
  scope?: string;
}

export interface MsAuthStartResult {
  sessionId: string;
  userCode: string;
  verificationUri: string;
  expiresInSeconds: number;
  intervalSeconds: number;
}

export interface MsAuthPollResult {
  status: 'pending' | 'signed_in' | 'expired' | 'declined' | 'error';
  account?: string;
  message?: string;
  expiresInSeconds: number;
}

export interface CloudOneNoteNotebookDto {
  id: string;
  name: string;
}

export interface CloudVerifyResult {
  ok: boolean;
  message: string;
}

export interface CloudAirtableBaseDto {
  id: string;
  name: string;
}

export interface CloudAirtableTableDto {
  id: string;
  name: string;
  fields: number;
}

export interface ClipperBrowserStatusDto {
  id: string;
  name: string;
  family: string;
  detected: boolean;
  connected: boolean;
  manifestPath: string;
  programPath: string;
  error?: string;
}

export interface PersistedClipperConfig {
  destination: 'new-page' | 'journal' | 'heading';
  folder: string;
  heading: string;
  template: 'brulion' | 'obsidian' | 'joplin' | 'link';
  downloadImages: boolean;
  extraChromeIds: string[];
}

export interface ClipperStatusDto {
  supported: boolean;
  isNixOs: boolean;
  programPath: string;
  browsers: ClipperBrowserStatusDto[];
  config: PersistedClipperConfig;
}

export interface ClipperPreviewResult {
  ok: boolean;
  targetPath: string;
  title: string;
  markdown: string;
  warnings: string[];
}

export const DEFAULT_CLIPPER_CONFIG: PersistedClipperConfig = {
  destination: 'new-page',
  folder: 'Clippings',
  heading: '',
  template: 'brulion',
  downloadImages: true,
  extraChromeIds: [],
};

export async function publishListTargets(): Promise<PublishTargetDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const res = await invokeTyped('publish_list_targets');
    return Array.isArray(res) ? res : [];
  } catch {
    return [];
  }
}

export async function publishSaveTarget(
  request: PublishTargetSaveRequest,
): Promise<PublishTargetDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote publish targets require the desktop app.');
  }
  return invokeTyped('publish_save_target', { request });
}

export async function publishDeleteTarget(targetId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  return invokeTyped('publish_delete_target', { targetId });
}

export async function publishTestTarget(
  request: PublishTargetSaveRequest,
): Promise<PublishTargetTestResult> {
  if (!isTauriRuntime()) {
    return { ok: false, message: 'Remote targets require the desktop app.', isNextcloud: false };
  }
  return invokeTyped('publish_test_target', { request });
}

export async function publishRunTarget(
  request: PublishTargetRunRequest,
): Promise<PublishTargetRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Remote publish targets require the desktop app.');
  }
  return invokeTyped('publish_run_target', { request });
}

export async function publishUnpublishTarget(
  targetId: string,
  force?: boolean,
): Promise<PublishTargetRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Remote publish targets require the desktop app.');
  }
  return invokeTyped('publish_unpublish_target', {
    targetId,
    force: force ?? false,
  });
}

export async function cloudMsTodoStartAuth(
  request: MsAuthStartRequest,
): Promise<MsAuthStartResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud sign-in requires the desktop or Android app.');
  }
  return invokeTyped('cloud_mstodo_start_auth', { request });
}

export async function cloudMsTodoPollAuth(sessionId: string): Promise<MsAuthPollResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud sign-in requires the desktop or Android app.');
  }
  const raw = await invokeTyped('cloud_mstodo_poll_auth', { sessionId });
  const status: MsAuthPollResult['status'] =
    raw.status === 'pending' ||
    raw.status === 'signed_in' ||
    raw.status === 'declined' ||
    raw.status === 'expired'
      ? raw.status
      : 'error';
  return { ...raw, status };
}

export async function cloudMsTodoCancelAuth(sessionId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  try {
    return await invokeTyped('cloud_mstodo_cancel_auth', { sessionId });
  } catch {
    return false;
  }
}

export async function cloudMsTodoImport(request: {
  sessionId: string;
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invokeTyped('cloud_mstodo_import', { request });
}

export async function cloudOneNoteListNotebooks(
  sessionId: string,
): Promise<CloudOneNoteNotebookDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invokeTyped('cloud_onenote_list_notebooks', {
    sessionId,
  });
  return Array.isArray(res) ? res : [];
}

export async function cloudOneNoteImport(request: {
  sessionId: string;
  notebookIds: string[];
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invokeTyped('cloud_onenote_import', { request });
}

export async function cloudTodoistVerify(token: string): Promise<CloudVerifyResult> {
  if (!isTauriRuntime()) {
    return { ok: false, message: 'Cloud import requires the desktop or Android app.' };
  }
  return invokeTyped('cloud_todoist_verify', { request: { token } });
}

export async function cloudTodoistImport(request: {
  token: string;
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invokeTyped('cloud_todoist_import', { request });
}

export async function cloudAirtableListBases(token: string): Promise<CloudAirtableBaseDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invokeTyped('cloud_airtable_list_bases', {
    request: { token },
  });
  return Array.isArray(res) ? res : [];
}

export async function cloudAirtableListTables(
  token: string,
  baseId: string,
): Promise<CloudAirtableTableDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invokeTyped('cloud_airtable_list_tables', {
    request: { token, baseId },
  });
  return Array.isArray(res) ? res : [];
}

export async function cloudAirtableImport(request: {
  token: string;
  baseId: string;
  baseName?: string;
  tableIds?: string[];
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invokeTyped('cloud_airtable_import', { request });
}

function narrowClipperConfig(raw: {
  destination: string;
  extraChromeIds: string[];
  folder: string;
  heading: string;
  template: string;
  downloadImages: boolean;
}): PersistedClipperConfig {
  const destination: PersistedClipperConfig['destination'] =
    raw.destination === 'journal' || raw.destination === 'heading' ? raw.destination : 'new-page';
  const template: PersistedClipperConfig['template'] =
    raw.template === 'obsidian' || raw.template === 'joplin' || raw.template === 'link'
      ? raw.template
      : 'brulion';
  return { ...raw, destination, template };
}

function narrowClipperStatus(raw: {
  supported: boolean;
  isNixOs: boolean;
  programPath: string;
  browsers: ClipperStatusDto['browsers'];
  config: {
    destination: string;
    extraChromeIds: string[];
    folder: string;
    heading: string;
    template: string;
    downloadImages: boolean;
  };
}): ClipperStatusDto {
  return { ...raw, config: narrowClipperConfig(raw.config) };
}

export async function clipperGetStatus(): Promise<ClipperStatusDto> {
  if (!isTauriRuntime()) {
    return {
      supported: false,
      isNixOs: false,
      programPath: '',
      browsers: [],
      config: { ...DEFAULT_CLIPPER_CONFIG },
    };
  }
  return narrowClipperStatus(await invokeTyped('clipper_get_status'));
}

export async function clipperInstallHost(
  browsers: string[],
  extraChromeIds?: string[],
): Promise<ClipperStatusDto> {
  if (!isTauriRuntime()) {
    throw new Error('Web Clipper host installation requires the desktop app.');
  }
  return narrowClipperStatus(
    await invokeTyped('clipper_install_host', {
      request: { browsers, extraChromeIds },
    }),
  );
}

export async function clipperUninstallHost(browsers: string[]): Promise<ClipperStatusDto> {
  if (!isTauriRuntime()) {
    throw new Error('Web Clipper host removal requires the desktop app.');
  }
  return narrowClipperStatus(await invokeTyped('clipper_uninstall_host', { browsers }));
}

export async function clipperSaveConfig(
  config: PersistedClipperConfig,
): Promise<PersistedClipperConfig> {
  if (!isTauriRuntime()) {
    return config;
  }
  return narrowClipperConfig(await invokeTyped('clipper_save_config', { config }));
}

export async function clipperPreviewClip(request: {
  url: string;
  html?: string;
  title?: string;
  config?: PersistedClipperConfig;
}): Promise<ClipperPreviewResult> {
  if (!isTauriRuntime()) {
    throw new Error('Web Clipper test requires the desktop app.');
  }
  return invokeTyped('clipper_preview_clip', { request });
}
