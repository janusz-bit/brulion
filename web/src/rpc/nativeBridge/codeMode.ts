import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isTauriRuntime } from '../transports/tauri';
import { invokeTyped } from './internal';
import type { TauriCommandResult } from '../tauriCommands.generated';
import { openExternalUrl, safeUnlisten } from './runtime';

// Wave 12A: Real Code Mode, Git & Terminal DTOs
export interface CodeOkDto {
  ok: boolean;
}

export interface CodeProjectDto {
  id: string;
  name: string;
  rootPath: string;
  addedAt: string;
  isGitRepo: boolean;
  currentBranch: string;
  dirtyCount: number;
}

export interface GitFileEntryDto {
  path: string;
  oldPath: string;
  status: string;
  letter: string;
  stagedCode: string;
  unstagedCode: string;
}

export interface GitBranchDto {
  name: string;
  current: boolean;
  remote: boolean;
  upstream: string;
  ahead: number;
  behind: number;
  oid: string;
}

export interface GitWorktreeDto {
  path: string;
  branch: string;
  head: string;
  bare: boolean;
  detached: boolean;
  locked: boolean;
}

export interface GitCommitDto {
  oid: string;
  shortOid: string;
  authorName: string;
  authorEmail: string;
  authorTime: number;
  subject: string;
}

export interface GitStatusDto {
  isGitRepo: boolean;
  branch: string;
  detached: boolean;
  initial: boolean;
  upstream: string;
  ahead: number;
  behind: number;
  staged: GitFileEntryDto[];
  unstaged: GitFileEntryDto[];
  untracked: GitFileEntryDto[];
  branches: GitBranchDto[];
  worktrees: GitWorktreeDto[];
  recentCommits: GitCommitDto[];
}

export type GitDiffLineKind = 'add' | 'del' | 'context' | 'meta';

export interface GitDiffLineDto {
  kind: GitDiffLineKind;
  prefix: string;
  text: string;
  oldLine?: number;
  newLine?: number;
}

export interface DiffHunkDto {
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  section: string;
  lines: GitDiffLineDto[];
}

export interface GitDiffDto {
  filePath: string;
  staged: boolean;
  isBinary: boolean;
  hunks: DiffHunkDto[];
  rawDiff: string;
  truncated?: boolean;
}

export interface GitCommitResultDto {
  ok: boolean;
  commitSha: string;
  summary: string;
}

export interface GitBranchSwitchResultDto {
  ok: boolean;
  branch: string;
}

export type GitCheckpointAction = 'create' | 'list' | 'apply';

export interface GitCheckpointDto {
  stashRef: string;
  index: number;
  oid: string;
  time: number;
  branch: string;
  message: string;
}

export interface GitCheckpointResultDto {
  ok: boolean;
  checkpoints: GitCheckpointDto[];
  message: string;
}

export interface CodeFileEntryDto {
  path: string;
  name: string;
  language: string;
  score: number;
  sizeBytes: number;
  /** A folder: only when folders were asked for. */
  isFolder: boolean;
}

export interface CodeFilesListDto {
  files: CodeFileEntryDto[];
  totalCount: number;
  truncated: boolean;
}

export interface CodeFileContentDto {
  relativePath: string;
  content: string;
  lineCount: number;
  language: string;
  truncated: boolean;
}

export interface CodeTerminalExecDto {
  exitCode: number;
  outputLines: string[];
  cwd: string;
  durationMs: number;
  truncated: boolean;
}

export const DEFAULT_GIT_STATUS: GitStatusDto = {
  isGitRepo: false,
  branch: '',
  detached: false,
  initial: false,
  upstream: '',
  ahead: 0,
  behind: 0,
  staged: [],
  unstaged: [],
  untracked: [],
  branches: [],
  worktrees: [],
  recentCommits: [],
};

// ---------------------------------------------------------------------------
// Wave 12A: Real Code Mode, Git & Terminal wrappers
// ---------------------------------------------------------------------------

function normalizeCodeProject(raw: Partial<CodeProjectDto> | null | undefined): CodeProjectDto {
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    name: typeof raw?.name === 'string' ? raw.name : '',
    rootPath: typeof raw?.rootPath === 'string' ? raw.rootPath : '',
    addedAt: typeof raw?.addedAt === 'string' ? raw.addedAt : '',
    isGitRepo: Boolean(raw?.isGitRepo),
    currentBranch: typeof raw?.currentBranch === 'string' ? raw.currentBranch : '',
    dirtyCount: typeof raw?.dirtyCount === 'number' && Number.isFinite(raw.dirtyCount)
      ? Math.max(0, Math.floor(raw.dirtyCount))
      : 0,
  };
}

