import {
  Download,
  ExternalLink,
  FolderGit2,
  GitPullRequest,
  ListFilter,
  ListTree,
  Minus,
  Play,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Undo2,
  Upload,
  X,
} from 'lucide-react';
import { type FormEvent, type KeyboardEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BrulionIcon, Button, Chip, EmptyState, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  codeFileHighlight,
  codeFileRead,
  codeFilesList,
  codeGitCheckpoint,
  codeGitCommit,
  codeGitDiff,
  codeGitDiffBase,
  codeGitDiscard,
  codeGitPr,
  codeGitRemoteOp,
  codeGitStage,
  codeGitStageHunk,
  codeGitStatus,
  codeGitSwitchBranch,
  codeOpenInIde,
  codeOpenPreviewWindow,
  codeProjectsAdd,
  codeProjectsList,
  codeProjectsRemove,
  codeScriptsLoad,
  codeTerminalExec,
  codeThreadsAction,
  codeThreadsList,
  DEFAULT_GIT_STATUS,
  isTauriRuntime,
  normalizeCodePreviewUrl,
  pickVaultDirectory,
  subscribeAcpEvents,
  type AcpEventDto,
  type CodeFileContentDto,
  type CodeFileEntryDto,
  type CodeHighlightedFileDto,
  type CodeProjectDto,
  type CodeScriptEntryDto,
  type CodeThreadItemDto,
  type GitCheckpointDto,
  type GitDiffBaseDto,
  type GitDiffDto,
  type GitFileEntryDto,
  type GitStatusDto,
  type HighlightTokenDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  CodeCloneDialog,
  CodeFilePicker,
  CodePrDialog,
  CodeProjectHeader,
  CodeScriptsModal,
  CodeSearchPanel,
  CodeThreadsDrawer,
  type OpenInTarget,
  type SnoozePreset,
} from '@/views/m10a/code/CodeModals';
import { EnhancedCodeTerminalPanel } from '@/views/m10a/code/CodeTerminalPanel';
import { M10aFindBar, M10aInlineConfirm } from '@/views/m10a/shared/M10aPrimitives';
import {
  detectInvisibleChars,
  detectInvisibleCharsInMany,
  formatInvisibleCodeList,
  splitInvisibleChars,
} from './invisibleChars';

function renderInvisibleChunk(chunk: string, keyPrefix: string) {
  const segments = splitInvisibleChars(chunk);
  if (segments.length === 0) return null;
  if (segments.length === 1 && segments[0]!.kind === 'text') return chunk;
  return segments.map((seg, idx) =>
    seg.kind === 'text' ? (
      <span key={`${keyPrefix}-t-${idx}`}>{seg.text}</span>
    ) : (
      <span
        key={`${keyPrefix}-inv-${seg.match.index}-${idx}`}
        className={`invisible-char-token invisible-char-token--${seg.match.category}`}
        title={`${seg.match.code} ${seg.match.name}`}
        data-testid="invisible-char-token"
        data-code={seg.match.code}
      >
        {seg.match.code}
      </span>
    ),
  );
}

function renderHighlightedText(text: string, tokens?: HighlightTokenDto[]) {
  if (!tokens || tokens.length === 0) return renderInvisibleChunk(text, 'plain');
  const nodes: Array<{ key: string; text: string; kind?: string }> = [];
  let cursor = 0;
  for (const tok of tokens) {
    const start = Math.max(cursor, Math.min(text.length, tok.start));
    const end = Math.max(start, Math.min(text.length, tok.end));
    if (start > cursor) {
      nodes.push({ key: `p-${cursor}`, text: text.slice(cursor, start) });
    }
    if (end > start) {
      nodes.push({ key: `t-${start}`, text: text.slice(start, end), kind: tok.kind });
    }
    cursor = end;
  }
  if (cursor < text.length) {
    nodes.push({ key: `p-${cursor}`, text: text.slice(cursor) });
  }
  return nodes.map((n) =>
    n.kind ? (
      <span key={n.key} className={`cide-tok--${n.kind}`}>
        {renderInvisibleChunk(n.text, n.key)}
      </span>
    ) : (
      <span key={n.key}>{renderInvisibleChunk(n.text, n.key)}</span>
    ),
  );
}

export function buildHunkPatch(
  filePath: string,
  header: string,
  lines: Array<{ kind: string; prefix: string; text: string }>,
  selectedIndices?: Set<number>,
  reverse = false,
): string {
  const outputLines = lines
    .map((ln, idx) => {
      if (!selectedIndices) return `${ln.prefix}${ln.text}`;
      if (selectedIndices.has(idx)) return `${ln.prefix}${ln.text}`;
      if (reverse) {
        // When unstaging (`git apply --cached --reverse`), unselected `+` lines already
        // exist in the index and must stay as context; unselected `-` lines are absent from
        // the index and must be omitted.
        if (ln.kind === 'add') return ` ${ln.text}`;
        if (ln.kind === 'del') return null;
        return `${ln.prefix}${ln.text}`;
      }
      if (ln.kind === 'add') return null;
      if (ln.kind === 'del') return ` ${ln.text}`;
      return `${ln.prefix}${ln.text}`;
    })
    .filter((x): x is string => x !== null);

  let effectiveHeader = header;
  if (selectedIndices) {
    const m = /^@@\s+-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s+@@(.*)$/.exec(header);
    if (m) {
      let oldCount = 0;
      let newCount = 0;
      for (const line of outputLines) {
        if (line.startsWith('-')) {
          oldCount += 1;
        } else if (line.startsWith('+')) {
          newCount += 1;
        } else if (line.startsWith(' ')) {
          oldCount += 1;
          newCount += 1;
        }
      }
      effectiveHeader = `@@ -${m[1]},${oldCount} +${m[2]},${newCount} @@${m[3] ?? ''}`;
    }
  }

  const body = outputLines.join('\n');
  return `diff --git a/${filePath} b/${filePath}\n--- a/${filePath}\n+++ b/${filePath}\n${effectiveHeader}\n${body}\n`;
}

export type CodeTabId = 'changes' | 'files' | 'history' | 'terminal';
export type CodeRightTabId = 'changes' | 'files' | 'history';

/** True only when the repository actually tracks a remote upstream or has remote branches. */
export function computeHasRemote(gitStatus: GitStatusDto): boolean {
  return (
    Boolean(gitStatus.upstream?.trim()) ||
    gitStatus.ahead > 0 ||
    gitStatus.behind > 0 ||
    gitStatus.branches.some((b) => b.remote || Boolean(b.upstream?.trim()))
  );
}

export interface SelectedDiffTarget {
  filePath: string;
  staged: boolean;
}

export interface TerminalEntry {
  id: string;
  command: string;
  cwd: string;
  exitCode: number;
  durationMs: number;
  truncated: boolean;
  outputLines: string[];
}

function formatError(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  if (typeof err === 'string' && err.trim().length > 0) {
    return err;
  }
  return 'Operation failed';
}

function formatMentionToken(path: string): string {
  return path.includes(' ') ? `@"${path}"` : `@${path}`;
}

function formatCommitDate(unixSeconds: number): string {
  if (!unixSeconds || !Number.isFinite(unixSeconds)) {
    return '';
  }
  try {
    const d = new Date(unixSeconds * 1000);
    const yyyy = d.getFullYear();
    const mm = String(d.getMonth() + 1).padStart(2, '0');
    const dd = String(d.getDate()).padStart(2, '0');
    const hh = String(d.getHours()).padStart(2, '0');
    const min = String(d.getMinutes()).padStart(2, '0');
    return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
  } catch {
    return '';
  }
}

