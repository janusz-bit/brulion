import { type FormEvent, type KeyboardEvent, useCallback, useEffect, useState } from 'react';
import { BrulionIcon, Button, Chip, EmptyState, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  codeFileRead,
  codeFilesList,
  codeGitCheckpoint,
  codeGitCommit,
  codeGitDiff,
  codeGitDiscard,
  codeGitStage,
  codeGitStatus,
  codeGitSwitchBranch,
  codeProjectsAdd,
  codeProjectsList,
  codeProjectsRemove,
  codeTerminalExec,
  DEFAULT_GIT_STATUS,
  isTauriRuntime,
  pickVaultDirectory,
  type CodeFileContentDto,
  type CodeFileEntryDto,
  type CodeProjectDto,
  type GitCheckpointDto,
  type GitDiffDto,
  type GitFileEntryDto,
  type GitStatusDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

export type CodeTabId = 'changes' | 'files' | 'history' | 'terminal';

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
  const { t } = useI18n();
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
                        {t('projectsOpenThreads', { count: project.openThreads })}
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

  const loadProjectGitAndCheckpoints = useCallback(async (projectId: string) => {
    if (!projectId) {
      setGitStatus(DEFAULT_GIT_STATUS);
      setCheckpoints([]);
      return;
    }
    setGitLoading(true);
    setGitError('');
    try {
      const status = await codeGitStatus(projectId);
      setGitStatus(status);
      if (status.isGitRepo) {
        const cp = await codeGitCheckpoint(projectId, { action: 'list' });
        setCheckpoints(cp.checkpoints);
      } else {
        setCheckpoints([]);
      }
    } catch (err) {
      setGitStatus(DEFAULT_GIT_STATUS);
      setGitError(formatError(err));
    } finally {
      setGitLoading(false);
    }
  }, []);

  const loadProjectFiles = useCallback(async (projectId: string, query: string) => {
    if (!projectId) {
      setFileList([]);
      setFileTotalCount(0);
      return;
    }
    setFilesLoading(true);
    try {
      const res = await codeFilesList(projectId, { query, limit: 200 });
      setFileList(res.files);
      setFileTotalCount(res.totalCount);
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setFilesLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void loadProjects();
  }, [loadProjects]);

  useEffect(() => {
    setSelectedDiffTarget(null);
    setActiveDiff(null);
    setOpenedFile(null);
    setFileQuery('');
    setTermEntries([]);
    if (!activeProjectId) {
      setGitStatus(DEFAULT_GIT_STATUS);
      setCheckpoints([]);
      setFileList([]);
      setFileTotalCount(0);
      return;
    }
    void loadProjectGitAndCheckpoints(activeProjectId);
    void loadProjectFiles(activeProjectId, '');
  }, [activeProjectId, loadProjectGitAndCheckpoints, loadProjectFiles]);

  const handleOpenDiff = useCallback(
    async (filePath: string, staged: boolean) => {
      if (!activeProjectId) return;
      setSelectedDiffTarget({ filePath, staged });
      setDiffLoading(true);
      try {
        const diff = await codeGitDiff(activeProjectId, filePath, staged);
        setActiveDiff(diff);
      } catch (err) {
        setActiveDiff(null);
        notify(formatError(err), 'danger');
      } finally {
        setDiffLoading(false);
      }
    },
    [activeProjectId, notify],
  );

  const handleRefreshAll = async () => {
    await loadProjects(activeProjectId);
    if (activeProjectId) {
      await Promise.all([
        loadProjectGitAndCheckpoints(activeProjectId),
        loadProjectFiles(activeProjectId, fileQuery),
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
      setGitStatus(nextStatus);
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
    if (activeProjectId) {
      void loadProjectFiles(activeProjectId, value);
    }
  };

  const handleOpenFile = async (relativePath: string) => {
    if (!activeProjectId) return;
    setFileReadLoading(true);
    try {
      const content = await codeFileRead(activeProjectId, relativePath);
      setOpenedFile(content);
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setFileReadLoading(false);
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

  /**
   * Switches the workspace to a git worktree. Re-uses an already registered project rooted at
   * the worktree path, otherwise registers the worktree as a new Code project first.
   */
  const activateWorktree = async (worktreePath: string) => {
    const trimmed = worktreePath.trim();
    if (!trimmed) return;
    const existing = projects.find((p) => p.rootPath === trimmed);
    if (existing) {
      setActiveProjectId(existing.id);
      return;
    }
    setAddingProject(true);
    try {
      const added = await codeProjectsAdd(trimmed);
      await loadProjects(added.id);
      notify(t('codeModeProjectAddedToast', { name: added.name }), 'success');
    } catch (err) {
      notify(formatError(err), 'danger');
    } finally {
      setAddingProject(false);
    }
  };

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
    diffLoading,
    commitMessage,
    setCommitMessage,
    totalDirty,
    unstagedAndUntrackedPaths,
    handleOpenDiff,
    handleStagePaths,
    handleDiscardPath,
    handleCommit,
  } = ws;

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
            <form
              className="code-commit-box"
              onSubmit={(e) => void handleCommit(e)}
              data-testid="code-commit-form"
            >
              <textarea
                className="b-input code-commit-box__input"
                rows={2}
                value={commitMessage}
                onChange={(e) => setCommitMessage(e.target.value)}
                placeholder={t('codeModeCommitPlaceholder')}
                data-testid="code-commit-input"
              />
              <div className="code-commit-box__actions">
                <Button
                  type="submit"
                  variant="primary"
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
              <div className="code-changes-groups">
                {gitStatus.staged.length > 0 ? (
                  <div className="code-changes-group" data-testid="code-staged-list">
                    <div className="code-changes-group__title voice-meta">
                      {t('codeModeStagedHeading', { count: gitStatus.staged.length })}
                    </div>
                    {gitStatus.staged.map((entry) =>
                      renderFileChangeRow(entry, 'staged'),
                    )}
                  </div>
                ) : null}

                {gitStatus.unstaged.length > 0 ? (
                  <div className="code-changes-group" data-testid="code-unstaged-list">
                    <div className="code-changes-group__title voice-meta">
                      {t('codeModeUnstagedHeading', {
                        count: gitStatus.unstaged.length,
                      })}
                    </div>
                    {gitStatus.unstaged.map((entry) =>
                      renderFileChangeRow(entry, 'unstaged'),
                    )}
                  </div>
                ) : null}

                {gitStatus.untracked.length > 0 ? (
                  <div className="code-changes-group" data-testid="code-untracked-list">
                    <div className="code-changes-group__title voice-meta">
                      {t('codeModeUntrackedHeading', {
                        count: gitStatus.untracked.length,
                      })}
                    </div>
                    {gitStatus.untracked.map((entry) =>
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
                  <span className="code-diff-pane__path">{activeDiff.filePath}</span>
                  <Chip kind={activeDiff.staged ? 'done' : 'reminder'}>
                    <span className="voice-meta">
                      {activeDiff.staged
                        ? t('codeModeDiffStagedBadge')
                        : t('codeModeDiffWorkingBadge')}
                    </span>
                  </Chip>
                </div>
                {activeDiff.isBinary ? (
                  <EmptyState message={t('codeModeDiffBinary')} />
                ) : activeDiff.hunks.length === 0 ? (
                  <EmptyState message={t('codeModeDiffEmpty')} />
                ) : (
                  <div className="code-diff-hunks">
                    {activeDiff.hunks.map((hunk, hunkIdx) => (
                      <div
                        key={`${hunk.header}-${hunkIdx}`}
                        className="code-diff-hunk"
                        data-testid={`code-diff-hunk-${hunkIdx}`}
                      >
                        <div className="code-diff-hunk__header">{hunk.header}</div>
                        <div className="code-diff-hunk__lines">
                          {hunk.lines.map((line, lineIdx) => (
                            <div
                              key={`${hunkIdx}-${lineIdx}`}
                              className={`code-diff-line code-diff-line--${line.kind}`}
                            >
                              <span className="code-diff-line__num">
                                {line.oldLine ?? ''}
                              </span>
                              <span className="code-diff-line__num">
                                {line.newLine ?? ''}
                              </span>
                              <span className="code-diff-line__prefix">
                                {line.prefix}
                              </span>
                              <span className="code-diff-line__text">{line.text}</span>
                            </div>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </>
            )}
          </div>
        </>
      )}
    </div>
  );
}

/** Integrated terminal (brulion-term decoded output) for the active Code project. */
export function CodeTerminalPanel({ ws }: { ws: CodeWorkspace }) {
  const { t } = useI18n();
  const {
    activeProject,
    termCommand,
    setTermCommand,
    termRunning,
    termEntries,
    setTermEntries,
    handleTerminalSubmit,
    handleTerminalKeyDown,
  } = ws;

  if (!activeProject) {
    return <EmptyState message={t('codeModeSelectProjectPrompt')} />;
  }

  return (
    <div className="code-terminal-layout" data-testid="code-terminal-panel">
      <div className="code-terminal-header">
        <div className="code-terminal-header__cwd voice-meta">
          <span>{t('codeModeTerminalCwdLabel')}:</span>
          <code className="code-terminal-cwd-path">{activeProject.rootPath}</code>
        </div>
        <div className="code-terminal-header__actions">
          {termEntries.length > 0 ? (
            <Chip
              kind={
                termEntries[termEntries.length - 1]!.exitCode === 0 ? 'done' : 'overdue'
              }
            >
              <span className="voice-meta" data-testid="code-terminal-exit-badge">
                {t('codeModeTerminalExitCode', {
                  code: termEntries[termEntries.length - 1]!.exitCode,
                })}
              </span>
            </Chip>
          ) : null}
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setTermEntries([])}
            data-testid="code-terminal-clear-btn"
          >
            {t('codeModeTerminalClearBtn')}
          </Button>
        </div>
      </div>

      <div className="code-terminal-log" data-testid="code-terminal-output">
        {termEntries.length === 0 ? (
          <p className="voice-meta code-terminal-empty">{t('codeModeTerminalEmpty')}</p>
        ) : (
          termEntries.map((entry) => (
            <div key={entry.id} className="code-terminal-entry">
              <div className="code-terminal-entry__cmd">
                <span>$ {entry.command}</span>
                <span className="voice-meta">
                  {t('codeModeTerminalExitCode', { code: entry.exitCode })} ·{' '}
                  {entry.durationMs} ms
                </span>
              </div>
              {entry.outputLines.length > 0 ? (
                <pre className="code-terminal-entry__lines">
                  {entry.outputLines.join('\n')}
                </pre>
              ) : null}
              {entry.truncated ? (
                <div className="voice-meta code-terminal-entry__truncated">
                  {t('codeModeTerminalTruncated')}
                </div>
              ) : null}
            </div>
          ))
        )}
      </div>

      <form
        className="code-terminal-form"
        onSubmit={(e) => void handleTerminalSubmit(e)}
      >
        <input
          type="text"
          className="b-input code-terminal-form__input"
          value={termCommand}
          onChange={(e) => setTermCommand(e.target.value)}
          onKeyDown={handleTerminalKeyDown}
          placeholder={t('codeModeTerminalInputPlaceholder')}
          disabled={termRunning}
          data-testid="code-terminal-input"
        />
        <Button
          type="submit"
          variant="primary"
          size="sm"
          loading={termRunning}
          disabled={!termCommand.trim()}
          icon={<BrulionIcon name="play" size={13} />}
          data-testid="code-terminal-run-btn"
        >
          {t('codeModeTerminalRunBtn')}
        </Button>
      </form>
    </div>
  );
}

/** Full Code workspace (project rail, branch/worktree controls and tabbed main area). */
export function CodeWorkspaceBody({
  ws,
  embedded = false,
  compact = false,
  onSwitchToNotes,
}: {
  ws: CodeWorkspace;
  embedded?: boolean;
  compact?: boolean;
  onSwitchToNotes?: () => void;
}) {
  const { t } = useI18n();
  const navigate = useAppStore((s) => s.navigate);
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
    checkpoints,
    checkpointLabel,
    setCheckpointLabel,
    fileQuery,
    fileList,
    fileTotalCount,
    filesLoading,
    openedFile,
    fileReadLoading,
    totalDirty,
    handleRefreshAll,
    handlePickFolder,
    handleAddProjectSubmit,
    handleRemoveProject,
    handleSwitchBranch,
    handleCreateCheckpoint,
    handleApplyCheckpoint,
    handleFileSearchChange,
    handleOpenFile,
    handleCopyMention,
  } = ws;

  return (
    <div
      className={`view-container code-mode-view ${embedded ? 'code-mode-view--embedded' : ''}`.trim()}
      data-testid="projects-view"
      data-code-mode="native"
    >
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

      <div className="code-mode-layout" data-testid="code-view">
        {/* Left Project & Branch Rail */}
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
              <p className="voice-meta code-rail__empty" data-testid="code-projects-empty">
                {t('codeModeProjectsEmpty')}
              </p>
            ) : (
              <div className="code-project-list">
                {projects.map((project) => {
                  const selected = project.id === activeProjectId;
                  return (
                    <div
                      key={project.id}
                      className={`code-project-item ${selected ? 'code-project-item--active' : ''}`.trim()}
                      data-project-id={project.id}
                      data-testid={`code-project-${project.id}`}
                    >
                      <button
                        type="button"
                        className="code-project-item__select"
                        onClick={() => setActiveProjectId(project.id)}
                      >
                        <div className="code-project-item__title">
                          <BrulionIcon name="folder" size={15} aria-hidden="true" />
                          <span>{project.name}</span>
                        </div>
                        <div className="code-project-item__path voice-meta">{project.rootPath}</div>
                        <div className="code-project-item__badges">
                          {project.isGitRepo ? (
                            <>
                              <Chip kind="neutral" icon={<BrulionIcon name="git-branch" size={11} />}>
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
                          onClick={() => void handleRemoveProject(project.id)}
                          data-testid={`code-project-remove-${project.id}`}
                        />
                      </div>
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
                        {wt.branch || (wt.detached ? 'detached' : 'bare')}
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

        {/* Main Workspace */}
        <section className="code-main">
          {!activeProject ? (
            compact ? (
              <div className="code-mobile-empty" data-testid="code-mobile-empty">
                <h2 className="code-mobile-empty__title">{t('agentsMobileNoProjectTitle')}</h2>
                <p className="code-mobile-empty__desc">{t('agentsMobileNoProjectDesc')}</p>
                <div className="code-mobile-empty__actions">
                  <Button
                    variant="primary"
                    size="sm"
                    icon={<BrulionIcon name="folder-plus" size={14} />}
                    loading={addingProject}
                    onClick={() => void handlePickFolder()}
                  >
                    {t('codeModeAddFolderBtn')}
                  </Button>
                  {onSwitchToNotes ? (
                    <Button
                      variant="secondary"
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
              {activeTab === 'changes' ? (
                <CodeChangesPanel ws={ws} />
              ) : null}

              {/* Tab 2: Files & @file Search */}
              {activeTab === 'files' ? (
                <div className="code-files-layout" data-testid="code-files-panel">
                  <div className="code-files-sidebar">
                    <div className="code-files-search">
                      <BrulionIcon name="search" size={14} className="code-files-search__icon" aria-hidden="true" />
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
                                <span className="code-file-row__lang voice-meta">
                                  {file.language}
                                </span>
                              ) : null}
                            </button>
                          );
                        })}
                      </div>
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
                        {openedFile.truncated ? (
                          <div className="voice-meta code-file-viewer__notice">
                            {t('codeModeFileTruncatedNotice')}
                          </div>
                        ) : null}
                        <pre className="code-source-pre" data-testid="code-file-source">
                          {openedFile.content.split('\n').map((line, idx) => (
                            <div key={idx} className="code-source-line">
                              <span className="code-source-line__num">{idx + 1}</span>
                              <span className="code-source-line__text">{line}</span>
                            </div>
                          ))}
                        </pre>
                      </>
                    )}
                  </div>
                </div>
              ) : null}

              {/* Tab 3: History & Checkpoints */}
              {activeTab === 'history' ? (
                <div className="code-history-layout" data-testid="code-history-panel">
                  {!gitStatus.isGitRepo ? (
                    <EmptyState message={t('codeModeNotGitRepo')} />
                  ) : (
                    <>
                      <div className="code-history-card">
                        <div className="code-history-card__header">
                          <h2 className="code-history-card__title">
                            {t('codeModeCheckpointsHeading')}
                          </h2>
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
                            variant="primary"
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
                          <h2 className="code-history-card__title">
                            {t('codeModeCommitsHeading')}
                          </h2>
                        </div>
                        {gitStatus.recentCommits.length === 0 ? (
                          <p className="voice-meta">{t('codeModeCommitsEmpty')}</p>
                        ) : (
                          <div className="code-commits-list" data-testid="code-commits-list">
                            {gitStatus.recentCommits.map((commit) => (
                              <div key={commit.oid} className="code-commit-row">
                                <BrulionIcon name="git-commit-horizontal"
                                  size={14}
                                  className="code-commit-row__icon"
                                  aria-hidden="true"
                                />
                                <span className="code-commit-sha">{commit.shortOid}</span>
                                <span className="code-commit-row__subject">{commit.subject}</span>
                                <span className="voice-meta code-commit-row__meta">
                                  {commit.authorName}
                                  {commit.authorTime
                                    ? ` · ${formatCommitDate(commit.authorTime)}`
                                    : ''}
                                </span>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    </>
                  )}
                </div>
              ) : null}

              {/* Tab 4: Integrated Terminal (brulion-term decoded) */}
              {activeTab === 'terminal' ? (
                <CodeTerminalPanel ws={ws} />
              ) : null}
            </>
          )}
        </section>
      </div>
    </div>
  );
}