function normalizeGitFileEntry(raw: Partial<GitFileEntryDto> | null | undefined): GitFileEntryDto {
  return {
    path: typeof raw?.path === 'string' ? raw.path : '',
    oldPath: typeof raw?.oldPath === 'string' ? raw.oldPath : '',
    status: typeof raw?.status === 'string' ? raw.status : 'modified',
    letter: typeof raw?.letter === 'string' ? raw.letter : 'M',
    stagedCode: typeof raw?.stagedCode === 'string' ? raw.stagedCode : '.',
    unstagedCode: typeof raw?.unstagedCode === 'string' ? raw.unstagedCode : '.',
  };
}

function normalizeGitStatus(raw: Partial<GitStatusDto> | null | undefined): GitStatusDto {
  return {
    isGitRepo: Boolean(raw?.isGitRepo),
    branch: typeof raw?.branch === 'string' ? raw.branch : '',
    detached: Boolean(raw?.detached),
    initial: Boolean(raw?.initial),
    upstream: typeof raw?.upstream === 'string' ? raw.upstream : '',
    ahead: typeof raw?.ahead === 'number' ? Math.max(0, Math.floor(raw.ahead)) : 0,
    behind: typeof raw?.behind === 'number' ? Math.max(0, Math.floor(raw.behind)) : 0,
    staged: Array.isArray(raw?.staged) ? raw.staged.map(normalizeGitFileEntry) : [],
    unstaged: Array.isArray(raw?.unstaged) ? raw.unstaged.map(normalizeGitFileEntry) : [],
    untracked: Array.isArray(raw?.untracked) ? raw.untracked.map(normalizeGitFileEntry) : [],
    branches: Array.isArray(raw?.branches)
      ? raw.branches
          .filter((b): b is GitBranchDto => Boolean(b && typeof b.name === 'string'))
          .map((b) => ({
            name: b.name,
            current: Boolean(b.current),
            remote: Boolean(b.remote),
            upstream: typeof b.upstream === 'string' ? b.upstream : '',
            ahead: typeof b.ahead === 'number' ? Math.max(0, Math.floor(b.ahead)) : 0,
            behind: typeof b.behind === 'number' ? Math.max(0, Math.floor(b.behind)) : 0,
            oid: typeof b.oid === 'string' ? b.oid : '',
          }))
      : [],
    worktrees: Array.isArray(raw?.worktrees)
      ? raw.worktrees
          .filter((w): w is GitWorktreeDto => Boolean(w && typeof w.path === 'string'))
          .map((w) => ({
            path: w.path,
            branch: typeof w.branch === 'string' ? w.branch : '',
            head: typeof w.head === 'string' ? w.head : '',
            bare: Boolean(w.bare),
            detached: Boolean(w.detached),
            locked: Boolean(w.locked),
          }))
      : [],
    recentCommits: Array.isArray(raw?.recentCommits)
      ? raw.recentCommits
          .filter((c): c is GitCommitDto => Boolean(c && typeof c.oid === 'string'))
          .map((c) => ({
            oid: c.oid,
            shortOid: typeof c.shortOid === 'string' ? c.shortOid : c.oid.slice(0, 7),
            authorName: typeof c.authorName === 'string' ? c.authorName : '',
            authorEmail: typeof c.authorEmail === 'string' ? c.authorEmail : '',
            authorTime: typeof c.authorTime === 'number' ? c.authorTime : 0,
            subject: typeof c.subject === 'string' ? c.subject : '',
          }))
      : [],
  };
}

function normalizeDiffLine(
  raw: (Omit<Partial<GitDiffLineDto>, 'kind'> & { kind?: string }) | null | undefined,
): GitDiffLineDto {
  const kind: GitDiffLineKind =
    raw?.kind === 'add' || raw?.kind === 'del' || raw?.kind === 'meta' ? raw.kind : 'context';
  return {
    kind,
    prefix: typeof raw?.prefix === 'string' ? raw.prefix : ' ',
    text: typeof raw?.text === 'string' ? raw.text : '',
    ...(typeof raw?.oldLine === 'number' ? { oldLine: raw.oldLine } : {}),
    ...(typeof raw?.newLine === 'number' ? { newLine: raw.newLine } : {}),
  };
}

