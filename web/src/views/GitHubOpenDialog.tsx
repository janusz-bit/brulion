import { AlertCircle, CheckCircle2, Eye, EyeOff, FolderGit2, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  githubCloneAsVault,
  githubTestConnection,
  isTauriRuntime,
  normalizeRpcError,
  pickVaultDirectory,
  type GitHostKind,
  type GitHubTestResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CredentialStorageBadge } from './SyncPanels';

const DEFAULT_API_BASES: Record<GitHostKind, string> = {
  github: 'https://api.github.com',
  gitlab: 'https://gitlab.com/api/v4',
  forgejo: 'https://codeberg.org/api/v1',
};

function parseRepoUrl(raw: string): {
  host?: GitHostKind;
  apiBase?: string;
  owner: string;
  repo: string;
} | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) return null;
  try {
    const u = new URL(trimmed);
    const parts = u.pathname
      .replace(/\.git$/i, '')
      .split('/')
      .filter(Boolean);
    if (parts.length < 2) return null;
    const owner = parts[0]!;
    const repo = parts[1]!;
    const hostLower = u.hostname.toLowerCase();
    if (hostLower.includes('github.com')) {
      return { host: 'github', apiBase: DEFAULT_API_BASES.github, owner, repo };
    }
    if (hostLower.includes('gitlab.com')) {
      return { host: 'gitlab', apiBase: DEFAULT_API_BASES.gitlab, owner, repo };
    }
    return { host: 'forgejo', apiBase: `${u.origin}/api/v1`, owner, repo };
  } catch {
    return null;
  }
}

export interface GitHubOpenDialogProps {
  open: boolean;
  onClose: () => void;
  onCloned?: () => void;
}

