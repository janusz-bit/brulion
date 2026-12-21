import {
  Check,
  Cloud,
  Copy,
  ExternalLink,
  Eye,
  EyeOff,
  FolderOpen,
  GitBranch,
  MoreHorizontal,
  Trash2,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Badge, Button, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  type GitHostKind,
  type KeychainStatusDto,
  openExternalUrl,
  publishDeleteTarget,
  publishListTargets,
  publishSaveTarget,
  publishTestTarget,
  type PublishTargetDto,
  type PublishTargetSaveRequest,
  publishUnpublishTarget,
  type SavedPublishTargetKind,
} from '@/rpc/nativeBridge';
import { CredentialStorageBadge } from './SyncPanels';

export interface RemotePublishPanelProps {
  nativeTauri: boolean;
  desktopNative: boolean;
  keychain: KeychainStatusDto;
  targetKind: SavedPublishTargetKind;
  onTargetKindChange: (kind: SavedPublishTargetKind) => void;
  localDestDir: string;
  onLocalDestDirChange: (dir: string) => void;
  onBrowseLocalFolder: () => void;
  selectedTargetId: string | null;
  onSelectTargetId: (id: string | null) => void;
  publishingTargetId: string | null;
  onPublishSavedTarget: (target: PublishTargetDto) => Promise<void>;
  onTargetsUpdated?: (targets: PublishTargetDto[]) => void;
}

const DEFAULT_API_BASE: Record<GitHostKind, string> = {
  github: 'https://api.github.com',
  gitlab: 'https://gitlab.com',
  forgejo: 'https://codeberg.org',
};

const DEFAULT_BRANCH: Record<GitHostKind, string> = {
  github: 'gh-pages',
  gitlab: 'pages',
  forgejo: 'pages',
};

function isValidHttpsUrl(raw: string): boolean {
  const s = raw.trim();
  return s.startsWith('https://') || s.startsWith('http://');
}

