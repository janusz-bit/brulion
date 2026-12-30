import { loadBrowserParity } from '../browserClient';
import { isTauriRuntime } from '../transports/tauri';
import { isWasmRuntime } from '../transports/wasm';
import { extractNativeErrorMessage, invoke } from './internal';

// Wave 11A: GitHub / GitLab / Codeberg (Forgejo) DTOs
export type GitHostKind = 'github' | 'gitlab' | 'forgejo';

export type GitHubSyncMode = 'pull' | 'push' | 'sync';

export interface GitHubConfigDto {
  hostKind: GitHostKind;
  apiBaseUrl: string;
  owner: string;
  repo: string;
  branch: string;
  subdir: string;
  hasToken: boolean;
  autoPullOnOpen: boolean;
  commitAuthorName: string;
  commitAuthorEmail: string;
  lastSyncedAt: string;
  lastCommitSha: string;
}

export interface SaveGitHubConfigPayload {
  hostKind: GitHostKind;
  apiBaseUrl: string;
  owner: string;
  repo: string;
  branch: string;
  subdir: string;
  token?: string | null;
  clearToken?: boolean;
  autoPullOnOpen?: boolean;
  commitAuthorName?: string;
  commitAuthorEmail?: string;
}

export interface GitHubTestResult {
  ok: boolean;
  message: string;
  defaultBranch: string;
  headSha: string;
}

export interface GitHubSyncResult {
  ok: boolean;
  pulledFiles: number;
  pushedFiles: number;
  headSha: string;
  conflicts: string[];
  message: string;
  proposalUrl?: string;
}

export interface GitHubLocalChangeDto {
  path: string;
  kind: 'added' | 'modified' | 'deleted';
  proposed: boolean;
  diffPreview: string;
}

export interface GitHubLocalChangesDto {
  hasPulled: boolean;
  headCommit: string;
  changes: GitHubLocalChangeDto[];
}

export interface GitHubCommitPayload {
  message: string;
  paths?: string[];
  propose?: boolean;
  proposalTitle?: string;
  proposalBody?: string;
}

export interface GitHubClonePayload {
  config: SaveGitHubConfigPayload;
  targetDir: string;
}

export interface GitHubCloneResult {
  ok: boolean;
  vaultPath: string;
  pulledFiles: number;
  headSha: string;
  message: string;
}

export const DEFAULT_GITHUB_CONFIG: GitHubConfigDto = {
  hostKind: 'github',
  apiBaseUrl: '',
  owner: '',
  repo: '',
  branch: 'main',
  subdir: '',
  hasToken: false,
  autoPullOnOpen: false,
  commitAuthorName: '',
  commitAuthorEmail: '',
  lastSyncedAt: '',
  lastCommitSha: '',
};

// ---------------------------------------------------------------------------
// Wave 11A: GitHub / GitLab / Codeberg (Forgejo) bridges
// ---------------------------------------------------------------------------

function isGitHostKind(value: unknown): value is GitHostKind {
  return value === 'github' || value === 'gitlab' || value === 'forgejo';
}

function normalizeGitHubConfig(raw: Partial<GitHubConfigDto> | null | undefined): GitHubConfigDto {
  return {
    hostKind: isGitHostKind(raw?.hostKind) ? raw.hostKind : 'github',
    apiBaseUrl: typeof raw?.apiBaseUrl === 'string' ? raw.apiBaseUrl : '',
    owner: typeof raw?.owner === 'string' ? raw.owner : '',
    repo: typeof raw?.repo === 'string' ? raw.repo : '',
    branch: typeof raw?.branch === 'string' ? raw.branch : '',
    subdir: typeof raw?.subdir === 'string' ? raw.subdir : '',
    hasToken: Boolean(raw?.hasToken),
    autoPullOnOpen: Boolean(raw?.autoPullOnOpen),
    commitAuthorName: typeof raw?.commitAuthorName === 'string' ? raw.commitAuthorName : '',
    commitAuthorEmail: typeof raw?.commitAuthorEmail === 'string' ? raw.commitAuthorEmail : '',
    lastSyncedAt: typeof raw?.lastSyncedAt === 'string' ? raw.lastSyncedAt : '',
    lastCommitSha: typeof raw?.lastCommitSha === 'string' ? raw.lastCommitSha : '',
  };
}

export async function githubGetConfig(): Promise<GitHubConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserGithubConfig();
    }
    return { ...DEFAULT_GITHUB_CONFIG };
  }
  try {
    const res = await invoke<Partial<GitHubConfigDto>>('github_get_config');
    return normalizeGitHubConfig(res);
  } catch {
    return { ...DEFAULT_GITHUB_CONFIG };
  }
}

export async function githubSaveConfig(payload: SaveGitHubConfigPayload): Promise<GitHubConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserGithubConfig(payload);
    }
    return {
      hostKind: payload.hostKind,
      apiBaseUrl: payload.apiBaseUrl.trim().replace(/\/+$/, ''),
      owner: payload.owner.trim(),
      repo: payload.repo.trim(),
      branch: payload.branch.trim(),
      subdir: payload.subdir.trim(),
      hasToken: payload.clearToken
        ? false
        : typeof payload.token === 'string' && payload.token.trim().length > 0,
      autoPullOnOpen: Boolean(payload.autoPullOnOpen),
      commitAuthorName: (payload.commitAuthorName ?? '').trim(),
      commitAuthorEmail: (payload.commitAuthorEmail ?? '').trim(),
      lastSyncedAt: '',
      lastCommitSha: '',
    };
  }
  const res = await invoke<Partial<GitHubConfigDto>>('github_save_config', { config: payload });
  return normalizeGitHubConfig(res);
}