export function GitHubOpenDialog({ open, onClose, onCloned }: GitHubOpenDialogProps) {
  const { t } = useI18n();
  const syncKeychain = useAppStore((s) => s.syncKeychain);
  const openVault = useAppStore((s) => s.openVault);
  const pushToast = useAppStore((s) => s.pushToast);

  const [hostKind, setHostKind] = useState<GitHostKind>('github');
  const [apiBaseUrl, setApiBaseUrl] = useState(DEFAULT_API_BASES.github);
  const [apiBaseCustom, setApiBaseCustom] = useState(false);
  const [owner, setOwner] = useState('');
  const [repo, setRepo] = useState('');
  const [branch, setBranch] = useState('');
  const [subdir, setSubdir] = useState('');
  const [token, setToken] = useState('');
  const [showToken, setShowToken] = useState(false);
  const [destFolder, setDestFolder] = useState('');
  const [vaultName, setVaultName] = useState('');
  const [vaultNameCustom, setVaultNameCustom] = useState(false);

  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<GitHubTestResult | null>(null);
  const [cloning, setCloning] = useState(false);
  const [cloneError, setCloneError] = useState<string | null>(null);
  const [touched, setTouched] = useState<Record<string, boolean>>({});
  const [submitAttempted, setSubmitAttempted] = useState(false);

  const ownerInputRef = useRef<HTMLInputElement | null>(null);
  const abortBtnRef = useRef<HTMLButtonElement | null>(null);
  const native = isTauriRuntime();

  useEffect(() => {
    if (!open) {
      setToken('');
      setShowToken(false);
      setTesting(false);
      setCloning(false);
      setCloneError(null);
      setTestResult(null);
      setSubmitAttempted(false);
      setTouched({});
      return;
    }
    const raf = window.requestAnimationFrame(() => {
      ownerInputRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open]);

  const handleHostChange = (nextHost: GitHostKind) => {
    setHostKind(nextHost);
    if (!apiBaseCustom) {
      setApiBaseUrl(DEFAULT_API_BASES[nextHost]);
    }
    setTestResult(null);
  };

  const applyParsedUrlIfMatched = (val: string) => {
    const parsed = parseRepoUrl(val);
    if (!parsed) return false;
    if (parsed.host) setHostKind(parsed.host);
    if (parsed.apiBase && !apiBaseCustom) setApiBaseUrl(parsed.apiBase);
    setOwner(parsed.owner);
    setRepo(parsed.repo);
    if (!vaultNameCustom) setVaultName(parsed.repo);
    setTestResult(null);
    return true;
  };

  const apiBaseValid = /^https?:\/\/.+/.test(apiBaseUrl.trim());
  const errors = {
    apiBaseUrl: !apiBaseUrl.trim()
      ? t('settingsGithubOpenRequired')
      : !apiBaseValid
        ? t('settingsGithubOpenInvalidUrl')
        : null,
    owner: !owner.trim() ? t('settingsGithubOpenRequired') : null,
    repo: !repo.trim() ? t('settingsGithubOpenRequired') : null,
    destFolder: native && !destFolder.trim() ? t('settingsGithubOpenRequired') : null,
    vaultName: !vaultName.trim() ? t('settingsGithubOpenRequired') : null,
  };
  const hasErrors = Boolean(
    errors.apiBaseUrl || errors.owner || errors.repo || errors.destFolder || errors.vaultName,
  );
  const showErr = (field: keyof typeof errors) =>
    (submitAttempted || touched[field]) && errors[field];

  const buildConfigPayload = () => ({
    hostKind,
    apiBaseUrl: apiBaseUrl.trim(),
    owner: owner.trim(),
    repo: repo.trim(),
    branch: branch.trim() || 'main',
    subdir: subdir.trim(),
    token: token.trim() ? token.trim() : null,
    clearToken: false,
    autoPullOnOpen: false,
    commitAuthorName: '',
    commitAuthorEmail: '',
  });

  const handleTest = async () => {
    if (testing || cloning) return;
    setTesting(true);
    setTestResult(null);
    try {
      const res = await githubTestConnection(buildConfigPayload());
      setTestResult(res);
    } catch (err) {
      setTestResult({
        ok: false,
        message: String(err),
        defaultBranch: '',
        headSha: '',
      });
    } finally {
      setTesting(false);
    }
  };

  const handleBrowse = async () => {
    try {
      const picked = await pickVaultDirectory({ title: t('settingsGithubOpenDestLabel') });
      if (picked) {
        setDestFolder(picked);
        setTouched((prev) => ({ ...prev, destFolder: true }));
      }
    } catch (err) {
      pushToast({
        id: `github-browse-err-${Date.now()}`,
        message: String(err),
        tone: 'danger',
      });
    }
  };

  const handleSubmit = async () => {
    setSubmitAttempted(true);
    if (hasErrors || cloning) return;
    setCloning(true);
    setCloneError(null);
    try {
      const res = await githubCloneAsVault({
        config: buildConfigPayload(),
        targetDir: destFolder.trim(),
      });
      if (!res.ok) {
        setCloneError(res.message || t('settingsGithubOpenFailed', { message: 'Unknown error' }));
        return;
      }
      if (!(await openVault(res.vaultPath))) return;
      pushToast({
        id: `github-clone-${Date.now()}`,
        message: t('settingsGithubOpenDoneToast', {
          repo: `${owner.trim()}/${repo.trim()}`,
          name: vaultName.trim(),
        }),
        tone: 'success',
      });
      onCloned?.();
      onClose();
    } catch (err) {
      setCloneError(t('settingsGithubOpenFailed', { message: normalizeRpcError(err).message }));
    } finally {
      setCloning(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!cloning) onClose();
      }}
      onEscape={() => {
        if (cloning) {
          abortBtnRef.current?.focus();
          return true;
        }
        return false;
      }}
      ariaLabel={t('settingsGithubOpenTitle')}
      className="b-modal--wide git-wizard"
    >
      <div
        role="presentation"
        className="git-wizard"
        data-testid="github-open-dialog"
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !cloning) {
            e.preventDefault();
            void handleSubmit();
          } else if (e.altKey && e.key.toLowerCase() === 't' && !cloning) {
            e.preventDefault();
            void handleTest();
          }
        }}
      >
        <header className="modal-header">
          <div className="modal-header__title-group">
            <FolderGit2 size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('settingsGithubOpenTitle')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            disabled={cloning}
            onClick={onClose}
          />
        </header>

        <div className="git-wizard__body" aria-busy={cloning}>
          {/* Section 1: Repository */}
          <section className="git-wizard__section">
            <div className="git-wizard__step">
              <span className="git-wizard__step-num">1</span>
              <span>{t('settingsGithubOpenStepRepo')}</span>
            </div>

            <div className="settings-field">
              <label className="settings-field-label" htmlFor="gh-open-host">
                {t('settingsGithubOpenHostLabel')}
              </label>
              <SegmentedControl<GitHostKind>
                data-testid="github-open-host-select"
                ariaLabel={t('settingsGithubOpenHostLabel')}
                value={hostKind}
                onChange={handleHostChange}
                options={[
                  { value: 'github', label: t('settingsGithubOpenHostGithub') },
                  { value: 'gitlab', label: t('settingsGithubOpenHostGitlab') },
                  { value: 'forgejo', label: t('settingsGithubOpenHostForgejo') },
                ]}
              />
            </div>

            <div className="settings-field">
              <label className="settings-field-label" htmlFor="gh-open-api-base">
                {t('settingsGithubOpenApiBaseLabel')}
              </label>
              <input
                id="gh-open-api-base"
                type="url"
                inputMode="url"
                className="b-field"
                data-testid="github-open-api-base-input"
                value={apiBaseUrl}
                disabled={cloning}
                aria-invalid={Boolean(showErr('apiBaseUrl'))}
                onBlur={() => setTouched((p) => ({ ...p, apiBaseUrl: true }))}
                onChange={(e) => {
                  setApiBaseUrl(e.target.value);
                  setApiBaseCustom(true);
                  setTestResult(null);
                }}
              />
              {showErr('apiBaseUrl') ? (
                <span className="b-field-error">
                  <AlertCircle size={13} aria-hidden="true" />
                  <span>{errors.apiBaseUrl}</span>
                </span>
              ) : (
                <span className="settings-field-desc">{t('settingsGithubOpenApiBaseHint')}</span>
              )}
            </div>

            <div className="git-wizard__repo-row">
              <div className="settings-field">
                <label className="settings-field-label" htmlFor="gh-open-owner">
                  {t('settingsGithubOpenOwnerLabel')}
                </label>
                <input
                  id="gh-open-owner"
                  ref={ownerInputRef}
                  type="text"
                  autoCapitalize="none"
                  spellCheck={false}
                  className="b-field"
                  data-testid="github-open-owner-input"
                  value={owner}
                  disabled={cloning}
                  aria-invalid={Boolean(showErr('owner'))}
                  onBlur={() => setTouched((p) => ({ ...p, owner: true }))}
                  onChange={(e) => {
                    if (!applyParsedUrlIfMatched(e.target.value)) {
                      setOwner(e.target.value);
                      setTestResult(null);
                    }
                  }}
                />
                {showErr('owner') ? (
                  <span className="b-field-error">
                    <AlertCircle size={13} aria-hidden="true" />
                    <span>{errors.owner}</span>
                  </span>
                ) : null}
              </div>

              <span className="git-wizard__slash" aria-hidden="true">
                /
              </span>

              <div className="settings-field">
                <label className="settings-field-label" htmlFor="gh-open-repo">
                  {t('settingsGithubOpenRepoLabel')}
                </label>
                <input
                  id="gh-open-repo"
                  type="text"
                  autoCapitalize="none"
                  spellCheck={false}
                  className="b-field"
                  data-testid="github-open-repo-input"
                  value={repo}
                  disabled={cloning}
                  aria-invalid={Boolean(showErr('repo'))}
                  onBlur={() => setTouched((p) => ({ ...p, repo: true }))}
                  onChange={(e) => {
                    if (!applyParsedUrlIfMatched(e.target.value)) {
                      const val = e.target.value;
                      setRepo(val);
                      if (!vaultNameCustom) setVaultName(val.trim());
                      setTestResult(null);
                    }
                  }}
                />
                {showErr('repo') ? (
                  <span className="b-field-error">
                    <AlertCircle size={13} aria-hidden="true" />
                    <span>{errors.repo}</span>
                  </span>
                ) : null}
              </div>
            </div>

            <div className="integration-grid-2">
              <div className="settings-field">
                <label className="settings-field-label" htmlFor="gh-open-branch">
                  {t('settingsGithubOpenBranchLabel')}
                </label>
                <input
                  id="gh-open-branch"
                  type="text"
                  autoCapitalize="none"
                  spellCheck={false}
                  placeholder="main"
                  className="b-field"
                  data-testid="github-open-branch-input"
                  value={branch}
                  disabled={cloning}
                  onChange={(e) => {
                    setBranch(e.target.value);
                    setTestResult(null);
                  }}
                />
                <span className="settings-field-desc">{t('settingsGithubOpenBranchHint')}</span>
              </div>

              <div className="settings-field">
                <label className="settings-field-label" htmlFor="gh-open-subdir">
                  {t('settingsGithubOpenSubdirLabel')}
                </label>
                <input
                  id="gh-open-subdir"
                  type="text"
                  autoCapitalize="none"
                  spellCheck={false}
                  placeholder="notes/"
                  className="b-field"
                  data-testid="github-open-subdir-input"
                  value={subdir}
                  disabled={cloning}
                  onChange={(e) => {
                    setSubdir(e.target.value);
                    setTestResult(null);
                  }}
                />
              </div>
            </div>
          </section>

          {/* Section 2: Access */}
          <section className="git-wizard__section">
            <div className="git-wizard__step">
              <span className="git-wizard__step-num">2</span>
              <span>{t('settingsGithubOpenStepAccess')}</span>
            </div>

            <div className="settings-field">
              <label className="settings-field-label" htmlFor="gh-open-token">
                {t('settingsGithubOpenTokenLabel')}
              </label>
              <div className="git-wizard__token-row">
                <input
                  id="gh-open-token"
                  type={showToken ? 'text' : 'password'}
                  autoComplete="off"
                  className="b-field"
                  data-testid="github-open-token-input"
                  value={token}
                  disabled={cloning}
                  onChange={(e) => {
                    setToken(e.target.value);
                    setTestResult(null);
                  }}
                />
                <Button
                  variant="icon"
                  size="sm"
                  aria-pressed={showToken}
                  aria-label={
                    showToken ? t('settingsGithubOpenTokenHide') : t('settingsGithubOpenTokenShow')
                  }
                  data-testid="github-open-token-reveal-btn"
                  icon={showToken ? <EyeOff size={15} /> : <Eye size={15} />}
                  onClick={() => setShowToken((v) => !v)}
                />
                <CredentialStorageBadge
                  keychain={syncKeychain}
                  hasSecret={token.trim().length > 0}
                  futureTense
                  testId="github-open-keychain-badge"
                />
              </div>
              <span className="settings-field-desc">
                {token.trim()
                  ? t('settingsGithubOpenTokenScopes')
                  : t('settingsGithubOpenTokenOptional')}
              </span>
            </div>

            <div className="git-wizard__test">
              <Button
                variant="secondary"
                size="sm"
                disabled={testing || cloning || !owner.trim() || !repo.trim()}
                data-testid="github-open-test-btn"
                onClick={() => void handleTest()}
              >
                {testing ? <Spinner size={13} /> : null}
                <span>{t('settingsGithubOpenTest')}</span>
              </Button>
              {testResult ? (
                <span
                  role="status"
                  data-testid="github-open-test-result"
                  className={
                    testResult.ok ? 'git-wizard__test--ok' : 'git-wizard__test--fail'
                  }
                >
                  {testResult.ok ? (
                    <>
                      <CheckCircle2 size={14} aria-hidden="true" />{' '}
                      {t('settingsGithubOpenTestOk', {
                        branch: testResult.defaultBranch || branch || 'main',
                        sha: testResult.headSha.slice(0, 7) || 'HEAD',
                      })}
                    </>
                  ) : (
                    testResult.message || t('settingsGithubOpenTestNotFound')
                  )}
                </span>
              ) : null}
            </div>
          </section>

          {/* Section 3: On this device */}
          <section className="git-wizard__section">
            <div className="git-wizard__step">
              <span className="git-wizard__step-num">3</span>
              <span>{t('settingsGithubOpenStepLocal')}</span>
            </div>

            {native ? (
              <div className="settings-field">
                <label className="settings-field-label" htmlFor="gh-open-dest">
                  {t('settingsGithubOpenDestLabel')}
                </label>
                <div className="git-wizard__token-row">
                  <input
                    id="gh-open-dest"
                    type="text"
                    autoCapitalize="none"
                    spellCheck={false}
                    className="b-field voice-meta"
                    data-testid="github-open-dest-input"
                    value={destFolder}
                    disabled={cloning}
                    aria-invalid={Boolean(showErr('destFolder'))}
                    onBlur={() => setTouched((p) => ({ ...p, destFolder: true }))}
                    onChange={(e) => setDestFolder(e.target.value)}
                  />
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={cloning}
                    data-testid="github-open-browse-btn"
                    onClick={() => void handleBrowse()}
                  >
                    {t('settingsGithubOpenBrowse')}
                  </Button>
                </div>
                {showErr('destFolder') ? (
                  <span className="b-field-error">
                    <AlertCircle size={13} aria-hidden="true" />
                    <span>{errors.destFolder}</span>
                  </span>
                ) : null}
              </div>
            ) : (
              <span className="settings-field-desc">{t('settingsGithubOpenWasmNote')}</span>
            )}

            <div className="settings-field">
              <label className="settings-field-label" htmlFor="gh-open-name">
                {t('settingsGithubOpenNameLabel')}
              </label>
              <input
                id="gh-open-name"
                type="text"
                className="b-field"
                data-testid="github-open-name-input"
                value={vaultName}
                disabled={cloning}
                aria-invalid={Boolean(showErr('vaultName'))}
                onBlur={() => setTouched((p) => ({ ...p, vaultName: true }))}
                onChange={(e) => {
                  setVaultName(e.target.value);
                  setVaultNameCustom(true);
                }}
              />
              {showErr('vaultName') ? (
                <span className="b-field-error">
                  <AlertCircle size={13} aria-hidden="true" />
                  <span>{errors.vaultName}</span>
                </span>
              ) : null}
            </div>
          </section>

          {cloning ? (
            <div className="sync-progress" data-testid="github-open-progress">
              <div className="sync-progress__head">
                <Spinner size={14} />
                <span className="sync-progress__phase" aria-live="polite">
                  {t('settingsGithubOpenPhaseDownloading')}
                </span>
              </div>
              <div className="sync-progress__track" role="progressbar">
                <div className="sync-progress__bar sync-progress__bar--indeterminate" />
              </div>
            </div>
          ) : null}

          {cloneError ? (
            <div className="git-wizard__error" role="alert" data-testid="github-open-error">
              <span>{cloneError}</span>
            </div>
          ) : null}
        </div>

        <footer className="git-wizard__footer">
          {cloning ? (
            <Button
              ref={abortBtnRef}
              variant="secondary"
              size="sm"
              data-testid="github-open-abort-btn"
              onClick={() => setCloning(false)}
            >
              {t('settingsGithubOpenAbort')}
            </Button>
          ) : (
            <Button
              variant="secondary"
              size="sm"
              data-testid="github-open-cancel-btn"
              onClick={onClose}
            >
              {t('settingsGithubOpenCancel')}
            </Button>
          )}
          <Button
            variant="primary"
            size="sm"
            disabled={cloning}
            aria-disabled={hasErrors ? 'true' : undefined}
            data-testid="github-open-submit-btn"
            onClick={() => void handleSubmit()}
          >
            {cloning ? <Spinner size={13} /> : null}
            <span>{t('settingsGithubOpenSubmit')}</span>
          </Button>
        </footer>
      </div>
    </Modal>
  );
}