function normalizeDiffHunk(
  raw:
    | (Omit<Partial<DiffHunkDto>, 'lines'> & {
        lines?: Array<(Omit<Partial<GitDiffLineDto>, 'kind'> & { kind?: string }) | null | undefined>;
      })
    | null
    | undefined,
): DiffHunkDto {
  return {
    header: typeof raw?.header === 'string' ? raw.header : '',
    oldStart: typeof raw?.oldStart === 'number' ? raw.oldStart : 0,
    oldLines: typeof raw?.oldLines === 'number' ? raw.oldLines : 0,
    newStart: typeof raw?.newStart === 'number' ? raw.newStart : 0,
    newLines: typeof raw?.newLines === 'number' ? raw.newLines : 0,
    section: typeof raw?.section === 'string' ? raw.section : '',
    lines: Array.isArray(raw?.lines) ? raw.lines.map(normalizeDiffLine) : [],
  };
}

function normalizeCheckpoint(raw: Partial<GitCheckpointDto> | null | undefined): GitCheckpointDto {
  const index = typeof raw?.index === 'number' ? Math.max(0, Math.floor(raw.index)) : 0;
  return {
    stashRef:
      typeof raw?.stashRef === 'string' && raw.stashRef.length > 0
        ? raw.stashRef
        : `stash@{${index}}`,
    index,
    oid: typeof raw?.oid === 'string' ? raw.oid : '',
    time: typeof raw?.time === 'number' ? raw.time : 0,
    branch: typeof raw?.branch === 'string' ? raw.branch : '',
    message: typeof raw?.message === 'string' ? raw.message : '',
  };
}

export async function codeProjectsList(): Promise<CodeProjectDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const res = await invokeTyped('code_projects_list');
    if (!Array.isArray(res)) {
      return [];
    }
    return res
      .filter((p) => Boolean(p && typeof p.id === 'string'))
      .map(normalizeCodeProject);
  } catch {
    return [];
  }
}

export async function codeProjectsAdd(rootPath: string, name?: string): Promise<CodeProjectDto> {
  if (!isTauriRuntime()) {
    throw new Error('Code Mode local repositories are available only in the native desktop or Android app.');
  }
  const args: { rootPath: string; name?: string } = { rootPath };
  if (typeof name === 'string' && name.trim().length > 0) {
    args.name = name.trim();
  }
  const res = await invokeTyped('code_projects_add', args);
  return normalizeCodeProject(res);
}

export async function codeProjectsRemove(projectId: string): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invokeTyped('code_projects_remove', { projectId });
  return { ok: Boolean(res?.ok) };
}

export async function codeGitStatus(projectId: string): Promise<GitStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_GIT_STATUS };
  }
  const res = await invokeTyped('code_git_status', { projectId });
  return normalizeGitStatus(res);
}

export async function codeGitDiff(
  projectId: string,
  filePath: string,
  staged: boolean,
): Promise<GitDiffDto> {
  if (!isTauriRuntime()) {
    return { filePath, staged, isBinary: false, hunks: [], rawDiff: '', truncated: false };
  }
  const res = await invokeTyped('code_git_diff', { projectId, filePath, staged });
  return {
    filePath: typeof res?.filePath === 'string' ? res.filePath : filePath,
    staged: typeof res?.staged === 'boolean' ? res.staged : staged,
    isBinary: Boolean(res?.isBinary),
    hunks: Array.isArray(res?.hunks) ? res.hunks.map(normalizeDiffHunk) : [],
    rawDiff: typeof res?.rawDiff === 'string' ? res.rawDiff : '',
    truncated: Boolean(res?.truncated),
  };
}

export async function codeGitStage(
  projectId: string,
  paths: string[],
  unstage: boolean,
): Promise<GitStatusDto> {
  if (!isTauriRuntime()) {
    throw new Error('Git staging is available only in the native desktop or Android app.');
  }
  const res = await invokeTyped('code_git_stage', {
    projectId,
    paths,
    unstage,
  });
  return normalizeGitStatus(res);
}

export async function codeGitDiscard(projectId: string, paths: string[]): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invokeTyped('code_git_discard', { projectId, paths });
  return { ok: Boolean(res?.ok) };
}

export async function codeGitCommit(
  projectId: string,
  message: string,
): Promise<GitCommitResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Git commit is available only in the native desktop or Android app.');
  }
  const res = await invokeTyped('code_git_commit', {
    projectId,
    message,
  });
  return {
    ok: Boolean(res?.ok),
    commitSha: typeof res?.commitSha === 'string' ? res.commitSha : '',
    summary: typeof res?.summary === 'string' ? res.summary : '',
  };
}