export function LegacyProjectsFallback() {
  const { t, tp } = useI18n();
  const projects = useAppStore((s) => s.projects);
  const navigate = useAppStore((s) => s.navigate);

  return (
    <div className="view-container" data-testid="projects-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navProjects')}</h1>
          <p className="view-subtitle">{t('projectsSubtitle')}</p>
        </div>
        <span className="voice-meta view-count-summary">
          {t('projectsCountSummary', { count: projects.length })}
        </span>
      </header>

      {projects.length === 0 ? (
        <EmptyState message={t('projectsEmpty')} />
      ) : (
        <div className="sheet-list">
          {projects.map((project, index) => (
            <div key={project.id} data-project-id={project.id}>
              {index > 0 ? <div className="sheet-divider" /> : null}
              <div className="project-row">
                <div className="project-row__main">
                  <div className="project-row__title-line">
                    <BrulionIcon name="folder" size={18} className="project-row__icon" aria-hidden="true" />
                    <span className="project-row__name">{project.name}</span>
                    <Chip kind="neutral" icon={<BrulionIcon name="git-branch" size={12} />}>
                      <span className="voice-meta">{project.branch}</span>
                    </Chip>
                  </div>

                  <div className="project-row__path voice-meta">{project.path}</div>

                  <div className="project-row__meta">
                    <Chip kind={project.dirtyCount > 0 ? 'reminder' : 'done'}>
                      <span className="voice-meta">
                        {project.dirtyCount > 0
                          ? t('projectsDirtyFiles', { count: project.dirtyCount })
                          : t('projectsClean')}
                      </span>
                    </Chip>
                    <Chip kind="neutral" icon={<BrulionIcon name="layers" size={12} />}>
                      <span className="voice-meta">
                        {t('projectsWorktrees', { count: project.worktreeCount })}
                      </span>
                    </Chip>
                    <Chip kind={project.openThreads > 0 ? 'agent' : 'neutral'} icon={<BrulionIcon name="sparkles" size={12} />}>
                      <span className="voice-meta">
                        {tp('projectsOpenThreads', project.openThreads)}
                      </span>
                    </Chip>
                  </div>
                </div>

                <div className="project-row__actions">
                  <Button
                    variant="secondary"
                    size="sm"
                    icon={<BrulionIcon name="sparkles" size={14} />}
                    onClick={() =>
                      void navigate({ destination: 'agents', project: project.name })
                    }
                  >
                    {t('projectsOpenAgents')}
                  </Button>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export function CodeView() {
  const native = isTauriRuntime();
  if (!native) {
    return <LegacyProjectsFallback />;
  }
  return <NativeCodeWorkspace />;
}

function NativeCodeWorkspace() {
  const ws = useCodeWorkspace();
  return <CodeWorkspaceBody ws={ws} />;
}

/**
 * Shared Code Mode state machine (projects, git status, diff, checkpoints, files and terminal).
 * Used by the standalone Code workspace and by the unified Agents screen (Changes panel and
 * Terminal dock) so no git / terminal logic is duplicated.
 */
export function useCodeWorkspace() {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);

  const [projects, setProjects] = useState<CodeProjectDto[]>([]);
  const [projectsLoading, setProjectsLoading] = useState(true);
  const [activeProjectId, setActiveProjectId] = useState<string>('');
  const [activeTab, setActiveTab] = useState<CodeTabId>('changes');

  // Add project form
  const [addFormOpen, setAddFormOpen] = useState(false);
  const [newProjectPath, setNewProjectPath] = useState('');
  const [newProjectName, setNewProjectName] = useState('');
  const [addingProject, setAddingProject] = useState(false);

  // Git state
  const [gitStatus, setGitStatus] = useState<GitStatusDto>(DEFAULT_GIT_STATUS);
  const [gitLoading, setGitLoading] = useState(false);
  const [gitBusy, setGitBusy] = useState(false);
  const [gitError, setGitError] = useState('');
  const [selectedDiffTarget, setSelectedDiffTarget] = useState<SelectedDiffTarget | null>(null);
  const [activeDiff, setActiveDiff] = useState<GitDiffDto | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [commitMessage, setCommitMessage] = useState('');
  const [newBranchName, setNewBranchName] = useState('');

  // Checkpoints state
  const [checkpoints, setCheckpoints] = useState<GitCheckpointDto[]>([]);
  const [checkpointLabel, setCheckpointLabel] = useState('');

  // Files & @file search state
  const [fileQuery, setFileQuery] = useState('');
  const [fileList, setFileList] = useState<CodeFileEntryDto[]>([]);
  const [fileTotalCount, setFileTotalCount] = useState(0);
  const [filesLoading, setFilesLoading] = useState(false);
  const [openedFile, setOpenedFile] = useState<CodeFileContentDto | null>(null);
  const [fileReadLoading, setFileReadLoading] = useState(false);

  // Terminal state
  const [termCommand, setTermCommand] = useState('');
  const [termHistory, setTermHistory] = useState<string[]>([]);
  const [termHistoryCursor, setTermHistoryCursor] = useState(-1);
  const [termRunning, setTermRunning] = useState(false);
  const [termEntries, setTermEntries] = useState<TerminalEntry[]>([]);

  // Milestone 10A extended Code IDE state
  const [baseBranch, setBaseBranch] = useState<string | null>(null);
  const [remoteBusy, setRemoteBusy] = useState<'fetch' | 'pull' | 'push' | null>(null);
  const [diffBaseDto, setDiffBaseDto] = useState<GitDiffBaseDto | null>(null);
  const [diffLayout, setDiffLayout] = useState<'unified' | 'split'>('unified');
  const [aiCommitBusy, setAiCommitBusy] = useState(false);
  const [highlightedFile, setHighlightedFile] = useState<CodeHighlightedFileDto | null>(null);
  const [targetLine, setTargetLine] = useState<number | null>(null);
  const [recentFiles, setRecentFiles] = useState<string[]>([]);
  const [threads, setThreads] = useState<CodeThreadItemDto[]>([]);
  const [threadsOpen, setThreadsOpen] = useState(false);
  const [neverAutoSettle, setNeverAutoSettle] = useState(false);
  const [projectScripts, setProjectScripts] = useState<CodeScriptEntryDto[]>([]);
  const [pendingScript, setPendingScript] = useState<CodeScriptEntryDto | null>(null);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? null;

  const notify = useCallback(
    (message: string, tone: 'neutral' | 'success' | 'warning' | 'danger' = 'neutral') => {
      pushToast({
        id: `code-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        message,
        tone,
      });
    },
    [pushToast],
  );

  const loadProjects = useCallback(async (preferProjectId?: string) => {
    setProjectsLoading(true);
    try {
      const list = await codeProjectsList();
      setProjects(list);
      setActiveProjectId((prev) => {
        if (preferProjectId && list.some((p) => p.id === preferProjectId)) {
          return preferProjectId;
        }
        if (prev && list.some((p) => p.id === prev)) {
          return prev;
        }
        return list[0]?.id ?? '';
      });
    } finally {
      setProjectsLoading(false);
    }
  }, []);

  const gitStatusSeqRef = useRef(0);
  const activeProjectIdRef = useRef(activeProjectId);
  activeProjectIdRef.current = activeProjectId;
  const selectedDiffTargetRef = useRef(selectedDiffTarget);
  selectedDiffTargetRef.current = selectedDiffTarget;
  const baseBranchRef = useRef(baseBranch);
  baseBranchRef.current = baseBranch;
  const fileSearchSeqRef = useRef(0);
  const diffReqSeqRef = useRef(0);
  const fileOpenSeqRef = useRef(0);
  const fileSearchTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      gitStatusSeqRef.current += 1;
      fileSearchSeqRef.current += 1;
      diffReqSeqRef.current += 1;
      fileOpenSeqRef.current += 1;
      if (fileSearchTimerRef.current) {
        clearTimeout(fileSearchTimerRef.current);
        fileSearchTimerRef.current = null;
      }
    };
  }, []);

  const syncProjectSummaryFromGitStatus = useCallback(
    (projectId: string, status: GitStatusDto) => {
      const uniqueDirtyCount = status.isGitRepo
        ? new Set([
            ...status.staged.map((e) => e.path),
            ...status.unstaged.map((e) => e.path),
            ...status.untracked.map((e) => e.path),
          ]).size
        : 0;
      setProjects((prev) => {
        let changed = false;
        const next = prev.map((p) => {
          if (p.id !== projectId) return p;
          const nextBranch = status.branch || p.currentBranch;
          if (
            p.isGitRepo === status.isGitRepo &&
            p.currentBranch === nextBranch &&
            p.dirtyCount === uniqueDirtyCount
          ) {
            return p;
          }
          changed = true;
          return {
            ...p,
            isGitRepo: status.isGitRepo,
            currentBranch: nextBranch,
            dirtyCount: uniqueDirtyCount,
          };
        });
        return changed ? next : prev;
      });
    },
    [],
  );

  const commitDirectGitStatus = useCallback(
    (projectId: string, status: GitStatusDto) => {
      if (activeProjectIdRef.current !== projectId) return;
      gitStatusSeqRef.current += 1;
      setGitStatus(status);
      setGitLoading(false);
      syncProjectSummaryFromGitStatus(projectId, status);
    },
    [syncProjectSummaryFromGitStatus],
  );

  const syncSelectedDiffAfterGitStatus = useCallback(
    (projectId: string, status: GitStatusDto, refreshExisting: boolean) => {
      const target = selectedDiffTargetRef.current;
      if (!target) return;
      const stillDirty =
        status.isGitRepo &&
        (target.staged
          ? status.staged.some((e) => e.path === target.filePath)
          : status.unstaged.some((e) => e.path === target.filePath) ||
            status.untracked.some((e) => e.path === target.filePath));
      if (!stillDirty) {
        diffReqSeqRef.current += 1;
        setSelectedDiffTarget(null);
        setActiveDiff(null);
        setDiffBaseDto(null);
        setDiffLoading(false);
        return;
      }
      if (!refreshExisting) return;
      const diffSeq = ++diffReqSeqRef.current;
      void codeGitDiff(projectId, target.filePath, target.staged)
        .then((diff) => {
          if (diffReqSeqRef.current !== diffSeq || activeProjectIdRef.current !== projectId) {
            return;
          }
          setActiveDiff(diff);
          void codeGitDiffBase({
            projectId,
            filePath: target.filePath,
            baseRef: baseBranchRef.current ?? undefined,
            staged: target.staged,
          })
            .then((res) => {
              if (diffReqSeqRef.current === diffSeq && activeProjectIdRef.current === projectId) {
                setDiffBaseDto(res);
              }
            })
            .catch(() => {
              if (diffReqSeqRef.current === diffSeq && activeProjectIdRef.current === projectId) {
                setDiffBaseDto(null);
              }
            });
        })
        .catch(() => {
          // Keep the previously loaded diff on transient background refresh errors.
        });
    },
    [],
  );

  const loadProjectGitAndCheckpoints = useCallback(
    async (
      projectId: string,
      options?: {
        silent?: boolean;
        includeCheckpoints?: boolean;
        refreshSelectedDiff?: boolean;
        preserveOnError?: boolean;
      },
    ) => {
      const seq = ++gitStatusSeqRef.current;
      if (!projectId) {
        setGitStatus(DEFAULT_GIT_STATUS);
        setCheckpoints([]);
        setGitError('');
        setGitLoading(false);
        return;
      }
      const silent = options?.silent ?? false;
      const includeCheckpoints = options?.includeCheckpoints ?? true;
      const refreshSelectedDiff = options?.refreshSelectedDiff ?? false;
      const preserveOnError = options?.preserveOnError ?? silent;
      if (!silent) {
        setGitLoading(true);
      }
      setGitError('');
      try {
        const status = await codeGitStatus(projectId);
        if (gitStatusSeqRef.current !== seq || activeProjectIdRef.current !== projectId) {
          return;
        }
        setGitStatus(status);
        setGitLoading(false);
        syncProjectSummaryFromGitStatus(projectId, status);
        syncSelectedDiffAfterGitStatus(projectId, status, refreshSelectedDiff);
        if (includeCheckpoints) {
          if (status.isGitRepo) {
            try {
              const cp = await codeGitCheckpoint(projectId, { action: 'list' });
              if (gitStatusSeqRef.current !== seq || activeProjectIdRef.current !== projectId) {
                return;
              }
              setCheckpoints(cp.checkpoints);
            } catch {
              // Keep already-loaded git status even if checkpoint listing fails.
            }
          } else {
            setCheckpoints([]);
          }
        }
      } catch (err) {
        if (gitStatusSeqRef.current !== seq || activeProjectIdRef.current !== projectId) {
          return;
        }
        if (!preserveOnError) {
          setGitStatus(DEFAULT_GIT_STATUS);
        }
        setGitError(formatError(err));
      } finally {
        if (gitStatusSeqRef.current === seq) {
          setGitLoading(false);
        }
      }
    },
    [syncProjectSummaryFromGitStatus, syncSelectedDiffAfterGitStatus],
  );

  const refreshGitStatus = useCallback(
    async (options?: { silent?: boolean; projectId?: string }) => {
      const targetProjectId = options?.projectId ?? activeProjectIdRef.current;
      if (!targetProjectId) return;
      await loadProjectGitAndCheckpoints(targetProjectId, {
        silent: options?.silent ?? true,
        includeCheckpoints: false,
        refreshSelectedDiff: true,
        preserveOnError: true,
      });
    },
    [loadProjectGitAndCheckpoints],
  );

  const loadProjectFiles = useCallback(async (projectId: string, query: string) => {
    const seq = ++fileSearchSeqRef.current;
    if (!projectId) {
      setFileList([]);
      setFileTotalCount(0);
      return;
    }
    setFilesLoading(true);
    try {
      const res = await codeFilesList(projectId, { query, limit: 200 });
      if (seq !== fileSearchSeqRef.current) return;
      setFileList(res.files);
      setFileTotalCount(res.totalCount);
    } catch (err) {
      if (seq === fileSearchSeqRef.current) {
        notify(formatError(err), 'danger');
      }
    } finally {
      if (seq === fileSearchSeqRef.current) {
        setFilesLoading(false);
      }
    }
  }, [notify]);

  useEffect(() => {
    void loadProjects();
  }, [loadProjects]);

  // Only the newest scripts load for the still-active project may land: a slow
  // answer for a project switched away from would show (and run) its scripts
  // under the new one.
  const scriptsSeqRef = useRef(0);
  const loadProjectScripts = useCallback(async (projectId: string) => {
    const seq = ++scriptsSeqRef.current;
    if (!projectId) {
      setProjectScripts([]);
      return;
    }
    const isCurrent = () =>
      scriptsSeqRef.current === seq && activeProjectIdRef.current === projectId;
    try {
      const res = await codeScriptsLoad(projectId);
      if (!isCurrent()) return;
      setProjectScripts(Array.isArray(res?.scripts) ? res.scripts : []);
    } catch {
      if (!isCurrent()) return;
      setProjectScripts([]);
    }
  }, []);
  useEffect(
    () => () => {
      // Unmounted: no answer still in flight may land.
      scriptsSeqRef.current += 1;
    },
    [],
  );

  const handleOpenScriptPreview = useCallback(
    async (script: Pick<CodeScriptEntryDto, 'name' | 'previewUrl'>) => {
      const valid = normalizeCodePreviewUrl(script.previewUrl ?? '');
      if (!valid) {
        notify(t('codeModeScriptPreviewInvalid'), 'danger');
        return;
      }
      try {
        await codeOpenPreviewWindow(valid, script.name);
      } catch (err) {
        notify(formatError(err), 'danger');
      }
    },
    [notify, t],
  );

  useEffect(() => {
    if (fileSearchTimerRef.current) {
      clearTimeout(fileSearchTimerRef.current);
      fileSearchTimerRef.current = null;
    }
    diffReqSeqRef.current += 1;
    setSelectedDiffTarget(null);
    setActiveDiff(null);
    setDiffBaseDto(null);
    setDiffLoading(false);
    setOpenedFile(null);
    setFileQuery('');
    setTermEntries([]);
    if (!activeProjectId) {
      gitStatusSeqRef.current += 1;
      setGitStatus(DEFAULT_GIT_STATUS);
      setGitLoading(false);
      setGitError('');
      setCheckpoints([]);
      setFileList([]);
      setFileTotalCount(0);
      scriptsSeqRef.current += 1;
      setProjectScripts([]);
      setPendingScript(null);
      return;
    }
    // The previous project's scripts must not stay pickable while this one's load.
    setProjectScripts([]);
    setPendingScript(null);
    void loadProjectGitAndCheckpoints(activeProjectId);
    void loadProjectFiles(activeProjectId, '');
    void loadProjectScripts(activeProjectId);
  }, [activeProjectId, loadProjectGitAndCheckpoints, loadProjectFiles, loadProjectScripts]);

  const prevActiveTabRef = useRef<CodeTabId>(activeTab);
  useEffect(() => {
    const prev = prevActiveTabRef.current;
    prevActiveTabRef.current = activeTab;
    if (prev !== 'changes' && activeTab === 'changes' && activeProjectId) {
      void refreshGitStatus({ silent: false });
    }
  }, [activeTab, activeProjectId, refreshGitStatus]);

  const hasActiveProject = Boolean(activeProjectId);
  useEffect(() => {
    if (!isTauriRuntime() || !hasActiveProject) return;
    let active = true;
    let unsub: (() => void) | null = null;
    const activeTurns = new Set<string>();
    void subscribeAcpEvents((ev: AcpEventDto) => {
      if (!active) return;
      if (ev.status === 'working' || ev.status === 'waiting_approval') {
        activeTurns.add(ev.sessionId);
        return;
      }
      const turnEnded =
        ev.kind === 'done' ||
        ev.kind === 'error' ||
        (ev.kind === 'status' &&
          (ev.status === 'ready' || ev.status === 'stopped') &&
          (activeTurns.has(ev.sessionId) || /cancel/i.test(ev.message ?? '')));
      if (!turnEnded) return;
      activeTurns.delete(ev.sessionId);
      void refreshGitStatus({ silent: true });
    }).then((fn) => {
      if (active) {
        unsub = fn;
      } else {
        fn();
      }
    });
    return () => {
      active = false;
      unsub?.();
    };
  }, [hasActiveProject, refreshGitStatus]);

  const handleOpenDiff = useCallback(
    async (filePath: string, staged: boolean) => {
      if (!activeProjectId) return;
      const seq = ++diffReqSeqRef.current;
      setSelectedDiffTarget({ filePath, staged });
      setDiffLoading(true);
      try {
        const diff = await codeGitDiff(activeProjectId, filePath, staged);
        if (diffReqSeqRef.current !== seq) return;
        setActiveDiff(diff);
        void codeGitDiffBase({
          projectId: activeProjectId,
          filePath,
          baseRef: baseBranch ?? undefined,
          staged,
        })
          .then((res) => {
            if (diffReqSeqRef.current === seq) {
              setDiffBaseDto(res);
            }
          })
          .catch(() => {
            if (diffReqSeqRef.current === seq) {
              setDiffBaseDto(null);
            }
          });
      } catch (err) {
        if (diffReqSeqRef.current !== seq) return;
        setActiveDiff(null);
        setDiffBaseDto(null);
        notify(formatError(err), 'danger');
      } finally {
        if (diffReqSeqRef.current === seq) {
          setDiffLoading(false);
        }
      }
    },
    [activeProjectId, baseBranch, notify],
  );

  const loadThreads = useCallback(async () => {
    try {
      const res = await codeThreadsList(activeProject?.name);
      setThreads(res.threads);
      setNeverAutoSettle(res.threads.some((th) => th.neverAutoSettle));
    } catch {
      setThreads([]);
    }
  }, [activeProject?.name]);

  useEffect(() => {
    if (activeProjectId) {
      void loadThreads();
    }
  }, [activeProjectId, loadThreads]);

  const handleRemoteOp = async (op: 'fetch' | 'pull' | 'push') => {
    if (!activeProjectId || remoteBusy) return;
    setRemoteBusy(op);
    setGitError('');
    try {
      const res = await codeGitRemoteOp({ projectId: activeProjectId, op });
      if (res.status) commitDirectGitStatus(activeProjectId, res.status);
      const toastKey =
        op === 'fetch'
          ? 'codeModeFetchDoneToast'
          : op === 'pull'
            ? 'codeModePullDoneToast'
            : 'codeModePushDoneToast';
      notify(
        op === 'pull'
          ? t(toastKey, { count: 1 })
          : t(toastKey, { remote: 'origin' }),
        'success',
      );
      await loadProjects(activeProjectId);
    } catch (err) {
      const msg = formatError(err);
      setGitError(msg);
      notify(t('codeModeRemoteFailed', { error: msg }), 'danger');
    } finally {
      setRemoteBusy(null);
    }
  };

  const handleStageHunkPatch = async (patch: string, reverse: boolean, cached: boolean) => {
    if (!activeProjectId) return;
    setGitBusy(true);
    try {
      const nextStatus = await codeGitStageHunk({
        projectId: activeProjectId,
        patch,
        reverse,
        cached,
      });
      commitDirectGitStatus(activeProjectId, nextStatus);
      await loadProjects(activeProjectId);
      if (selectedDiffTarget) {
        await handleOpenDiff(selectedDiffTarget.filePath, selectedDiffTarget.staged);
      }
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleDraftAiCommit = async () => {
    if (!activeProjectId || aiCommitBusy) return;
    setAiCommitBusy(true);
    try {
      const res = await codeGitPr({ projectId: activeProjectId, action: 'draft_ai' });
      const msg = res.draftedCommit || res.draftedTitle || '';
      if (msg) setCommitMessage(msg);
    } catch {
      notify(t('codeModeAiCommitFailed'), 'danger');
    } finally {
      setAiCommitBusy(false);
    }
  };

  const handleOpenInIde = async (ide: OpenInTarget) => {
    if (!activeProjectId) return;
    try {
      const res = await codeOpenInIde({
        projectId: activeProjectId,
        ide,
        relativePath: openedFile?.relativePath,
        line: targetLine ?? undefined,
      });
      if (!res.ok) notify(res.message || t('codeModeOpenInFailed', { editor: ide }), 'warning');
    } catch (err) {
      notify(formatError(err), 'danger');
    }
  };

  const handleThreadAction = async (
    threadPath: string,
    action: 'settle' | 'unsettle' | 'snooze' | 'wake' | 'never_auto_settle',
    opts?: { preset?: SnoozePreset; never?: boolean },
  ) => {
    try {
      await codeThreadsAction({
        threadPath,
        action,
        preset: opts?.preset,
        never: opts?.never,
      });
      await loadThreads();
      if (action === 'settle') notify(t('codeModeThreadSettledToast'), 'neutral');
      if (action === 'snooze') notify(t('codeModeThreadSnoozedToast', { time: opts?.preset ?? '' }), 'neutral');
    } catch (err) {
      notify(formatError(err), 'danger');
    }
  };

  const handleRefreshAll = async () => {
    await loadProjects(activeProjectId);
    if (activeProjectId) {
      await Promise.all([
        loadProjectGitAndCheckpoints(activeProjectId),
        loadProjectFiles(activeProjectId, fileQuery),
        loadProjectScripts(activeProjectId),
      ]);
      if (selectedDiffTarget) {
        await handleOpenDiff(selectedDiffTarget.filePath, selectedDiffTarget.staged);
      }
    }
  };

  const handlePickFolder = async () => {
    const picked = await pickVaultDirectory({ title: t('codeModeAddFolderBtn') });
    if (picked) {
      setAddingProject(true);
      try {
        const added = await codeProjectsAdd(picked);
        await loadProjects(added.id);
        notify(t('codeModeProjectAddedToast', { name: added.name }), 'success');
      } catch (err) {
        notify(formatError(err), 'danger');
      } finally {
        setAddingProject(false);
      }
    } else {
      setAddFormOpen((prev) => !prev);
    }
  };

  const handleAddProjectSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const trimmedPath = newProjectPath.trim();
    if (!trimmedPath) return;
    setAddingProject(true);
    try {
      const added = await codeProjectsAdd(trimmedPath, newProjectName.trim() || undefined);
      setNewProjectPath('');
      setNewProjectName('');
      setAddFormOpen(false);
      await loadProjects(added.id);
      notify(t('codeModeProjectAddedToast', { name: added.name }), 'success');
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setAddingProject(false);
    }
  };

  const handleRemoveProject = async (projectId: string) => {
    try {
      const res = await codeProjectsRemove(projectId);
      if (res.ok) {
        notify(t('codeModeProjectRemovedToast'), 'neutral');
        await loadProjects();
      }
    } catch (err) {
      notify(formatError(err), 'danger');
    }
  };

  const handleStagePaths = async (paths: string[], unstage: boolean) => {
    if (!activeProjectId || paths.length === 0) return;
    setGitBusy(true);
    try {
      const nextStatus = await codeGitStage(activeProjectId, paths, unstage);
      commitDirectGitStatus(activeProjectId, nextStatus);
      await loadProjects(activeProjectId);
      if (selectedDiffTarget && paths.includes(selectedDiffTarget.filePath)) {
        await handleOpenDiff(selectedDiffTarget.filePath, !unstage);
      }
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleDiscardPath = async (filePath: string) => {
    if (!activeProjectId) return;
    setGitBusy(true);
    try {
      await codeGitDiscard(activeProjectId, [filePath]);
      notify(t('codeModeDiscardSuccessToast', { path: filePath }), 'neutral');
      await loadProjectGitAndCheckpoints(activeProjectId);
      await loadProjects(activeProjectId);
      if (selectedDiffTarget?.filePath === filePath) {
        setSelectedDiffTarget(null);
        setActiveDiff(null);
      }
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleCommit = async (event: FormEvent) => {
    event.preventDefault();
    if (!activeProjectId || !commitMessage.trim()) return;
    setGitBusy(true);
    try {
      const res = await codeGitCommit(activeProjectId, commitMessage.trim());
      setCommitMessage('');
      setSelectedDiffTarget(null);
      setActiveDiff(null);
      notify(
        t('codeModeCommitSuccessToast', { sha: res.commitSha.slice(0, 7) || 'HEAD' }),
        'success',
      );
      await loadProjectGitAndCheckpoints(activeProjectId);
      await loadProjects(activeProjectId);
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleSwitchBranch = async (branch: string, create: boolean) => {
    if (!activeProjectId || !branch.trim()) return;
    setGitBusy(true);
    try {
      const res = await codeGitSwitchBranch(activeProjectId, branch.trim(), create);
      if (create) {
        setNewBranchName('');
      }
      notify(t('codeModeBranchSwitchedToast', { branch: res.branch }), 'success');
      await loadProjectGitAndCheckpoints(activeProjectId);
      await loadProjects(activeProjectId);
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleCreateCheckpoint = async (customLabel?: string) => {
    if (!activeProjectId) return;
    setGitBusy(true);
    try {
      const res = await codeGitCheckpoint(activeProjectId, {
        action: 'create',
        label: (customLabel ?? checkpointLabel).trim() || undefined,
      });
      setCheckpoints(res.checkpoints);
      setCheckpointLabel('');
      notify(res.message || t('codeModeCheckpointCreatedToast'), 'success');
      await loadProjectGitAndCheckpoints(activeProjectId);
      await loadProjects(activeProjectId);
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleApplyCheckpoint = async (stashRef: string) => {
    if (!activeProjectId) return;
    setGitBusy(true);
    try {
      const res = await codeGitCheckpoint(activeProjectId, {
        action: 'apply',
        stashRef,
      });
      setCheckpoints(res.checkpoints);
      notify(t('codeModeCheckpointAppliedToast', { ref: stashRef }), 'success');
      await loadProjectGitAndCheckpoints(activeProjectId);
      await loadProjects(activeProjectId);
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setGitBusy(false);
    }
  };

  const handleFileSearchChange = (value: string) => {
    setFileQuery(value);
    if (fileSearchTimerRef.current) {
      clearTimeout(fileSearchTimerRef.current);
      fileSearchTimerRef.current = null;
    }
    if (!activeProjectId) return;
    const targetProjectId = activeProjectId;
    fileSearchTimerRef.current = setTimeout(() => {
      fileSearchTimerRef.current = null;
      void loadProjectFiles(targetProjectId, value);
    }, 180);
  };

  const handleOpenFile = async (
    relativePath: string,
    line?: number,
    projectIdOverride?: string,
  ) => {
    const targetProjectId = projectIdOverride ?? activeProjectId;
    if (!targetProjectId) return;
    const seq = ++fileOpenSeqRef.current;
    setFileReadLoading(true);
    setTargetLine(line ?? null);
    setRecentFiles((prev) => [relativePath, ...prev.filter((p) => p !== relativePath)].slice(0, 12));
    try {
      const content = await codeFileRead(targetProjectId, relativePath);
      if (fileOpenSeqRef.current !== seq) return;
      setOpenedFile(content);
      setHighlightedFile(null);
      void codeFileHighlight(targetProjectId, relativePath)
        .then((hl) => {
          if (fileOpenSeqRef.current === seq) {
            setHighlightedFile(hl);
          }
        })
        .catch(() => {
          if (fileOpenSeqRef.current === seq) {
            setHighlightedFile(null);
          }
        });
    } catch (err) {
      if (fileOpenSeqRef.current !== seq) return;
      notify(formatError(err), 'danger');
    } finally {
      if (fileOpenSeqRef.current === seq) {
        setFileReadLoading(false);
      }
    }
  };

  const handleCopyMention = async (relativePath: string) => {
    const token = formatMentionToken(relativePath);
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(token);
      }
      notify(t('codeModeMentionCopiedToast', { path: relativePath }), 'success');
    } catch {
      notify(t('codeModeMentionCopiedToast', { path: relativePath }), 'neutral');
    }
  };

  const handleTerminalSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const cmd = termCommand.trim();
    if (!activeProjectId || !cmd || termRunning) return;

    setTermRunning(true);
    setTermHistory((prev) => [cmd, ...prev.filter((item) => item !== cmd)].slice(0, 50));
    setTermHistoryCursor(-1);
    setTermCommand('');

    try {
      const res = await codeTerminalExec(activeProjectId, cmd, { cols: 120, rows: 40 });
      setTermEntries((prev) => [
        ...prev,
        {
          id: `term-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
          command: cmd,
          cwd: res.cwd,
          exitCode: res.exitCode,
          durationMs: res.durationMs,
          truncated: res.truncated,
          outputLines: res.outputLines,
        },
      ]);
    } catch (err) {
      setTermEntries((prev) => [
        ...prev,
        {
          id: `term-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
          command: cmd,
          cwd: activeProject?.rootPath ?? '',
          exitCode: -1,
          durationMs: 0,
          truncated: false,
          outputLines: [formatError(err)],
        },
      ]);
    } finally {
      setTermRunning(false);
    }
  };

  const handleTerminalKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowUp') {
      if (termHistory.length === 0) return;
      event.preventDefault();
      const next = Math.min(termHistoryCursor + 1, termHistory.length - 1);
      setTermHistoryCursor(next);
      setTermCommand(termHistory[next] ?? '');
    } else if (event.key === 'ArrowDown') {
      if (termHistoryCursor < 0) return;
      event.preventDefault();
      const next = termHistoryCursor - 1;
      setTermHistoryCursor(next);
      setTermCommand(next >= 0 ? (termHistory[next] ?? '') : '');
    }
  };

  const totalDirty =
    gitStatus.staged.length + gitStatus.unstaged.length + gitStatus.untracked.length;
  const unstagedAndUntrackedPaths = [
    ...gitStatus.unstaged.map((e) => e.path),
    ...gitStatus.untracked.map((e) => e.path),
  ];

  const projectsRef = useRef(projects);
  projectsRef.current = projects;

  /**
   * Switches the workspace to a git worktree. Re-uses an already registered project rooted at
   * the worktree path, otherwise registers the worktree as a new Code project first.
   */
  const activateWorktree = useCallback(
    async (worktreePath: string, opts?: { silent?: boolean }) => {
      const trimmed = worktreePath.trim();
      if (!trimmed) return;
      const existing = projectsRef.current.find((p) => p.rootPath === trimmed);
      if (existing) {
        setActiveProjectId(existing.id);
        return;
      }
      setAddingProject(true);
      try {
        const added = await codeProjectsAdd(trimmed);
        await loadProjects(added.id);
        if (!opts?.silent) {
          notify(t('codeModeProjectAddedToast', { name: added.name }), 'success');
        }
      } catch (err) {
        if (!opts?.silent) {
          notify(formatError(err), 'danger');
        }
      } finally {
        setAddingProject(false);
      }
    },
    [loadProjects, notify, t],
  );

  return {
    projects,
    projectsLoading,
    activeProjectId,
    setActiveProjectId,
    activeProject,
    activeTab,
    setActiveTab,
    addFormOpen,
    setAddFormOpen,
    newProjectPath,
    setNewProjectPath,
    newProjectName,
    setNewProjectName,
    addingProject,
    gitStatus,
    gitLoading,
    gitBusy,
    gitError,
    selectedDiffTarget,
    activeDiff,
    diffLoading,
    commitMessage,
    setCommitMessage,
    newBranchName,
    setNewBranchName,
    checkpoints,
    checkpointLabel,
    setCheckpointLabel,
    fileQuery,
    fileList,
    fileTotalCount,
    filesLoading,
    openedFile,
    fileReadLoading,
    termCommand,
    setTermCommand,
    termRunning,
    termEntries,
    setTermEntries,
    totalDirty,
    unstagedAndUntrackedPaths,
    loadProjects,
    handleOpenDiff,
    handleRefreshAll,
    handlePickFolder,
    handleAddProjectSubmit,
    handleRemoveProject,
    handleStagePaths,
    handleDiscardPath,
    handleCommit,
    handleSwitchBranch,
    handleCreateCheckpoint,
    handleApplyCheckpoint,
    handleFileSearchChange,
    handleOpenFile,
    handleCopyMention,
    handleTerminalSubmit,
    handleTerminalKeyDown,
    activateWorktree,
    baseBranch,
    setBaseBranch,
    remoteBusy,
    handleRemoteOp,
    diffBaseDto,
    diffLayout,
    setDiffLayout,
    aiCommitBusy,
    handleDraftAiCommit,
    handleStageHunkPatch,
    highlightedFile,
    targetLine,
    setTargetLine,
    recentFiles,
    threads,
    threadsOpen,
    setThreadsOpen,
    neverAutoSettle,
    setNeverAutoSettle,
    handleThreadAction,
    handleOpenInIde,
    projectScripts,
    setProjectScripts,
    handleOpenScriptPreview,
    pendingScript,
    setPendingScript,
    loadProjectGitAndCheckpoints,
    refreshGitStatus,
  };
}

export type CodeWorkspace = ReturnType<typeof useCodeWorkspace>;

/** Changes list, commit box and unified diff viewer for the active Code project. */
export function CodeChangesPanel({ ws }: { ws: CodeWorkspace }) {
  const { t } = useI18n();
  const {
    gitStatus,
    gitLoading,
    gitBusy,
    selectedDiffTarget,
    activeDiff,
    diffBaseDto,
    diffLayout,
    setDiffLayout,
    diffLoading,
    commitMessage,
    setCommitMessage,
    aiCommitBusy,
    handleDraftAiCommit,
    handleStageHunkPatch,
    totalDirty,
    unstagedAndUntrackedPaths,
    handleOpenDiff,
    handleStagePaths,
    handleDiscardPath,
    handleCommit,
  } = ws;

  const [changesFilter, setChangesFilter] = useState('');
  const [treeMode, setTreeMode] = useState(false);
  const [revertConfirmHunk, setRevertConfirmHunk] = useState<number | null>(null);
  const [pickedLines, setPickedLines] = useState<{ hunkIdx: number; indices: Set<number> } | null>(null);

  const diffInvisibleSummary = useMemo(() => {
    if (!activeDiff || activeDiff.isBinary) return null;
    const chunks: string[] = [activeDiff.filePath];
    for (const hunk of activeDiff.hunks) {
      for (const line of hunk.lines) {
        chunks.push(line.text);
      }
    }
    const summary = detectInvisibleCharsInMany(chunks);
    return summary.total > 0 ? summary : null;
  }, [activeDiff]);

  useEffect(() => {
    setPickedLines(null);
    setRevertConfirmHunk(null);
  }, [selectedDiffTarget?.filePath, selectedDiffTarget?.staged]);

  const filterMatch = (path: string) => {
    const q = changesFilter.trim().toLowerCase();
    return !q || path.toLowerCase().includes(q);
  };

  const filteredStaged = gitStatus.staged.filter((e) => filterMatch(e.path));
  const filteredUnstaged = gitStatus.unstaged.filter((e) => filterMatch(e.path));
  const filteredUntracked = gitStatus.untracked.filter((e) => filterMatch(e.path));

  const toggleLinePick = (hunkIdx: number, lineIdx: number) => {
    setPickedLines((prev) => {
      if (!prev || prev.hunkIdx !== hunkIdx) {
        return { hunkIdx, indices: new Set([lineIdx]) };
      }
      const next = new Set(prev.indices);
      if (next.has(lineIdx)) next.delete(lineIdx);
      else next.add(lineIdx);
      return next.size === 0 ? null : { hunkIdx, indices: next };
    });
  };

  const renderFileChangeRow = (entry: GitFileEntryDto, kind: 'staged' | 'unstaged' | 'untracked') => {
    const stagedFlag = kind === 'staged';
    const isSelected =
      selectedDiffTarget?.filePath === entry.path && selectedDiffTarget.staged === stagedFlag;
    return (
      <div
        key={`${kind}:${entry.path}`}
        className={`code-change-row ${isSelected ? 'code-change-row--active' : ''}`.trim()}
        data-testid={`code-change-row-${kind}-${entry.path}`}
      >
        <button
          type="button"
          className="code-change-row__select"
          onClick={() => void handleOpenDiff(entry.path, stagedFlag)}
          data-testid={`code-diff-open-${kind}-${entry.path}`}
        >
          <span className={`code-status-badge code-status-badge--${entry.status}`}>
            {entry.letter}
          </span>
          <span className="code-change-row__path">{entry.path}</span>
        </button>

        <div className="code-change-row__actions">
          {kind === 'staged' ? (
            <Button
              variant="ghost"
              size="sm"
              disabled={gitBusy}
              icon={<BrulionIcon name="minus" size={12} />}
              onClick={() => void handleStagePaths([entry.path], true)}
              data-testid={`code-unstage-${entry.path}`}
            >
              {t('codeModeUnstageBtn')}
            </Button>
          ) : (
            <>
              <Button
                variant="ghost"
                size="sm"
                disabled={gitBusy}
                icon={<BrulionIcon name="plus" size={12} />}
                onClick={() => void handleStagePaths([entry.path], false)}
                data-testid={`code-stage-${entry.path}`}
              >
                {t('codeModeStageBtn')}
              </Button>
              {kind === 'unstaged' ? (
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={gitBusy}
                  icon={<BrulionIcon name="rotate-ccw" size={12} />}
                  onClick={() => void handleDiscardPath(entry.path)}
                  data-testid={`code-discard-${entry.path}`}
                >
                  {t('codeModeDiscardBtn')}
                </Button>
              ) : null}
            </>
          )}
        </div>
      </div>
    );
  };

  return (
    <div className="code-changes-layout" data-testid="code-changes-panel">
      {gitLoading ? (
        <div className="code-center-state">
          <Spinner size={20} />
        </div>
      ) : !gitStatus.isGitRepo ? (
        <EmptyState message={t('codeModeNotGitRepo')} />
      ) : (
        <>
          <div className="code-changes-sidebar">
            <div className="cide-changes-filter">
              <input
                type="search"
                className="b-input"
                value={changesFilter}
                placeholder={t('codeModeFilterChangesPlaceholder')}
                data-testid="code-changes-filter-input"
                onChange={(e) => setChangesFilter(e.target.value)}
              />
              <button
                type="button"
                className="m10a-iconbtn"
                aria-label={treeMode ? t('codeModeChangesAsList') : t('codeModeChangesAsTree')}
                aria-pressed={treeMode}
                title={treeMode ? t('codeModeChangesAsList') : t('codeModeChangesAsTree')}
                data-testid="code-changes-tree-toggle"
                onClick={() => setTreeMode((v) => !v)}
              >
                {treeMode ? <ListTree size={14} /> : <ListFilter size={14} />}
              </button>
            </div>

            <form
              className="code-commit-box"
              onSubmit={(e) => void handleCommit(e)}
              data-testid="code-commit-form"
            >
              <div className="cide-commit-wrap">
                <textarea
                  className="b-input code-commit-box__input"
                  rows={2}
                  value={commitMessage}
                  onChange={(e) => setCommitMessage(e.target.value)}
                  placeholder={t('codeModeCommitPlaceholder')}
                  data-testid="code-commit-input"
                />
                <button
                  type="button"
                  className="m10a-iconbtn m10a-iconbtn--agent cide-commit-ai"
                  disabled={aiCommitBusy || gitStatus.staged.length === 0}
                  title={
                    gitStatus.staged.length === 0
                      ? t('codeModeAiCommitNeedsStaged')
                      : t('codeModeAiCommitBtn')
                  }
                  aria-label={t('codeModeAiCommitBtn')}
                  data-testid="code-ai-commit-btn"
                  onClick={() => void handleDraftAiCommit()}
                >
                  {aiCommitBusy ? <Spinner size={13} /> : <Sparkles size={14} />}
                </button>
              </div>
              <div className="code-commit-box__actions">
                <Button
                  type="submit"
                  variant={
                    gitStatus.staged.length > 0 && commitMessage.trim().length > 0
                      ? 'primary'
                      : 'secondary'
                  }
                  size="sm"
                  disabled={
                    gitBusy || !commitMessage.trim() || gitStatus.staged.length === 0
                  }
                  icon={<BrulionIcon name="check" size={14} />}
                  data-testid="code-commit-btn"
                >
                  {t('codeModeCommitBtn')}
                </Button>
                {unstagedAndUntrackedPaths.length > 0 ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={gitBusy}
                    onClick={() =>
                      void handleStagePaths(unstagedAndUntrackedPaths, false)
                    }
                    data-testid="code-stage-all-btn"
                  >
                    {t('codeModeStageAllBtn')}
                  </Button>
                ) : null}
              </div>
            </form>

            {totalDirty === 0 ? (
              <p className="voice-meta code-changes-clean" data-testid="code-clean-msg">
                {t('codeModeNoChanges')}
              </p>
            ) : (
              <div className={`code-changes-groups ${treeMode ? 'cide-changes--tree' : ''}`.trim()}>
                {filteredStaged.length > 0 ? (
                  <div className="code-changes-group" data-testid="code-staged-list">
                    <div className="code-changes-group__title voice-meta">
                      {t('codeModeStagedHeading', { count: filteredStaged.length })}
                    </div>
                    {filteredStaged.map((entry) =>
                      renderFileChangeRow(entry, 'staged'),
                    )}
                  </div>
                ) : null}

                {filteredUnstaged.length > 0 ? (
                  <div className="code-changes-group" data-testid="code-unstaged-list">
                    <div className="code-changes-group__title voice-meta">
                      {t('codeModeUnstagedHeading', {
                        count: filteredUnstaged.length,
                      })}
                    </div>
                    {filteredUnstaged.map((entry) =>
                      renderFileChangeRow(entry, 'unstaged'),
                    )}
                  </div>
                ) : null}

                {filteredUntracked.length > 0 ? (
                  <div className="code-changes-group" data-testid="code-untracked-list">
                    <div className="code-changes-group__title voice-meta">
                      {t('codeModeUntrackedHeading', {
                        count: filteredUntracked.length,
                      })}
                    </div>
                    {filteredUntracked.map((entry) =>
                      renderFileChangeRow(entry, 'untracked'),
                    )}
                  </div>
                ) : null}
              </div>
            )}
          </div>

          <div className="code-diff-pane" data-testid="code-diff-viewer">
            {diffLoading ? (
              <div className="code-center-state">
                <Spinner size={18} />
              </div>
            ) : !selectedDiffTarget || !activeDiff ? (
              <EmptyState message={t('codeModeDiffSelectFile')} />
            ) : (
              <>
                <div className="code-diff-pane__header">
                  <span className="code-diff-pane__path">
                    {renderInvisibleChunk(activeDiff.filePath, 'diff-path')}
                  </span>
                  <Chip kind={activeDiff.staged ? 'done' : 'reminder'}>
                    <span className="voice-meta">
                      {activeDiff.staged
                        ? t('codeModeDiffStagedBadge')
                        : t('codeModeDiffWorkingBadge')}
                    </span>
                  </Chip>
                  <SegmentedControl<'unified' | 'split'>
                    ariaLabel={t('codeModeDiffViewAria')}
                    testIdPrefix="code-diff-layout"
                    value={diffLayout}
                    onChange={setDiffLayout}
                    options={[
                      { value: 'unified', label: t('codeModeDiffUnified') },
                      { value: 'split', label: t('codeModeDiffSplit') },
                    ]}
                  />
                </div>
                {activeDiff.truncated ? (
                  <div
                    className="code-diff-truncated-banner"
                    role="status"
                    data-testid="code-diff-truncated-banner"
                  >
                    <BrulionIcon name="circle-alert" size={14} aria-hidden="true" />
                    <span>{t('codeModeDiffTruncated')}</span>
                  </div>
                ) : null}
                {diffInvisibleSummary ? (
                  <div
                    className={`invisible-char-banner invisible-char-banner--${diffInvisibleSummary.hasBidi ? 'bidi' : 'zero-width'}`}
                    role="alert"
                    data-testid="code-diff-invisible-warning"
                    data-severity={diffInvisibleSummary.hasBidi ? 'bidi' : 'zero-width'}
                  >
                    <BrulionIcon name="circle-alert" size={14} aria-hidden="true" />
                    <span>
                      {t(
                        diffInvisibleSummary.hasBidi
                          ? 'codeModeDiffInvisibleBidiWarning'
                          : 'codeModeDiffInvisibleZeroWidthWarning',
                        {
                          count: diffInvisibleSummary.total,
                          codes: formatInvisibleCodeList(diffInvisibleSummary),
                        },
                      )}
                    </span>
                  </div>
                ) : null}
                {activeDiff.isBinary ? (
                  <EmptyState message={t('codeModeDiffBinary')} />
                ) : activeDiff.hunks.length === 0 ? (
                  <EmptyState message={t('codeModeDiffEmpty')} />
                ) : (
                  <div className={`code-diff-hunks cide-diff--${diffLayout}`}>
                    {activeDiff.hunks.map((hunk, hunkIdx) => {
                      const richHunk = diffBaseDto?.hunks[hunkIdx];
                      const hunkPatch =
                        richHunk?.rawPatch ||
                        buildHunkPatch(activeDiff.filePath, hunk.header, hunk.lines);
                      return (
                        <div
                          key={`${hunk.header}-${hunkIdx}`}
                          className="code-diff-hunk"
                          data-testid={`code-diff-hunk-${hunkIdx}`}
                        >
                          <div className="code-diff-hunk__header">
                            <span className="cide-mono">{hunk.header}</span>
                            <div className="cide-hunk__actions">
                              {activeDiff.staged ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  disabled={gitBusy}
                                  icon={<Minus size={12} />}
                                  data-testid={`code-hunk-unstage-${hunkIdx}`}
                                  onClick={() => void handleStageHunkPatch(hunkPatch, true, true)}
                                >
                                  {t('codeModeUnstageHunkBtn')}
                                </Button>
                              ) : (
                                <>
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    disabled={gitBusy}
                                    icon={<Plus size={12} />}
                                    data-testid={`code-hunk-stage-${hunkIdx}`}
                                    onClick={() => void handleStageHunkPatch(hunkPatch, false, true)}
                                  >
                                    {t('codeModeStageHunkBtn')}
                                  </Button>
                                  <Button
                                    type="button"
                                    variant="danger"
                                    size="sm"
                                    disabled={gitBusy}
                                    icon={<Undo2 size={12} />}
                                    data-testid={`code-hunk-revert-${hunkIdx}`}
                                    onClick={() => setRevertConfirmHunk(hunkIdx)}
                                  >
                                    {t('codeModeRevertHunkBtn')}
                                  </Button>
                                </>
                              )}
                            </div>
                          </div>

                          {revertConfirmHunk === hunkIdx ? (
                            <M10aInlineConfirm
                              message={t('codeModeRevertHunkConfirm')}
                              confirmLabel={t('codeModeRevertHunkBtn')}
                              cancelLabel={t('cancel')}
                              danger
                              onConfirm={() => {
                                setRevertConfirmHunk(null);
                                void handleStageHunkPatch(hunkPatch, true, false);
                              }}
                              onCancel={() => setRevertConfirmHunk(null)}
                            />
                          ) : null}

                          <div className="code-diff-hunk__lines">
                            {hunk.lines.map((line, lineIdx) => {
                              const richLine = richHunk?.lines[lineIdx];
                              const picked =
                                pickedLines?.hunkIdx === hunkIdx && pickedLines.indices.has(lineIdx);
                              const canPick = line.kind === 'add' || line.kind === 'del';
                              const lineInvisible = detectInvisibleChars(line.text);
                              return (
                                <div
                                  key={`${hunkIdx}-${lineIdx}`}
                                  className={`code-diff-line code-diff-line--${line.kind} cide-line`}
                                  data-kind={line.kind === 'context' ? 'ctx' : line.kind}
                                  data-picked={picked ? 'true' : undefined}
                                  data-has-invisible={lineInvisible.total > 0 ? 'true' : undefined}
                                >
                                  {canPick ? (
                                    <button
                                      type="button"
                                      className="cide-line__pick"
                                      aria-pressed={picked}
                                      aria-label={t('codeModePickLineAria', { line: line.newLine ?? line.oldLine ?? lineIdx + 1 })}
                                      data-testid={`code-line-pick-${hunkIdx}-${lineIdx}`}
                                      onClick={() => toggleLinePick(hunkIdx, lineIdx)}
                                    />
                                  ) : (
                                    <span className="cide-line__pick-empty" aria-hidden="true" />
                                  )}
                                  <span className="code-diff-line__num">
                                    {line.oldLine ?? ''}
                                  </span>
                                  <span className="code-diff-line__num">
                                    {line.newLine ?? ''}
                                  </span>
                                  <span className="code-diff-line__prefix">
                                    {line.prefix}
                                  </span>
                                  <span className="code-diff-line__text">
                                    {renderHighlightedText(line.text, richLine?.tokens)}
                                    {lineInvisible.total > 0 ? (
                                      <span
                                        className={`code-diff-line__invisible-badge code-diff-line__invisible-badge--${lineInvisible.hasBidi ? 'bidi' : 'zero-width'}`}
                                        data-testid={`code-diff-line-invisible-${hunkIdx}-${lineIdx}`}
                                        title={formatInvisibleCodeList(lineInvisible)}
                                      >
                                        {t('invisibleCharLineBadge', { count: lineInvisible.total })}
                                      </span>
                                    ) : null}
                                  </span>
                                </div>
                              );
                            })}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}

                {pickedLines && activeDiff.hunks[pickedLines.hunkIdx] ? (
                  <div className="m10a-pill cide-linesbar" data-testid="code-lines-bar">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      onClick={() => {
                        const hunk = activeDiff.hunks[pickedLines.hunkIdx]!;
                        const patch = buildHunkPatch(
                          activeDiff.filePath,
                          hunk.header,
                          hunk.lines,
                          pickedLines.indices,
                          activeDiff.staged,
                        );
                        setPickedLines(null);
                        void handleStageHunkPatch(patch, activeDiff.staged, true);
                      }}
                    >
                      {activeDiff.staged
                        ? t('codeModeUnstageLinesBtn', { count: pickedLines.indices.size })
                        : t('codeModeStageLinesBtn', { count: pickedLines.indices.size })}
                    </Button>
                    <button
                      type="button"
                      className="m10a-iconbtn"
                      aria-label={t('close')}
                      onClick={() => setPickedLines(null)}
                    >
                      <X size={13} />
                    </button>
                  </div>
                ) : null}
              </>
            )}
          </div>
        </>
      )}
    </div>
  );
}

/** Integrated PTY + fallback decoded terminal for the active Code project. */
export function CodeTerminalPanel({
  ws,
  onOpenFile,
}: {
  ws: CodeWorkspace;
  onOpenFile?: (path: string, line?: number) => void;
}) {
  return (
    <EnhancedCodeTerminalPanel
      ws={ws}
      onOpenFile={onOpenFile}
      pendingScript={ws.pendingScript}
      onPendingScriptHandled={() => ws.setPendingScript(null)}
    />
  );
}

function matchStoreThreadForPath(path: string, codeThreads: CodeThreadItemDto[]): string | null {
  const storeThreads = useAppStore.getState().agentThreads;
  const normalized = path.trim();
  const baseName = normalized.split('/').pop()?.replace(/\.md$/i, '') ?? '';
  const item = codeThreads.find((th) => th.path === normalized);
  const match =
    storeThreads.find(
      (th) =>
        th.id === normalized ||
        th.id === baseName ||
        (item !== undefined &&
          th.title === item.title &&
          (!item.project || th.project === item.project)),
    ) ?? null;
  return match?.id ?? null;
}

function resolveTargetCodeThread(
  codeThreads: CodeThreadItemDto[],
  selectedThreadPath?: string | null,
): CodeThreadItemDto | null {
  if (selectedThreadPath) {
    const exact = codeThreads.find((th) => th.path === selectedThreadPath);
    if (exact) return exact;
  }
  const { activeThreadId, agentThreads } = useAppStore.getState();
  if (activeThreadId) {
    const active = agentThreads.find((th) => th.id === activeThreadId);
    if (active) {
      const matched = codeThreads.find(
        (th) =>
          th.path === active.id ||
          th.path.endsWith(`/${active.id}.md`) ||
          (th.title === active.title && th.project === active.project),
      );
      if (matched) return matched;
    }
  }
  return (
    codeThreads.find((th) => th.section === 'active' || th.section === 'pinned') ??
    codeThreads[0] ??
    null
  );
}

/** Reusable Files, Repo Search & Syntax-Highlighted Viewer panel for the active Code project. */
export function CodeFilesPanel({
  ws,
  sideTab: controlledSideTab,
  onSideTabChange,
  findOpen: controlledFindOpen,
  onFindOpenChange,
}: {
  ws: CodeWorkspace;
  sideTab?: 'files' | 'search';
  onSideTabChange?: (tab: 'files' | 'search') => void;
  findOpen?: boolean;
  onFindOpenChange?: (open: boolean) => void;
}) {
  const { t } = useI18n();
  const {
    activeProject,
    fileQuery,
    fileList,
    fileTotalCount,
    filesLoading,
    openedFile,
    fileReadLoading,
    highlightedFile,
    targetLine,
    handleFileSearchChange,
    handleOpenFile,
    handleCopyMention,
  } = ws;

  const [uncontrolledSideTab, setUncontrolledSideTab] = useState<'files' | 'search'>('files');
  const filesSideTab = controlledSideTab ?? uncontrolledSideTab;
  const setFilesSideTab = (next: 'files' | 'search') => {
    setUncontrolledSideTab(next);
    onSideTabChange?.(next);
  };

  const [uncontrolledFindOpen, setUncontrolledFindOpen] = useState(false);
  const fileFindOpen = controlledFindOpen ?? uncontrolledFindOpen;
  const setFileFindOpen = (next: boolean) => {
    setUncontrolledFindOpen(next);
    onFindOpenChange?.(next);
  };

  const [fileFindQuery, setFileFindQuery] = useState('');
  const [fileFindCase, setFileFindCase] = useState(false);
  const [fileFindIdx, setFileFindIdx] = useState(0);
  const fileSourcePreRef = useRef<HTMLPreElement | null>(null);

  const fileFindMatches = useMemo(() => {
    const q = fileFindQuery.trim();
    if (!fileFindOpen || !q || !openedFile) return [];
    const needle = fileFindCase ? q : q.toLowerCase();
    const lines = openedFile.content.split('\n');
    const hits: number[] = [];
    lines.forEach((ln, idx) => {
      const hay = fileFindCase ? ln : ln.toLowerCase();
      if (hay.includes(needle)) hits.push(idx + 1);
    });
    return hits;
  }, [fileFindOpen, fileFindQuery, fileFindCase, openedFile]);

  const activeFindLine =
    fileFindMatches.length > 0 ? (fileFindMatches[fileFindIdx] ?? null) : null;

  useEffect(() => {
    const lineToFocus = targetLine ?? activeFindLine;
    if (!lineToFocus || !openedFile) return;
    const container = fileSourcePreRef.current;
    if (!container) return;
    const targetEl = container.querySelector<HTMLElement>('[data-target="true"]');
    targetEl?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
  }, [openedFile, targetLine, activeFindLine]);

  if (!activeProject) {
    return <EmptyState message={t('codeModeSelectProjectPrompt')} />;
  }

  return (
    <div className="code-files-layout" data-testid="code-files-panel">
      <div className="code-files-sidebar">
        <SegmentedControl<'files' | 'search'>
          ariaLabel={t('codeModeSideTabsAria')}
          testIdPrefix="code-side-tab"
          value={filesSideTab}
          onChange={setFilesSideTab}
          options={[
            { value: 'files', label: t('codeModeSideTabFiles') },
            { value: 'search', label: t('codeModeSideTabSearch') },
          ]}
        />

        {filesSideTab === 'search' ? (
          <CodeSearchPanel
            projectId={activeProject.id}
            onOpenMatch={(path, line) => void handleOpenFile(path, line)}
          />
        ) : (
          <>
            <div className="code-files-search">
              <BrulionIcon
                name="search"
                size={14}
                className="code-files-search__icon"
                aria-hidden="true"
              />
              <input
                type="text"
                className="b-input code-files-search__input"
                value={fileQuery}
                onChange={(e) => handleFileSearchChange(e.target.value)}
                placeholder={t('codeModeFilesSearchPlaceholder')}
                data-testid="code-files-search-input"
              />
            </div>
            <div className="voice-meta code-files-count">
              {t('codeModeFilesCount', {
                shown: fileList.length,
                total: fileTotalCount,
              })}
            </div>

            {filesLoading ? (
              <div className="code-center-state">
                <Spinner size={16} />
              </div>
            ) : fileList.length === 0 ? (
              <p className="voice-meta code-rail__empty">{t('codeModeFilesEmpty')}</p>
            ) : (
              <div className="code-files-list" data-testid="code-files-list">
                {fileList.map((file) => {
                  const selected = openedFile?.relativePath === file.path;
                  return (
                    <button
                      key={file.path}
                      type="button"
                      className={`code-file-row ${selected ? 'code-file-row--active' : ''}`.trim()}
                      onClick={() => void handleOpenFile(file.path)}
                      data-testid={`code-file-row-${file.path}`}
                    >
                      <span className="code-file-row__path">{file.path}</span>
                      {file.language ? (
                        <span className="code-file-row__lang voice-meta">{file.language}</span>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            )}
          </>
        )}
      </div>

      <div className="code-file-viewer" data-testid="code-file-viewer">
        {fileReadLoading ? (
          <div className="code-center-state">
            <Spinner size={18} />
          </div>
        ) : !openedFile ? (
          <EmptyState message={t('codeModeFileSelectPrompt')} />
        ) : (
          <>
            <div className="code-file-viewer__header">
              <div className="code-file-viewer__meta">
                <span className="code-file-viewer__path">{openedFile.relativePath}</span>
                {openedFile.language ? (
                  <Chip kind="neutral">
                    <span className="voice-meta">{openedFile.language}</span>
                  </Chip>
                ) : null}
                <span className="voice-meta">
                  {t('codeModeFileLinesCount', { count: openedFile.lineCount })}
                </span>
              </div>
              <div className="cide-row">
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('codeModeFindInFile')}
                  title={t('codeModeFindInFile')}
                  aria-pressed={fileFindOpen}
                  data-testid="code-find-open-btn"
                  onClick={() => setFileFindOpen(!fileFindOpen)}
                >
                  <Search size={14} />
                </button>
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<BrulionIcon name="copy" size={13} />}
                  onClick={() => void handleCopyMention(openedFile.relativePath)}
                  data-testid="code-copy-mention-btn"
                >
                  {t('codeModeCopyMentionBtn')}
                </Button>
              </div>
            </div>
            {fileFindOpen ? (
              <M10aFindBar
                query={fileFindQuery}
                onQueryChange={(q) => {
                  setFileFindQuery(q);
                  setFileFindIdx(0);
                }}
                current={fileFindIdx}
                total={fileFindMatches.length}
                onPrev={() =>
                  setFileFindIdx((i) =>
                    fileFindMatches.length
                      ? (i - 1 + fileFindMatches.length) % fileFindMatches.length
                      : 0,
                  )
                }
                onNext={() =>
                  setFileFindIdx((i) =>
                    fileFindMatches.length ? (i + 1) % fileFindMatches.length : 0,
                  )
                }
                onClose={() => {
                  setFileFindOpen(false);
                  setFileFindQuery('');
                }}
                placeholder={t('codeModeFindPlaceholder')}
                ariaLabel={t('codeModeFindInFile')}
                caseSensitive={fileFindCase}
                onToggleCase={() => setFileFindCase((v) => !v)}
                variant="sticky"
                testIdPrefix="code-find"
              />
            ) : null}
            {openedFile.truncated ? (
              <div className="voice-meta code-file-viewer__notice">
                {t('codeModeFileTruncatedNotice')}
              </div>
            ) : null}
            <pre
              ref={fileSourcePreRef}
              className="code-source-pre"
              data-testid="code-file-source"
            >
              {openedFile.content.split('\n').map((line, idx) => {
                const lineNum = idx + 1;
                const hlLine =
                  highlightedFile?.path === openedFile.relativePath
                    ? highlightedFile.lines[idx]
                    : undefined;
                const isTarget =
                  targetLine === lineNum ||
                  (fileFindMatches.length > 0 && fileFindMatches[fileFindIdx] === lineNum);
                return (
                  <div
                    key={idx}
                    className="code-source-line"
                    data-target={isTarget ? 'true' : undefined}
                  >
                    <span className="code-source-line__num">{lineNum}</span>
                    <span className="code-source-line__text">
                      {renderHighlightedText(line, hlLine?.tokens)}
                    </span>
                  </div>
                );
              })}
            </pre>
          </>
        )}
      </div>
    </div>
  );
}

/** Reusable Checkpoints & Recent Commits panel for the active Code project. */
export function CodeHistoryPanel({ ws }: { ws: CodeWorkspace }) {
  const { t } = useI18n();
  const {
    gitStatus,
    gitBusy,
    checkpoints,
    checkpointLabel,
    setCheckpointLabel,
    handleCreateCheckpoint,
    handleApplyCheckpoint,
  } = ws;

  return (
    <div className="code-history-layout" data-testid="code-history-panel">
      {!gitStatus.isGitRepo ? (
        <EmptyState message={t('codeModeNotGitRepo')} />
      ) : (
        <>
          <div className="code-history-card">
            <div className="code-history-card__header">
              <h2 className="code-history-card__title">{t('codeModeCheckpointsHeading')}</h2>
            </div>
            <form
              className="code-checkpoint-form"
              onSubmit={(e) => {
                e.preventDefault();
                void handleCreateCheckpoint();
              }}
            >
              <input
                type="text"
                className="b-input"
                value={checkpointLabel}
                onChange={(e) => setCheckpointLabel(e.target.value)}
                placeholder={t('codeModeCheckpointLabelPlaceholder')}
                data-testid="code-checkpoint-label-input"
              />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                disabled={gitBusy}
                icon={<BrulionIcon name="bookmark" size={13} />}
                data-testid="code-checkpoint-create-btn"
              >
                {t('codeModeCheckpointCreateBtn')}
              </Button>
            </form>

            {checkpoints.length === 0 ? (
              <p className="voice-meta">{t('codeModeCheckpointsEmpty')}</p>
            ) : (
              <div className="code-checkpoints-list" data-testid="code-checkpoints-list">
                {checkpoints.map((cp) => (
                  <div
                    key={`${cp.stashRef}-${cp.oid}`}
                    className="code-checkpoint-row"
                    data-testid={`code-checkpoint-row-${cp.index}`}
                  >
                    <div className="code-checkpoint-row__info">
                      <span className="code-commit-sha">{cp.stashRef}</span>
                      <span className="code-checkpoint-row__msg">{cp.message}</span>
                    </div>
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={gitBusy}
                      onClick={() => void handleApplyCheckpoint(cp.stashRef)}
                      data-testid={`code-checkpoint-apply-${cp.index}`}
                    >
                      {t('codeModeCheckpointApplyBtn')}
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </div>

          <div className="code-history-card">
            <div className="code-history-card__header">
              <h2 className="code-history-card__title">{t('codeModeCommitsHeading')}</h2>
            </div>
            {gitStatus.recentCommits.length === 0 ? (
              <p className="voice-meta">{t('codeModeCommitsEmpty')}</p>
            ) : (
              <div className="code-commits-list" data-testid="code-commits-list">
                {gitStatus.recentCommits.map((commit) => (
                  <div key={commit.oid} className="code-commit-row">
                    <BrulionIcon
                      name="git-commit-horizontal"
                      size={14}
                      className="code-commit-row__icon"
                      aria-hidden="true"
                    />
                    <span className="code-commit-sha">{commit.shortOid}</span>
                    <span className="code-commit-row__subject">{commit.subject}</span>
                    <span className="voice-meta code-commit-row__meta">
                      {commit.authorName}
                      {commit.authorTime ? ` · ${formatCommitDate(commit.authorTime)}` : ''}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </div>
  );
}

/**
 * Variant A tabbed right dock panel for `AgentsView`: Changes | Files | History with a compact
 * project toolbar (Open in IDE, Scripts, Preview, PR, Clone, Quick Open, Remote sync) — zero
 * second sidebar and zero redundant project switchers.
 */
export function CodeRightPanel({
  ws,
  activeTab,
  onTabChange,
  onOpenTerminal,
  onSelectThreadPath,
}: {
  ws: CodeWorkspace;
  activeTab: CodeRightTabId;
  onTabChange: (tab: CodeRightTabId) => void;
  onOpenTerminal?: () => void;
  onSelectThreadPath?: (path: string) => void;
}) {
  const { t } = useI18n();
  const selectAgentThread = useAppStore((s) => s.selectAgentThread);
  const {
    activeProject,
    addingProject,
    addFormOpen,
    newProjectPath,
    setNewProjectPath,
    newProjectName,
    setNewProjectName,
    gitStatus,
    gitError,
    fileList,
    totalDirty,
    remoteBusy,
    recentFiles,
    threads,
    threadsOpen,
    setThreadsOpen,
    neverAutoSettle,
    setNeverAutoSettle,
    projectScripts,
    setProjectScripts,
    handlePickFolder,
    handleAddProjectSubmit,
    handleRefreshAll,
    handleSwitchBranch,
    handleOpenFile,
    activateWorktree,
    handleRemoteOp,
    handleOpenInIde,
    handleOpenScriptPreview,
    setPendingScript,
    handleThreadAction,
    loadProjects,
    loadProjectGitAndCheckpoints,
  } = ws;

  const [filesSideTab, setFilesSideTab] = useState<'files' | 'search'>('files');
  const [fileFindOpen, setFileFindOpen] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [cloneOpen, setCloneOpen] = useState(false);
  const [prOpen, setPrOpen] = useState(false);
  const [scriptsOpen, setScriptsOpen] = useState(false);
  const [ideOpen, setIdeOpen] = useState(false);
  const [selectedDrawerPath, setSelectedDrawerPath] = useState<string | null>(null);

  const hasRemote = computeHasRemote(gitStatus);
  const branchNames = gitStatus.branches.map((b) => b.name);
  const previewScripts = useMemo(
    () => projectScripts.filter((sc) => Boolean(normalizeCodePreviewUrl(sc.previewUrl ?? ''))),
    [projectScripts],
  );

  const openFileInFilesTab = (path: string, line?: number) => {
    onTabChange('files');
    void handleOpenFile(path, line);
  };

  const handlePanelKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.defaultPrevented || e.isDefaultPrevented()) return;
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'p') {
      e.preventDefault();
      setPickerOpen(true);
    } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      onTabChange('files');
      setFilesSideTab('search');
    } else if (
      (e.ctrlKey || e.metaKey) &&
      !e.shiftKey &&
      !e.altKey &&
      e.key.toLowerCase() === 'f' &&
      activeTab === 'files' &&
      ws.openedFile
    ) {
      e.preventDefault();
      setFileFindOpen(true);
    }
  };

  return (
    <div
      className="agents-code-right-panel"
      data-testid="agents-code-right-panel"
      onKeyDown={handlePanelKeyDown}
    >
      <div className="agents-code-right-panel__tabs">
        <SegmentedControl<CodeRightTabId>
          ariaLabel={t('agentsDockRightTabsAria')}
          testIdPrefix="agents-dock-tab"
          value={activeTab}
          onChange={onTabChange}
          options={[
            {
              value: 'changes',
              label: `${t('agentsDockTabChanges')}${totalDirty > 0 ? ` (${totalDirty})` : ''}`,
              icon: <BrulionIcon name="file-diff" size={13} />,
            },
            {
              value: 'files',
              label: t('agentsDockTabFiles'),
              icon: <BrulionIcon name="code" size={13} />,
            },
            {
              value: 'history',
              label: t('agentsDockTabHistory'),
              icon: <BrulionIcon name="history" size={13} />,
            },
          ]}
        />
      </div>

      {activeProject ? (
        <div className="agents-code-right-panel__toolbar" data-testid="agents-dock-project-toolbar">
          <button
            type="button"
            className="t3-dock-tool-btn"
            data-testid="code-quick-open-btn"
            title={`${t('codeModeQuickOpenBtn')} (Ctrl+P)`}
            onClick={() => setPickerOpen(true)}
          >
            <Search size={13} aria-hidden="true" />
            <span>{t('codeModeQuickOpenBtn')}</span>
          </button>

          <div className="agents-dock-menu-anchor">
            <button
              type="button"
              className="t3-dock-tool-btn"
              data-testid="code-open-in-btn"
              aria-expanded={ideOpen}
              title={t('codeModeOpenInBtn')}
              onClick={() => setIdeOpen((v) => !v)}
            >
              <ExternalLink size={13} aria-hidden="true" />
              <span>{t('codeModeOpenInBtn')}</span>
            </button>
            {ideOpen ? (
              <div className="m10a-popover m10a-menu" role="menu">
                {(
                  [
                    ['vscode', 'VS Code'],
                    ['cursor', 'Cursor'],
                    ['zed', 'Zed'],
                    ['intellij', 'IntelliJ'],
                    ['antigravity', 'Antigravity'],
                    ['system', t('codeModeOpenInSystem')],
                  ] as Array<[OpenInTarget, string]>
                ).map(([target, label]) => (
                  <button
                    key={target}
                    type="button"
                    role="menuitem"
                    className="m10a-menu__item"
                    onClick={() => {
                      setIdeOpen(false);
                      void handleOpenInIde(target);
                    }}
                  >
                    <span>{label}</span>
                  </button>
                ))}
              </div>
            ) : null}
          </div>

          <button
            type="button"
            className="t3-dock-tool-btn"
            data-testid="code-scripts-btn"
            title={t('codeModeScriptsBtn')}
            onClick={() => setScriptsOpen(true)}
          >
            <Play size={13} aria-hidden="true" />
            <span>{t('codeModeScriptsBtn')}</span>
          </button>

          {previewScripts.length > 0 ? (
            <button
              type="button"
              className="t3-dock-tool-btn"
              data-testid="code-preview-btn"
              title={previewScripts[0]!.name}
              onClick={() => void handleOpenScriptPreview(previewScripts[0]!)}
            >
              <ExternalLink size={13} aria-hidden="true" />
              <span>{previewScripts[0]!.name}</span>
            </button>
          ) : null}

          {gitStatus.isGitRepo ? (
            <>
              <button
                type="button"
                className="t3-dock-tool-btn"
                data-testid="code-pr-btn"
                title={t('codeModePrBtn')}
                onClick={() => setPrOpen(true)}
              >
                <GitPullRequest size={13} aria-hidden="true" />
                <span>{t('codeModePrBtn')}</span>
              </button>
              <button
                type="button"
                className="t3-dock-tool-btn"
                data-testid="code-clone-btn"
                title={t('codeModeCloneTitle')}
                onClick={() => setCloneOpen(true)}
              >
                <FolderGit2 size={13} aria-hidden="true" />
                <span>{t('codeModeCloneTab')}</span>
              </button>
              {hasRemote ? (
                <>
                  <button
                    type="button"
                    className="t3-dock-tool-btn"
                    data-testid="code-remote-pull-btn"
                    disabled={remoteBusy !== null}
                    title={t('codeModePullBtn')}
                    onClick={() => void handleRemoteOp('pull')}
                  >
                    <Download size={13} aria-hidden="true" />
                    {gitStatus.behind > 0 ? (
                      <span className="voice-meta">{gitStatus.behind}</span>
                    ) : null}
                  </button>
                  <button
                    type="button"
                    className="t3-dock-tool-btn"
                    data-testid="code-remote-push-btn"
                    disabled={remoteBusy !== null}
                    title={t('codeModePushBtn')}
                    onClick={() => void handleRemoteOp('push')}
                  >
                    <Upload size={13} aria-hidden="true" />
                    {gitStatus.ahead > 0 ? (
                      <span className="voice-meta">{gitStatus.ahead}</span>
                    ) : null}
                  </button>
                </>
              ) : null}
            </>
          ) : null}

          <button
            type="button"
            className="t3-dock-tool-btn"
            data-testid="code-refresh-btn"
            aria-label={t('codeModeRefreshBtn')}
            title={t('codeModeRefreshBtn')}
            onClick={() => void handleRefreshAll()}
          >
            <RefreshCw size={13} aria-hidden="true" />
          </button>
        </div>
      ) : null}

      {gitError ? (
        <div className="code-error-banner" role="alert" data-testid="code-error-banner">
          {gitError}
        </div>
      ) : null}

      {!activeProject ? (
        <div className="agents-code-right-panel__empty">
          <p className="agents-unified-empty">{t('codeModeSelectProjectPrompt')}</p>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            icon={<BrulionIcon name="folder-plus" size={14} />}
            loading={addingProject}
            data-testid="code-add-folder-btn"
            onClick={() => void handlePickFolder()}
          >
            {t('codeModeAddFolderBtn')}
          </Button>
          {addFormOpen ? (
            <form
              className="code-add-form"
              onSubmit={(e) => void handleAddProjectSubmit(e)}
              data-testid="code-add-project-form"
            >
              <input
                type="text"
                className="b-input"
                value={newProjectPath}
                onChange={(e) => setNewProjectPath(e.target.value)}
                placeholder={t('codeModeAddPathPlaceholder')}
                data-testid="code-add-path-input"
              />
              <input
                type="text"
                className="b-input"
                value={newProjectName}
                onChange={(e) => setNewProjectName(e.target.value)}
                placeholder={t('codeModeAddNamePlaceholder')}
                data-testid="code-add-name-input"
              />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                loading={addingProject}
                disabled={!newProjectPath.trim()}
                data-testid="code-add-submit-btn"
              >
                {t('codeModeAddSubmitBtn')}
              </Button>
            </form>
          ) : null}
        </div>
      ) : (
        <div className="agents-code-right-panel__body">
          {activeTab === 'changes' ? <CodeChangesPanel ws={ws} /> : null}
          {activeTab === 'files' ? (
            <CodeFilesPanel
              ws={ws}
              sideTab={filesSideTab}
              onSideTabChange={setFilesSideTab}
              findOpen={fileFindOpen}
              onFindOpenChange={setFileFindOpen}
            />
          ) : null}
          {activeTab === 'history' ? <CodeHistoryPanel ws={ws} /> : null}
        </div>
      )}

      <CodeFilePicker
        open={pickerOpen}
        files={fileList}
        recent={recentFiles}
        onPick={(path, line) => openFileInFilesTab(path, line)}
        onClose={() => setPickerOpen(false)}
      />

      {activeProject ? (
        <>
          <CodeCloneDialog
            open={cloneOpen}
            projectId={activeProject.id}
            branches={branchNames}
            onClose={() => setCloneOpen(false)}
            onCloned={(proj) => void loadProjects(proj.id)}
            onOpenWorktree={(path) => void activateWorktree(path)}
            onWorktreesChanged={() => void loadProjectGitAndCheckpoints(activeProject.id)}
          />

          <CodePrDialog
            open={prOpen}
            projectId={activeProject.id}
            projectName={activeProject.name}
            currentBranch={gitStatus.branch || activeProject.currentBranch}
            branches={branchNames}
            hasRemote={hasRemote}
            onClose={() => setPrOpen(false)}
            onSwitchBranch={(b) => void handleSwitchBranch(b, false)}
          />

          <CodeScriptsModal
            open={scriptsOpen}
            projectId={activeProject.id}
            onClose={() => setScriptsOpen(false)}
            onSaved={(nextScripts) => setProjectScripts(nextScripts)}
            onOpenPreview={(sc) => handleOpenScriptPreview(sc)}
            onRunScript={(sc) => {
              setPendingScript(sc);
              onOpenTerminal?.();
              if (sc.autoOpenPreview && sc.previewUrl) {
                void handleOpenScriptPreview(sc);
              }
            }}
          />
        </>
      ) : null}

      <CodeThreadsDrawer
        open={threadsOpen}
        threads={threads}
        neverAutoSettle={neverAutoSettle}
        onOpenThread={(path) => {
          setSelectedDrawerPath(path);
          setThreadsOpen(false);
          if (onSelectThreadPath) {
            onSelectThreadPath(path);
            return;
          }
          const matchedId = matchStoreThreadForPath(path, threads);
          if (matchedId) {
            selectAgentThread(matchedId);
          }
        }}
        onSettle={(path) => {
          setSelectedDrawerPath(path);
          void handleThreadAction(path, 'settle');
        }}
        onSnooze={(path, preset) => {
          setSelectedDrawerPath(path);
          void handleThreadAction(path, 'snooze', { preset });
        }}
        onReactivate={(path) => {
          setSelectedDrawerPath(path);
          void handleThreadAction(path, 'unsettle');
        }}
        onNeverAutoSettleChange={(next) => {
          setNeverAutoSettle(next);
          const target = resolveTargetCodeThread(threads, selectedDrawerPath);
          if (target) {
            void handleThreadAction(target.path, 'never_auto_settle', { never: next });
          }
        }}
        onClose={() => setThreadsOpen(false)}
      />
    </div>
  );
}

/** Full Code workspace (standalone view; strips header and rail whenever `embedded` is true). */
export function CodeWorkspaceBody({
  ws,
  embedded = false,
  compact = false,
  onSwitchToNotes,
  onSelectThreadPath,
}: {
  ws: CodeWorkspace;
  embedded?: boolean;
  compact?: boolean;
  onSwitchToNotes?: () => void;
  onSelectThreadPath?: (path: string) => void;
}) {
  const { t } = useI18n();
  const navigate = useAppStore((s) => s.navigate);
  const selectAgentThread = useAppStore((s) => s.selectAgentThread);
  const {
    projects,
    projectsLoading,
    activeProjectId,
    setActiveProjectId,
    activeProject,
    activeTab,
    setActiveTab,
    addFormOpen,
    newProjectPath,
    setNewProjectPath,
    newProjectName,
    setNewProjectName,
    addingProject,
    gitStatus,
    gitBusy,
    gitError,
    newBranchName,
    setNewBranchName,
    fileList,
    openedFile,
    totalDirty,
    handleRefreshAll,
    handlePickFolder,
    handleAddProjectSubmit,
    handleRemoveProject,
    handleSwitchBranch,
    handleCreateCheckpoint,
    handleOpenFile,
    activateWorktree,
    baseBranch,
    setBaseBranch,
    remoteBusy,
    handleRemoteOp,
    recentFiles,
    threads,
    threadsOpen,
    setThreadsOpen,
    neverAutoSettle,
    setNeverAutoSettle,
    handleThreadAction,
    handleOpenInIde,
    projectScripts,
    setProjectScripts,
    handleOpenScriptPreview,
    setPendingScript,
    loadProjects,
    loadProjectGitAndCheckpoints,
  } = ws;

  const previewScripts = useMemo(
    () => projectScripts.filter((sc) => Boolean(normalizeCodePreviewUrl(sc.previewUrl ?? ''))),
    [projectScripts],
  );

  const [filesSideTab, setFilesSideTab] = useState<'files' | 'search'>('files');
  const [fileFindOpen, setFileFindOpen] = useState(false);
  const [confirmRemoveProjectId, setConfirmRemoveProjectId] = useState<string | null>(null);
  const [selectedDrawerPath, setSelectedDrawerPath] = useState<string | null>(null);

  const [pickerOpen, setPickerOpen] = useState(false);
  const [cloneOpen, setCloneOpen] = useState(false);
  const [prOpen, setPrOpen] = useState(false);
  const [scriptsOpen, setScriptsOpen] = useState(false);

  const openFileInFilesTab = (path: string, line?: number) => {
    setActiveTab('files');
    void handleOpenFile(path, line);
  };

  const activeThreadsCount = threads.filter(
    (th) => th.section === 'active' || th.section === 'pinned',
  ).length;
  const branchNames = gitStatus.branches.map((b) => b.name);
  const hasRemote = computeHasRemote(gitStatus);

  const handleWorkspaceKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.defaultPrevented || e.isDefaultPrevented()) return;
    const target =
      e.target instanceof HTMLElement
        ? e.target
        : e.target instanceof Node
          ? e.target.parentElement
          : null;
    if (target?.closest('.cide-term__screen, [data-keys-owner="terminal"]')) {
      return;
    }
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'p') {
      e.preventDefault();
      setPickerOpen(true);
    } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      setActiveTab('files');
      setFilesSideTab('search');
    } else if (
      (e.ctrlKey || e.metaKey) &&
      !e.shiftKey &&
      !e.altKey &&
      e.key.toLowerCase() === 'f' &&
      activeTab === 'files' &&
      openedFile
    ) {
      e.preventDefault();
      setFileFindOpen(true);
    } else if (e.altKey && !e.ctrlKey && !e.metaKey && e.key.toLowerCase() === 't') {
      e.preventDefault();
      setThreadsOpen((v) => !v);
    } else if (e.altKey && !e.ctrlKey && !e.metaKey && ['1', '2', '3', '4'].includes(e.key)) {
      e.preventDefault();
      const map: CodeTabId[] = ['changes', 'files', 'history', 'terminal'];
      setActiveTab(map[Number(e.key) - 1]!);
    }
  };

  return (
    <div
      className={`view-container code-mode-view ${embedded ? 'code-mode-view--embedded' : ''}`.trim()}
      data-testid="projects-view"
      data-code-mode="native"
      onKeyDown={handleWorkspaceKeyDown}
    >
      {!embedded ? (
        <header className="view-header">
          <div>
            <h1 className="view-title">{t('codeModeTitle')}</h1>
            <p className="view-subtitle">{t('codeModeSubtitle')}</p>
          </div>
          <div className="code-mode-header-actions">
            <Button
              variant="secondary"
              size="sm"
              icon={<BrulionIcon name="folder-plus" size={14} />}
              loading={addingProject}
              onClick={() => void handlePickFolder()}
              data-testid="code-add-folder-btn"
            >
              {t('codeModeAddFolderBtn')}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              icon={<BrulionIcon name="refresh-cw" size={14} />}
              onClick={() => void handleRefreshAll()}
              data-testid="code-refresh-btn"
            >
              {t('codeModeRefreshBtn')}
            </Button>
          </div>
        </header>
      ) : null}

      <div
        className={`code-mode-layout ${embedded ? 'code-mode-layout--embedded' : ''}`.trim()}
        data-testid="code-view"
      >
        {/* Left Project & Branch Rail (standalone only — suppressed when embedded in AgentsView) */}
        {!embedded ? (
          <aside className="code-rail" data-testid="code-rail">
            <div className="code-rail__section">
              <div className="code-rail__heading">
                <span>{t('codeModeProjectsHeading')}</span>
                <span className="voice-meta">{projects.length}</span>
              </div>

              {addFormOpen ? (
                <form
                  className="code-add-form"
                  onSubmit={(e) => void handleAddProjectSubmit(e)}
                  data-testid="code-add-project-form"
                >
                  <input
                    type="text"
                    className="b-input"
                    value={newProjectPath}
                    onChange={(e) => setNewProjectPath(e.target.value)}
                    placeholder={t('codeModeAddPathPlaceholder')}
                    data-testid="code-add-path-input"
                  />
                  <input
                    type="text"
                    className="b-input"
                    value={newProjectName}
                    onChange={(e) => setNewProjectName(e.target.value)}
                    placeholder={t('codeModeAddNamePlaceholder')}
                    data-testid="code-add-name-input"
                  />
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    loading={addingProject}
                    disabled={!newProjectPath.trim()}
                    data-testid="code-add-submit-btn"
                  >
                    {t('codeModeAddSubmitBtn')}
                  </Button>
                </form>
              ) : null}

              {projectsLoading ? (
                <div className="code-rail__loading">
                  <Spinner size={16} />
                </div>
              ) : projects.length === 0 ? (
                <p className="code-rail__empty" data-testid="code-projects-empty">
                  {t('codeModeProjectsEmpty')}
                </p>
              ) : (
                <div className="code-project-list">
                  {projects.map((project) => {
                    const selected = project.id === activeProjectId;
                    const confirming = confirmRemoveProjectId === project.id;
                    return (
                      <div
                        key={project.id}
                        className={`code-project-item ${selected ? 'code-project-item--active' : ''}`.trim()}
                        data-project-id={project.id}
                        data-testid={`code-project-${project.id}`}
                      >
                        {confirming ? (
                          <M10aInlineConfirm
                            message={t('codeModeRemoveProjectConfirm', { name: project.name })}
                            confirmLabel={t('delete')}
                            cancelLabel={t('cancel')}
                            danger
                            testId={`code-project-remove-confirm-${project.id}`}
                            onConfirm={() => {
                              setConfirmRemoveProjectId(null);
                              void handleRemoveProject(project.id);
                            }}
                            onCancel={() => setConfirmRemoveProjectId(null)}
                          />
                        ) : (
                          <>
                            <button
                              type="button"
                              className="code-project-item__select"
                              onClick={() => setActiveProjectId(project.id)}
                            >
                              <div className="code-project-item__title">
                                <BrulionIcon name="folder" size={15} aria-hidden="true" />
                                <span>{project.name}</span>
                              </div>
                              <div className="code-project-item__path voice-meta">
                                {project.rootPath}
                              </div>
                              <div className="code-project-item__badges">
                                {project.isGitRepo ? (
                                  <>
                                    <Chip
                                      kind="neutral"
                                      icon={<BrulionIcon name="git-branch" size={11} />}
                                    >
                                      <span className="voice-meta">
                                        {project.currentBranch || 'HEAD'}
                                      </span>
                                    </Chip>
                                    <Chip kind={project.dirtyCount > 0 ? 'reminder' : 'done'}>
                                      <span className="voice-meta">
                                        {project.dirtyCount > 0
                                          ? t('projectsDirtyFiles', { count: project.dirtyCount })
                                          : t('projectsClean')}
                                      </span>
                                    </Chip>
                                  </>
                                ) : null}
                              </div>
                            </button>

                            <div className="code-project-item__actions">
                              <Button
                                variant="ghost"
                                size="sm"
                                icon={<BrulionIcon name="sparkles" size={13} />}
                                aria-label={t('projectsOpenAgents')}
                                onClick={() =>
                                  void navigate({ destination: 'agents', project: project.name })
                                }
                              />
                              <Button
                                variant="ghost"
                                size="sm"
                                icon={<BrulionIcon name="trash-2" size={13} />}
                                aria-label={t('codeModeRemoveProjectBtn')}
                                onClick={() => setConfirmRemoveProjectId(project.id)}
                                data-testid={`code-project-remove-${project.id}`}
                              />
                            </div>
                          </>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            {activeProject && gitStatus.isGitRepo ? (
              <>
                <div className="code-rail__section" data-testid="code-branch-controls">
                  <div className="code-rail__heading">
                    <span>{t('codeModeBranchLabel')}</span>
                    {gitStatus.ahead > 0 || gitStatus.behind > 0 ? (
                      <span className="voice-meta">
                        ↑{gitStatus.ahead} ↓{gitStatus.behind}
                      </span>
                    ) : null}
                  </div>

                  <select
                    className="b-input code-branch-select"
                    aria-label={t('codeModeBranchLabel')}
                    value={gitStatus.branch}
                    disabled={gitBusy || gitStatus.branches.length === 0}
                    onChange={(e) => void handleSwitchBranch(e.target.value, false)}
                    data-testid="code-branch-select"
                  >
                    {gitStatus.branches.length === 0 ? (
                      <option value={gitStatus.branch}>{gitStatus.branch || 'HEAD'}</option>
                    ) : (
                      gitStatus.branches.map((branch) => (
                        <option key={branch.name} value={branch.name}>
                          {branch.name}
                        </option>
                      ))
                    )}
                  </select>

                  <form
                    className="code-branch-create"
                    onSubmit={(e) => {
                      e.preventDefault();
                      void handleSwitchBranch(newBranchName, true);
                    }}
                  >
                    <input
                      type="text"
                      className="b-input"
                      value={newBranchName}
                      onChange={(e) => setNewBranchName(e.target.value)}
                      placeholder={t('codeModeCreateBranchPlaceholder')}
                      data-testid="code-new-branch-input"
                    />
                    <Button
                      type="submit"
                      variant="secondary"
                      size="sm"
                      disabled={gitBusy || !newBranchName.trim()}
                      icon={<BrulionIcon name="git-branch" size={13} />}
                      data-testid="code-create-branch-btn"
                    >
                      {t('codeModeCreateBranchBtn')}
                    </Button>
                  </form>
                </div>

                <div className="code-rail__section" data-testid="code-worktrees-card">
                  <div className="code-rail__heading">
                    <span>{t('codeModeWorktreesHeading')}</span>
                    <Chip kind="neutral" icon={<BrulionIcon name="layers" size={11} />}>
                      <span className="voice-meta">
                        {t('codeModeWorktreeCount', { count: gitStatus.worktrees.length })}
                      </span>
                    </Chip>
                  </div>
                  <div className="code-worktrees-list">
                    {gitStatus.worktrees.map((wt) => (
                      <div key={wt.path} className="code-worktree-row voice-meta">
                        <span className="code-worktree-row__branch">
                          {wt.branch ||
                            (wt.detached
                              ? t('codeModeWorktreeDetached')
                              : t('codeModeWorktreeBare'))}
                        </span>
                        <span className="code-worktree-row__path">{wt.path}</span>
                      </div>
                    ))}
                  </div>

                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={gitBusy}
                    icon={<BrulionIcon name="bookmark" size={13} />}
                    onClick={() => void handleCreateCheckpoint()}
                    data-testid="code-quick-checkpoint-btn"
                  >
                    {t('codeModeQuickCheckpointBtn')}
                  </Button>
                </div>
              </>
            ) : null}
          </aside>
        ) : null}

        {/* Main Workspace */}
        <section className="code-main">
          {!activeProject ? (
            compact ? (
              <div className="code-mobile-empty" data-testid="code-mobile-empty">
                <h2 className="code-mobile-empty__title">{t('agentsMobileNoProjectTitle')}</h2>
                <p className="code-mobile-empty__desc">{t('agentsMobileNoProjectDesc')}</p>
                <div className="code-mobile-empty__actions">
                  <Button
                    variant="secondary"
                    size="sm"
                    icon={<BrulionIcon name="folder-plus" size={14} />}
                    loading={addingProject}
                    onClick={() => void handlePickFolder()}
                  >
                    {t('codeModeAddFolderBtn')}
                  </Button>
                  {onSwitchToNotes ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      icon={<BrulionIcon name="book-open" size={14} />}
                      onClick={onSwitchToNotes}
                    >
                      {t('agentsMobileSwitchToNotesBtn')}
                    </Button>
                  ) : null}
                </div>
              </div>
            ) : (
              <EmptyState message={t('codeModeSelectProjectPrompt')} />
            )
          ) : (
            <>
              <CodeProjectHeader
                projects={projects}
                activeProject={activeProject}
                branch={gitStatus.branch || activeProject.currentBranch}
                baseBranch={baseBranch}
                branches={branchNames}
                ahead={gitStatus.ahead}
                behind={gitStatus.behind}
                hasRemote={hasRemote}
                remoteBusy={remoteBusy}
                activeThreadsCount={activeThreadsCount}
                threadsOpen={threadsOpen}
                onSelectProject={setActiveProjectId}
                onAddProject={() => void handlePickFolder()}
                onBaseBranchChange={setBaseBranch}
                onRemoteOp={(op) => void handleRemoteOp(op)}
                onOpenPr={() => setPrOpen(true)}
                onOpenClone={() => setCloneOpen(true)}
                onOpenScripts={() => setScriptsOpen(true)}
                previewScripts={previewScripts}
                onOpenPreview={(sc) => void handleOpenScriptPreview(sc)}
                onOpenInIde={(ide) => void handleOpenInIde(ide)}
                onQuickOpen={() => setPickerOpen(true)}
                onToggleThreads={() => setThreadsOpen((v) => !v)}
                onStashChanged={() => void loadProjectGitAndCheckpoints(activeProject.id)}
              />

              <div className="code-main__toolbar">
                <SegmentedControl<CodeTabId>
                  ariaLabel={t('codeModeTitle')}
                  value={activeTab}
                  onChange={setActiveTab}
                  options={[
                    {
                      value: 'changes',
                      label: `${t('codeModeTabChanges')}${totalDirty > 0 ? ` (${totalDirty})` : ''}`,
                      icon: <BrulionIcon name="file-diff" size={14} />,
                    },
                    {
                      value: 'files',
                      label: t('codeModeTabFiles'),
                      icon: <BrulionIcon name="code" size={14} />,
                    },
                    {
                      value: 'history',
                      label: t('codeModeTabHistory'),
                      icon: <BrulionIcon name="history" size={14} />,
                    },
                    {
                      value: 'terminal',
                      label: t('codeModeTabTerminal'),
                      icon: <BrulionIcon name="terminal" size={14} />,
                    },
                  ]}
                />
              </div>

              {gitError ? (
                <div className="code-error-banner" role="alert" data-testid="code-error-banner">
                  {gitError}
                </div>
              ) : null}

              {/* Tab 1: Changes & Unified Diff */}
              {activeTab === 'changes' ? <CodeChangesPanel ws={ws} /> : null}

              {/* Tab 2: Files, Repo Search & Syntax-Highlighted Viewer */}
              {activeTab === 'files' ? (
                <CodeFilesPanel
                  ws={ws}
                  sideTab={filesSideTab}
                  onSideTabChange={setFilesSideTab}
                  findOpen={fileFindOpen}
                  onFindOpenChange={setFileFindOpen}
                />
              ) : null}

              {/* Tab 3: History & Checkpoints */}
              {activeTab === 'history' ? <CodeHistoryPanel ws={ws} /> : null}

              {/* Tab 4: Integrated PTY / Fallback Terminal */}
              {activeTab === 'terminal' ? (
                <CodeTerminalPanel ws={ws} onOpenFile={openFileInFilesTab} />
              ) : null}
            </>
          )}
        </section>
      </div>

      {/* Milestone 10A Modals & Threads Drawer */}
      <CodeFilePicker
        open={pickerOpen}
        files={fileList}
        recent={recentFiles}
        onPick={(path, line) => openFileInFilesTab(path, line)}
        onClose={() => setPickerOpen(false)}
      />

      {activeProject ? (
        <>
          <CodeCloneDialog
            open={cloneOpen}
            projectId={activeProject.id}
            branches={branchNames}
            onClose={() => setCloneOpen(false)}
            onCloned={(proj) => void loadProjects(proj.id)}
            onOpenWorktree={(path) => void activateWorktree(path)}
            onWorktreesChanged={() => void loadProjectGitAndCheckpoints(activeProject.id)}
          />

          <CodePrDialog
            open={prOpen}
            projectId={activeProject.id}
            projectName={activeProject.name}
            currentBranch={gitStatus.branch || activeProject.currentBranch}
            branches={branchNames}
            hasRemote={hasRemote}
            onClose={() => setPrOpen(false)}
            onSwitchBranch={(b) => void handleSwitchBranch(b, false)}
          />

          <CodeScriptsModal
            open={scriptsOpen}
            projectId={activeProject.id}
            onClose={() => setScriptsOpen(false)}
            onSaved={(nextScripts) => setProjectScripts(nextScripts)}
            onOpenPreview={(sc) => handleOpenScriptPreview(sc)}
            onRunScript={(sc) => {
              setPendingScript(sc);
              setActiveTab('terminal');
              if (sc.autoOpenPreview && sc.previewUrl) {
                void handleOpenScriptPreview(sc);
              }
            }}
          />
        </>
      ) : null}

      <CodeThreadsDrawer
        open={threadsOpen}
        threads={threads}
        neverAutoSettle={neverAutoSettle}
        onOpenThread={(path) => {
          setSelectedDrawerPath(path);
          setThreadsOpen(false);
          if (onSelectThreadPath) {
            onSelectThreadPath(path);
            return;
          }
          const matchedId = matchStoreThreadForPath(path, threads);
          if (matchedId) {
            selectAgentThread(matchedId);
          }
          if (activeProject) {
            void navigate({ destination: 'agents', project: activeProject.name });
          }
        }}
        onSettle={(path) => {
          setSelectedDrawerPath(path);
          void handleThreadAction(path, 'settle');
        }}
        onSnooze={(path, preset) => {
          setSelectedDrawerPath(path);
          void handleThreadAction(path, 'snooze', { preset });
        }}
        onReactivate={(path) => {
          setSelectedDrawerPath(path);
          void handleThreadAction(path, 'unsettle');
        }}
        onNeverAutoSettleChange={(next) => {
          setNeverAutoSettle(next);
          const target = resolveTargetCodeThread(threads, selectedDrawerPath);
          if (target) {
            void handleThreadAction(target.path, 'never_auto_settle', { never: next });
          }
        }}
        onClose={() => setThreadsOpen(false)}
      />
    </div>
  );
}
