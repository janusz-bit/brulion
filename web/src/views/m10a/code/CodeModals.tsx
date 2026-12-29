import {
  AppWindow,
  Archive,
  ArrowDownToLine,
  ArrowUpFromLine,
  CaseSensitive,
  ChevronsUpDown,
  CircleCheck,
  Clock,
  CloudUpload,
  Download,
  Ellipsis,
  ExternalLink,
  File,
  FileSearch,
  FolderGit2,
  FolderOpen,
  GitBranch,
  GitCompare,
  GitPullRequest,
  MessagesSquare,
  Play,
  Plus,
  RefreshCw,
  Regex,
  RotateCcw,
  Sparkles,
  Trash2,
  WholeWord,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Chip, Field, Kbd, Modal, Popover, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  codeGitClone,
  codeGitPr,
  codeGitStash,
  codeGitWorktrees,
  codeOpenPreviewWindow,
  codeRepoSearch,
  codeScriptsLoad,
  codeScriptsSave,
  normalizeCodePreviewUrl,
  openExternalUrl,
  pickVaultDirectory,
  type CodeFileEntryDto,
  type CodeProjectDto,
  type CodeScriptEntryDto,
  type CodeSearchMatchDto,
  type CodeThreadItemDto,
  type GitPrItemDto,
  type GitStashEntryDto,
  type GitWorktreeEntryDto,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { M10aInlineConfirm } from '@/views/m10a/shared/M10aPrimitives';

export type OpenInTarget = 'antigravity' | 'vscode' | 'cursor' | 'zed' | 'intellij' | 'system';
export type SnoozePreset = '1h' | '3h' | 'evening' | 'tomorrow' | 'monday';

export function matchesGlobPattern(filePath: string, rawPattern: string): boolean {
  const normalizedPath = filePath.replaceAll('\\', '/');
  const patterns = rawPattern
    .split(',')
    .map((p) => p.trim())
    .filter(Boolean);
  if (patterns.length === 0) return true;
  return patterns.some((pat) => {
    const normPat = pat.replaceAll('\\', '/');
    if (!normPat.includes('*') && !normPat.includes('?')) {
      return normalizedPath.toLowerCase().includes(normPat.toLowerCase());
    }
    const escaped = normPat
      .replace(/[.+^${}()|[\]\\]/g, '\\$&')
      .replace(/\*\*/g, '__DOUBLE_STAR__')
      .replace(/\*/g, '[^/]*')
      .replace(/\?/g, '[^/]')
      .replace(/__DOUBLE_STAR__/g, '.*');
    const anchored = normPat.includes('/') ? `^${escaped}$` : `(?:^|/)${escaped}$`;
    try {
      return new RegExp(anchored, 'i').test(normalizedPath);
    } catch {
      return normalizedPath.toLowerCase().includes(normPat.toLowerCase());
    }
  });
}

const IDE_OPTIONS: Array<{ id: OpenInTarget; label: string }> = [
  { id: 'antigravity', label: 'Antigravity (agy)' },
  { id: 'vscode', label: 'VS Code' },
  { id: 'cursor', label: 'Cursor' },
  { id: 'zed', label: 'Zed' },
  { id: 'intellij', label: 'IntelliJ IDEA' },
  { id: 'system', label: 'System' },
];

export interface CodeProjectHeaderProps {
  projects: CodeProjectDto[];
  activeProject: CodeProjectDto;
  branch: string;
  baseBranch: string | null;
  branches: string[];
  ahead: number;
  behind: number;
  hasRemote: boolean;
  remoteBusy: 'fetch' | 'pull' | 'push' | null;
  activeThreadsCount: number;
  threadsOpen: boolean;
  onSelectProject: (id: string) => void;
  onAddProject: () => void;
  onBaseBranchChange: (base: string | null) => void;
  onRemoteOp: (op: 'fetch' | 'pull' | 'push') => void;
  onOpenPr: () => void;
  onOpenClone: () => void;
  onOpenScripts: () => void;
  previewScripts?: CodeScriptEntryDto[];
  onOpenPreview?: (script: CodeScriptEntryDto) => void;
  onOpenInIde: (ide: OpenInTarget) => void;
  onQuickOpen: () => void;
  onToggleThreads: () => void;
  onStashChanged: () => void;
}

export function CodeProjectHeader({
  projects,
  activeProject,
  branch,
  baseBranch,
  branches,
  ahead,
  behind,
  hasRemote,
  remoteBusy,
  activeThreadsCount,
  threadsOpen,
  onSelectProject,
  onAddProject,
  onBaseBranchChange,
  onRemoteOp,
  onOpenPr,
  onOpenClone,
  onOpenScripts,
  previewScripts = [],
  onOpenPreview,
  onOpenInIde,
  onQuickOpen,
  onToggleThreads,
  onStashChanged,
}: CodeProjectHeaderProps) {
  const { t } = useI18n();
  type HeaderPopover = 'project' | 'base' | 'stash' | 'preview' | 'ide' | 'more';
  const [openPopover, setOpenPopover] = useState<HeaderPopover | null>(null);
  const headerRef = useRef<HTMLDivElement | null>(null);
  const basePillRef = useRef<HTMLButtonElement | null>(null);
  const stashBtnRef = useRef<HTMLButtonElement | null>(null);
  const projMenuOpen = openPopover === 'project';
  const basePopoverOpen = openPopover === 'base';
  const stashOpen = openPopover === 'stash';
  const previewMenuOpen = openPopover === 'preview';
  const ideOpen = openPopover === 'ide';
  const moreOpen = openPopover === 'more';
  const menuPopoverOpen =
    openPopover !== null && openPopover !== 'base' && openPopover !== 'stash';

  const togglePopover = (popover: HeaderPopover) =>
    setOpenPopover((prev) => (prev === popover ? null : popover));

  useAndroidBackHandler(menuPopoverOpen, BACK_PRIORITY.POPOVER, () => setOpenPopover(null));

  useEffect(() => {
    if (!menuPopoverOpen) return;
    const onPointerDown = (event: Event) => {
      const header = headerRef.current;
      const target = event.target;
      if (!header || !(target instanceof Node)) {
        setOpenPopover(null);
        return;
      }
      const activeAnchor = header.querySelector(`[data-popover-id="${openPopover}"]`);
      if (activeAnchor && activeAnchor.contains(target)) {
        return;
      }
      setOpenPopover(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setOpenPopover(null);
      }
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('mousedown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('mousedown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [menuPopoverOpen, openPopover]);

  // Stash popover state
  const [stashes, setStashes] = useState<GitStashEntryDto[]>([]);
  const [stashLoading, setStashLoading] = useState(false);
  const [stashMsg, setStashMsg] = useState('');
  const [stashUntracked, setStashUntracked] = useState(false);
  const [confirmDropRef, setConfirmDropRef] = useState<string | null>(null);

  const loadStashes = async () => {
    setStashLoading(true);
    try {
      const res = await codeGitStash({ projectId: activeProject.id, action: 'list' });
      setStashes(res.stashes);
    } catch {
      setStashes([]);
    } finally {
      setStashLoading(false);
    }
  };

  useEffect(() => {
    if (stashOpen) void loadStashes();
  }, [stashOpen, activeProject.id]);

  const handleStashAction = async (
    action: 'push' | 'apply' | 'pop' | 'drop',
    stashRef?: string,
  ) => {
    setStashLoading(true);
    try {
      const res = await codeGitStash({
        projectId: activeProject.id,
        action,
        message: action === 'push' ? stashMsg.trim() || undefined : undefined,
        includeUntracked: action === 'push' ? stashUntracked : undefined,
        stashRef,
      });
      setStashes(res.stashes);
      if (action === 'push') setStashMsg('');
      setConfirmDropRef(null);
      onStashChanged();
    } finally {
      setStashLoading(false);
    }
  };

  return (
    <div ref={headerRef} className="cide-header" data-testid="code-project-header">
      <div className="cide-header__left">
        {/* Project switcher */}
        <div className="cide-header__anchor" data-popover-id="project">
          <button
            type="button"
            className="cide-header__pill"
            aria-expanded={projMenuOpen}
            data-testid="code-project-switcher"
            onClick={() => togglePopover('project')}
          >
            <FolderGit2 size={14} aria-hidden="true" />
            <span>{activeProject.name}</span>
            <ChevronsUpDown size={12} aria-hidden="true" />
          </button>
          {projMenuOpen ? (
            <div className="m10a-popover m10a-menu" role="menu" data-testid="code-project-menu">
              {projects.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  role="menuitem"
                  className="m10a-menu__item"
                  onClick={() => {
                    onSelectProject(p.id);
                    setOpenPopover(null);
                  }}
                >
                  <span>{p.name}</span>
                </button>
              ))}
              <button
                type="button"
                role="menuitem"
                className="m10a-menu__item"
                onClick={() => {
                  setOpenPopover(null);
                  onAddProject();
                }}
              >
                <Plus size={13} />
                <span>{t('codeModeAddFolderBtn')}</span>
              </button>
            </div>
          ) : null}
        </div>

        {/* Branch & base diff pill */}
        <div className="cide-header__anchor" data-popover-id="base">
          <button
            ref={basePillRef}
            type="button"
            className="cide-header__pill"
            aria-expanded={basePopoverOpen}
            data-testid="code-branch-pill"
            onClick={() => togglePopover('base')}
          >
            <GitBranch size={13} aria-hidden="true" />
            <span className="cide-mono">{branch || 'HEAD'}</span>
            {baseBranch ? (
              <span className="voice-meta">
                {t('codeModeBaseVersus', { base: baseBranch })}
              </span>
            ) : null}
          </button>

          <Popover
            open={basePopoverOpen}
            onClose={() => setOpenPopover((cur) => (cur === 'base' ? null : cur))}
            anchor={{ ref: basePillRef }}
            triggerRef={basePillRef}
            placement="bottom-start"
            look="m10a"
            popoverClassName="m10a-menu"
            aria-label={t('codeModeBaseBranchLabel')}
            testId="code-base-popover"
          >
            <button
              type="button"
              className="m10a-menu__item"
              data-testid="code-base-option-HEAD"
              onClick={() => {
                onBaseBranchChange(null);
                setOpenPopover(null);
              }}
            >
              <GitCompare size={13} />
              <span>{t('codeModeBaseHead')}</span>
            </button>
            {branches.map((b) => (
              <button
                key={b}
                type="button"
                className="m10a-menu__item"
                data-testid={`code-base-option-${b}`}
                onClick={() => {
                  onBaseBranchChange(b);
                  setOpenPopover(null);
                }}
              >
                <GitBranch size={13} />
                <span className="cide-mono">{b}</span>
              </button>
            ))}
          </Popover>
        </div>

        {/* Remote Fetch / Pull / Push */}
        <div className="cide-header__remotes">
          <button
            type="button"
            className="m10a-iconbtn"
            disabled={remoteBusy !== null}
            title={t('codeModeFetchBtn')}
            aria-label={t('codeModeFetchBtn')}
            data-testid="code-fetch-btn"
            onClick={() => onRemoteOp('fetch')}
          >
            {remoteBusy === 'fetch' ? <Spinner size={13} /> : <RefreshCw size={14} />}
            <span className="cide-header__btn-label">{t('codeModeFetchBtn')}</span>
          </button>

          <button
            type="button"
            className="m10a-iconbtn"
            disabled={remoteBusy !== null}
            title={t('codeModePullBtn')}
            aria-label={t('codeModePullBtn')}
            data-testid="code-pull-btn"
            onClick={() => onRemoteOp('pull')}
          >
            {remoteBusy === 'pull' ? <Spinner size={13} /> : <ArrowDownToLine size={14} />}
            <span className="cide-header__btn-label">{t('codeModePullBtn')}</span>
            {behind > 0 ? (
              <span className="m10a-count" data-testid="code-behind-count">
                {behind}
              </span>
            ) : null}
          </button>

          <button
            type="button"
            className="m10a-iconbtn"
            disabled={remoteBusy !== null}
            title={t('codeModePushBtn')}
            aria-label={t('codeModePushBtn')}
            data-testid="code-push-btn"
            onClick={() => onRemoteOp('push')}
          >
            {remoteBusy === 'push' ? <Spinner size={13} /> : <ArrowUpFromLine size={14} />}
            <span className="cide-header__btn-label">{t('codeModePushBtn')}</span>
            {ahead > 0 ? (
              <span
                className="m10a-count cide-ahead--waiting"
                data-testid="code-ahead-count"
              >
                {ahead}
              </span>
            ) : null}
          </button>
        </div>
      </div>

      <div className="cide-header__right">
        {/* Stash popover */}
        <div className="cide-header__anchor cide-header__secondary" data-popover-id="stash">
          <button
            ref={stashBtnRef}
            type="button"
            className="m10a-iconbtn"
            aria-label={t('codeModeStashBtn')}
            title={t('codeModeStashBtn')}
            aria-expanded={stashOpen}
            data-testid="code-stash-btn"
            onClick={() => togglePopover('stash')}
          >
            <Archive size={14} />
            <span className="cide-header__btn-label">{t('codeModeStashBtn')}</span>
          </button>
          <Popover
            open={stashOpen}
            onClose={() => setOpenPopover((cur) => (cur === 'stash' ? null : cur))}
            anchor={{ ref: stashBtnRef }}
            triggerRef={stashBtnRef}
            placement="bottom-end"
            look="m10a"
            className="cide-stash-popover"
            aria-label={t('codeModeStashTitle')}
            testId="code-stash-popover"
          >
              <div className="cide-stash-form">
                <input
                  type="text"
                  className="b-input"
                  value={stashMsg}
                  placeholder={t('codeModeStashMessagePlaceholder')}
                  data-testid="code-stash-message-input"
                  onChange={(e) => setStashMsg(e.target.value)}
                />
                <label className="ink-toggle-row">
                  <input
                    type="checkbox"
                    checked={stashUntracked}
                    data-testid="code-stash-untracked-checkbox"
                    onChange={(e) => setStashUntracked(e.target.checked)}
                  />
                  <span>{t('codeModeStashIncludeUntracked')}</span>
                </label>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  loading={stashLoading}
                  data-testid="code-stash-save-btn"
                  onClick={() => void handleStashAction('push')}
                >
                  {t('codeModeStashSaveBtn')}
                </Button>
              </div>

              {stashes.length === 0 ? (
                <p className="voice-meta">{t('codeModeStashEmpty')}</p>
              ) : (
                <div className="m10a-list">
                  {stashes.map((st, idx) => (
                    <div
                      key={st.stashRef}
                      className="cide-stash-row"
                      data-testid={`code-stash-row-${idx}`}
                    >
                      <div className="cide-stash-row__meta">
                        <span className="cide-mono">{st.stashRef}</span>
                        <span>{st.message}</span>
                      </div>
                      <div className="cide-stash-row__actions">
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid={`code-stash-apply-${idx}`}
                          onClick={() => void handleStashAction('apply', st.stashRef)}
                        >
                          {t('codeModeCheckpointApplyBtn')}
                        </Button>
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid={`code-stash-pop-${idx}`}
                          onClick={() => void handleStashAction('pop', st.stashRef)}
                        >
                          {t('codeModeStashPopBtn')}
                        </Button>
                        <Button
                          variant="danger"
                          size="sm"
                          data-testid={`code-stash-drop-${idx}`}
                          onClick={() => setConfirmDropRef(st.stashRef)}
                        >
                          {t('codeModeStashDropBtn')}
                        </Button>
                      </div>
                      {confirmDropRef === st.stashRef ? (
                        <M10aInlineConfirm
                          message={t('codeModeStashDropBtn')}
                          confirmLabel={t('delete')}
                          cancelLabel={t('cancel')}
                          danger
                          onConfirm={() => void handleStashAction('drop', st.stashRef)}
                          onCancel={() => setConfirmDropRef(null)}
                        />
                      ) : null}
                    </div>
                  ))}
                </div>
              )}
          </Popover>
        </div>

        {/* PR / Publish */}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          className="cide-header__secondary"
          icon={hasRemote ? <GitPullRequest size={14} /> : <CloudUpload size={14} />}
          data-testid="code-pr-btn"
          onClick={onOpenPr}
        >
          <span className="cide-header__btn-label">
            {hasRemote ? t('codeModePrBtn') : t('codeModePublishBtn')}
          </span>
        </Button>

        {/* Clone / Worktrees */}
        <button
          type="button"
          className="m10a-iconbtn cide-header__secondary"
          aria-label={t('codeModeWorktreesBtn')}
          title={t('codeModeWorktreesBtn')}
          data-testid="code-clone-btn"
          onClick={onOpenClone}
        >
          <FolderGit2 size={14} />
        </button>

        {/* Scripts */}
        <button
          type="button"
          className="m10a-iconbtn cide-header__secondary"
          aria-label={t('codeModeScriptsBtn')}
          title={t('codeModeScriptsBtn')}
          data-testid="code-scripts-btn"
          onClick={onOpenScripts}
        >
          <Play size={14} />
        </button>

        {/* One-click script Preview window (single button or menu when multiple scripts define previewUrl) */}
        {previewScripts.length > 0 && onOpenPreview ? (
          <div className="cide-header__anchor cide-header__secondary" data-popover-id="preview">
            {previewScripts.length === 1 ? (
              <button
                type="button"
                className="m10a-iconbtn"
                aria-label={t('codeModeScriptOpenPreviewNamed', { name: previewScripts[0]!.name })}
                title={t('codeModeScriptOpenPreviewNamed', { name: previewScripts[0]!.name })}
                data-testid="code-preview-btn"
                onClick={() => onOpenPreview(previewScripts[0]!)}
              >
                <AppWindow size={14} />
                <span className="cide-header__btn-label">{t('codeModeScriptOpenPreview')}</span>
              </button>
            ) : (
              <>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('codeModeScriptOpenPreview')}
                  title={t('codeModeScriptOpenPreview')}
                  aria-expanded={previewMenuOpen}
                  data-testid="code-preview-btn"
                  onClick={() => togglePopover('preview')}
                >
                  <AppWindow size={14} />
                  <span className="cide-header__btn-label">{t('codeModeScriptOpenPreview')}</span>
                </button>
                {previewMenuOpen ? (
                  <div
                    className="m10a-popover m10a-popover--end m10a-menu"
                    role="menu"
                    data-testid="code-preview-menu"
                  >
                    {previewScripts.map((sc, idx) => (
                      <button
                        key={sc.id}
                        type="button"
                        role="menuitem"
                        className="m10a-menu__item"
                        data-testid={`code-preview-menu-item-${idx}`}
                        onClick={() => {
                          onOpenPreview(sc);
                          setOpenPopover(null);
                        }}
                      >
                        <AppWindow size={13} />
                        <span>{t('codeModeScriptOpenPreviewNamed', { name: sc.name })}</span>
                      </button>
                    ))}
                  </div>
                ) : null}
              </>
            )}
          </div>
        ) : null}

        {/* Open in IDE */}
        <div className="cide-header__anchor cide-header__secondary" data-popover-id="ide">
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('codeModeOpenInBtn')}
            title={t('codeModeOpenInBtn')}
            aria-expanded={ideOpen}
            data-testid="code-open-in-btn"
            onClick={() => togglePopover('ide')}
          >
            <ExternalLink size={14} />
          </button>
          {ideOpen ? (
            <div
              className="m10a-popover m10a-popover--end m10a-menu"
              role="menu"
              data-testid="code-open-in-menu"
            >
              {IDE_OPTIONS.map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  role="menuitem"
                  className="m10a-menu__item"
                  data-testid={`code-open-in-${opt.id}`}
                  onClick={() => {
                    onOpenInIde(opt.id);
                    setOpenPopover(null);
                  }}
                >
                  <ExternalLink size={13} />
                  <span>{opt.label}</span>
                </button>
              ))}
            </div>
          ) : null}
        </div>

        {/* Quick File Picker (Ctrl+P) */}
        <button
          type="button"
          className="cide-quickopen"
          data-testid="code-quick-open-btn"
          onClick={onQuickOpen}
        >
          <FileSearch size={14} aria-hidden="true" />
          <span className="cide-header__btn-label">{t('codeModeQuickOpenBtn')}</span>
          <Kbd>Ctrl+P</Kbd>
        </button>

        {/* Threads Drawer Toggle */}
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('codeModeThreadsBtn')}
          title={t('codeModeThreadsBtn')}
          aria-expanded={threadsOpen}
          data-testid="code-threads-btn"
          onClick={onToggleThreads}
        >
          <MessagesSquare size={14} />
          {activeThreadsCount > 0 ? (
            <span className="m10a-count" data-testid="code-threads-count">
              {activeThreadsCount}
            </span>
          ) : null}
        </button>

        {/* Mobile overflow */}
        <div className="cide-header__anchor cide-header__more" data-popover-id="more">
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('moreActions')}
            aria-expanded={moreOpen}
            data-testid="code-header-more-btn"
            onClick={() => togglePopover('more')}
          >
            <Ellipsis size={15} />
          </button>
          {moreOpen ? (
            <div
              className="m10a-popover m10a-popover--end m10a-menu"
              role="menu"
              data-testid="code-header-more-menu"
            >
              <button type="button" className="m10a-menu__item" onClick={() => setOpenPopover('stash')}>
                <Archive size={13} /> {t('codeModeStashBtn')}
              </button>
              <button type="button" className="m10a-menu__item" onClick={() => { setOpenPopover(null); onOpenPr(); }}>
                <GitPullRequest size={13} /> {t('codeModePrBtn')}
              </button>
              <button type="button" className="m10a-menu__item" onClick={() => { setOpenPopover(null); onOpenClone(); }}>
                <FolderGit2 size={13} /> {t('codeModeWorktreesBtn')}
              </button>
              <button type="button" className="m10a-menu__item" onClick={() => { setOpenPopover(null); onOpenScripts(); }}>
                <Play size={13} /> {t('codeModeScriptsBtn')}
              </button>
              {onOpenPreview
                ? previewScripts.map((sc) => (
                    <button
                      key={`more-preview-${sc.id}`}
                      type="button"
                      className="m10a-menu__item"
                      onClick={() => {
                        setOpenPopover(null);
                        onOpenPreview(sc);
                      }}
                    >
                      <AppWindow size={13} /> {t('codeModeScriptOpenPreviewNamed', { name: sc.name })}
                    </button>
                  ))
                : null}
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* Repo-wide Code Search Panel                                                */
/* -------------------------------------------------------------------------- */

export function CodeSearchPanel({
  projectId,
  onOpenMatch,
}: {
  projectId: string;
  onOpenMatch: (path: string, line: number) => void;
}) {
  const { t } = useI18n();
  const [query, setQuery] = useState('');
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [useRegex, setUseRegex] = useState(false);
  const [wholeWord, setWholeWord] = useState(false);
  const [includeGlob, setIncludeGlob] = useState('');
  const [excludeGlob, setExcludeGlob] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [matches, setMatches] = useState<CodeSearchMatchDto[]>([]);
  const [truncated, setTruncated] = useState(false);

  useEffect(() => {
    const q = query.trim();
    if (!q || !projectId) {
      setMatches([]);
      setError('');
      setTruncated(false);
      return;
    }
    if (useRegex) {
      try {
        new RegExp(q);
      } catch {
        setError(t('codeModeSearchInvalidRegex'));
        setMatches([]);
        return;
      }
    }
    setError('');
    let cancelled = false;
    const timer = window.setTimeout(() => {
      setLoading(true);
      const effectiveQuery = wholeWord && !useRegex ? `\\b${q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\b` : q;
      void codeRepoSearch({
        projectId,
        query: effectiveQuery,
        caseSensitive,
        useRegex: useRegex || wholeWord,
        maxResults: 200,
      })
        .then((res) => {
          if (cancelled) return;
          let filtered = res.matches;
          const inc = includeGlob.trim();
          const exc = excludeGlob.trim();
          if (inc) filtered = filtered.filter((m) => matchesGlobPattern(m.path, inc));
          if (exc) filtered = filtered.filter((m) => !matchesGlobPattern(m.path, exc));
          setMatches(filtered);
          setTruncated(res.truncated);
        })
        .catch(() => {
          if (!cancelled) setMatches([]);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 220);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [projectId, query, caseSensitive, useRegex, wholeWord, includeGlob, excludeGlob, t]);

  const grouped = useMemo(() => {
    const map = new Map<string, CodeSearchMatchDto[]>();
    for (const m of matches) {
      const list = map.get(m.path) ?? [];
      list.push(m);
      map.set(m.path, list);
    }
    return Array.from(map.entries());
  }, [matches]);

  return (
    <div className="cide-search" data-testid="code-search-panel">
      <div className="cide-search__bar">
        <input
          type="search"
          className="b-input"
          value={query}
          placeholder={t('codeModeSearchPlaceholder')}
          data-testid="code-search-input"
          onChange={(e) => setQuery(e.target.value)}
        />
        <div className="cide-search__flags">
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('searchCaseSensitive')}
            aria-pressed={caseSensitive}
            data-testid="code-search-case"
            onClick={() => setCaseSensitive((v) => !v)}
          >
            <CaseSensitive size={14} />
          </button>
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('searchRegex')}
            aria-pressed={useRegex}
            data-testid="code-search-regex"
            onClick={() => setUseRegex((v) => !v)}
          >
            <Regex size={14} />
          </button>
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('codeModeSearchWholeWord')}
            aria-pressed={wholeWord}
            data-testid="code-search-word"
            onClick={() => setWholeWord((v) => !v)}
          >
            <WholeWord size={14} />
          </button>
        </div>
      </div>

      <div className="cide-search__globs">
        <input
          type="text"
          className="b-input"
          value={includeGlob}
          placeholder={t('codeModeSearchInclude')}
          data-testid="code-search-include"
          onChange={(e) => setIncludeGlob(e.target.value)}
        />
        <input
          type="text"
          className="b-input"
          value={excludeGlob}
          placeholder={t('codeModeSearchExclude')}
          data-testid="code-search-exclude"
          onChange={(e) => setExcludeGlob(e.target.value)}
        />
      </div>

      {error ? <p className="cide-search__error">{error}</p> : null}

      <div className="voice-meta cide-search__summary" data-testid="code-search-summary">
        {loading
          ? t('findBarSearching')
          : !query.trim()
            ? t('codeModeSearchPrompt')
            : matches.length === 0
              ? t('codeModeSearchNoResults', { query })
              : t('codeModeSearchSummary', { matches: matches.length, files: grouped.length })}
        {truncated ? ` · ${t('codeModeSearchTruncated', { count: matches.length })}` : ''}
      </div>

      <div className="cide-search__results">
        {grouped.map(([filePath, fileMatches], fIdx) => (
          <div key={filePath} className="cide-search__group">
            <div className="cide-search__file" data-testid={`code-search-file-${fIdx}`}>
              <span className="cide-mono">{filePath}</span>
              <span className="m10a-count">{fileMatches.length}</span>
            </div>
            {fileMatches.map((m, mIdx) => {
              const start = Math.max(0, m.column - 1);
              const len = Math.max(1, m.length);
              const before = m.text.slice(0, start);
              const hit = m.text.slice(start, start + len);
              const after = m.text.slice(start + len);
              return (
                <button
                  key={`${m.line}-${m.column}-${mIdx}`}
                  type="button"
                  className="cide-search__match"
                  data-testid={`code-search-match-${fIdx}-${mIdx}`}
                  onClick={() => onOpenMatch(m.path, m.line)}
                >
                  <span className="cide-search__ln">{m.line}</span>
                  <span className="cide-search__snippet">
                    {before}
                    <mark>{hit}</mark>
                    {after}
                  </span>
                </button>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* Quick File Picker (Ctrl+P)                                                 */
/* -------------------------------------------------------------------------- */

export function CodeFilePicker({
  open,
  files,
  recent,
  onPick,
  onClose,
}: {
  open: boolean;
  files: CodeFileEntryDto[];
  recent: string[];
  onPick: (path: string, line?: number) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [raw, setRaw] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);

  useEffect(() => {
    if (open) {
      setRaw('');
      setSelectedIdx(0);
    }
  }, [open]);

  const parsed = useMemo(() => {
    const m = /^(.+):(\d+)$/.exec(raw.trim());
    return {
      query: (m ? m[1]! : raw).trim().toLowerCase(),
      line: m ? Math.max(1, Number(m[2])) : undefined,
    };
  }, [raw]);

  const items = useMemo(() => {
    if (!parsed.query) {
      if (recent.length > 0) {
        return recent.map((p) => ({ path: p }));
      }
      return files.slice(0, 30);
    }
    return files
      .filter((f) => f.path.toLowerCase().includes(parsed.query))
      .slice(0, 40);
  }, [files, recent, parsed.query]);

  const pickItem = (idx: number) => {
    const target = items[idx];
    if (!target) return;
    onPick(target.path, parsed.line);
    onClose();
  };

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('codeModeQuickOpenBtn')} className="cide-picker">
      <div className="cide-picker__body">
        <input
          type="text"
          className="b-input cide-picker__input"
          // oxlint-disable-next-line jsx-a11y/no-autofocus -- the first control of a dialog the user has just opened: focus moves into it (WAI-ARIA APG dialog)
          autoFocus
          value={raw}
          placeholder={t('codeModePickerPlaceholder')}
          data-testid="code-picker-input"
          onChange={(e) => {
            setRaw(e.target.value);
            setSelectedIdx(0);
          }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setSelectedIdx((i) => Math.min(items.length - 1, i + 1));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setSelectedIdx((i) => Math.max(0, i - 1));
            } else if (e.key === 'Enter') {
              e.preventDefault();
              pickItem(selectedIdx);
            }
          }}
        />
        <div className="cide-picker__list" role="listbox" data-testid="code-picker-list">
          {items.length === 0 ? (
            <p className="m10a-empty">{t('codeModePickerEmpty')}</p>
          ) : (
            items.map((item, idx) => {
              const parts = item.path.split('/');
              const name = parts.pop() ?? item.path;
              const dir = parts.join('/');
              return (
                <button
                  key={item.path}
                  type="button"
                  role="option"
                  aria-selected={idx === selectedIdx}
                  className={`cide-picker__row ${idx === selectedIdx ? 'cide-picker__row--active' : ''}`.trim()}
                  data-testid={`code-picker-row-${idx}`}
                  onClick={() => pickItem(idx)}
                >
                  <File size={14} aria-hidden="true" />
                  <span className="cide-picker__name">{name}</span>
                  {dir ? <span className="cide-picker__dir cide-mono">{dir}</span> : null}
                </button>
              );
            })
          )}
        </div>
      </div>
    </Modal>
  );
}

/* -------------------------------------------------------------------------- */
/* Clone Repository & Worktree Manager Modal                                  */
/* -------------------------------------------------------------------------- */

export function CodeCloneDialog({
  open,
  projectId,
  branches,
  onClose,
  onCloned,
  onOpenWorktree,
  onWorktreesChanged,
}: {
  open: boolean;
  projectId: string;
  branches: string[];
  onClose: () => void;
  onCloned: (proj: CodeProjectDto) => void;
  onOpenWorktree: (path: string) => void;
  onWorktreesChanged: () => void;
}) {
  const { t } = useI18n();
  const [tab, setTab] = useState<'clone' | 'worktrees'>('clone');
  const [cloneUrl, setCloneUrl] = useState('');
  const [cloneDest, setCloneDest] = useState('');
  const [addProject, setAddProject] = useState(true);
  const [cloning, setCloning] = useState(false);
  const [cloneMsg, setCloneMsg] = useState('');
  const [cloneErr, setCloneErr] = useState('');

  const [worktrees, setWorktrees] = useState<GitWorktreeEntryDto[]>([]);
  const [wtBranch, setWtBranch] = useState('');
  const [wtNewBranch, setWtNewBranch] = useState(false);
  const [wtPath, setWtPath] = useState('');
  const [wtBusy, setWtBusy] = useState(false);
  const [wtErr, setWtErr] = useState('');
  const [confirmRemovePath, setConfirmRemovePath] = useState<string | null>(null);

  const loadWorktrees = async () => {
    if (!projectId) return;
    try {
      const res = await codeGitWorktrees({ projectId, action: 'list' });
      setWorktrees(res.worktrees);
    } catch {
      setWorktrees([]);
    }
  };

  useEffect(() => {
    if (open && projectId) void loadWorktrees();
  }, [open, projectId]);

  const handleClone = async () => {
    if (!cloneUrl.trim() || !cloneDest.trim()) return;
    setCloning(true);
    setCloneMsg('');
    setCloneErr('');
    try {
      const proj = await codeGitClone({ url: cloneUrl.trim(), destinationDir: cloneDest.trim() });
      setCloneMsg(t('codeModeCloneDone', { path: proj.rootPath }));
      if (addProject) onCloned(proj);
    } catch (err) {
      setCloneErr(t('codeModeCloneFailed', { error: err instanceof Error ? err.message : '' }));
    } finally {
      setCloning(false);
    }
  };

  const handleCreateWorktree = async () => {
    if (!projectId || !wtPath.trim() || !wtBranch.trim()) return;
    setWtBusy(true);
    setWtErr('');
    try {
      const res = await codeGitWorktrees({
        projectId,
        action: 'add',
        path: wtPath.trim(),
        branch: wtBranch.trim(),
        createBranch: wtNewBranch,
      });
      setWorktrees(res.worktrees);
      setWtPath('');
      onWorktreesChanged();
    } catch (err) {
      setWtErr(err instanceof Error ? err.message : String(err));
    } finally {
      setWtBusy(false);
    }
  };

  const handleRemoveWorktree = async (path: string) => {
    setWtBusy(true);
    setWtErr('');
    try {
      const res = await codeGitWorktrees({ projectId, action: 'remove', path, force: true });
      setWorktrees(res.worktrees);
      setConfirmRemovePath(null);
      onWorktreesChanged();
    } catch (err) {
      setWtErr(err instanceof Error ? err.message : String(err));
    } finally {
      setWtBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('codeModeCloneTitle')}
      className="m10a-modal--medium"
    >
      <div className="m10a-dialog cide-dialog" data-testid="code-clone-dialog">
        <div className="b-modal-header">
          <h2>{t('codeModeCloneTitle')}</h2>
          <SegmentedControl<'clone' | 'worktrees'>
            ariaLabel={t('codeModeCloneTitle')}
            testIdPrefix="code-clone-tabs"
            value={tab}
            onChange={setTab}
            options={[
              { value: 'clone', label: t('codeModeCloneTab') },
              { value: 'worktrees', label: t('codeModeWorktreesTab') },
            ]}
          />
          <Button
            variant="icon"
            aria-label={t('close')}
            title={t('close')}
            icon={<X size={16} />}
            data-testid="code-clone-close"
            onClick={onClose}
          />
        </div>

        {tab === 'clone' ? (
          <div className="m10a-dialog__body">
            <Field label={t('codeModeCloneUrlLabel')}>
              {(control) => (
                <input
                  {...control}
                  type="url"
                  value={cloneUrl}
                  placeholder={t('codeModeCloneUrlPlaceholder')}
                  data-testid="code-clone-url-input"
                  onChange={(e) => setCloneUrl(e.target.value)}
                />
              )}
            </Field>
            <div className="cide-row cide-row--end">
              <Field label={t('codeModeCloneDestLabel')}>
                {(control) => (
                  <input
                    {...control}
                    type="text"
                    value={cloneDest}
                    data-testid="code-clone-dest-input"
                    onChange={(e) => setCloneDest(e.target.value)}
                  />
                )}
              </Field>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<FolderOpen size={14} />}
                data-testid="code-clone-browse-btn"
                onClick={() => {
                  void pickVaultDirectory({ title: t('codeModeCloneDestLabel') }).then((d) => {
                    if (d) setCloneDest(d);
                  });
                }}
              >
                {t('codeModeCloneBrowse')}
              </Button>
            </div>
            <label className="m10a-check">
              <input
                type="checkbox"
                checked={addProject}
                data-testid="code-clone-add-project-checkbox"
                onChange={(e) => setAddProject(e.target.checked)}
              />
              <span>{t('codeModeCloneAddProject')}</span>
            </label>
            {cloning ? (
              <div
                className="cide-row"
                role="progressbar"
                aria-busy="true"
                aria-label={t('codeModeCloning', { percent: '' }).replace(/\s*%$/, '').trim()}
                data-indeterminate="true"
                data-testid="code-clone-progress"
              >
                <Spinner size={14} />
                <span>{t('codeModeCloning', { percent: '' }).replace(/\s*%$/, '').trim()}</span>
              </div>
            ) : null}
            {cloneMsg ? <div className="m10a-banner">{cloneMsg}</div> : null}
            {cloneErr ? <div className="m10a-banner m10a-banner--danger">{cloneErr}</div> : null}
            <div className="m10a-dialog__foot">
              <Button variant="ghost" size="sm" onClick={onClose}>
                {t('close')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                loading={cloning}
                disabled={!cloneUrl.trim() || !cloneDest.trim()}
                icon={<Download size={14} />}
                data-testid="code-clone-submit-btn"
                onClick={() => void handleClone()}
              >
                {t('codeModeCloneSubmit')}
              </Button>
            </div>
          </div>
        ) : (
          <div className="m10a-dialog__body">
            <div className="m10a-list" data-testid="code-worktree-list">
              {worktrees.length === 0 ? (
                <p className="voice-meta">{t('codeModeWorktreesEmpty')}</p>
              ) : (
                worktrees.map((wt, idx) => (
                  <div key={wt.path} className="m10a-list__row" data-testid={`code-worktree-row-${idx}`}>
                    <div className="m10a-list__main">
                      <span className="cide-row">
                        <span className="m10a-list__title cide-mono">
                          {wt.branch || (wt.detached ? t('codeModeWorktreeDetached') : t('codeModeWorktreeBare'))}
                        </span>
                        {wt.isMain ? <Chip kind="neutral">{t('codeModeWorktreeMain')}</Chip> : null}
                      </span>
                      <span className="m10a-list__meta">{wt.path}</span>
                    </div>
                    <div className="m10a-list__actions">
                      <Button
                        variant="secondary"
                        size="sm"
                        data-testid={`code-worktree-open-${idx}`}
                        onClick={() => {
                          onOpenWorktree(wt.path);
                          onClose();
                        }}
                      >
                        {t('codeModeWorktreeOpenBtn')}
                      </Button>
                      {!wt.isMain ? (
                        <Button
                          variant="danger"
                          size="sm"
                          icon={<Trash2 size={13} />}
                          data-testid={`code-worktree-remove-${idx}`}
                          onClick={() => setConfirmRemovePath(wt.path)}
                        >
                          {t('delete')}
                        </Button>
                      ) : null}
                    </div>
                    {confirmRemovePath === wt.path ? (
                      <M10aInlineConfirm
                        message={t('codeModeWorktreeRemoveConfirm', { path: wt.path })}
                        confirmLabel={t('delete')}
                        cancelLabel={t('cancel')}
                        danger
                        onConfirm={() => void handleRemoveWorktree(wt.path)}
                        onCancel={() => setConfirmRemovePath(null)}
                      />
                    ) : null}
                  </div>
                ))
              )}
            </div>

            <div className="cide-dialog__section">
              <h3 className="m10a-label">{t('codeModeWorktreeNewHeading')}</h3>
              <label className="m10a-check">
                <input
                  type="checkbox"
                  checked={wtNewBranch}
                  data-testid="code-worktree-new-branch-toggle"
                  onChange={(e) => setWtNewBranch(e.target.checked)}
                />
                <span>{t('codeModeWorktreeNewBranchToggle')}</span>
              </label>
              <Field label={t('codeModeWorktreeBranchLabel')}>
                {(control) =>
                  wtNewBranch || branches.length === 0 ? (
                    <input
                      {...control}
                      type="text"
                      value={wtBranch}
                      placeholder={t('codeModeCreateBranchPlaceholder')}
                      data-testid="code-worktree-branch-input"
                      onChange={(e) => setWtBranch(e.target.value)}
                    />
                  ) : (
                    <select
                      {...control}
                      value={wtBranch}
                      data-testid="code-worktree-branch-input"
                      onChange={(e) => setWtBranch(e.target.value)}
                    >
                      <option value="">{t('codeModeBranchLabel')}</option>
                      {branches.map((b) => (
                        <option key={b} value={b}>
                          {b}
                        </option>
                      ))}
                    </select>
                  )
                }
              </Field>
              <Field label={t('codeModeWorktreePathLabel')}>
                {(control) => (
                  <input
                    {...control}
                    type="text"
                    value={wtPath}
                    data-testid="code-worktree-path-input"
                    onChange={(e) => setWtPath(e.target.value)}
                  />
                )}
              </Field>
              <Button
                variant="secondary"
                size="sm"
                loading={wtBusy}
                disabled={!wtBranch.trim() || !wtPath.trim()}
                data-testid="code-worktree-create-btn"
                onClick={() => void handleCreateWorktree()}
              >
                {t('codeModeWorktreeCreateBtn')}
              </Button>
              {wtErr ? (
                <div className="m10a-banner m10a-banner--danger" role="alert" data-testid="code-worktree-error">
                  {wtErr}
                </div>
              ) : null}
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}

/* -------------------------------------------------------------------------- */
/* Pull Request & Publish Modal                                               */
/* -------------------------------------------------------------------------- */

export function CodePrDialog({
  open,
  projectId,
  projectName,
  currentBranch,
  branches,
  hasRemote,
  onClose,
  onSwitchBranch,
}: {
  open: boolean;
  projectId: string;
  projectName: string;
  currentBranch: string;
  branches: string[];
  hasRemote: boolean;
  onClose: () => void;
  onSwitchBranch: (branch: string) => void;
}) {
  const { t } = useI18n();
  const [tab, setTab] = useState<'new' | 'open' | 'publish'>(hasRemote ? 'new' : 'publish');
  const [baseBranch, setBaseBranch] = useState('main');
  const [headBranch, setHeadBranch] = useState(currentBranch || 'main');
  const [title, setTitle] = useState('');
  const [body, setBody] = useState('');
  const [draft, setDraft] = useState(false);
  const [busy, setBusy] = useState(false);
  const [aiBusy, setAiBusy] = useState(false);
  const [feedback, setFeedback] = useState('');

  const [prs, setPrs] = useState<GitPrItemDto[]>([]);
  const [prsLoading, setPrsLoading] = useState(false);

  const [publishHost, setPublishHost] = useState<'github' | 'gitlab' | 'forgejo'>('github');
  const [publishName, setPublishName] = useState(projectName);
  const [publishPrivate, setPublishPrivate] = useState(true);

  useEffect(() => {
    if (!open) return;
    setHeadBranch(currentBranch || 'main');
    setPublishName(projectName);
    setFeedback('');
    setTab(hasRemote ? 'new' : 'publish');
  }, [open, currentBranch, projectName, hasRemote]);

  useEffect(() => {
    if (!open || tab !== 'open' || !projectId) return;
    setPrsLoading(true);
    void codeGitPr({ projectId, action: 'list' })
      .then((res) => setPrs(res.pullRequests))
      .catch(() => setPrs([]))
      .finally(() => setPrsLoading(false));
  }, [open, tab, projectId]);

  const handleAiDraft = async () => {
    setAiBusy(true);
    setFeedback('');
    try {
      const res = await codeGitPr({ projectId, action: 'draft_ai', baseBranch, headBranch });
      if (res.draftedTitle) setTitle(res.draftedTitle);
      if (res.draftedBody) setBody(res.draftedBody);
    } catch (err) {
      setFeedback(t('codeModePrFailed', { error: err instanceof Error ? err.message : '' }));
    } finally {
      setAiBusy(false);
    }
  };

  const handleCreatePr = async () => {
    if (!title.trim()) return;
    setBusy(true);
    setFeedback('');
    try {
      const res = await codeGitPr({
        projectId,
        action: 'create',
        title: title.trim(),
        body,
        baseBranch,
        headBranch,
        draft,
      });
      setFeedback(res.message || res.url || t('codeModePrCreated', { number: '' }));
    } catch (err) {
      setFeedback(t('codeModePrFailed', { error: err instanceof Error ? err.message : '' }));
    } finally {
      setBusy(false);
    }
  };

  const handlePublish = async () => {
    setBusy(true);
    setFeedback('');
    try {
      const res = await codeGitPr({
        projectId,
        action: 'publish',
        title: publishName.trim() || projectName,
        visibility: publishPrivate ? 'private' : 'public',
        ...({ host: publishHost } as Record<string, unknown>),
      });
      setFeedback(res.message || t('codeModePublishDone', { url: res.url ?? '' }));
    } catch (err) {
      setFeedback(t('codeModePrFailed', { error: err instanceof Error ? err.message : '' }));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('codeModePrTitle')} className="m10a-modal--medium">
      <div className="m10a-dialog cide-dialog" data-testid="code-pr-dialog">
        <div className="b-modal-header">
          <h2>{t('codeModePrTitle')}</h2>
          <SegmentedControl<'new' | 'open' | 'publish'>
            ariaLabel={t('codeModePrTitle')}
            testIdPrefix="code-pr-tabs"
            value={tab}
            onChange={setTab}
            options={[
              { value: 'new', label: t('codeModePrTabCreate') },
              { value: 'open', label: t('codeModePrTabList') },
              { value: 'publish', label: t('codeModePrTabPublish') },
            ]}
          />
          <Button
            variant="icon"
            aria-label={t('close')}
            title={t('close')}
            icon={<X size={16} />}
            data-testid="code-pr-close"
            onClick={onClose}
          />
        </div>

        {tab === 'new' ? (
          <div className="m10a-dialog__body">
            <div className="cide-row">
              <Field label={t('codeModePrBaseLabel')}>
                {(control) => (
                  <select
                    {...control}
                    value={baseBranch}
                    data-testid="code-pr-base-select"
                    onChange={(e) => setBaseBranch(e.target.value)}
                  >
                    {Array.from(new Set(['main', 'master', ...branches])).map((b) => (
                      <option key={b} value={b}>
                        {b}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
              <Field label={t('codeModePrHeadLabel')}>
                {(control) => (
                  <select
                    {...control}
                    value={headBranch}
                    data-testid="code-pr-head-select"
                    onChange={(e) => setHeadBranch(e.target.value)}
                  >
                    {Array.from(new Set([currentBranch || 'main', ...branches])).map((b) => (
                      <option key={b} value={b}>
                        {b}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
            </div>
            <Field label={t('codeModePrTitleLabel')}>
              {(control) => (
                <input
                  {...control}
                  type="text"
                  value={title}
                  data-testid="code-pr-title-input"
                  onChange={(e) => setTitle(e.target.value)}
                />
              )}
            </Field>
            <Field label={t('codeModePrBodyLabel')}>
              {(control) => (
                <textarea
                  {...control}
                  className={`${control.className} cide-pr__body`}
                  rows={5}
                  value={body}
                  data-testid="code-pr-body-input"
                  onChange={(e) => setBody(e.target.value)}
                />
              )}
            </Field>
            <div className="cide-row">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={aiBusy}
                icon={<Sparkles size={14} />}
                data-testid="code-pr-ai-draft-btn"
                onClick={() => void handleAiDraft()}
              >
                {t('codeModePrAiDraft')}
              </Button>
              <label className="m10a-check">
                <input
                  type="checkbox"
                  checked={draft}
                  data-testid="code-pr-draft-toggle"
                  onChange={(e) => setDraft(e.target.checked)}
                />
                <span>{t('codeModePrDraftToggle')}</span>
              </label>
            </div>
            {feedback ? <div className="m10a-banner">{feedback}</div> : null}
            <div className="m10a-dialog__foot">
              <Button variant="ghost" size="sm" onClick={onClose}>
                {t('close')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                loading={busy}
                disabled={!title.trim()}
                data-testid="code-pr-create-btn"
                onClick={() => void handleCreatePr()}
              >
                {t('codeModePrCreateSubmit')}
              </Button>
            </div>
          </div>
        ) : tab === 'open' ? (
          <div className="m10a-dialog__body">
            {prsLoading ? (
              <Spinner size={16} />
            ) : prs.length === 0 ? (
              <p className="m10a-empty">{t('codeModePrListEmpty')}</p>
            ) : (
              <div className="m10a-list" data-testid="code-pr-list">
                {prs.map((pr, idx) => (
                  <div key={pr.number} className="m10a-list__row" data-testid={`code-pr-row-${idx}`}>
                    <div className="m10a-list__main">
                      <span className="m10a-list__title">{pr.title}</span>
                      <span className="m10a-list__meta">
                        PR {pr.number} · {pr.headRef} → {pr.baseRef}
                      </span>
                    </div>
                    <span
                      className="cide-status"
                      data-state={pr.isDraft ? 'draft' : pr.state.toLowerCase()}
                      data-testid={`code-pr-status-${idx}`}
                    >
                      {pr.isDraft ? t('codePrDraft') : pr.state}
                    </span>
                    <div className="m10a-list__actions">
                      <Button
                        variant="ghost"
                        size="sm"
                        data-testid={`code-pr-checkout-${idx}`}
                        onClick={() => {
                          onSwitchBranch(pr.headRef);
                          onClose();
                        }}
                      >
                        {t('codeModePrCheckout')}
                      </Button>
                      {pr.url ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          icon={<ExternalLink size={13} />}
                          data-testid={`code-pr-open-browser-${idx}`}
                          onClick={() => {
                            try {
                              const parsed = new URL(pr.url);
                              if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
                                void openExternalUrl(parsed.toString()).catch(() => {});
                              }
                            } catch {
                              // Ignore malformed PR URL
                            }
                          }}
                        >
                          {t('codeModePrOpenInBrowser')}
                        </Button>
                      ) : null}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        ) : (
          <div className="m10a-dialog__body">
            <SegmentedControl<'github' | 'gitlab' | 'forgejo'>
              ariaLabel={t('codeModePublishHostLabel')}
              testIdPrefix="code-publish-host"
              value={publishHost}
              onChange={setPublishHost}
              options={[
                { value: 'github', label: 'GitHub' },
                { value: 'gitlab', label: 'GitLab' },
                { value: 'forgejo', label: 'Forgejo' },
              ]}
            />
            <Field label={t('codeModePublishRepoName')}>
              {(control) => (
                <input
                  {...control}
                  type="text"
                  value={publishName}
                  data-testid="code-publish-name-input"
                  onChange={(e) => setPublishName(e.target.value)}
                />
              )}
            </Field>
            <label className="m10a-check">
              <input
                type="checkbox"
                checked={publishPrivate}
                data-testid="code-publish-private-toggle"
                onChange={(e) => setPublishPrivate(e.target.checked)}
              />
              <span>{t('codeModePublishPrivate')}</span>
            </label>
            {feedback ? <div className="m10a-banner">{feedback}</div> : null}
            <div className="m10a-dialog__foot">
              <Button variant="ghost" size="sm" onClick={onClose}>
                {t('close')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                loading={busy}
                icon={<CloudUpload size={14} />}
                data-testid="code-publish-submit-btn"
                onClick={() => void handlePublish()}
              >
                {t('codeModePublishSubmit')}
              </Button>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}

/* -------------------------------------------------------------------------- */
/* Project Scripts Modal (.brulion/scripts.json + t3.json + package.json)     */
/* -------------------------------------------------------------------------- */

function isEditableScriptSource(source: string): boolean {
  const trimmed = source.trim();
  return trimmed === '' || trimmed === 'project' || trimmed === 'brulion';
}

export function CodeScriptsModal({
  open,
  projectId,
  onClose,
  onRunScript,
  onOpenPreview,
  onSaved,
}: {
  open: boolean;
  projectId: string;
  onClose: () => void;
  onRunScript: (script: CodeScriptEntryDto) => void;
  onOpenPreview?: (script: CodeScriptEntryDto) => void | Promise<void>;
  onSaved?: (scripts: CodeScriptEntryDto[]) => void;
}) {
  const { t } = useI18n();
  const [scripts, setScripts] = useState<CodeScriptEntryDto[]>([]);
  const [rawMode, setRawMode] = useState(false);
  const [rawJson, setRawJson] = useState('[]');
  const [jsonErr, setJsonErr] = useState('');
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open || !projectId) return;
    setJsonErr('');
    void codeScriptsLoad(projectId)
      .then((res) => {
        setScripts(res.scripts);
        const editable = res.scripts.filter((s) => isEditableScriptSource(s.source));
        setRawJson(JSON.stringify(editable, null, 2));
      })
      .catch(() => setScripts([]));
  }, [open, projectId]);

  const brulionScripts = scripts.filter((s) => isEditableScriptSource(s.source));
  const detectedScripts = scripts.filter((s) => !isEditableScriptSource(s.source));

  const handleOpenPreview = async (sc: CodeScriptEntryDto) => {
    const valid = normalizeCodePreviewUrl(sc.previewUrl ?? '');
    if (!valid) {
      setJsonErr(t('codeModeScriptPreviewInvalid'));
      return;
    }
    setJsonErr('');
    try {
      if (onOpenPreview) {
        await onOpenPreview({ ...sc, previewUrl: valid });
      } else {
        await codeOpenPreviewWindow(valid, sc.name);
      }
    } catch (err) {
      setJsonErr(
        err instanceof Error && err.message.trim().length > 0
          ? err.message
          : t('codeModeScriptPreviewInvalid'),
      );
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setJsonErr('');
    try {
      let toSave = brulionScripts;
      if (rawMode) {
        const parsed = JSON.parse(rawJson) as CodeScriptEntryDto[];
        if (!Array.isArray(parsed)) throw new Error('Expected array');
        toSave = parsed;
      }
      const normalizedToSave: CodeScriptEntryDto[] = [];
      for (const sc of toSave) {
        const rawUrl = (sc.previewUrl ?? '').trim();
        let previewUrl: string | undefined;
        if (rawUrl.length > 0) {
          const valid = normalizeCodePreviewUrl(sc.previewUrl ?? '');
          if (!valid) {
            setJsonErr(t('codeModeScriptPreviewInvalid'));
            return;
          }
          previewUrl = rawUrl;
        }
        normalizedToSave.push({
          ...sc,
          source: 'project',
          previewUrl,
          autoOpenPreview: Boolean(previewUrl && sc.autoOpenPreview),
        });
      }
      const res = await codeScriptsSave(projectId, normalizedToSave);
      setScripts(res.scripts);
      onSaved?.(res.scripts);
      onClose();
    } catch (err) {
      setJsonErr(t('codeModeScriptsInvalid', { error: err instanceof Error ? err.message : '' }));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('codeModeScriptsBtn')}
      className="m10a-modal--medium"
    >
      <div className="m10a-dialog cide-dialog" data-testid="code-scripts-modal">
        <div className="b-modal-header">
          <h2>{t('codeModeScriptsTitle')}</h2>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="code-scripts-raw-toggle"
            onClick={() => {
              if (!rawMode) {
                setRawJson(JSON.stringify(brulionScripts, null, 2));
              }
              setRawMode((v) => !v);
            }}
          >
            {rawMode ? t('codeModeScriptsEditList') : t('codeModeScriptsEditRaw')}
          </Button>
          <Button
            variant="icon"
            aria-label={t('close')}
            title={t('close')}
            icon={<X size={16} />}
            data-testid="code-scripts-close"
            onClick={onClose}
          />
        </div>

        <div className="m10a-dialog__body">
          {rawMode ? (
            <Field label={t('codeModeScriptsEditRaw')} labelHidden>
              {(control) => (
                <textarea
                  {...control}
                  className={`${control.className} cide-scripts__raw`}
                  rows={10}
                  value={rawJson}
                  data-testid="code-scripts-raw-input"
                  onChange={(e) => {
                    setRawJson(e.target.value);
                    setJsonErr('');
                  }}
                />
              )}
            </Field>
          ) : (
            <>
              <div className="cide-dialog__section">
                <h3 className="m10a-label">{t('codeModeScriptsFromBrulion')}</h3>
                {brulionScripts.map((sc, idx) => (
                  <div key={sc.id} className="m10a-list">
                    <div
                      className="cide-scripts__row cide-scripts__row--edit"
                      data-testid={`code-script-row-custom-${idx}`}
                    >
                      <Field label={t('codeModeScriptNamePlaceholder')} labelHidden>
                        {(control) => (
                          <input
                            {...control}
                            type="text"
                            value={sc.name}
                            placeholder={t('codeModeScriptNamePlaceholder')}
                            data-testid={`code-script-name-${idx}`}
                            onChange={(e) =>
                              setScripts((prev) =>
                                prev.map((x) =>
                                  x.id === sc.id ? { ...x, name: e.target.value } : x,
                                ),
                              )
                            }
                          />
                        )}
                      </Field>
                      <Field label={t('codeModeScriptCommandPlaceholder')} labelHidden>
                        {(control) => (
                          <input
                            {...control}
                            className={`${control.className} cide-mono`}
                            type="text"
                            value={sc.command}
                            placeholder={t('codeModeScriptCommandPlaceholder')}
                            data-testid={`code-script-command-${idx}`}
                            onChange={(e) =>
                              setScripts((prev) =>
                                prev.map((x) =>
                                  x.id === sc.id ? { ...x, command: e.target.value } : x,
                                ),
                              )
                            }
                          />
                        )}
                      </Field>
                      <div className="m10a-list__actions">
                        {(sc.previewUrl ?? '').trim().length > 0 ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<AppWindow size={13} />}
                            title={t('codeModeScriptOpenPreviewNamed', { name: sc.name })}
                            data-testid={`code-script-preview-custom-${idx}`}
                            onClick={() => void handleOpenPreview(sc)}
                          >
                            {t('codeModeScriptOpenPreview')}
                          </Button>
                        ) : null}
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          icon={<Play size={13} />}
                          data-testid={`code-script-run-custom-${idx}`}
                          onClick={() => {
                            onRunScript(sc);
                            onClose();
                          }}
                        >
                          {t('codeModeScriptRun')}
                        </Button>
                        <button
                          type="button"
                          className="m10a-iconbtn m10a-iconbtn--danger"
                          aria-label={t('delete')}
                          data-testid={`code-script-delete-${idx}`}
                          onClick={() => setScripts((prev) => prev.filter((x) => x.id !== sc.id))}
                        >
                          <Trash2 size={14} />
                        </button>
                      </div>
                    </div>
                    <div className="cide-row cide-row--end cide-scripts__preview">
                      <Field label={t('codeModeScriptPreviewUrlLabel')}>
                        {(control) => (
                          <input
                            {...control}
                            className={`${control.className} cide-mono`}
                            type="url"
                            value={sc.previewUrl ?? ''}
                            placeholder={t('codeModeScriptPreviewUrlPlaceholder')}
                            data-testid={`code-script-preview-url-${idx}`}
                            onChange={(e) => {
                              const nextVal = e.target.value;
                              setJsonErr('');
                              setScripts((prev) =>
                                prev.map((x) =>
                                  x.id === sc.id ? { ...x, previewUrl: nextVal } : x,
                                ),
                              );
                            }}
                          />
                        )}
                      </Field>
                      <label className="m10a-check">
                        <input
                          type="checkbox"
                          checked={Boolean(sc.autoOpenPreview)}
                          disabled={(sc.previewUrl ?? '').trim().length === 0}
                          data-testid={`code-script-auto-preview-${idx}`}
                          onChange={(e) =>
                            setScripts((prev) =>
                              prev.map((x) =>
                                x.id === sc.id ? { ...x, autoOpenPreview: e.target.checked } : x,
                              ),
                            )
                          }
                        />
                        <span>{t('codeModeScriptAutoOpenPreview')}</span>
                      </label>
                    </div>
                  </div>
                ))}
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  icon={<Plus size={13} />}
                  data-testid="code-script-add-btn"
                  onClick={() =>
                    setScripts((prev) => [
                      ...prev,
                      {
                        id: `sc-${Date.now()}`,
                        name: 'dev',
                        command: 'npm test',
                        source: 'project',
                        previewUrl: '',
                        autoOpenPreview: false,
                      },
                    ])
                  }
                >
                  {t('codeModeScriptAdd')}
                </Button>
              </div>

              {detectedScripts.length > 0 ? (
                <div className="cide-dialog__section">
                  <h3 className="m10a-label">{t('codeModeScriptsFromPackage')}</h3>
                  {detectedScripts.map((sc, idx) => (
                    <div
                      key={sc.id}
                      className="cide-scripts__row"
                      data-testid={`code-script-row-pkg-${idx}`}
                    >
                      <span className="cide-mono cide-scripts__name">{sc.name}</span>
                      <div className="m10a-list__main">
                        <span className="voice-meta cide-mono cide-scripts__cmd">{sc.command}</span>
                        {sc.previewUrl ? (
                          <span className="m10a-list__meta">{sc.previewUrl}</span>
                        ) : null}
                      </div>
                      <div className="m10a-list__actions">
                        <Chip kind="neutral">
                          {sc.source === 't3.json' || sc.source === '.brulion/code.json'
                            ? sc.source
                            : t('codeModeScriptReadOnly')}
                        </Chip>
                        {sc.previewUrl ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<AppWindow size={13} />}
                            title={t('codeModeScriptOpenPreviewNamed', { name: sc.name })}
                            data-testid={`code-script-preview-pkg-${idx}`}
                            onClick={() => void handleOpenPreview(sc)}
                          >
                            {t('codeModeScriptOpenPreview')}
                          </Button>
                        ) : null}
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          icon={<Play size={13} />}
                          data-testid={`code-script-run-pkg-${idx}`}
                          onClick={() => {
                            onRunScript(sc);
                            onClose();
                          }}
                        >
                          {t('codeModeScriptRun')}
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              ) : null}
            </>
          )}

          {jsonErr ? (
            <div className="m10a-banner m10a-banner--danger" data-testid="code-scripts-error">
              {jsonErr}
            </div>
          ) : null}

          <div className="m10a-dialog__foot">
            <Button variant="ghost" size="sm" onClick={onClose}>
              {t('close')}
            </Button>
            <Button
              variant="primary"
              size="sm"
              loading={saving}
              disabled={Boolean(jsonErr)}
              data-testid="code-scripts-save-btn"
              onClick={() => void handleSave()}
            >
              {t('save')}
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  );
}

/* -------------------------------------------------------------------------- */
/* Code Threads Drawer (Active / Snoozed / Settled lifecycle)                 */
/* -------------------------------------------------------------------------- */

export function CodeThreadsDrawer({
  open,
  threads,
  neverAutoSettle,
  onOpenThread,
  onSettle,
  onSnooze,
  onReactivate,
  onNeverAutoSettleChange,
  onClose,
}: {
  open: boolean;
  threads: CodeThreadItemDto[];
  neverAutoSettle: boolean;
  onOpenThread: (path: string) => void;
  onSettle: (path: string) => void;
  onSnooze: (path: string, preset: SnoozePreset) => void;
  onReactivate: (path: string) => void;
  onNeverAutoSettleChange: (next: boolean) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [snoozeOpenFor, setSnoozeOpenFor] = useState<string | null>(null);

  if (!open) return null;

  const active = threads.filter((th) => th.section === 'active' || th.section === 'pinned');
  const snoozed = threads.filter((th) => th.section === 'snoozed');
  const settled = threads.filter((th) => th.section === 'settled' || th.section === 'archived');

  const presets: Array<{ id: SnoozePreset; label: string }> = [
    { id: '1h', label: t('codeModeSnooze1h') },
    { id: '3h', label: t('codeModeSnooze3h') },
    { id: 'evening', label: t('codeModeSnoozeEvening') },
    { id: 'tomorrow', label: t('codeModeSnoozeTomorrow') },
    { id: 'monday', label: t('codeModeSnoozeMonday') },
  ];

  const renderGroup = (
    groupId: 'active' | 'snoozed' | 'settled',
    heading: string,
    items: CodeThreadItemDto[],
  ) => {
    if (items.length === 0) return null;
    return (
      <div className="cide-threads__group" data-testid={`code-threads-group-${groupId}`}>
        <div className="cide-threads__group-head">
          <span>{heading}</span>
          <span className="m10a-count">{items.length}</span>
        </div>
        {items.map((th) => (
          <div
            key={th.path}
            className="cide-thread"
            data-group={groupId}
            data-testid={`code-thread-row-${th.path}`}
          >
            <button
              type="button"
              className="cide-thread__main"
              data-testid={`code-thread-open-${th.path}`}
              onClick={() => onOpenThread(th.path)}
            >
              <span className="cide-thread__title">{th.title}</span>
              <span className="voice-meta">
                {th.snoozedUntil
                  ? t('codeModeThreadSnoozedUntil', { time: th.snoozedUntil })
                  : th.project}
              </span>
            </button>
            <div className="cide-thread__actions">
              {groupId === 'active' ? (
                <>
                  <button
                    type="button"
                    className="m10a-iconbtn"
                    aria-label={t('codeModeThreadSettle')}
                    title={t('codeModeThreadSettle')}
                    data-testid={`code-thread-settle-${th.path}`}
                    onClick={() => onSettle(th.path)}
                  >
                    <CircleCheck size={14} />
                  </button>
                  <div className="cide-header__anchor">
                    <button
                      type="button"
                      className="m10a-iconbtn"
                      aria-label={t('codeModeThreadSnooze')}
                      title={t('codeModeThreadSnooze')}
                      data-testid={`code-thread-snooze-${th.path}`}
                      onClick={() => setSnoozeOpenFor((cur) => (cur === th.path ? null : th.path))}
                    >
                      <Clock size={14} />
                    </button>
                    {snoozeOpenFor === th.path ? (
                      <div
                        className="m10a-popover m10a-popover--end m10a-menu"
                        role="menu"
                        data-testid="code-thread-snooze-menu"
                      >
                        {presets.map((p) => (
                          <button
                            key={p.id}
                            type="button"
                            role="menuitem"
                            className="m10a-menu__item"
                            data-testid={`code-thread-snooze-${p.id}`}
                            onClick={() => {
                              onSnooze(th.path, p.id);
                              setSnoozeOpenFor(null);
                            }}
                          >
                            {p.label}
                          </button>
                        ))}
                      </div>
                    ) : null}
                  </div>
                </>
              ) : (
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('codeModeThreadReactivate')}
                  title={t('codeModeThreadReactivate')}
                  data-testid={`code-thread-reactivate-${th.path}`}
                  onClick={() => onReactivate(th.path)}
                >
                  <RotateCcw size={14} />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
    );
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      onEscape={() => {
        if (snoozeOpenFor) {
          setSnoozeOpenFor(null);
          return true;
        }
        return false;
      }}
      onBack={() => {
        if (snoozeOpenFor) {
          setSnoozeOpenFor(null);
          return true;
        }
        onClose();
        return true;
      }}
      bare
      backdropClassName="m10a-drawer-scrim"
      className="m10a-drawer"
      ariaLabel={t('codeModeThreadsBtn')}
      testId="code-threads-drawer"
    >
        <div className="m10a-drawer__head">
          <h2>{t('codeModeThreadsBtn')}</h2>
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('close')}
            data-testid="code-threads-close-btn"
            onClick={onClose}
          >
            <X size={15} />
          </button>
        </div>

        <div className="m10a-drawer__body">
          {threads.length === 0 ? (
            <p className="m10a-empty">{t('codeModeThreadsEmpty')}</p>
          ) : (
            <>
              {renderGroup('active', t('codeModeThreadsActive'), active)}
              {renderGroup('snoozed', t('codeModeThreadsSnoozed'), snoozed)}
              {renderGroup('settled', t('codeModeThreadsSettled'), settled)}
            </>
          )}
        </div>

        <div className="m10a-drawer__foot">
          <label className="ink-toggle-row">
            <input
              type="checkbox"
              checked={neverAutoSettle}
              data-testid="code-threads-never-settle-toggle"
              onChange={(e) => onNeverAutoSettleChange(e.target.checked)}
            />
            <span>{t('codeModeThreadNeverAutoSettle')}</span>
          </label>
        </div>
    </Modal>
  );
}