export async function codeGitSwitchBranch(
  projectId: string,
  branch: string,
  create: boolean,
): Promise<GitBranchSwitchResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Git branches are available only in the native desktop or Android app.');
  }
  const res = await invokeTyped('code_git_switch_branch', {
    projectId,
    branch,
    create,
  });
  return {
    ok: Boolean(res?.ok),
    branch: typeof res?.branch === 'string' ? res.branch : branch,
  };
}

export async function codeGitCheckpoint(
  projectId: string,
  options?: { action?: GitCheckpointAction; label?: string; stashRef?: string },
): Promise<GitCheckpointResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, checkpoints: [], message: '' };
  }
  const args: {
    projectId: string;
    action?: GitCheckpointAction;
    label?: string;
    stashRef?: string;
  } = { projectId };
  if (options?.action) {
    args.action = options.action;
  }
  if (typeof options?.label === 'string' && options.label.trim().length > 0) {
    args.label = options.label.trim();
  }
  if (typeof options?.stashRef === 'string' && options.stashRef.trim().length > 0) {
    args.stashRef = options.stashRef.trim();
  }
  const res = await invokeTyped('code_git_checkpoint', args);
  return {
    ok: Boolean(res?.ok),
    checkpoints: Array.isArray(res?.checkpoints) ? res.checkpoints.map(normalizeCheckpoint) : [],
    message: typeof res?.message === 'string' ? res.message : '',
  };
}

export async function codeFilesList(
  projectId: string,
  options?: { query?: string; limit?: number; folders?: boolean },
): Promise<CodeFilesListDto> {
  if (!isTauriRuntime()) {
    return { files: [], totalCount: 0, truncated: false };
  }
  const args: { projectId: string; query?: string; limit?: number; folders?: boolean } = {
    projectId,
  };
  if (typeof options?.query === 'string' && options.query.trim().length > 0) {
    args.query = options.query.trim();
  }
  if (options?.folders) {
    args.folders = true;
  }
  if (typeof options?.limit === 'number' && Number.isFinite(options.limit) && options.limit > 0) {
    args.limit = Math.floor(options.limit);
  }
  const res = await invokeTyped('code_files_list', args);
  const files = Array.isArray(res?.files)
    ? res.files
        .filter((f): f is CodeFileEntryDto => Boolean(f && typeof f.path === 'string'))
        .map((f) => ({
          path: f.path,
          name: typeof f.name === 'string' ? f.name : f.path.split('/').pop() ?? f.path,
          language: typeof f.language === 'string' ? f.language : '',
          score: typeof f.score === 'number' ? f.score : 0,
          sizeBytes: typeof f.sizeBytes === 'number' ? Math.max(0, Math.floor(f.sizeBytes)) : 0,
          isFolder: f.isFolder === true,
        }))
    : [];
  return {
    files,
    totalCount: typeof res?.totalCount === 'number' ? Math.max(0, Math.floor(res.totalCount)) : files.length,
    truncated: Boolean(res?.truncated),
  };
}

export async function codeFileRead(
  projectId: string,
  relativePath: string,
): Promise<CodeFileContentDto> {
  if (!isTauriRuntime()) {
    throw new Error('Reading local repository files is available only in the native desktop or Android app.');
  }
  const res = await invokeTyped('code_file_read', {
    projectId,
    relativePath,
  });
  return {
    relativePath: typeof res?.relativePath === 'string' ? res.relativePath : relativePath,
    content: typeof res?.content === 'string' ? res.content : '',
    lineCount: typeof res?.lineCount === 'number' ? Math.max(0, Math.floor(res.lineCount)) : 0,
    language: typeof res?.language === 'string' ? res.language : '',
    truncated: Boolean(res?.truncated),
  };
}

export async function codeTerminalExec(
  projectId: string,
  command: string,
  options?: { cols?: number; rows?: number },
): Promise<CodeTerminalExecDto> {
  if (!isTauriRuntime()) {
    throw new Error('Integrated terminal is available only in the native desktop or Android app.');
  }
  const args: { projectId: string; command: string; cols?: number; rows?: number } = {
    projectId,
    command,
  };
  if (typeof options?.cols === 'number' && Number.isFinite(options.cols)) {
    args.cols = Math.floor(options.cols);
  }
  if (typeof options?.rows === 'number' && Number.isFinite(options.rows)) {
    args.rows = Math.floor(options.rows);
  }
  const res = await invokeTyped('code_terminal_exec', args);
  return {
    exitCode: typeof res?.exitCode === 'number' ? res.exitCode : -1,
    outputLines: Array.isArray(res?.outputLines)
      ? res.outputLines.filter((l): l is string => typeof l === 'string')
      : [],
    cwd: typeof res?.cwd === 'string' ? res.cwd : '',
    durationMs: typeof res?.durationMs === 'number' ? Math.max(0, Math.floor(res.durationMs)) : 0,
    truncated: Boolean(res?.truncated),
  };
}

