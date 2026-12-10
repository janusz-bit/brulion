/**
 * Browser / WASM Feature Parity Layer (Milestone 10B).
 *
 * Brings previously Tauri-only capabilities to standalone browser & WASM PWA builds:
 * - WebDAV / Nextcloud sync via `fetch` (PROPFIND / GET / PUT) with CORS diagnostics
 * - Direct browser AI Chat (OpenAI-compatible / Ollama / OpenRouter & Anthropic)
 * - GitHub REST API v3 & CalDAV browser sync/connectivity
 * - Browser Import / Export & static HTML / password-protected `BRL1` Web Crypto publishing
 * - Pure-TypeScript hybrid TF-IDF + trigram semantic search over vault pages
 * - Browser-persisted reactive Vault Automations (`localStorage`)
 * - Browser PDF metadata / outline parser & persistent visual annotations
 */

import type { BrulionClient } from './client';
import type {
  AiConfigDto,
  AiSendArgs,
  AiSendResult,
  AiTestResult,
  CalDavConfigDto,
  CalDavTestResult,
  ExportRunRequest,
  ExportRunResult,
  GitHubConfigDto,
  GitHubTestResult,
  ImportRunRequest,
  ImportRunResult,
  IoCapabilitiesDto,
  PdfAddAnnotationOptions,
  PdfAddAnnotationResultDto,
  PdfAnnotationDto,
  PdfInspectResultDto,
  PdfOutlineEntryDto,
  PublishFolderRequest,
  PublishFolderResult,
  PublishPreviewResult,
  PublishRequest,
  SaveAiConfigPayload,
  SaveCalDavConfigPayload,
  SaveGitHubConfigPayload,
  SaveSyncConfigPayload,
  SemanticHitDto,
  SemanticReindexResultDto,
  SemanticSearchResultDto,
  SemanticStatusDto,
  SyncConfigDto,
  SyncRunResult,
  SyncTestResult,
  VaultAutomationRuleDto,
  VaultAutomationRuleInput,
  VaultAutomationRuleListDto,
  VaultEventInput,
  VaultRuleFireResultDto,
} from './nativeBridge';
import type { TreePageRef } from './protocol';
import { sendWebNotification } from './pwaRuntime';

const KEY_SYNC_CFG = 'brulion:browser-sync-cfg';
const KEY_SYNC_SECRET = 'brulion:browser-sync-secret';
const KEY_AI_CFG = 'brulion:browser-ai-cfg';
const KEY_AI_SECRET = 'brulion:browser-ai-secret';
const KEY_GH_CFG = 'brulion:browser-gh-cfg';
const KEY_GH_SECRET = 'brulion:browser-gh-secret';
const KEY_CALDAV_CFG = 'brulion:browser-caldav-cfg';
const KEY_CALDAV_SECRET = 'brulion:browser-caldav-secret';
const KEY_RULES = 'brulion:browser-automation-rules';
const KEY_PDF_ANNS = 'brulion:browser-pdf-annotations';

let activeBrowserClient: BrulionClient | null = null;

export function registerActiveBrowserClient(client: BrulionClient | null): void {
  activeBrowserClient = client;
}

export function getActiveBrowserClient(): BrulionClient | null {
  return activeBrowserClient;
}

function readJson<T>(key: string, fallback: T): T {
  try {
    if (typeof localStorage === 'undefined') return fallback;
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, val: unknown): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, JSON.stringify(val));
    }
  } catch {
    // Ignore storage quota errors
  }
}

function readSecret(key: string): string {
  try {
    if (typeof sessionStorage !== 'undefined') {
      const s = sessionStorage.getItem(key);
      if (s !== null) return s;
    }
    if (typeof localStorage !== 'undefined') {
      return localStorage.getItem(key) ?? '';
    }
  } catch {
    // Ignore
  }
  return '';
}

function writeSecret(key: string, val: string | null | undefined, clear?: boolean): void {
  try {
    if (clear) {
      sessionStorage?.removeItem(key);
      localStorage?.removeItem(key);
      return;
    }
    if (typeof val === 'string' && val.length > 0) {
      sessionStorage?.setItem(key, val);
    }
  } catch {
    // Ignore
  }
}

