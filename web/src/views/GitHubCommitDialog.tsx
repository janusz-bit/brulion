import {
  ArrowLeft,
  CheckCircle2,
  ExternalLink,
  GitCommitHorizontal,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  githubCommitChanges,
  githubLocalChanges,
  githubSyncNow,
  openExternalUrl,
  type GitHubConfigDto,
  type GitHubLocalChangeDto,
  type GitHubSyncResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

type CommitMode = 'direct' | 'propose';

export interface GitHubCommitDialogProps {
  open: boolean;
  config: GitHubConfigDto;
  initialChanges?: GitHubLocalChangeDto[];
  onClose: () => void;
  onCommitted?: () => void;
}

export function GitHubCommitDialog({
  open,
  config,
  initialChanges,
  onClose,
  onCommitted,
}: GitHubCommitDialogProps) {
  const { t, tp } = useI18n();
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);

  const [loading, setLoading] = useState(false);
  const [changes, setChanges] = useState<GitHubLocalChangeDto[]>([]);
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(new Set());
  const [activePath, setActivePath] = useState<string | null>(null);
  const [mobileDiffOpen, setMobileDiffOpen] = useState(false);

  const [message, setMessage] = useState('');
  const [body, setBody] = useState('');
  const [commitMode, setCommitMode] = useState<CommitMode>('direct');
  const [prTitle, setPrTitle] = useState('');
  const [prTitleEdited, setPrTitleEdited] = useState(false);
  const [prBody, setPrBody] = useState('');

  const [submitting, setSubmitting] = useState(false);
  const [result, setResult] = useState<GitHubSyncResult | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [showDivergedRetry, setShowDivergedRetry] = useState(false);

  const msgInputRef = useRef<HTMLInputElement | null>(null);

  const loadChanges = useCallback(async () => {
    if (initialChanges) {
      const sorted = [...initialChanges].sort((a, b) => a.path.localeCompare(b.path));
      setChanges(sorted);
      setSelectedPaths(new Set(sorted.map((c) => c.path)));
      setActivePath(sorted[0]?.path ?? null);
      return;
    }
    setLoading(true);
    try {
      const res = await githubLocalChanges();
      const sorted = [...res.changes].sort((a, b) => a.path.localeCompare(b.path));
      setChanges(sorted);
      setSelectedPaths(new Set(sorted.map((c) => c.path)));
      setActivePath(sorted[0]?.path ?? null);
    } finally {
      setLoading(false);
    }
  }, [initialChanges]);

  useEffect(() => {
    if (!open) {
      setResult(null);
      setErrorMsg(null);
      setShowDivergedRetry(false);
      setMessage('');
      setBody('');
      setPrTitle('');
      setPrTitleEdited(false);
      setPrBody('');
      setCommitMode('direct');
      setMobileDiffOpen(false);
      return;
    }
    void loadChanges();
    const raf = window.requestAnimationFrame(() => {
      msgInputRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open, loadChanges]);

  const activeChange = useMemo(
    () => changes.find((c) => c.path === activePath) ?? changes[0] ?? null,
    [changes, activePath],
  );

  const proposedBranchName = useMemo(() => {
    const slug = (prTitle || message || 'notes')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '')
      .slice(0, 28);
    return `brulion/${slug || 'update'}`;
  }, [prTitle, message]);

  const submitHint = useMemo(() => {
    if (selectedPaths.size === 0) return t('settingsGithubCommitHintNoFiles');
    if (!message.trim()) return t('settingsGithubCommitHintNoMessage');
    if (commitMode === 'propose' && !prTitle.trim()) return t('settingsGithubCommitHintNoPrTitle');
    return null;
  }, [selectedPaths.size, message, commitMode, prTitle, t]);

  const canSubmit = submitHint === null && !submitting && changes.length > 0;

  const togglePath = (path: string) => {
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const handleSubmit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setErrorMsg(null);
    setShowDivergedRetry(false);
    try {
      const fullMessage = body.trim()
        ? `${message.trim()}\n\n${body.trim()}`
        : message.trim();
      const res = await githubCommitChanges({
        message: fullMessage,
        paths: Array.from(selectedPaths),
        propose: commitMode === 'propose',
        proposalTitle: commitMode === 'propose' ? prTitle.trim() : undefined,
        proposalBody: commitMode === 'propose' ? prBody.trim() : undefined,
      });
      if (!res.ok) {
        setErrorMsg(res.message || t('settingsGithubCommitFailed', { message: 'Unknown error' }));
        const lower = (res.message || '').toLowerCase();
        if (lower.includes('fast-forward') || lower.includes('conflict') || lower.includes('newer')) {
          setShowDivergedRetry(true);
        }
        return;
      }
      setResult(res);
      await refreshCoreData();
      onCommitted?.();
    } catch (err) {
      setErrorMsg(t('settingsGithubCommitFailed', { message: String(err) }));
    } finally {
      setSubmitting(false);
    }
  };

  const handlePullAndRetry = async () => {
    setSubmitting(true);
    setErrorMsg(null);
    try {
      await githubSyncNow('pull');
      await loadChanges();
      setShowDivergedRetry(false);
    } catch (err) {
      setErrorMsg(t('settingsGithubCommitFailed', { message: String(err) }));
    } finally {
      setSubmitting(false);
    }
  };

  const statusMeta = (kind: GitHubLocalChangeDto['kind']) => {
    switch (kind) {
      case 'added':
        return { letter: 'A', cls: 'git-commit__status--added', label: t('settingsGithubCommitStatusAdded') };
      case 'deleted':
        return { letter: 'D', cls: 'git-commit__status--deleted', label: t('settingsGithubCommitStatusDeleted') };
      default:
        return { letter: 'M', cls: 'git-commit__status--modified', label: t('settingsGithubCommitStatusModified') };
    }
  };

  const parsedDiffLines = useMemo(() => {
    if (!activeChange?.diffPreview) return [];
    let oldLine = 1;
    let newLine = 1;
    return activeChange.diffPreview.split('\n').map((raw, idx) => {
      if (raw.startsWith('@@')) {
        const match = /^@@\s+-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s+@@/.exec(raw);
        if (match?.[1] && match[2]) {
          oldLine = Number.parseInt(match[1], 10);
          newLine = Number.parseInt(match[2], 10);
        }
        return { idx, kind: 'hunk' as const, oldNo: '', newNo: '', marker: '', text: raw };
      }
      if (raw.startsWith('---') || raw.startsWith('+++')) {
        return { idx, kind: 'hunk' as const, oldNo: '', newNo: '', marker: '', text: raw };
      }
      if (raw.startsWith('+')) {
        const line = { idx, kind: 'add' as const, oldNo: '', newNo: String(newLine++), marker: '+', text: raw.slice(1) };
        return line;
      }
      if (raw.startsWith('-')) {
        const line = { idx, kind: 'del' as const, oldNo: String(oldLine++), newNo: '', marker: '−', text: raw.slice(1) };
        return line;
      }
      const text = raw.startsWith(' ') ? raw.slice(1) : raw;
      return { idx, kind: 'ctx' as const, oldNo: String(oldLine++), newNo: String(newLine++), marker: ' ', text };
    });
  }, [activeChange]);

  const targetSummary = `${config.owner}/${config.repo} · ${config.branch || 'main'}`;
  const proposeLabel =
    config.hostKind === 'gitlab'
      ? t('settingsGithubCommitModeProposeMr')
      : t('settingsGithubCommitModeProposePr');

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!submitting) onClose();
      }}
      ariaLabel={t('settingsGithubCommitTitle')}
      className="b-modal--wide"
    >
      <div
        role="presentation"
        className="git-commit-modal"
        data-testid="github-commit-dialog"
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && canSubmit && !result) {
            e.preventDefault();
            void handleSubmit();
          }
        }}
      >
        <header className="modal-header">
          <div className="modal-header__title-group">
            <GitCommitHorizontal size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('settingsGithubCommitTitle')}</h2>
            <span className="voice-meta" data-testid="github-commit-target">
              {targetSummary}
            </span>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            disabled={submitting}
            onClick={onClose}
          />
        </header>

        {result ? (
          <div className="git-commit__done" role="status" data-testid="github-commit-result">
            <CheckCircle2 size={32} aria-hidden="true" className="git-wizard__test--ok" />
            <p>
              {result.proposalUrl
                ? result.message
                : tp('settingsGithubCommitDoneDirect', result.pushedFiles || selectedPaths.size, {
                  sha: result.headSha.slice(0, 7) || 'HEAD',
                })}
            </p>
            <div className="sync-guard__confirm-actions">
              {result.proposalUrl ? (
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<ExternalLink size={14} />}
                  data-testid="github-commit-open-url-btn"
                  onClick={() => void openExternalUrl(result.proposalUrl!)}
                >
                  {t('settingsGithubCommitOpenUrl')}
                </Button>
              ) : null}
              <Button variant="primary" size="sm" onClick={onClose}>
                {t('close')}
              </Button>
            </div>
          </div>
        ) : loading ? (
          <div className="git-wizard__body">
            {Array.from({ length: 5 }, (_, idx) => (
              <div key={idx} className="git-commit__skeleton" />
            ))}
          </div>
        ) : changes.length === 0 ? (
          <div className="git-commit__done" data-testid="github-commit-empty">
            <EmptyState message={t('settingsGithubCommitEmpty')} />
            <Button variant="secondary" size="sm" onClick={onClose}>
              {t('close')}
            </Button>
          </div>
        ) : (
          <>
            <div className="git-commit" data-mobile-diff-open={mobileDiffOpen ? 'true' : 'false'}>
              <div
                className="git-commit__list"
                role="listbox"
                aria-multiselectable="true"
                aria-label={t('settingsGithubCommitTitle')}
                data-testid="github-commit-file-list"
              >
                <div className="git-commit__list-bar">
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="github-commit-select-all-btn"
                    onClick={() => setSelectedPaths(new Set(changes.map((c) => c.path)))}
                  >
                    {t('settingsGithubCommitSelectAll')}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="github-commit-select-none-btn"
                    onClick={() => setSelectedPaths(new Set())}
                  >
                    {t('settingsGithubCommitSelectNone')}
                  </Button>
                  <span
                    className="voice-meta"
                    aria-live="polite"
                    data-testid="github-commit-selected-count"
                  >
                    {t('settingsGithubCommitSelectedCount', {
                      selected: selectedPaths.size,
                      total: changes.length,
                    })}
                  </span>
                </div>

                {changes.map((item) => {
                  const st = statusMeta(item.kind);
                  const isActive = activeChange?.path === item.path;
                  const isChecked = selectedPaths.has(item.path);
                  return (
                    <div
                      key={item.path}
                      role="option"
                      aria-selected={isActive}
                      tabIndex={0}
                      className="git-commit__file"
                      data-testid={`github-commit-file-${item.path}`}
                      onClick={() => {
                        setActivePath(item.path);
                        setMobileDiffOpen(true);
                      }}
                      onKeyDown={(e) => {
                        if (e.key === ' ') {
                          e.preventDefault();
                          togglePath(item.path);
                        }
                      }}
                    >
                      <input
                        type="checkbox"
                        checked={isChecked}
                        data-testid={`github-commit-check-${item.path}`}
                        aria-label={item.path}
                        onClick={(e) => e.stopPropagation()}
                        onChange={() => togglePath(item.path)}
                      />
                      <span
                        className={`git-commit__status ${st.cls}`}
                        aria-label={st.label}
                        title={st.label}
                      >
                        {st.letter}
                      </span>
                      <span className="voice-meta sync-guard__path" title={item.path}>
                        {item.path}
                      </span>
                    </div>
                  );
                })}
              </div>

              <div
                className="git-commit__diff"
                role="region"
                aria-label={activeChange?.path ?? t('settingsGithubCommitDiffPick')}
                data-testid="github-commit-diff"
              >
                {activeChange ? (
                  <>
                    <div className="git-commit__diff-head">
                      {mobileDiffOpen ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          icon={<ArrowLeft size={13} />}
                          data-testid="github-commit-diff-back-btn"
                          onClick={() => setMobileDiffOpen(false)}
                        >
                          {t('settingsGithubCommitDiffBack')}
                        </Button>
                      ) : null}
                      <span className="voice-meta">{activeChange.path}</span>
                      <Badge
                        kind={
                          activeChange.kind === 'added'
                            ? 'success'
                            : activeChange.kind === 'deleted'
                              ? 'danger'
                              : 'info'
                        }
                      >
                        {statusMeta(activeChange.kind).label}
                      </Badge>
                    </div>
                    <div>
                      {parsedDiffLines.map((line) => (
                        <div
                          key={line.idx}
                          className={`git-diff__line ${
                            line.kind === 'add'
                              ? 'git-diff__line--add'
                              : line.kind === 'del'
                                ? 'git-diff__line--del'
                                : line.kind === 'hunk'
                                  ? 'git-diff__hunk'
                                  : ''
                          }`.trim()}
                        >
                          <span className="git-diff__lineno">{line.oldNo}</span>
                          <span className="git-diff__lineno">{line.newNo}</span>
                          <span className="git-diff__marker" aria-hidden="true">
                            {line.marker}
                          </span>
                          <span>{line.text}</span>
                        </div>
                      ))}
                    </div>
                  </>
                ) : (
                  <div className="git-commit__done">
                    <span className="settings-field-desc">{t('settingsGithubCommitDiffPick')}</span>
                  </div>
                )}
              </div>
            </div>

            <div className="git-commit__form">
              {errorMsg ? (
                <div className="git-wizard__error" role="alert" data-testid="github-commit-error">
                  <span>{errorMsg}</span>
                  {showDivergedRetry ? (
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={submitting}
                      data-testid="github-commit-pull-retry-btn"
                      onClick={() => void handlePullAndRetry()}
                    >
                      {t('settingsGithubCommitPullRetry')}
                    </Button>
                  ) : null}
                </div>
              ) : null}

              <div className="settings-field">
                <div className="settings-sync-schedule__row">
                  <label className="settings-field-label" htmlFor="gh-commit-msg">
                    {t('settingsGithubCommitMessageLabel')}
                  </label>
                  <span
                    className={`git-commit__counter ${message.length > 72 ? 'git-commit__counter--long' : ''}`.trim()}
                  >
                    {message.length}/72
                  </span>
                </div>
                <input
                  id="gh-commit-msg"
                  ref={msgInputRef}
                  type="text"
                  className="b-field"
                  placeholder={t('settingsGithubCommitMessagePlaceholder')}
                  data-testid="github-commit-message-input"
                  value={message}
                  disabled={submitting}
                  onChange={(e) => {
                    const val = e.target.value;
                    setMessage(val);
                    if (!prTitleEdited) setPrTitle(val);
                  }}
                />
              </div>

              <div className="settings-field">
                <label className="settings-field-label" htmlFor="gh-commit-body">
                  {t('settingsGithubCommitBodyLabel')}
                </label>
                <textarea
                  id="gh-commit-body"
                  rows={2}
                  className="b-field"
                  data-testid="github-commit-body-input"
                  value={body}
                  disabled={submitting}
                  onChange={(e) => setBody(e.target.value)}
                />
              </div>

              <div className="settings-sync-schedule__row">
                <span className="settings-field-label">{t('settingsGithubCommitModeLabel')}</span>
                <SegmentedControl<CommitMode>
                  data-testid="github-commit-mode-toggle"
                  ariaLabel={t('settingsGithubCommitModeLabel')}
                  value={commitMode}
                  onChange={setCommitMode}
                  options={[
                    { value: 'direct', label: t('settingsGithubCommitModeDirect') },
                    { value: 'propose', label: proposeLabel },
                  ]}
                />
              </div>

              {commitMode === 'propose' ? (
                <div
                  className="git-commit__proposal"
                  data-testid="github-commit-proposal-fields"
                >
                  <div className="settings-field">
                    <label className="settings-field-label" htmlFor="gh-commit-pr-title">
                      {t('settingsGithubCommitPrTitleLabel')}
                    </label>
                    <input
                      id="gh-commit-pr-title"
                      type="text"
                      className="b-field"
                      data-testid="github-commit-pr-title-input"
                      value={prTitle}
                      disabled={submitting}
                      onChange={(e) => {
                        setPrTitle(e.target.value);
                        setPrTitleEdited(true);
                      }}
                    />
                  </div>
                  <div className="settings-field">
                    <label className="settings-field-label" htmlFor="gh-commit-pr-body">
                      {t('settingsGithubCommitPrBodyLabel')}
                    </label>
                    <textarea
                      id="gh-commit-pr-body"
                      rows={2}
                      className="b-field"
                      data-testid="github-commit-pr-body-input"
                      value={prBody}
                      disabled={submitting}
                      onChange={(e) => setPrBody(e.target.value)}
                    />
                  </div>
                  <span className="settings-field-desc">
                    {t('settingsGithubCommitProposeHint', {
                      branch: proposedBranchName,
                      target: config.branch || 'main',
                    })}{' '}
                    <span className="voice-meta" data-testid="github-commit-pr-branch">
                      {proposedBranchName}
                    </span>
                  </span>
                </div>
              ) : null}
            </div>

            <footer className="git-wizard__footer">
              {submitHint ? (
                <span
                  id="github-commit-submit-hint-id"
                  className="settings-field-desc"
                  data-testid="github-commit-submit-hint"
                >
                  {submitHint}
                </span>
              ) : null}
              <span className="conflict-footer__spacer" aria-hidden="true" />
              <Button
                variant="secondary"
                size="sm"
                disabled={submitting}
                data-testid="github-commit-cancel-btn"
                onClick={onClose}
              >
                {t('settingsGithubOpenCancel')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={submitting}
                aria-disabled={!canSubmit ? 'true' : undefined}
                aria-describedby={submitHint ? 'github-commit-submit-hint-id' : undefined}
                data-testid="github-commit-submit-btn"
                onClick={() => void handleSubmit()}
              >
                {submitting ? <Spinner size={13} /> : null}
                <span>
                  {commitMode === 'propose'
                    ? t('settingsGithubCommitSubmitPropose')
                    : t('settingsGithubCommitSubmitDirect')}
                </span>
              </Button>
            </footer>
          </>
        )}
      </div>
    </Modal>
  );
}