// ---------------------------------------------------------------------------
// Milestone 10A — Interactive PTY Terminal & Extended Code Mode Git/Tools
// ---------------------------------------------------------------------------

export interface PtySessionInfoDto {
  sessionId: string;
  projectId: string;
  title: string;
  cwd: string;
  shell: string;
  cols: number;
  rows: number;
  running: boolean;
  exitCode?: number | null;
  usesPty: boolean;
  altScreen: boolean;
}

export interface PtySpanDto {
  text: string;
  fg?: string;
  bg?: string;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  inverse?: boolean;
  strike?: boolean;
}

export interface PtyLinkDto {
  kind: 'url' | 'file';
  text: string;
  target: string;
  startCol: number;
  endCol: number;
  line?: number;
  column?: number;
}

export interface PtyRowDto {
  index: number;
  text: string;
  spans: PtySpanDto[];
  links?: PtyLinkDto[];
}

export interface PtyScreenSnapshotDto {
  sessionId: string;
  projectId: string;
  title: string;
  cwd: string;
  cols: number;
  rows: number;
  running: boolean;
  exitCode?: number | null;
  usesPty: boolean;
  altScreen: boolean;
  cursorRow: number;
  cursorCol: number;
  cursorVisible: boolean;
  cursorShape: 'block' | 'underline' | 'bar';
  historySize: number;
  historyRows: PtyRowDto[];
  screenRows: PtyRowDto[];
}

export interface PtySearchHitDto {
  line: number;
  startCol: number;
  endCol: number;
  snippet: string;
}

export interface PtySearchResultDto {
  sessionId: string;
  query: string;
  total: number;
  hits: PtySearchHitDto[];
}

export interface PtyKeyModifiersDto {
  shift?: boolean;
  ctrl?: boolean;
  alt?: boolean;
  meta?: boolean;
}

export interface GitRemoteOpResultDto {
  ok: boolean;
  op: string;
  output: string;
  status: GitStatusDto;
}

export interface GitStashEntryDto {
  stashRef: string;
  branch: string;
  message: string;
  date: string;
}

export interface GitStashResultDto {
  ok: boolean;
  message: string;
  stashes: GitStashEntryDto[];
  status: GitStatusDto;
}

export interface HighlightTokenDto {
  start: number;
  end: number;
  kind: string;
}

export interface DiffHunkLineDto {
  kind: 'context' | 'add' | 'del' | 'meta';
  oldLine?: number | null;
  newLine?: number | null;
  text: string;
  tokens?: HighlightTokenDto[];
}

export interface GitDiffBaseHunkDto {
  index: number;
  header: string;
  oldStart: number;
  oldCount: number;
  newStart: number;
  newCount: number;
  rawPatch: string;
  lines: DiffHunkLineDto[];
}

export interface GitDiffBaseDto {
  filePath: string;
  baseRef: string;
  staged: boolean;
  language: string;
  diffText: string;
  addedLines: number;
  removedLines: number;
  hunks: GitDiffBaseHunkDto[];
  branches: string[];
}

export interface GitWorktreeEntryDto {
  path: string;
  head: string;
  branch: string;
  isMain: boolean;
  bare: boolean;
  detached: boolean;
}

export interface GitWorktreesResultDto {
  ok: boolean;
  message: string;
  worktrees: GitWorktreeEntryDto[];
}

export interface GitPrItemDto {
  number: number;
  title: string;
  state: string;
  url: string;
  headRef: string;
  baseRef: string;
  isDraft: boolean;
  author: string;
}

export interface GitPrResultDto {
  ok: boolean;
  action: string;
  message: string;
  url?: string | null;
  draftedTitle?: string | null;
  draftedBody?: string | null;
  draftedCommit?: string | null;
  pullRequests: GitPrItemDto[];
  ghAvailable: boolean;
}

export interface CodeSearchMatchDto {
  path: string;
  line: number;
  column: number;
  length: number;
  text: string;
}

export interface CodeSearchResultDto {
  query: string;
  totalMatches: number;
  filesScanned: number;
  truncated: boolean;
  matches: CodeSearchMatchDto[];
}

export interface HighlightedLineDto {
  lineNumber: number;
  text: string;
  tokens?: HighlightTokenDto[];
}

export interface CodeHighlightedFileDto {
  path: string;
  language: string;
  totalLines: number;
  truncated: boolean;
  lines: HighlightedLineDto[];
}