function tomorrowIso(): string {
  const d = new Date(Date.now() + 86_400_000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export function RemotePublishPanel({
  nativeTauri,
  desktopNative,
  keychain,
  targetKind,
  onTargetKindChange,
  localDestDir,
  onLocalDestDirChange,
  onBrowseLocalFolder,
  selectedTargetId,
  onSelectTargetId,
  publishingTargetId,
  onPublishSavedTarget,
  onTargetsUpdated,
}: RemotePublishPanelProps) {
  const { t } = useI18n();
  const [targets, setTargets] = useState<PublishTargetDto[]>([]);
  const [editingId, setEditingId] = useState<string | null>(null);

  // Git Pages form state
  const [gitHost, setGitHost] = useState<GitHostKind>('github');
  const [gitApiBase, setGitApiBase] = useState(DEFAULT_API_BASE.github);
  const [gitOwner, setGitOwner] = useState('');
  const [gitRepo, setGitRepo] = useState('');
  const [gitBranch, setGitBranch] = useState(DEFAULT_BRANCH.github);
  const [gitSubpath, setGitSubpath] = useState('');
  const [gitToken, setGitToken] = useState('');
  const [gitHasSavedToken, setGitHasSavedToken] = useState(false);
  const [showGitToken, setShowGitToken] = useState(false);
  const [gitCustomUrl, setGitCustomUrl] = useState('');

  // WebDAV / Nextcloud form state
  const [davUrl, setDavUrl] = useState('');
  const [davPath, setDavPath] = useState('');
  const [davUser, setDavUser] = useState('');
  const [davPassword, setDavPassword] = useState('');
  const [davHasSavedPassword, setDavHasSavedPassword] = useState(false);
  const [showDavPassword, setShowDavPassword] = useState(false);
  const [davShare, setDavShare] = useState(false);
  const [davSharePassword, setDavSharePassword] = useState('');
  const [davShareExpiry, setDavShareExpiry] = useState('');

  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<{ ok: boolean; message: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [openMenuId, setOpenMenuId] = useState<string | null>(null);
  const [armedUnpublishId, setArmedUnpublishId] = useState<string | null>(null);
  const [unpublishBanner, setUnpublishBanner] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const copyTimerRef = useRef<number | null>(null);
  /** False once unmounted; set in an effect so StrictMode's trial unmount does not leave it false. */
  const mountedRef = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
        copyTimerRef.current = null;
      }
    };
  }, []);

  const reloadTargets = async () => {
    if (!nativeTauri) return;
    try {
      const list = await publishListTargets();
      setTargets(list);
      onTargetsUpdated?.(list);
    } catch (err) {
      setTestResult({
        ok: false,
        message: err instanceof Error ? err.message : String(err),
      });
    }
  };

  useEffect(() => {
    void reloadTargets();
  }, [nativeTauri]);

  useEffect(() => {
    if (!armedUnpublishId) return;
    const timer = window.setTimeout(() => setArmedUnpublishId(null), 4000);
    return () => window.clearTimeout(timer);
  }, [armedUnpublishId]);

  const isNextcloud =
    davUrl.toLowerCase().includes('nextcloud') ||
    davUrl.toLowerCase().includes('/remote.php/dav') ||
    davShare;

  const gitUrlValid = !gitApiBase.trim() || isValidHttpsUrl(gitApiBase);
  const gitCustomValid = !gitCustomUrl.trim() || isValidHttpsUrl(gitCustomUrl);
  const gitFormValid =
    gitOwner.trim().length > 0 &&
    gitRepo.trim().length > 0 &&
    (gitToken.trim().length > 0 || gitHasSavedToken) &&
    gitUrlValid &&
    gitCustomValid;

  const davUrlValid = isValidHttpsUrl(davUrl);
  const davFormValid = davUrlValid;

  const buildSavePayload = (): PublishTargetSaveRequest => {
    if (targetKind === 'git') {
      return {
        ...(editingId ? { id: editingId } : {}),
        kind: 'git',
        hostKind: gitHost,
        apiBase: gitApiBase.trim(),
        owner: gitOwner.trim(),
        repo: gitRepo.trim(),
        branch: gitBranch.trim() || DEFAULT_BRANCH[gitHost],
        subpath: gitSubpath.trim(),
        ...(gitToken.trim() ? { token: gitToken.trim() } : {}),
        customUrl: gitCustomUrl.trim(),
      };
    }
    if (targetKind === 'webdav') {
      return {
        ...(editingId ? { id: editingId } : {}),
        kind: 'webdav',
        davUrl: davUrl.trim(),
        remotePath: davPath.trim(),
        username: davUser.trim(),
        ...(davPassword ? { password: davPassword } : {}),
        nextcloudShare: davShare,
        ...(davSharePassword ? { sharePassword: davSharePassword } : {}),
        shareExpiry: davShareExpiry.trim(),
      };
    }
    return {
      ...(editingId ? { id: editingId } : {}),
      kind: 'local',
      localPath: localDestDir.trim(),
    };
  };

  const handleTest = async () => {
    setTesting(true);
    setTestResult(null);
    try {
      const res = await publishTestTarget(buildSavePayload());
      setTestResult({
        ok: res.ok,
        message: res.ok
          ? t('settingsIoPublishTestOk')
          : t('settingsIoPublishTestFailed', { reason: res.message }),
      });
    } catch (err) {
      setTestResult({
        ok: false,
        message: t('settingsIoPublishTestFailed', {
          reason: err instanceof Error ? err.message : String(err),
        }),
      });
    } finally {
      setTesting(false);
    }
  };

  const handleSave = async () => {
    if (saving) return;
    setSaving(true);
    setTestResult(null);
    try {
      const saved = await publishSaveTarget(buildSavePayload());
      setEditingId(null);
      setGitToken('');
      setDavPassword('');
      setDavSharePassword('');
      await reloadTargets();
      onSelectTargetId(saved.id);
    } catch (err) {
      setTestResult({
        ok: false,
        message: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setSaving(false);
    }
  };

  const handleEdit = (target: PublishTargetDto) => {
    setOpenMenuId(null);
    setEditingId(target.id);
    onTargetKindChange(target.kind);
    if (target.kind === 'git') {
      setGitHost(target.hostKind);
      setGitApiBase(target.apiBase || DEFAULT_API_BASE[target.hostKind]);
      setGitOwner(target.owner);
      setGitRepo(target.repo);
      setGitBranch(target.branch || DEFAULT_BRANCH[target.hostKind]);
      setGitSubpath(target.subpath);
      setGitToken('');
      setGitHasSavedToken(target.hasToken);
      setGitCustomUrl(target.customUrl);
    } else if (target.kind === 'webdav') {
      setDavUrl(target.davUrl);
      setDavPath(target.remotePath);
      setDavUser(target.username);
      setDavPassword('');
      setDavHasSavedPassword(target.hasPassword);
      setDavShare(target.nextcloudShare);
      setDavSharePassword('');
      setDavShareExpiry(target.shareExpiry);
    } else {
      onLocalDestDirChange(target.localPath);
    }
  };

  const handleUnpublish = async (target: PublishTargetDto) => {
    if (armedUnpublishId !== target.id) {
      setArmedUnpublishId(target.id);
      return;
    }
    setArmedUnpublishId(null);
    setOpenMenuId(null);
    try {
      const res = await publishUnpublishTarget(target.id);
      if (res.ok) {
        setUnpublishBanner(t('settingsIoPublishUnpublished', { name: target.name }));
        await reloadTargets();
      } else {
        setTestResult({ ok: false, message: res.error ?? 'Unpublish failed' });
      }
    } catch (err) {
      setTestResult({
        ok: false,
        message: err instanceof Error ? err.message : String(err),
      });
    }
  };

  const handleRemove = async (target: PublishTargetDto) => {
    setOpenMenuId(null);
    try {
      await publishDeleteTarget(target.id);
      if (selectedTargetId === target.id) {
        onSelectTargetId(null);
      }
      if (editingId === target.id) {
        setEditingId(null);
      }
      await reloadTargets();
    } catch (err) {
      setTestResult({
        ok: false,
        message: err instanceof Error ? err.message : String(err),
      });
    }
  };

  const copyUrl = async (id: string, url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      if (!mountedRef.current) return;
      setCopiedId(id);
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        setCopiedId((prev) => (prev === id ? null : prev));
      }, 2000);
    } catch {
      // clipboard unavailable
    }
  };

  return (
    <div className="settings-sync-form">
      <div className="io-option-row">
        <span className="settings-sync-label">{t('settingsIoPublishTargetLabel')}</span>
        <SegmentedControl<SavedPublishTargetKind>
          role="radiogroup"
          className="publish-target-segmented"
          ariaLabel={t('settingsIoPublishTargetLabel')}
          data-testid="io-publish-target-kind"
          testIdPrefix="io-publish-target-kind"
          value={targetKind}
          onChange={(next) => {
            setEditingId(null);
            onTargetKindChange(next);
            setTestResult(null);
            if (next === 'local') {
              onSelectTargetId(null);
            }
          }}
          options={[
            { value: 'local', label: t('settingsIoPublishTargetLocal') },
            {
              value: 'git',
              label: t('settingsIoPublishTargetGitShort'),
              disabled: !nativeTauri,
              title: !nativeTauri ? t('settingsIoPublishRemoteDesktopOnly') : undefined,
            },
            {
              value: 'webdav',
              label: t('settingsIoPublishTargetDav'),
              disabled: !nativeTauri,
              title: !nativeTauri ? t('settingsIoPublishRemoteDesktopOnly') : undefined,
            },
          ]}
        />
      </div>

      {targetKind === 'local' ? (
        <div className="settings-sync-field">
          <label className="settings-sync-label" htmlFor="io-publish-dest">
            {t('settingsIoPublishDestLabel')}
          </label>
          <div className="settings-sync-input-row">
            <input
              id="io-publish-dest"
              type="text"
              className="b-field voice-meta"
              data-testid="io-publish-dest-input"
              placeholder={t('settingsIoPublishDestPlaceholder')}
              value={localDestDir}
              onChange={(e) => onLocalDestDirChange(e.target.value)}
            />
            {desktopNative ? (
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<FolderOpen size={14} />}
                data-testid="io-publish-browse-btn"
                onClick={onBrowseLocalFolder}
              >
                {t('settingsIoBrowseFolderBtn')}
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}

      {targetKind === 'git' ? (
        <div className="io-panel" data-testid="io-publish-git-form">
          <div className="io-option-row">
            <span className="settings-sync-label">{t('settingsIoPublishGitHostLabel')}</span>
            <SegmentedControl<GitHostKind>
              role="radiogroup"
              ariaLabel={t('settingsIoPublishGitHostLabel')}
              data-testid="io-publish-git-host"
              testIdPrefix="io-publish-git-host"
              value={gitHost}
              onChange={(host) => {
                setGitHost(host);
                setGitApiBase(DEFAULT_API_BASE[host]);
                setGitBranch(DEFAULT_BRANCH[host]);
              }}
              options={[
                { value: 'github', label: 'GitHub' },
                { value: 'gitlab', label: 'GitLab' },
                { value: 'forgejo', label: 'Forgejo' },
              ]}
            />
          </div>

          <label className="settings-sync-field" htmlFor="io-publish-git-apibase">
            <span className="settings-sync-label">{t('settingsIoPublishGitApiBaseLabel')}</span>
            <input
              id="io-publish-git-apibase"
              type="url"
              className="b-field voice-meta"
              data-testid="io-publish-git-apibase-input"
              aria-invalid={!gitUrlValid ? 'true' : undefined}
              value={gitApiBase}
              onChange={(e) => setGitApiBase(e.target.value)}
            />
            {!gitUrlValid ? (
              <span className="b-field-error">{t('settingsIoPublishInvalidUrl')}</span>
            ) : null}
          </label>

          <div className="io-grid-2">
            <label className="settings-sync-field" htmlFor="io-publish-git-owner">
              <span className="settings-sync-label">{t('settingsIoPublishGitOwnerLabel')}</span>
              <input
                id="io-publish-git-owner"
                type="text"
                aria-required="true"
                className="b-field"
                data-testid="io-publish-git-owner-input"
                value={gitOwner}
                onChange={(e) => setGitOwner(e.target.value)}
              />
            </label>
            <label className="settings-sync-field" htmlFor="io-publish-git-repo">
              <span className="settings-sync-label">{t('settingsIoPublishGitRepoLabel')}</span>
              <input
                id="io-publish-git-repo"
                type="text"
                aria-required="true"
                className="b-field"
                data-testid="io-publish-git-repo-input"
                value={gitRepo}
                onChange={(e) => setGitRepo(e.target.value)}
              />
            </label>
          </div>

          <div className="io-grid-2">
            <label className="settings-sync-field" htmlFor="io-publish-git-branch">
              <span className="settings-sync-label">{t('settingsIoPublishGitBranchLabel')}</span>
              <input
                id="io-publish-git-branch"
                type="text"
                className="b-field voice-meta"
                data-testid="io-publish-git-branch-input"
                value={gitBranch}
                onChange={(e) => setGitBranch(e.target.value)}
              />
            </label>
            <label className="settings-sync-field" htmlFor="io-publish-git-subpath">
              <span className="settings-sync-label">{t('settingsIoPublishGitSubpathLabel')}</span>
              <input
                id="io-publish-git-subpath"
                type="text"
                className="b-field voice-meta"
                data-testid="io-publish-git-subpath-input"
                placeholder="docs"
                value={gitSubpath}
                onChange={(e) => setGitSubpath(e.target.value)}
              />
            </label>
          </div>

          <div className="settings-sync-field">
            <div className="io-panel__head">
              <label className="settings-sync-label" htmlFor="io-publish-git-token">
                {t('settingsIoPublishGitTokenLabel')}
              </label>
              <CredentialStorageBadge
                keychain={keychain}
                hasSecret={gitHasSavedToken || gitToken.trim().length > 0}
                futureTense={!gitHasSavedToken}
                testId="io-publish-git-keychain-badge"
              />
            </div>
            <div className="io-secret-wrap">
              <input
                id="io-publish-git-token"
                type={showGitToken ? 'text' : 'password'}
                autoComplete="new-password"
                aria-required="true"
                className="b-field voice-meta"
                data-testid="io-publish-git-token-input"
                placeholder={gitHasSavedToken ? '••••••••' : ''}
                value={gitToken}
                onChange={(e) => setGitToken(e.target.value)}
              />
              <button
                type="button"
                className="b-btn b-btn--ghost b-btn--sm"
                aria-label={showGitToken ? t('settingsIoHideSecret') : t('settingsIoShowSecret')}
                onClick={() => setShowGitToken((p) => !p)}
              >
                {showGitToken ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
            <span className="voice-meta">{t('settingsIoPublishGitTokenHint')}</span>
          </div>

          <label className="settings-sync-field" htmlFor="io-publish-git-customurl">
            <span className="settings-sync-label">{t('settingsIoPublishGitCustomUrlLabel')}</span>
            <input
              id="io-publish-git-customurl"
              type="url"
              className="b-field voice-meta"
              data-testid="io-publish-git-customurl-input"
              aria-invalid={!gitCustomValid ? 'true' : undefined}
              placeholder="https://notes.example.org"
              value={gitCustomUrl}
              onChange={(e) => setGitCustomUrl(e.target.value)}
            />
          </label>

          <div className="io-panel__footer">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              loading={testing}
              disabled={!gitFormValid}
              data-testid="io-publish-test-btn"
              onClick={() => void handleTest()}
            >
              {t('settingsIoPublishTestBtn')}
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              loading={saving}
              disabled={!gitFormValid}
              data-testid="io-publish-save-target-btn"
              onClick={() => void handleSave()}
            >
              {t('settingsIoPublishSaveTargetBtn')}
            </Button>
          </div>
        </div>
      ) : null}

      {targetKind === 'webdav' ? (
        <div className="io-panel" data-testid="io-publish-dav-form">
          <div className="io-grid-2">
            <label className="settings-sync-field" htmlFor="io-publish-dav-url">
              <span className="settings-sync-label">{t('settingsIoPublishDavUrlLabel')}</span>
              <input
                id="io-publish-dav-url"
                type="url"
                aria-required="true"
                aria-invalid={davUrl.trim().length > 0 && !davUrlValid ? 'true' : undefined}
                className="b-field voice-meta"
                data-testid="io-publish-dav-url-input"
                placeholder="https://cloud.example.com"
                value={davUrl}
                onChange={(e) => setDavUrl(e.target.value)}
              />
              {davUrl.trim().length > 0 && !davUrlValid ? (
                <span className="b-field-error">{t('settingsIoPublishInvalidUrl')}</span>
              ) : null}
            </label>
            <label className="settings-sync-field" htmlFor="io-publish-dav-path">
              <span className="settings-sync-label">{t('settingsIoPublishDavPathLabel')}</span>
              <input
                id="io-publish-dav-path"
                type="text"
                className="b-field voice-meta"
                data-testid="io-publish-dav-path-input"
                placeholder="Public/Notes"
                value={davPath}
                onChange={(e) => setDavPath(e.target.value)}
              />
            </label>
          </div>

          <div className="io-grid-2">
            <label className="settings-sync-field" htmlFor="io-publish-dav-user">
              <span className="settings-sync-label">{t('settingsIoPublishDavUserLabel')}</span>
              <input
                id="io-publish-dav-user"
                type="text"
                className="b-field"
                data-testid="io-publish-dav-user-input"
                value={davUser}
                onChange={(e) => setDavUser(e.target.value)}
              />
            </label>

            <div className="settings-sync-field">
              <div className="io-panel__head">
                <label className="settings-sync-label" htmlFor="io-publish-dav-password">
                  {t('settingsIoPublishDavPasswordLabel')}
                </label>
                <CredentialStorageBadge
                  keychain={keychain}
                  hasSecret={davHasSavedPassword || davPassword.length > 0}
                  futureTense={!davHasSavedPassword}
                  testId="io-publish-dav-keychain-badge"
                />
              </div>
              <div className="io-secret-wrap">
                <input
                  id="io-publish-dav-password"
                  type={showDavPassword ? 'text' : 'password'}
                  autoComplete="new-password"
                  className="b-field"
                  data-testid="io-publish-dav-password-input"
                  placeholder={davHasSavedPassword ? '••••••••' : ''}
                  value={davPassword}
                  onChange={(e) => setDavPassword(e.target.value)}
                />
                <button
                  type="button"
                  className="b-btn b-btn--ghost b-btn--sm"
                  aria-label={
                    showDavPassword ? t('settingsIoHideSecret') : t('settingsIoShowSecret')
                  }
                  onClick={() => setShowDavPassword((p) => !p)}
                >
                  {showDavPassword ? <EyeOff size={14} /> : <Eye size={14} />}
                </button>
              </div>
            </div>
          </div>

          <div className="io-toggle-row">
            <div>
              <div className="settings-field-title">{t('settingsIoPublishDavShareLabel')}</div>
              <div className="settings-field-desc">
                {isNextcloud
                  ? t('settingsIoPublishDavShareDesc')
                  : t('settingsIoPublishDavShareUnavailable')}
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={davShare}
              aria-label={t('settingsIoPublishDavShareLabel')}
              className={`b-switch${davShare ? ' b-switch--on' : ''}`}
              data-testid="io-publish-dav-share-toggle"
              onClick={() => setDavShare((prev) => !prev)}
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          </div>

          {davShare ? (
            <div className="io-grid-2">
              <label className="settings-sync-field" htmlFor="io-publish-dav-share-pw">
                <span className="settings-sync-label">
                  {t('settingsIoPublishDavSharePasswordLabel')}
                </span>
                <input
                  id="io-publish-dav-share-pw"
                  type="password"
                  autoComplete="new-password"
                  className="b-field"
                  data-testid="io-publish-dav-share-password-input"
                  value={davSharePassword}
                  onChange={(e) => setDavSharePassword(e.target.value)}
                />
              </label>
              <label className="settings-sync-field" htmlFor="io-publish-dav-share-expiry">
                <span className="settings-sync-label">
                  {t('settingsIoPublishDavShareExpiryLabel')}
                </span>
                <input
                  id="io-publish-dav-share-expiry"
                  type="date"
                  min={tomorrowIso()}
                  className="b-field"
                  data-testid="io-publish-dav-share-expiry-input"
                  value={davShareExpiry}
                  onChange={(e) => setDavShareExpiry(e.target.value)}
                />
              </label>
            </div>
          ) : null}

          <div className="io-panel__footer">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              loading={testing}
              disabled={!davFormValid}
              data-testid="io-publish-test-btn"
              onClick={() => void handleTest()}
            >
              {t('settingsIoPublishTestBtn')}
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              loading={saving}
              disabled={!davFormValid}
              data-testid="io-publish-save-target-btn"
              onClick={() => void handleSave()}
            >
              {t('settingsIoPublishSaveTargetBtn')}
            </Button>
          </div>
        </div>
      ) : null}

      {testResult ? (
        <div data-testid="io-publish-test-result" role="status">
          <Badge kind={testResult.ok ? 'success' : 'danger'}>{testResult.message}</Badge>
        </div>
      ) : null}

      {unpublishBanner ? (
        <div className="io-result-banner io-result-banner--ok" role="status">
          <span>{unpublishBanner}</span>
        </div>
      ) : null}

      {nativeTauri ? (
        <div className="settings-sync-field">
          <div className="settings-sync-label">{t('settingsIoPublishTargetsTitle')}</div>
          {targets.length === 0 ? (
            <div className="settings-field-desc" data-testid="io-publish-targets-empty">
              {t('settingsIoPublishTargetsEmpty')}
            </div>
          ) : (
            <ul className="io-targets" data-testid="io-publish-targets-list">
              {targets.map((target) => {
                const isRunning = publishingTargetId === target.id;
                const isSelected = selectedTargetId === target.id;
                const rawPublishedUrl = target.lastShareUrl || target.lastUrl || '';
                const publishedUrl = isValidHttpsUrl(rawPublishedUrl)
                  ? rawPublishedUrl.trim()
                  : '';
                const statusBadge = isRunning ? (
                  <Badge kind="info">
                    <Spinner size={11} /> {t('settingsIoPublishStatusRunning')}
                  </Badge>
                ) : target.lastStatus === 'published' ? (
                  <Badge kind="success">
                    {t('settingsIoPublishStatusPublished', {
                      when: target.lastPublishedAt?.slice(0, 16) ?? '',
                    })}
                  </Badge>
                ) : target.lastStatus === 'failed' ? (
                  <Badge kind="danger" title={target.lastError ?? undefined}>
                    {t('settingsIoPublishStatusFailed')}
                  </Badge>
                ) : (
                  <Badge kind="neutral">{t('settingsIoPublishStatusNever')}</Badge>
                );

                return (
                  <li
                    key={target.id}
                    className="io-target"
                    aria-current={isSelected ? 'true' : undefined}
                    data-testid={`io-publish-target-row-${target.id}`}
                  >
                    <input
                      type="radio"
                      name="io-publish-selected-target"
                      checked={isSelected}
                      aria-label={target.name}
                      onChange={() => onSelectTargetId(target.id)}
                    />
                    {target.kind === 'git' ? (
                      <GitBranch size={15} aria-hidden="true" />
                    ) : target.kind === 'webdav' ? (
                      <Cloud size={15} aria-hidden="true" />
                    ) : (
                      <FolderOpen size={15} aria-hidden="true" />
                    )}
                    <span className="io-target__name">{target.name}</span>
                    <span data-testid={`io-publish-target-status-${target.id}`}>
                      {statusBadge}
                    </span>

                    {publishedUrl ? (
                      <>
                        <a
                          href={publishedUrl}
                          target="_blank"
                          rel="noopener noreferrer"
                          className="io-url-badge"
                          data-testid={`io-publish-url-badge-${target.id}`}
                          onClick={(e) => {
                            if (nativeTauri) {
                              e.preventDefault();
                              void openExternalUrl(publishedUrl);
                            }
                          }}
                        >
                          <ExternalLink size={11} aria-hidden="true" />
                          <span>{publishedUrl}</span>
                        </a>
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          aria-label={t('settingsIoPublishCopyUrl')}
                          icon={copiedId === target.id ? <Check size={13} /> : <Copy size={13} />}
                          data-testid={`io-publish-url-copy-${target.id}`}
                          onClick={() => void copyUrl(target.id, publishedUrl)}
                        />
                      </>
                    ) : null}

                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      loading={isRunning}
                      data-testid={`io-publish-target-publish-${target.id}`}
                      onClick={() => {
                        void onPublishSavedTarget(target)
                          .then(() => reloadTargets())
                          .catch((err) => {
                            setTestResult({
                              ok: false,
                              message: err instanceof Error ? err.message : String(err),
                            });
                          });
                      }}
                    >
                      {t('settingsIoPublishTargetPublishBtn')}
                    </Button>

                    <div className="io-target__menu">
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        aria-label={t('settingsIoPublishTargetMenu', { name: target.name })}
                        icon={<MoreHorizontal size={14} />}
                        data-testid={`io-publish-target-menu-${target.id}`}
                        onClick={() =>
                          setOpenMenuId((prev) => (prev === target.id ? null : target.id))
                        }
                      />
                      {openMenuId === target.id ? (
                        <div
                          role="presentation"
                          className="io-target__popover"
                          onKeyDown={(e) => {
                            if (e.key === 'Escape') {
                              setArmedUnpublishId(null);
                              setOpenMenuId(null);
                            }
                          }}
                        >
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            data-testid={`io-publish-target-edit-${target.id}`}
                            onClick={() => handleEdit(target)}
                          >
                            {t('settingsIoPublishTargetEdit')}
                          </Button>
                          <button
                            type="button"
                            className={`b-btn b-btn--sm ${
                              armedUnpublishId === target.id
                                ? 'b-btn--danger-solid'
                                : 'b-btn--ghost clipper-browser__disconnect'
                            }`}
                            data-testid={`io-publish-target-unpublish-${target.id}`}
                            onClick={() => void handleUnpublish(target)}
                          >
                            {armedUnpublishId === target.id
                              ? t('settingsIoPublishTargetUnpublishArmed')
                              : t('settingsIoPublishTargetUnpublish')}
                          </button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<Trash2 size={13} />}
                            data-testid={`io-publish-target-remove-${target.id}`}
                            onClick={() => void handleRemove(target)}
                          >
                            {t('settingsIoPublishTargetRemove')}
                          </Button>
                        </div>
                      ) : null}
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      ) : null}
    </div>
  );
}