export async function githubTestConnection(
  payload?: SaveGitHubConfigPayload,
): Promise<GitHubTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestGithubConnection(payload);
    }
    return {
      ok: false,
      message: 'Git repository sync is available only in the desktop or Android app.',
      defaultBranch: '',
      headSha: '',
    };
  }
  try {
    const res = await invoke<Partial<GitHubTestResult>>(
      'github_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      defaultBranch: typeof res?.defaultBranch === 'string' ? res.defaultBranch : '',
      headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
      defaultBranch: '',
      headSha: '',
    };
  }
}

export async function githubSyncNow(
  mode: GitHubSyncMode,
  commitMessage?: string,
): Promise<GitHubSyncResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      pulledFiles: 0,
      pushedFiles: 0,
      headSha: '',
      conflicts: [],
      message: 'Git repository sync is available only in the desktop or Android app.',
    };
  }
  const args: { mode: GitHubSyncMode; commitMessage?: string } = { mode };
  if (typeof commitMessage === 'string' && commitMessage.trim().length > 0) {
    args.commitMessage = commitMessage.trim();
  }
  const res = await invoke<Partial<GitHubSyncResult>>('github_sync_now', args);
  return {
    ok: Boolean(res?.ok),
    pulledFiles: typeof res?.pulledFiles === 'number' ? res.pulledFiles : 0,
    pushedFiles: typeof res?.pushedFiles === 'number' ? res.pushedFiles : 0,
    headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    conflicts: Array.isArray(res?.conflicts)
      ? res.conflicts.filter((c): c is string => typeof c === 'string')
      : [],
    message: typeof res?.message === 'string' ? res.message : '',
    ...(typeof res?.proposalUrl === 'string' && res.proposalUrl.trim().length > 0
      ? { proposalUrl: res.proposalUrl.trim() }
      : {}),
  };
}

/**
 * Lists uncommitted local changes for a GitHub/GitLab/Forgejo linked vault (`github_local_changes`).
 */
export async function githubLocalChanges(): Promise<GitHubLocalChangesDto> {
  if (!isTauriRuntime()) {
    return { hasPulled: false, headCommit: '', changes: [] };
  }
  try {
    const raw = await invoke<Partial<GitHubLocalChangesDto>>('github_local_changes');
    const changes: GitHubLocalChangeDto[] = Array.isArray(raw?.changes)
      ? raw.changes
          .filter((c): c is GitHubLocalChangeDto => Boolean(c && typeof c.path === 'string'))
          .map((c) => ({
            path: c.path,
            kind: c.kind === 'added' || c.kind === 'deleted' ? c.kind : 'modified',
            proposed: Boolean(c.proposed),
            diffPreview: typeof c.diffPreview === 'string' ? c.diffPreview : '',
          }))
      : [];
    return {
      hasPulled: Boolean(raw?.hasPulled),
      headCommit: typeof raw?.headCommit === 'string' ? raw.headCommit : '',
      changes,
    };
  } catch {
    return { hasPulled: false, headCommit: '', changes: [] };
  }
}

/**
 * Commits selected local changes directly or proposes a Pull/Merge Request (`github_commit_changes`).
 */
export async function githubCommitChanges(
  payload: GitHubCommitPayload,
): Promise<GitHubSyncResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      pulledFiles: 0,
      pushedFiles: 0,
      headSha: '',
      conflicts: [],
      message: 'Git repository sync is available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<GitHubSyncResult>>('github_commit_changes', { args: payload });
  return {
    ok: Boolean(res?.ok),
    pulledFiles: typeof res?.pulledFiles === 'number' ? res.pulledFiles : 0,
    pushedFiles: typeof res?.pushedFiles === 'number' ? res.pushedFiles : 0,
    headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    conflicts: Array.isArray(res?.conflicts)
      ? res.conflicts.filter((c): c is string => typeof c === 'string')
      : [],
    message: typeof res?.message === 'string' ? res.message : '',
    ...(typeof res?.proposalUrl === 'string' && res.proposalUrl.trim().length > 0
      ? { proposalUrl: res.proposalUrl.trim() }
      : {}),
  };
}

/**
 * Clones a GitHub/GitLab/Forgejo repository into a local folder (`github_clone_as_vault`). The caller
 * opens it as a notebook, with the store's `openVault`.
 */
export async function githubCloneAsVault(payload: GitHubClonePayload): Promise<GitHubCloneResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      vaultPath: '',
      pulledFiles: 0,
      headSha: '',
      message: 'Git repository cloning is available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<GitHubCloneResult>>('github_clone_as_vault', { args: payload });
  return {
    ok: Boolean(res?.ok),
    vaultPath: typeof res?.vaultPath === 'string' ? res.vaultPath : '',
    pulledFiles: typeof res?.pulledFiles === 'number' ? res.pulledFiles : 0,
    headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    message: typeof res?.message === 'string' ? res.message : '',
  };
}