export interface CodeThreadItemDto {
  path: string;
  title: string;
  project: string;
  section: 'pinned' | 'active' | 'snoozed' | 'settled' | 'archived' | string;
  settledAt?: string | null;
  snoozedUntil?: string | null;
  neverAutoSettle: boolean;
  updatedAtMs: number;
}

export interface CodeThreadsListDto {
  threads: CodeThreadItemDto[];
}

export interface CodeScriptEntryDto {
  id: string;
  name: string;
  command: string;
  source: string;
  previewUrl?: string;
  autoOpenPreview?: boolean;
}

export interface CodeScriptsResultDto {
  scripts: CodeScriptEntryDto[];
}

export interface CodeOpenPreviewResultDto {
  openedInApp: boolean;
  fallbackToExternal: boolean;
  url: string;
  windowLabel?: string;
}

export interface CodeIdeOptionDto {
  id: string;
  label: string;
  available: boolean;
}

export interface CodeOpenIdeResultDto {
  ok: boolean;
  ide: string;
  message: string;
  availableIdes: CodeIdeOptionDto[];
}

const M10A_CODE_NATIVE_ONLY_MSG =
  'Code Mode terminal, git operations, and external IDE launch require the native Desktop or Android app.';

function emptyPtyScreenSnapshot(
  sessionId: string,
  cols: number,
  rows: number,
): PtyScreenSnapshotDto {
  return {
    sessionId,
    projectId: '',
    title: '',
    cwd: '',
    cols,
    rows,
    running: false,
    exitCode: null,
    usesPty: false,
    altScreen: false,
    cursorRow: 0,
    cursorCol: 0,
    cursorVisible: false,
    cursorShape: 'block',
    historySize: 0,
    historyRows: [],
    screenRows: [],
  };
}

export async function codePtySpawn(params: {
  projectId: string;
  shell?: string;
  command?: string;
  cols?: number;
  rows?: number;
  title?: string;
}): Promise<PtySessionInfoDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId: '',
      projectId: params.projectId,
      title: params.title ?? 'Terminal',
      cwd: '',
      shell: params.shell ?? '',
      cols: params.cols ?? 100,
      rows: params.rows ?? 28,
      running: false,
      exitCode: null,
      usesPty: false,
      altScreen: false,
    };
  }
  return invokeTyped('code_pty_spawn', params);
}

export async function codePtyInput(params: {
  sessionId: string;
  data?: string;
  keyName?: string;
  modifiers?: PtyKeyModifiersDto;
  isPaste?: boolean;
}): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invokeTyped('code_pty_input', params);
}

export function narrowPtyRows(
  rows: TauriCommandResult<'code_pty_resize'>['screenRows'],
): PtyRowDto[] {
  return rows.map((row) => ({
    ...row,
    links: row.links?.map((link) => ({
      ...link,
      kind: link.kind === 'file' ? 'file' : 'url',
    })),
  }));
}

function narrowPtySnapshot(raw: TauriCommandResult<'code_pty_resize'>): PtyScreenSnapshotDto {
  const cursorShape: PtyScreenSnapshotDto['cursorShape'] =
    raw.cursorShape === 'bar' || raw.cursorShape === 'underline' ? raw.cursorShape : 'block';
  return {
    ...raw,
    cursorShape,
    historyRows: narrowPtyRows(raw.historyRows),
    screenRows: narrowPtyRows(raw.screenRows),
  };
}

export async function codePtyResize(
  sessionId: string,
  cols: number,
  rows: number,
): Promise<PtyScreenSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyPtyScreenSnapshot(sessionId, cols, rows);
  }
  return narrowPtySnapshot(await invokeTyped('code_pty_resize', { sessionId, cols, rows }));
}

export async function codePtySnapshot(sessionId: string): Promise<PtyScreenSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyPtyScreenSnapshot(sessionId, 80, 24);
  }
  return narrowPtySnapshot(await invokeTyped('code_pty_snapshot', { sessionId }));
}

export async function codePtySearch(
  sessionId: string,
  query: string,
  caseSensitive = false,
): Promise<PtySearchResultDto> {
  if (!isTauriRuntime()) {
    return { sessionId, query, total: 0, hits: [] };
  }
  return invokeTyped('code_pty_search', { sessionId, query, caseSensitive });
}

export async function codePtyClose(sessionId: string): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invokeTyped('code_pty_close', { sessionId });
}

export async function codePtyList(projectId?: string): Promise<PtySessionInfoDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invokeTyped('code_pty_list', projectId ? { projectId } : {});
}