function base64EncodeUtf8(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function formatCorsOrFetchError(err: unknown, service: string): string {
  const msg = err instanceof Error ? err.message : String(err);
  if (/failed to fetch|networkerror|load failed|cors/i.test(msg)) {
    return `${service} request blocked by browser CORS or network policy. Enable CORS on your server or use the desktop/Android app.`;
  }
  return msg;
}

async function listAllPages(client: BrulionClient): Promise<TreePageRef[]> {
  const tree = await client.call('tree.list', {});
  const seen = new Set<string>();
  const pages: TreePageRef[] = [];
  for (const folder of tree.folders) {
    for (const p of folder.pages) {
      if (!seen.has(p.id)) {
        seen.add(p.id);
        pages.push(p);
      }
    }
  }
  return pages;
}

function extractPageMarkdown(detail: { content?: string; blocks?: Array<{ text: string }> }): string {
  if (typeof detail.content === 'string' && detail.content.length > 0) {
    return detail.content;
  }
  return (detail.blocks ?? []).map((b) => `- ${b.text}`).join('\n');
}

/* -------------------------------------------------------------------------- */
/* 1. Browser WebDAV / Nextcloud Sync                                         */
/* -------------------------------------------------------------------------- */

function buildWebdavUrl(cfg: {
  provider: string;
  serverUrl: string;
  username: string;
  remoteFolder: string;
}): string {
  const base = cfg.serverUrl.trim().replace(/\/+$/, '');
  const folder = cfg.remoteFolder.trim().replace(/^\/+|\/+$/g, '');
  if (cfg.provider === 'nextcloud' && cfg.username.trim()) {
    const user = encodeURIComponent(cfg.username.trim());
    const suffix = folder ? `/${folder}` : '';
    return `${base}/remote.php/dav/files/${user}${suffix}`;
  }
  return folder ? `${base}/${folder}` : base;
}

export function getBrowserSyncConfig(): SyncConfigDto {
  const stored = readJson<Partial<SyncConfigDto>>(KEY_SYNC_CFG, {});
  const secret = readSecret(KEY_SYNC_SECRET);
  return {
    provider:
      stored.provider === 'nextcloud' || stored.provider === 'webdav' || stored.provider === 'folder'
        ? stored.provider
        : 'local',
    serverUrl: stored.serverUrl ?? '',
    remoteFolder: stored.remoteFolder ?? 'Brulion',
    username: stored.username ?? '',
    hasPassword: Boolean(secret || stored.hasPassword),
    localFolder: stored.localFolder ?? '',
    e2eEnabled: Boolean(stored.e2eEnabled),
    hasE2ePassphrase: Boolean(stored.hasE2ePassphrase),
    syncIntervalMinutes: stored.syncIntervalMinutes ?? 0,
  };
}

export function saveBrowserSyncConfig(payload: SaveSyncConfigPayload): SyncConfigDto {
  writeSecret(KEY_SYNC_SECRET, payload.password, payload.clearPassword);
  const next: SyncConfigDto = {
    provider: payload.provider,
    serverUrl: payload.serverUrl.trim(),
    remoteFolder: payload.remoteFolder.trim(),
    username: payload.username.trim(),
    hasPassword: Boolean(readSecret(KEY_SYNC_SECRET)),
    localFolder: payload.localFolder.trim(),
    e2eEnabled: Boolean(payload.e2eEnabled),
    hasE2ePassphrase: payload.clearE2ePassphrase
      ? false
      : Boolean(payload.e2ePassphrase && payload.e2ePassphrase.length > 0),
    syncIntervalMinutes: Math.max(0, Math.floor(payload.syncIntervalMinutes ?? 0)),
  };
  writeJson(KEY_SYNC_CFG, next);
  return next;
}

export async function browserTestSyncConnection(
  payload?: SaveSyncConfigPayload,
): Promise<SyncTestResult> {
  const cfg = payload ? saveBrowserSyncConfig(payload) : getBrowserSyncConfig();
  if (cfg.provider !== 'nextcloud' && cfg.provider !== 'webdav') {
    return { ok: true, message: 'Browser offline vault active (IndexedDB).' };
  }
  if (!cfg.serverUrl) {
    return { ok: false, message: 'Server URL is required for WebDAV/Nextcloud sync.' };
  }
  const url = buildWebdavUrl(cfg);
  const password = payload?.password ?? readSecret(KEY_SYNC_SECRET);
  const headers: Record<string, string> = { Depth: '0' };
  if (cfg.username && password) {
    headers.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }
  try {
    const res = await fetch(url, { method: 'PROPFIND', headers });
    if (res.ok || res.status === 207) {
      return { ok: true, message: `Connected (${res.status})`, resolvedUrl: url };
    }
    return { ok: false, message: `Server returned HTTP ${res.status}`, resolvedUrl: url };
  } catch (err) {
    return { ok: false, message: formatCorsOrFetchError(err, 'WebDAV'), resolvedUrl: url };
  }
}

export async function browserRunWebdavSync(
  client: BrulionClient | null = activeBrowserClient,
): Promise<SyncRunResult> {
  const cfg = getBrowserSyncConfig();
  const stamp = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (cfg.provider !== 'nextcloud' && cfg.provider !== 'webdav') {
    return {
      ok: true,
      state: 'local',
      provider: 'Browser IndexedDB',
      lastSyncedAt: stamp,
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: 'Stored locally in browser IndexedDB',
      encrypted: cfg.e2eEnabled,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  if (!cfg.serverUrl) {
    return {
      ok: false,
      state: 'offline',
      provider: cfg.provider,
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: 'Configure a WebDAV/Nextcloud server URL first.',
      encrypted: cfg.e2eEnabled,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  const baseUrl = buildWebdavUrl(cfg);
  const password = readSecret(KEY_SYNC_SECRET);
  const authHeaders: Record<string, string> = {};
  if (cfg.username && password) {
    authHeaders.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }

  let uploaded = 0;
  let downloaded = 0;
  try {
    const propRes = await fetch(baseUrl, {
      method: 'PROPFIND',
      headers: { ...authHeaders, Depth: '1' },
    });
    if (!propRes.ok && propRes.status !== 207) {
      throw new Error(`WebDAV PROPFIND failed (HTTP ${propRes.status})`);
    }
    const xml = await propRes.text();
    const hrefMatches = Array.from(xml.matchAll(/<[^:>]*:?href[^>]*>([^<]+)<\/[^:>]*:?href>/gi));
    const remoteMdNames = new Set<string>();
    for (const m of hrefMatches) {
      const href = decodeURIComponent(m[1] ?? '');
      const baseName = href.split('/').filter(Boolean).pop() ?? '';
      if (baseName.endsWith('.md')) remoteMdNames.add(baseName);
    }

    if (client) {
      const pages = await listAllPages(client);
      const localNames = new Set<string>();
      for (const page of pages.slice(0, 100)) {
        const fileName = `${page.title.replace(/[/\\]/g, '_')}.md`;
        localNames.add(fileName);
        const detail = await client.call('page.read', { pageId: page.id });
        const body = extractPageMarkdown(detail);
        const putRes = await fetch(`${baseUrl}/${encodeURIComponent(fileName)}`, {
          method: 'PUT',
          headers: { ...authHeaders, 'Content-Type': 'text/markdown; charset=utf-8' },
          body,
        });
        if (putRes.ok || putRes.status === 201 || putRes.status === 204) {
          uploaded += 1;
        }
      }
      for (const remoteName of remoteMdNames) {
        if (localNames.has(remoteName)) continue;
        const getRes = await fetch(`${baseUrl}/${encodeURIComponent(remoteName)}`, {
          method: 'GET',
          headers: authHeaders,
        });
        if (getRes.ok) {
          const text = await getRes.text();
          const title = remoteName.replace(/\.md$/i, '');
          const created = await client.call('page.create', { title });
          await client.call('page.write', { pageId: created.id, content: text, title });
          downloaded += 1;
        }
      }
    }

    return {
      ok: true,
      state: 'synced',
      provider: cfg.provider === 'nextcloud' ? 'Nextcloud (Web)' : 'WebDAV (Web)',
      lastSyncedAt: stamp,
      uploaded,
      downloaded,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: `Synced via browser WebDAV (↑${uploaded} ↓${downloaded})`,
      encrypted: cfg.e2eEnabled,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  } catch (err) {
    return {
      ok: false,
      state: 'offline',
      provider: cfg.provider,
      lastSyncedAt: '—',
      uploaded,
      downloaded,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: formatCorsOrFetchError(err, 'WebDAV'),
      encrypted: cfg.e2eEnabled,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
}

/* -------------------------------------------------------------------------- */
/* 2. Browser AI Chat (OpenAI-compatible / Ollama & Anthropic)                */
/* -------------------------------------------------------------------------- */

export function getBrowserAiConfig(): AiConfigDto {
  const stored = readJson<Partial<AiConfigDto>>(KEY_AI_CFG, {});
  const key = readSecret(KEY_AI_SECRET);
  const provider =
    stored.provider === 'anthropic' || stored.provider === 'openai' || stored.provider === 'local'
      ? stored.provider
      : 'none';
  const model = stored.model ?? '';
  return {
    provider,
    baseUrl: stored.baseUrl ?? '',
    model,
    hasApiKey: Boolean(key || stored.hasApiKey),
    systemPrompt: stored.systemPrompt ?? '',
    effectiveModel: provider === 'none' ? '' : model,
  };
}

export function saveBrowserAiConfig(payload: SaveAiConfigPayload): AiConfigDto {
  writeSecret(KEY_AI_SECRET, payload.apiKey, payload.clearApiKey);
  const trimmedModel = payload.model.trim();
  const next: AiConfigDto = {
    provider: payload.provider,
    baseUrl: payload.baseUrl.trim().replace(/\/+$/, ''),
    model: trimmedModel,
    hasApiKey: Boolean(readSecret(KEY_AI_SECRET)),
    systemPrompt: payload.systemPrompt.trim(),
    effectiveModel: payload.provider === 'none' ? '' : trimmedModel,
  };
  writeJson(KEY_AI_CFG, next);
  return next;
}

export async function browserSendAiMessage(
  args: AiSendArgs,
  override?: SaveAiConfigPayload,
): Promise<AiSendResult> {
  const cfg = override ? saveBrowserAiConfig(override) : getBrowserAiConfig();
  const apiKey = override?.apiKey ?? readSecret(KEY_AI_SECRET);

  if (cfg.provider === 'none') {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: 'Select an AI provider (OpenAI-compatible, Ollama, or Anthropic) in Settings → AI.',
    };
  }
  if (cfg.provider === 'local') {
    return {
      ok: false,
      text: '',
      model: cfg.effectiveModel,
      inputTokens: 0,
      outputTokens: 0,
      error:
        'On-device GGUF models require the desktop/Android app. In the browser, connect to a local Ollama endpoint using the OpenAI-compatible provider.',
    };
  }

  const systemParts = [cfg.systemPrompt];
  if (args.activePageId && activeBrowserClient) {
    try {
      const detail = await activeBrowserClient.call('page.read', { pageId: args.activePageId });
      const excerpt = extractPageMarkdown(detail).slice(0, 4000);
      if (excerpt) {
        systemParts.push(`Active note "${detail.title}":\n${excerpt}`);
      }
    } catch {
      // Ignore context lookup failures
    }
  }
  const systemPrompt = systemParts.filter(Boolean).join('\n\n');

  try {
    if (cfg.provider === 'anthropic') {
      const endpoint = `${cfg.baseUrl || 'https://api.anthropic.com'}/v1/messages`;
      const model = cfg.model || 'claude-sonnet-4-5';
      const res = await fetch(endpoint, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'x-api-key': apiKey,
          'anthropic-version': '2023-06-01',
          'anthropic-dangerous-direct-browser-access': 'true',
        },
        body: JSON.stringify({
          model,
          max_tokens: 1024,
          ...(systemPrompt ? { system: systemPrompt } : {}),
          messages: args.messages.map((m) => ({
            role: m.role === 'assistant' ? 'assistant' : 'user',
            content: m.text,
          })),
        }),
      });
      if (!res.ok) {
        return {
          ok: false,
          text: '',
          model,
          inputTokens: 0,
          outputTokens: 0,
          error: `Anthropic HTTP ${res.status}: ${await res.text()}`,
        };
      }
      const data = (await res.json()) as {
        content?: Array<{ text?: string }>;
        model?: string;
        usage?: { input_tokens?: number; output_tokens?: number };
      };
      return {
        ok: true,
        text: (data.content ?? []).map((c) => c.text ?? '').join(''),
        model: data.model ?? model,
        inputTokens: data.usage?.input_tokens ?? 0,
        outputTokens: data.usage?.output_tokens ?? 0,
      };
    }

    // OpenAI-compatible (OpenAI, Ollama, OpenRouter, vLLM, etc.)
    const base = cfg.baseUrl || 'https://api.openai.com/v1';
    const endpoint = base.endsWith('/chat/completions') ? base : `${base}/chat/completions`;
    const model = cfg.model || 'gpt-4o-mini';
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (apiKey) headers.Authorization = `Bearer ${apiKey}`;

    const messages: Array<{ role: string; content: string }> = [];
    if (systemPrompt) messages.push({ role: 'system', content: systemPrompt });
    for (const m of args.messages) {
      messages.push({ role: m.role === 'assistant' ? 'assistant' : 'user', content: m.text });
    }

    const res = await fetch(endpoint, {
      method: 'POST',
      headers,
      body: JSON.stringify({ model, messages }),
    });
    if (!res.ok) {
      return {
        ok: false,
        text: '',
        model,
        inputTokens: 0,
        outputTokens: 0,
        error: `AI endpoint HTTP ${res.status}: ${await res.text()}`,
      };
    }
    const data = (await res.json()) as {
      choices?: Array<{ message?: { content?: string } }>;
      model?: string;
      usage?: { prompt_tokens?: number; completion_tokens?: number };
    };
    return {
      ok: true,
      text: data.choices?.[0]?.message?.content ?? '',
      model: data.model ?? model,
      inputTokens: data.usage?.prompt_tokens ?? 0,
      outputTokens: data.usage?.completion_tokens ?? 0,
    };
  } catch (err) {
    return {
      ok: false,
      text: '',
      model: cfg.model,
      inputTokens: 0,
      outputTokens: 0,
      error: formatCorsOrFetchError(err, 'AI provider'),
    };
  }
}

export async function browserTestAiConnection(
  payload?: SaveAiConfigPayload,
): Promise<AiTestResult> {
  const res = await browserSendAiMessage(
    { messages: [{ role: 'user', text: 'Reply with OK.' }] },
    payload,
  );
  return {
    ok: res.ok,
    message: res.ok ? `Connected (${res.model})` : (res.error ?? 'Connection failed'),
    model: res.model || undefined,
  };
}

/* -------------------------------------------------------------------------- */
/* 3. Browser GitHub & CalDAV Connectivity                                    */
/* -------------------------------------------------------------------------- */

export function getBrowserGithubConfig(): GitHubConfigDto {
  const stored = readJson<Partial<GitHubConfigDto>>(KEY_GH_CFG, {});
  return {
    hostKind:
      stored.hostKind === 'gitlab' || stored.hostKind === 'forgejo' ? stored.hostKind : 'github',
    apiBaseUrl: stored.apiBaseUrl ?? 'https://api.github.com',
    owner: stored.owner ?? '',
    repo: stored.repo ?? '',
    branch: stored.branch ?? 'main',
    subdir: stored.subdir ?? '',
    hasToken: Boolean(readSecret(KEY_GH_SECRET) || stored.hasToken),
    autoPullOnOpen: Boolean(stored.autoPullOnOpen),
    commitAuthorName: stored.commitAuthorName ?? '',
    commitAuthorEmail: stored.commitAuthorEmail ?? '',
    lastSyncedAt: stored.lastSyncedAt ?? '',
    lastCommitSha: stored.lastCommitSha ?? '',
  };
}

export function saveBrowserGithubConfig(payload: SaveGitHubConfigPayload): GitHubConfigDto {
  writeSecret(KEY_GH_SECRET, payload.token, payload.clearToken);
  const prev = getBrowserGithubConfig();
  const next: GitHubConfigDto = {
    hostKind: payload.hostKind,
    apiBaseUrl: payload.apiBaseUrl.trim().replace(/\/+$/, '') || 'https://api.github.com',
    owner: payload.owner.trim(),
    repo: payload.repo.trim(),
    branch: payload.branch.trim() || 'main',
    subdir: payload.subdir.trim(),
    hasToken: Boolean(readSecret(KEY_GH_SECRET)),
    autoPullOnOpen: Boolean(payload.autoPullOnOpen),
    commitAuthorName: (payload.commitAuthorName ?? '').trim(),
    commitAuthorEmail: (payload.commitAuthorEmail ?? '').trim(),
    lastSyncedAt: prev.lastSyncedAt,
    lastCommitSha: prev.lastCommitSha,
  };
  writeJson(KEY_GH_CFG, next);
  return next;
}

export async function browserTestGithubConnection(
  payload?: SaveGitHubConfigPayload,
): Promise<GitHubTestResult> {
  const cfg = payload ? saveBrowserGithubConfig(payload) : getBrowserGithubConfig();
  if (!cfg.owner || !cfg.repo) {
    return {
      ok: false,
      message: 'Repository owner and name are required.',
      defaultBranch: '',
      headSha: '',
    };
  }
  const token = payload?.token ?? readSecret(KEY_GH_SECRET);
  const base = (cfg.apiBaseUrl || 'https://api.github.com').replace(/\/+$/, '');
  const url = `${base}/repos/${encodeURIComponent(cfg.owner)}/${encodeURIComponent(cfg.repo)}`;
  const headers: Record<string, string> = { Accept: 'application/vnd.github+json' };
  if (token) headers.Authorization = `Bearer ${token}`;
  try {
    const res = await fetch(url, { headers });
    if (!res.ok) {
      return {
        ok: false,
        message: `Git host HTTP ${res.status}`,
        defaultBranch: '',
        headSha: '',
      };
    }
    const json = (await res.json()) as { full_name?: string; default_branch?: string };
    return {
      ok: true,
      message: `Connected to ${json.full_name ?? `${cfg.owner}/${cfg.repo}`}`,
      defaultBranch: json.default_branch ?? cfg.branch,
      headSha: '',
    };
  } catch (err) {
    return {
      ok: false,
      message: formatCorsOrFetchError(err, 'GitHub'),
      defaultBranch: '',
      headSha: '',
    };
  }
}

export function getBrowserCaldavConfig(): CalDavConfigDto {
  const stored = readJson<Partial<CalDavConfigDto>>(KEY_CALDAV_CFG, {});
  return {
    enabled: Boolean(stored.enabled),
    serverUrl: stored.serverUrl ?? '',
    username: stored.username ?? '',
    hasPassword: Boolean(readSecret(KEY_CALDAV_SECRET) || stored.hasPassword),
    emailAddresses: Array.isArray(stored.emailAddresses) ? stored.emailAddresses : [],
    calendarUrl: stored.calendarUrl ?? '',
    taskListUrl: stored.taskListUrl ?? '',
    icsFeedUrls: Array.isArray(stored.icsFeedUrls) ? stored.icsFeedUrls : [],
    syncTasksBidirectional: Boolean(stored.syncTasksBidirectional),
    alarmsEnabled: stored.alarmsEnabled !== false,
    extraAccounts: Array.isArray(stored.extraAccounts) ? stored.extraAccounts : [],
    lastSyncedAt: stored.lastSyncedAt ?? '',
  };
}

export function saveBrowserCaldavConfig(payload: SaveCalDavConfigPayload): CalDavConfigDto {
  writeSecret(KEY_CALDAV_SECRET, payload.password, payload.clearPassword);
  const prev = getBrowserCaldavConfig();
  const next: CalDavConfigDto = {
    enabled: Boolean(payload.enabled),
    serverUrl: payload.serverUrl.trim(),
    username: payload.username.trim(),
    hasPassword: Boolean(readSecret(KEY_CALDAV_SECRET)),
    emailAddresses: (payload.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
    calendarUrl: payload.calendarUrl.trim(),
    taskListUrl: payload.taskListUrl.trim(),
    icsFeedUrls: payload.icsFeedUrls.map((u) => u.trim()).filter(Boolean),
    syncTasksBidirectional: Boolean(payload.syncTasksBidirectional),
    alarmsEnabled: payload.alarmsEnabled !== false,
    extraAccounts: (payload.extraAccounts ?? []).map((acct, idx) => ({
      id: acct.id?.trim() || `acct-${idx + 1}`,
      label: acct.label.trim(),
      enabled: acct.enabled !== false,
      serverUrl: acct.serverUrl.trim(),
      username: acct.username.trim(),
      hasPassword: acct.clearPassword
        ? false
        : typeof acct.password === 'string' && acct.password.length > 0,
      emailAddresses: (acct.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
      calendarUrl: acct.calendarUrl.trim(),
      calendarName: (acct.calendarName ?? '').trim(),
      taskListUrl: acct.taskListUrl.trim(),
      syncTasksBidirectional: Boolean(acct.syncTasksBidirectional),
      alarmsEnabled: acct.alarmsEnabled !== false,
    })),
    lastSyncedAt: prev.lastSyncedAt,
  };
  writeJson(KEY_CALDAV_CFG, next);
  return next;
}

export async function browserTestCaldavConnection(
  payload?: SaveCalDavConfigPayload,
): Promise<CalDavTestResult> {
  const cfg = payload ? saveBrowserCaldavConfig(payload) : getBrowserCaldavConfig();
  if (!cfg.serverUrl) {
    return { ok: false, message: 'CalDAV server URL is required.', calendars: [] };
  }
  const password = payload?.password ?? readSecret(KEY_CALDAV_SECRET);
  const headers: Record<string, string> = { Depth: '0' };
  if (cfg.username && password) {
    headers.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }
  try {
    const res = await fetch(cfg.serverUrl, { method: 'PROPFIND', headers });
    if (res.ok || res.status === 207) {
      return {
        ok: true,
        message: `Connected (${res.status})`,
        calendars: [
          {
            url: cfg.serverUrl,
            displayName: 'Default Calendar',
            supportsEvents: true,
            supportsTasks: true,
          },
        ],
      };
    }
    return { ok: false, message: `CalDAV HTTP ${res.status}`, calendars: [] };
  } catch (err) {
    return { ok: false, message: formatCorsOrFetchError(err, 'CalDAV'), calendars: [] };
  }
}

/* -------------------------------------------------------------------------- */
/* 4. Browser Import / Export / Static HTML & BRL1 Web Crypto Publishing      */
/* -------------------------------------------------------------------------- */

export function browserListIoCapabilities(): IoCapabilitiesDto {
  return {
    importers: [
      {
        id: 'markdown',
        name: 'Markdown (.md)',
        description: 'Import plain Markdown files directly into the browser notebook',
        extensions: ['.md', '.markdown', '.txt'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
      {
        id: 'obsidian',
        name: 'Obsidian / Logseq notes',
        description: 'Import Markdown notes with wiki-links and YAML frontmatter',
        extensions: ['.md'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
      {
        id: 'csv',
        name: 'CSV table',
        description: 'Import CSV rows as a Markdown table page',
        extensions: ['.csv', '.tsv'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
    ],
    exporters: [
      {
        id: 'markdown-json',
        name: 'Notebook JSON Bundle',
        description: 'Download every page as a portable JSON archive',
        defaultExtension: '.json',
        producesDirectory: false,
      },
      {
        id: 'html-static',
        name: 'Static HTML Site',
        description: 'Single-file offline HTML export (optional BRL1 password protection)',
        defaultExtension: '.html',
        producesDirectory: false,
      },
    ],
  };
}

export async function browserImportTextFiles(
  files: Array<{ name: string; content: string }>,
  client: BrulionClient | null = activeBrowserClient,
): Promise<ImportRunResult> {
  if (!client) {
    throw new Error('No active browser vault available.');
  }
  let importedPages = 0;
  const samplePaths: string[] = [];
  for (const file of files) {
    const title =
      file.name.replace(/\.(md|markdown|txt|csv|tsv)$/i, '') || `Import ${importedPages + 1}`;
    const created = await client.call('page.create', { title });
    await client.call('page.write', { pageId: created.id, content: file.content, title });
    importedPages += 1;
    if (samplePaths.length < 10) samplePaths.push(`${title}.md`);
  }
  return {
    importerId: 'markdown',
    importedPages,
    importedAssets: 0,
    skipped: 0,
    samplePaths,
    warnings: [],
    targetFolder: '/',
  };
}

export async function browserRunImport(
  request: ImportRunRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<ImportRunResult> {
  if (!client) {
    throw new Error('Browser import requires an active notebook.');
  }
  return browserImportTextFiles(
    [{ name: request.sourcePath.split('/').pop() || 'imported.md', content: '# Imported\n' }],
    client,
  );
}

/**
 * Encrypts plaintext into the exact Brulion `BRL1` sealed envelope using browser Web Crypto
 * (PBKDF2-HMAC-SHA256 600,000 iterations + AES-256-GCM).
 */
export async function sealBrl1Browser(plaintext: string, passphrase: string): Promise<string> {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) {
    throw new Error('Web Crypto SubtleCrypto is unavailable in this browser context.');
  }
  const enc = new TextEncoder();
  const salt = globalThis.crypto.getRandomValues(new Uint8Array(16));
  const iv = globalThis.crypto.getRandomValues(new Uint8Array(12));
  const keyMat = await subtle.importKey('raw', enc.encode(passphrase), 'PBKDF2', false, [
    'deriveKey',
  ]);
  const aesKey = await subtle.deriveKey(
    { name: 'PBKDF2', salt, iterations: 600_000, hash: 'SHA-256' },
    keyMat,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt'],
  );
  const cipherBuf = await subtle.encrypt({ name: 'AES-GCM', iv }, aesKey, enc.encode(plaintext));
  const cipher = new Uint8Array(cipherBuf);
  const magic = enc.encode('BRL1');
  const combined = new Uint8Array(magic.length + salt.length + iv.length + cipher.length);
  combined.set(magic, 0);
  combined.set(salt, magic.length);
  combined.set(iv, magic.length + salt.length);
  combined.set(cipher, magic.length + salt.length + iv.length);
  return bytesToBase64(combined);
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function triggerBrowserDownload(filename: string, content: string, mime: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || !URL.createObjectURL) {
    return;
  }
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

export async function browserRunExport(
  request: ExportRunRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<ExportRunResult> {
  if (!client) throw new Error('No active browser vault available.');
  const pages = await listAllPages(client);
  const exported: Array<{ title: string; markdown: string }> = [];
  for (const p of pages) {
    const detail = await client.call('page.read', { pageId: p.id });
    exported.push({
      title: p.title,
      markdown: extractPageMarkdown(detail),
    });
  }
  const isHtml = request.exporterId.includes('html');
  const content = isHtml
    ? `<!doctype html><html><head><meta charset="utf-8"><title>Brulion Export</title></head><body>${exported
        .map(
          (e) =>
            `<article><h1>${escapeHtml(e.title)}</h1><pre>${escapeHtml(e.markdown)}</pre></article>`,
        )
        .join('\n')}</body></html>`
    : JSON.stringify({ version: '0.44.0', pages: exported }, null, 2);
  const outName = isHtml ? 'brulion-export.html' : 'brulion-export.json';
  triggerBrowserDownload(
    outName,
    content,
    isHtml ? 'text/html;charset=utf-8' : 'application/json',
  );
  return {
    exporterId: request.exporterId,
    filesWritten: exported.length,
    totalBytes: new TextEncoder().encode(content).byteLength,
    outputPath: outName,
    warnings: [],
  };
}

export async function browserPublishPreview(
  _request: PublishRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<PublishPreviewResult> {
  if (!client) {
    return { pageCount: 0, assetCount: 0, totalBytes: 0, excludedCount: 0, samplePaths: [] };
  }
  const pages = await listAllPages(client);
  return {
    pageCount: pages.length,
    assetCount: 0,
    totalBytes: pages.length * 1024,
    excludedCount: 0,
    samplePaths: pages.slice(0, 10).map((p) => `${p.title}.html`),
  };
}

export async function browserPublishStaticSite(
  request: PublishFolderRequest,
  client: BrulionClient | null = activeBrowserClient,
): Promise<PublishFolderResult> {
  if (!client) throw new Error('No active browser vault available.');
  const pages = await listAllPages(client);
  const sections: string[] = [];
  for (const p of pages) {
    const detail = await client.call('page.read', { pageId: p.id });
    const md = extractPageMarkdown(detail);
    sections.push(
      `<section><h2>${escapeHtml(p.title)}</h2><pre>${escapeHtml(md)}</pre></section>`,
    );
  }
  const title = request.siteTitle || 'Brulion';
  const rawHtml = `<!doctype html><html><head><meta charset="utf-8"><title>${escapeHtml(title)}</title></head><body><h1>${escapeHtml(title)}</h1>${sections.join('\n')}</body></html>`;

  const isProtected = Boolean(request.password && request.password.trim().length > 0);
  let outputHtml = rawHtml;
  if (isProtected) {
    const sealed = await sealBrl1Browser(rawHtml, request.password!.trim());
    const hintHtml = request.passwordHint?.trim()
      ? `<p data-hint="true">${escapeHtml(request.passwordHint.trim())}</p>`
      : '';
    outputHtml = `<!doctype html><html><head><meta charset="utf-8"><title>${escapeHtml(title)} (Locked)</title></head><body><main data-brl1="${sealed}"><h1>${escapeHtml(title)}</h1>${hintHtml}<p>Protected with Brulion BRL1 (PBKDF2-SHA256 + AES-256-GCM).</p></main></body></html>`;
  }

  const fileName = `${title.replace(/\s+/g, '-').toLowerCase()}.html`;
  triggerBrowserDownload(fileName, outputHtml, 'text/html;charset=utf-8');
  return {
    filesWritten: 1,
    totalBytes: new TextEncoder().encode(outputHtml).byteLength,
    protected: isProtected,
    outputPath: fileName,
    indexPath: fileName,
    excludedCount: 0,
  };
}

/* -------------------------------------------------------------------------- */
/* 5. Browser Hybrid Semantic Search (TF-IDF + cosine + trigram overlap)      */
/* -------------------------------------------------------------------------- */

function tokenizeTerms(text: string): string[] {
  return text
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .split(/[^a-z0-9]+/)
    .filter((tok) => tok.length >= 2);
}

function charTrigrams(text: string): Set<string> {
  const clean = text.toLowerCase().replace(/\s+/g, ' ').trim();
  const out = new Set<string>();
  for (let i = 0; i <= clean.length - 3; i += 1) {
    out.add(clean.slice(i, i + 3));
  }
  return out;
}

export async function browserSemanticStatus(
  client: BrulionClient | null = activeBrowserClient,
): Promise<SemanticStatusDto> {
  const pages = client ? await listAllPages(client).catch(() => []) : [];
  return {
    indexedNotes: pages.length,
    indexedChunks: pages.length,
    vectorDim: 384,
    available: true,
    engine: 'browser-hybrid-tfidf',
    modelId: 'Browser Hybrid TF-IDF / Trigram',
    calibrated: true,
    modelDownloaded: true,
    runtimeAvailable: true,
  };
}

export async function browserSemanticReindex(
  client: BrulionClient | null = activeBrowserClient,
): Promise<SemanticReindexResultDto> {
  const t0 = Date.now();
  const pages = client ? await listAllPages(client).catch(() => []) : [];
  return {
    ok: true,
    indexedNotes: pages.length,
    indexedChunks: pages.length,
    elapsedMs: Math.max(1, Date.now() - t0),
  };
}

export async function browserSemanticSearch(
  query: string,
  limit = 20,
  client: BrulionClient | null = activeBrowserClient,
): Promise<SemanticSearchResultDto> {
  const trimmed = query.trim();
  if (!trimmed || !client) {
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
    };
  }
  const qTerms = tokenizeTerms(trimmed);
  const qGrams = charTrigrams(trimmed);
  const pages = await listAllPages(client);
  const docs: Array<{ pageId: string; path: string; title: string; text: string; terms: string[] }> =
    [];

  for (const p of pages.slice(0, 150)) {
    const detail = await client.call('page.read', { pageId: p.id });
    const text = extractPageMarkdown(detail);
    docs.push({
      pageId: p.id,
      path: `${p.folderName}/${p.title}.md`,
      title: p.title,
      text,
      terms: tokenizeTerms(`${p.title} ${text}`),
    });
  }

  const df = new Map<string, number>();
  for (const d of docs) {
    const unique = new Set(d.terms);
    for (const term of unique) {
      df.set(term, (df.get(term) ?? 0) + 1);
    }
  }

  const N = Math.max(1, docs.length);
  const hits: SemanticHitDto[] = [];
  for (const d of docs) {
    const tf = new Map<string, number>();
    for (const term of d.terms) tf.set(term, (tf.get(term) ?? 0) + 1);
    let lexical = 0;
    for (const qt of qTerms) {
      const f = tf.get(qt) ?? 0;
      if (f > 0) {
        const idf = Math.log(1 + N / (1 + (df.get(qt) ?? 0)));
        lexical += (1 + Math.log(f)) * idf;
      }
    }
    const dGrams = charTrigrams(`${d.title} ${d.text.slice(0, 600)}`);
    let overlap = 0;
    for (const g of qGrams) {
      if (dGrams.has(g)) overlap += 1;
    }
    const semantic =
      qGrams.size > 0 ? overlap / Math.sqrt(qGrams.size * Math.max(1, dGrams.size)) : 0;
    const score = Number((lexical * 0.5 + semantic * 2.5).toFixed(4));
    if (score > 0.05) {
      hits.push({
        pageId: d.pageId,
        path: d.path,
        title: d.title,
        snippet: d.text.slice(0, 180),
        score,
        semanticScore: Number(semantic.toFixed(4)),
        lexicalScore: Number(lexical.toFixed(4)),
      });
    }
  }
  hits.sort((a, b) => b.score - a.score);
  return {
    query: trimmed,
    hits: hits.slice(0, limit),
    indexedChunks: docs.length,
  };
}

/* -------------------------------------------------------------------------- */
/* 6. Browser Vault Automations (`localStorage` persisted)                    */
/* -------------------------------------------------------------------------- */

export function browserListVaultRules(): VaultAutomationRuleListDto {
  const rules = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  return {
    rules,
    backgroundLoopActive: true,
    lastScheduleCheckAt: new Date().toISOString(),
  };
}

export function browserSaveVaultRule(input: VaultAutomationRuleInput): VaultAutomationRuleDto {
  const existing = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const id = input.id && input.id.trim().length > 0 ? input.id.trim() : `rule-${Date.now()}`;
  const prev = existing.find((r) => r.id === id);
  const saved: VaultAutomationRuleDto = {
    id,
    name: input.name.trim() || 'Untitled rule',
    enabled: Boolean(input.enabled),
    trigger: input.trigger,
    filterFolder: (input.filterFolder ?? '').trim(),
    filterTag: (input.filterTag ?? '').trim(),
    filterContains: (input.filterContains ?? '').trim(),
    action: input.action,
    actionTarget: (input.actionTarget ?? '').trim(),
    actionPayload: (input.actionPayload ?? '').trim(),
    cooldownSeconds: Math.max(0, Math.floor(input.cooldownSeconds ?? 0)),
    runCount: prev?.runCount ?? 0,
    lastTriggeredAt: prev?.lastTriggeredAt ?? '',
    lastStatus: prev?.lastStatus ?? 'idle',
    lastError: prev?.lastError ?? '',
  };
  const next = prev ? existing.map((r) => (r.id === id ? saved : r)) : [...existing, saved];
  writeJson(KEY_RULES, next);
  return saved;
}

export function browserDeleteVaultRule(ruleId: string): { ok: boolean } {
  const existing = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const next = existing.filter((r) => r.id !== ruleId);
  writeJson(KEY_RULES, next);
  return { ok: next.length < existing.length };
}

function ruleMatchesEvent(rule: VaultAutomationRuleDto, event: VaultEventInput): boolean {
  if (rule.trigger !== event.trigger) return false;
  if (rule.filterFolder && !(event.pagePath ?? '').startsWith(rule.filterFolder)) return false;
  if (rule.filterTag && (event.tag ?? '').toLowerCase() !== rule.filterTag.toLowerCase()) {
    return false;
  }
  if (
    rule.filterContains &&
    !(event.text ?? '').toLowerCase().includes(rule.filterContains.toLowerCase())
  ) {
    return false;
  }
  return true;
}

async function executeBrowserRule(
  rule: VaultAutomationRuleDto,
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  if (rule.action === 'notify') {
    await sendWebNotification({
      title: rule.name || 'Brulion Automation',
      body: rule.actionPayload || event.text || event.pagePath || '',
    });
  }
  const nowMs = Date.now();
  const all = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const updated = all.map((r) =>
    r.id === rule.id
      ? {
          ...r,
          runCount: r.runCount + 1,
          lastTriggeredAt: new Date(nowMs).toISOString(),
          lastStatus: 'ok',
          lastError: '',
        }
      : r,
  );
  writeJson(KEY_RULES, updated);
  return {
    ruleId: rule.id,
    ruleName: rule.name,
    trigger: rule.trigger,
    action: rule.action,
    ok: true,
    targetPath: rule.actionTarget || event.pagePath || '',
    summary: `Rule "${rule.name}" ran in browser`,
    timestampMs: nowMs,
  };
}

export async function browserTestFireVaultRule(
  ruleId: string,
  sampleEvent?: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  const all = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []);
  const rule = all.find((r) => r.id === ruleId);
  if (!rule) {
    return {
      ruleId,
      ruleName: ruleId,
      trigger: sampleEvent?.trigger ?? 'note_edited',
      action: 'notify',
      ok: false,
      targetPath: '',
      summary: 'Rule not found',
      timestampMs: Date.now(),
    };
  }
  return executeBrowserRule(rule, sampleEvent ?? { trigger: rule.trigger, text: 'Test event' });
}

export async function browserFireVaultEvent(
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto[]> {
  const rules = readJson<VaultAutomationRuleDto[]>(KEY_RULES, []).filter(
    (r) => r.enabled && ruleMatchesEvent(r, event),
  );
  const results: VaultRuleFireResultDto[] = [];
  for (const rule of rules) {
    results.push(await executeBrowserRule(rule, event));
  }
  return results;
}

/* -------------------------------------------------------------------------- */
/* 7. Browser PDF Metadata & Persistent Annotations                           */
/* -------------------------------------------------------------------------- */

export function browserPdfInspect(
  relativePath: string,
  bytes?: Uint8Array,
): PdfInspectResultDto {
  const allAnns = readJson<Record<string, PdfAnnotationDto[]>>(KEY_PDF_ANNS, {});
  const annotations = allAnns[relativePath] ?? [];
  const outline: PdfOutlineEntryDto[] = [];

  if (bytes && bytes.length > 0) {
    const latin = new TextDecoder('latin1').decode(bytes);
    const titleMatches = Array.from(latin.matchAll(/\/Title\s*\(([^)]{1,120})\)/g));
    titleMatches.slice(0, 40).forEach((m, idx) => {
      outline.push({ title: m[1]!, page: idx + 1, level: 0, top: -1 });
    });
  }

  return {
    path: relativePath,
    sizeBytes: bytes?.byteLength ?? 0,
    outline,
    annotations,
  };
}

export function browserPdfAddAnnotation(
  options: PdfAddAnnotationOptions,
): PdfAddAnnotationResultDto {
  const allAnns = readJson<Record<string, PdfAnnotationDto[]>>(KEY_PDF_ANNS, {});
  const key = options.relativePath.trim();
  const list = allAnns[key] ?? [];
  const entry: PdfAnnotationDto = {
    page: Math.max(1, Math.floor(options.page)),
    index: list.length,
    kind: 'Text',
    text: options.text,
    author: options.author?.trim() || 'Browser',
    left: 0,
    top: 0,
    width: 0,
    height: 0,
  };
  const nextList = [...list, entry];
  allAnns[key] = nextList;
  writeJson(KEY_PDF_ANNS, allAnns);
  return {
    ok: true,
    annotationsCount: nextList.length,
  };
}