export function subscribeTerminalOutput(cb: (snap: PtyScreenSnapshotDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<PtyScreenSnapshotDto>('brulion://terminal-output', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export async function codeGitRemoteOp(params: {
  projectId: string;
  op: 'fetch' | 'pull' | 'push';
  remote?: string;
  branch?: string;
  setUpstream?: boolean;
}): Promise<GitRemoteOpResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      op: params.op,
      output: M10A_CODE_NATIVE_ONLY_MSG,
      status: { ...DEFAULT_GIT_STATUS },
    };
  }
  return invokeTyped('code_git_remote_op', params);
}

export async function codeGitStash(params: {
  projectId: string;
  action: 'list' | 'push' | 'apply' | 'pop' | 'drop';
  message?: string;
  stashRef?: string;
  includeUntracked?: boolean;
}): Promise<GitStashResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      message: M10A_CODE_NATIVE_ONLY_MSG,
      stashes: [],
      status: { ...DEFAULT_GIT_STATUS },
    };
  }
  return invokeTyped('code_git_stash', params);
}

export async function codeGitDiffBase(params: {
  projectId: string;
  filePath: string;
  baseRef?: string;
  staged?: boolean;
}): Promise<GitDiffBaseDto> {
  if (!isTauriRuntime()) {
    return {
      filePath: params.filePath,
      baseRef: params.baseRef ?? 'HEAD',
      staged: Boolean(params.staged),
      language: 'text',
      diffText: '',
      addedLines: 0,
      removedLines: 0,
      hunks: [],
      branches: [],
    };
  }
  const raw = await invokeTyped('code_git_diff_base', params);
  return {
    ...raw,
    hunks: raw.hunks.map((h) => ({
      ...h,
      lines: h.lines.map((line) => ({
        ...line,
        kind:
          line.kind === 'add' || line.kind === 'del' || line.kind === 'meta'
            ? line.kind
            : 'context',
      })),
    })),
  };
}

export async function codeGitStageHunk(params: {
  projectId: string;
  patch: string;
  reverse?: boolean;
  cached?: boolean;
}): Promise<GitStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_GIT_STATUS };
  }
  return invokeTyped('code_git_stage_hunk', params);
}

export async function codeGitWorktrees(params: {
  projectId: string;
  action: 'list' | 'add' | 'remove';
  path?: string;
  branch?: string;
  createBranch?: boolean;
  force?: boolean;
}): Promise<GitWorktreesResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      message: M10A_CODE_NATIVE_ONLY_MSG,
      worktrees: [],
    };
  }
  return invokeTyped('code_git_worktrees', params);
}

export async function codeGitClone(params: {
  url: string;
  destinationDir: string;
  name?: string;
}): Promise<CodeProjectDto> {
  if (!isTauriRuntime()) {
    throw new Error(M10A_CODE_NATIVE_ONLY_MSG);
  }
  return invokeTyped('code_git_clone', params);
}

export async function codeGitPr(params: {
  projectId: string;
  action: 'list' | 'create' | 'publish' | 'draft_ai';
  title?: string;
  body?: string;
  baseBranch?: string;
  headBranch?: string;
  draft?: boolean;
  visibility?: 'private' | 'public';
}): Promise<GitPrResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      action: params.action,
      message: M10A_CODE_NATIVE_ONLY_MSG,
      url: null,
      draftedTitle: null,
      draftedBody: null,
      draftedCommit: null,
      pullRequests: [],
      ghAvailable: false,
    };
  }
  return invokeTyped('code_git_pr', params);
}

export async function codeRepoSearch(params: {
  projectId: string;
  query: string;
  caseSensitive?: boolean;
  useRegex?: boolean;
  maxResults?: number;
}): Promise<CodeSearchResultDto> {
  if (!isTauriRuntime()) {
    return {
      query: params.query,
      totalMatches: 0,
      filesScanned: 0,
      truncated: false,
      matches: [],
    };
  }
  return invokeTyped('code_repo_search', params);
}

export async function codeFileHighlight(
  projectId: string,
  relativePath: string,
): Promise<CodeHighlightedFileDto> {
  if (!isTauriRuntime()) {
    return {
      path: relativePath,
      language: 'text',
      totalLines: 0,
      truncated: false,
      lines: [],
    };
  }
  return invokeTyped('code_file_highlight', { projectId, relativePath });
}

export async function codeThreadsList(projectFilter?: string): Promise<CodeThreadsListDto> {
  if (!isTauriRuntime()) {
    return { threads: [] };
  }
  return invokeTyped(
    'code_threads_list',
    projectFilter ? { projectFilter } : {},
  );
}

export async function codeThreadsAction(params: {
  threadPath: string;
  action: 'settle' | 'unsettle' | 'snooze' | 'wake' | 'never_auto_settle';
  preset?: string;
  customUntil?: string;
  never?: boolean;
}): Promise<CodeThreadItemDto> {
  if (!isTauriRuntime()) {
    return {
      path: params.threadPath,
      title: '',
      project: '',
      section: 'active',
      settledAt: null,
      snoozedUntil: null,
      neverAutoSettle: Boolean(params.never),
      updatedAtMs: 0,
    };
  }
  return invokeTyped('code_threads_action', params);
}

export async function codeScriptsLoad(projectId: string): Promise<CodeScriptsResultDto> {
  if (!isTauriRuntime()) {
    return { scripts: [] };
  }
  return invokeTyped('code_scripts_load', { projectId });
}

export async function codeScriptsSave(
  projectId: string,
  scripts: CodeScriptEntryDto[],
): Promise<CodeScriptsResultDto> {
  if (!isTauriRuntime()) {
    return { scripts: [] };
  }
  return invokeTyped('code_scripts_save', { projectId, scripts });
}

const INTERNAL_TAURI_HOSTS = new Set([
  'tauri.localhost',
  'ipc.localhost',
  'asset.localhost',
]);

function isInternalTauriHost(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  if (INTERNAL_TAURI_HOSTS.has(lower)) {
    return true;
  }
  return (
    lower.endsWith('.tauri.localhost') ||
    lower.endsWith('.ipc.localhost') ||
    lower.endsWith('.asset.localhost')
  );
}

/**
 * Validates and normalizes a Code Mode script `previewUrl` strictly to `http://` or `https://`
 * URLs with a non-empty non-internal host, no control characters, and no raw whitespace.
 */
export function normalizeCodePreviewUrl(raw: string): string | null {
  if (typeof raw !== 'string') {
    return null;
  }
  // Reject ASCII C0/DEL and C1 control characters before trimming.
  for (let i = 0; i < raw.length; i += 1) {
    const code = raw.charCodeAt(i);
    if (code <= 0x1f || (code >= 0x7f && code <= 0x9f)) {
      return null;
    }
  }
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 2048 || /\s/.test(trimmed)) {
    return null;
  }
  // WHATWG URL treats `http:///path` as host `path`; reject empty-authority triple-slash forms.
  if (/^https?:\/\/\//i.test(trimmed)) {
    return null;
  }
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return null;
    }
    if (!parsed.hostname || isInternalTauriHost(parsed.hostname)) {
      return null;
    }
    return parsed.toString();
  } catch {
    return null;
  }
}

/**
 * Opens a script's validated `http(s)` `previewUrl` in a dedicated, IPC-isolated in-app Tauri
 * desktop `WebviewWindow` (`code_open_preview_window`), falling back cleanly to the external
 * opener (`tauri-plugin-opener` on mobile/Android, `window.open(..., '_blank', 'noopener,noreferrer')`
 * on web/WASM). Rejects unsafe schemes and malformed URLs before invoking any native or browser API.
 */
export async function codeOpenPreviewWindow(
  url: string,
  title?: string,
): Promise<CodeOpenPreviewResultDto> {
  const normalized = normalizeCodePreviewUrl(url);
  if (!normalized) {
    throw new Error('Invalid preview URL: only http:// and https:// URLs with a host are allowed.');
  }

  if (isTauriRuntime()) {
    try {
      const payload = title && title.trim().length > 0 ? { url: normalized, title } : { url: normalized };
      const res = await invokeTyped('code_open_preview_window', payload);
      if (res?.openedInApp) {
        return res;
      }
      const target = (res?.url ? normalizeCodePreviewUrl(res.url) : null) ?? normalized;
      await openExternalUrl(target);
      return {
        openedInApp: false,
        fallbackToExternal: true,
        url: target,
      };
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err ?? '');
      if (msg.includes('EINVAL')) {
        throw err;
      }
      await openExternalUrl(normalized);
      return {
        openedInApp: false,
        fallbackToExternal: true,
        url: normalized,
      };
    }
  }

  await openExternalUrl(normalized);
  return {
    openedInApp: false,
    fallbackToExternal: true,
    url: normalized,
  };
}

export async function codeOpenInIde(params: {
  projectId: string;
  ide?: string;
  relativePath?: string;
  line?: number;
}): Promise<CodeOpenIdeResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      ide: params.ide ?? '',
      message: M10A_CODE_NATIVE_ONLY_MSG,
      availableIdes: [],
    };
  }
  return invokeTyped('code_open_in_ide', params);
}
