import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isTauriRuntime } from '../transports/tauri';
import { invoke } from './internal';
import { safeUnlisten } from './runtime';

// Wave 12B: ACP Coding Agents, Usage & Limits, Secret Drop & Tailscale Pairing
// ---------------------------------------------------------------------------

export const ACP_EVENT = 'brulion://acp-event';

const ACP_DESKTOP_ONLY_MSG =
  'ACP coding agents, usage scanning, secret drop, and Tailscale pairing require the native Tauri app.';

const SCRIPTED_ACP_HARNESS_ONLY_MSG =
  'Scripted ACP harness is only available when the UI flow test harness is explicitly enabled';

/**
 * Strictly opt-in scripted ACP transport interface for browser UI flow testing
 * (`docs/UI-FLOW-SPEC.md` §4.1.4, Phase F3). Unreachable in production builds and default sessions.
 */
export interface ScriptedAcpTransport {
  discoverAgents: () => Promise<AcpDiscoverResultDto>;
  manageAgents: (options: AcpAgentsManageOptions) => Promise<AcpAgentsManageDto>;
  startSession: (options: AcpSessionStartOptions) => Promise<AcpSessionStartDto>;
  sendSession: (sessionId: string, prompt: string, mode?: string) => Promise<AcpSessionSendDto>;
  setSessionOption: (
    sessionId: string,
    optionId: string,
    value: string,
  ) => Promise<AcpSessionOptionResultDto>;
  queueSession: (sessionId: string, prompt: string, steer?: boolean) => Promise<AcpQueueResultDto>;
  resumeSessionQueue: (sessionId: string) => Promise<AcpQueueResultDto>;
  respondPermission: (
    sessionId: string,
    requestId: string,
    approved: boolean,
    optionId?: string,
  ) => Promise<AcpOkDto>;
  cancelSession: (sessionId: string) => Promise<AcpOkDto>;
  stopSession: (sessionId: string) => Promise<AcpOkDto>;
  pollSession: (sessionId: string) => Promise<AcpSessionPollDto>;
  subscribeEvents: (listener: (event: AcpEventDto) => void) => Promise<() => void>;
  threadSession: (args: {
    threadId: string;
    project?: string;
    mode?: string;
    model?: string;
    sync?: boolean;
  }) => Promise<AcpThreadSessionDto>;
  threadSend: (args: AcpThreadSendArgs) => Promise<AcpThreadSendResultDto>;
  threadSetNotesAccess: (
    threadId: string,
    notesAccess: boolean,
  ) => Promise<AcpThreadNotesAccessDto>;
  threadDelegate: (args: AcpThreadDelegateArgs) => Promise<AcpThreadSendResultDto>;
}

let scriptedAcpHarness: ScriptedAcpTransport | null = null;

function isLoopbackHarnessHost(hostname: string): boolean {
  const normalized = hostname.trim().toLowerCase();
  return (
    normalized === '127.0.0.1' ||
    normalized === 'localhost' ||
    normalized === '[::1]' ||
    normalized === '::1'
  );
}

/**
 * Mirrors `flowHarness.ts::isFlowHarnessBootRequested` without introducing a circular import.
 * Strictly returns `false` on Tauri runtimes and default/production browser sessions.
 */
function isFlowHarnessOptInPresent(): boolean {
  if (isTauriRuntime() || typeof window === 'undefined') {
    return false;
  }
  const win = window as Window & {
    __BRULION_FLOW_HARNESS_BOOT__?: unknown;
    __BRULION_FLOW_HARNESS__?: { isActive?: () => boolean };
  };
  const preBoot = win.__BRULION_FLOW_HARNESS_BOOT__;
  if (preBoot === true || (typeof preBoot === 'object' && preBoot !== null)) {
    return true;
  }
  if (win.__BRULION_FLOW_HARNESS__?.isActive?.() === true) {
    return true;
  }
  const search = win.location?.search ?? '';
  const hostname = win.location?.hostname ?? '';
  if (!search || !isLoopbackHarnessHost(hostname)) {
    return false;
  }
  const raw = new URLSearchParams(search).get('flowHarness');
  return raw === '1' || raw === 'true';
}

/**
 * Registers (or clears with `null`) the opt-in scripted ACP browser harness.
 * Throws explicitly outside harness mode or inside a native Tauri runtime.
 */
export function registerScriptedAcpHarness(provider: ScriptedAcpTransport | null): void {
  if (provider === null) {
    scriptedAcpHarness = null;
    return;
  }
  if (!isFlowHarnessOptInPresent()) {
    scriptedAcpHarness = null;
    throw new Error(SCRIPTED_ACP_HARNESS_ONLY_MSG);
  }
  scriptedAcpHarness = provider;
}

/**
 * Returns the active scripted ACP harness ONLY when `!isTauriRuntime()` and flow harness opt-in
 * is explicitly present. Always returns `null` in default production boot.
 */
export function getScriptedAcpHarness(): ScriptedAcpTransport | null {
  if (!scriptedAcpHarness || !isFlowHarnessOptInPresent()) {
    return null;
  }
  return scriptedAcpHarness;
}

/** Whether the opt-in scripted ACP browser harness is currently registered and active. */
export function isScriptedAcpHarnessActive(): boolean {
  return getScriptedAcpHarness() !== null;
}

/** Whether an ACP transport is available (native Tauri runtime OR opt-in flow harness). */
export function isAcpTransportAvailable(): boolean {
  return isTauriRuntime() || isScriptedAcpHarnessActive();
}

export interface AcpOkDto {
  ok: boolean;
}

export interface AcpAgentInfoDto {
  id: string;
  name: string;
  command: string;
  args: string[];
  installed: boolean;
  resolvedPath?: string;
  protocol: string;
  note?: string;
}

export interface PersistedAcpAgentDto {
  id: string;
  name: string;
  command: string;
  args: string[];
}

export interface AcpAgentsManageOptions {
  action: 'list' | 'add' | 'remove';
  id?: string;
  name?: string;
  command?: string;
  args?: string[];
}

export interface AcpAgentsManageDto {
  agents: AcpAgentInfoDto[];
  customAgents: PersistedAcpAgentDto[];
  message?: string;
}

export interface AcpConfigChoiceDto {
  value: string;
  name: string;
  description?: string;
  group?: string;
}

export interface AcpConfigOptionDto {
  id: string;
  name: string;
  description?: string;
  category?: string;
  boolean: boolean;
  currentValue: unknown;
  choices: AcpConfigChoiceDto[];
  via: string;
}

export interface AcpSlashCommandDto {
  name: string;
  description?: string;
  hint?: string;
}

export interface AcpSessionUsageDto {
  used: number;
  size: number;
  cost?: number;
  currency?: string;
}

export interface AcpSessionInfoDto {
  title?: string;
  options: AcpConfigOptionDto[];
  commands: AcpSlashCommandDto[];
  usage?: AcpSessionUsageDto;
}

export interface AcpSessionOptionResultDto {
  ok: boolean;
  sessionInfo?: AcpSessionInfoDto;
}

export interface AcpQueueResultDto {
  ok: boolean;
  queuedPrompts: string[];
  queueHeld: boolean;
  status: string;
}

export interface AcpActiveSessionSummaryDto {
  sessionId: string;
  agentId: string;
  agentName: string;
  workingDir: string;
  status: string;
}

export interface AcpDiscoverResultDto {
  agents: AcpAgentInfoDto[];
  activeSession?: AcpActiveSessionSummaryDto;
}

export interface AcpCapabilitiesDto {
  agentName: string;
  agentVersion: string;
  images: boolean;
  embeddedContext: boolean;
  resumes: boolean;
  protocolVersion: number;
}

export interface AcpSessionStartOptions {
  agentId: string;
  workingDir: string;
  customCommand?: string;
  customArgs?: string[];
  targetDeviceId?: string;
  notesAccess?: boolean;
  resumeSessionId?: string;
  project?: string;
  branch?: string;
}

export interface AcpSessionStartDto {
  sessionId: string;
  agentId: string;
  workingDir: string;
  capabilities: AcpCapabilitiesDto;
  status: string;
  notesAccess?: boolean;
  targetDeviceId?: string;
  targetDeviceName?: string;
}

export interface AcpSessionSendDto {
  ok: boolean;
  turnId: string;
}

export interface AcpPermissionOptionDto {
  id: string;
  name: string;
  kind: string;
}

export interface AcpDiffDto {
  path: string;
  oldText: string;
  newText: string;
}

export interface AcpApprovalRequestDto {
  requestId: string;
  title: string;
  kind: string;
  details: string;
  plan: string;
  options: AcpPermissionOptionDto[];
  diffs: AcpDiffDto[];
}

export interface AcpMessageDto {
  id: string;
  role: 'user' | 'assistant' | 'system' | string;
  text: string;
  thoughts?: string;
  status?: string;
  turnId?: string;
  timestampMs: number;
}

export interface AcpToolCallDto {
  id?: string;
  title: string;
  kind: string;
  status: string;
  output?: string;
  diff?: AcpDiffDto;
  paths?: string[];
  background?: boolean;
}

export interface AcpPlanEntryDto {
  content: string;
  status: string;
  priority?: string;
}

export interface AcpActivityDto {
  status?: string;
  tools: AcpToolCallDto[];
  plan: AcpPlanEntryDto[];
}

export type AcpEventKind =
  | 'delta'
  | 'toolApproval'
  | 'sessionInfo'
  | 'activity'
  | 'status'
  | 'done'
  | 'error';

export interface AcpEventDto {
  sessionId: string;
  kind: AcpEventKind | string;
  turnId?: string;
  text?: string;
  delta?: string;
  thoughts?: string;
  status?: string;
  message?: string;
  stopReason?: string;
  error?: string;
  approval?: AcpApprovalRequestDto;
  sessionInfo?: AcpSessionInfoDto;
  activity?: AcpActivityDto;
  timestampMs: number;
}

export interface AcpSessionPollDto {
  sessionId: string;
  acpSessionId?: string;
  agentId: string;
  agentName: string;
  workingDir: string;
  status: string;
  notesAccess?: boolean;
  capabilities: AcpCapabilitiesDto;
  messages: AcpMessageDto[];
  pendingApprovals: AcpApprovalRequestDto[];
  events: AcpEventDto[];
  sessionInfo?: AcpSessionInfoDto;
  activity?: AcpActivityDto;
  queuedPrompts?: string[];
  queueHeld?: boolean;
  error?: string;
}

export interface AgentUsageModelDto {
  model: string;
  normalizedModel: string;
  provider: string;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  reasoningTokens: number;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
  costKnown: boolean;
}

export interface AgentUsageProviderDto {
  provider: string;
  found: boolean;
  files: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
}

export interface AgentUsageDayDto {
  date: string;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
}

export interface AgentUsageSummaryDto {
  days: number;
  pricesAsOf: string;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  reasoningTokens: number;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
  costKnown: boolean;
  providers: AgentUsageProviderDto[];
  models: AgentUsageModelDto[];
  daily: AgentUsageDayDto[];
}

export interface AgentLimitWindowDto {
  id: string;
  label: string;
  kind: string;
  usedPercent: number;
  level: 'normal' | 'warning' | 'danger' | string;
  resetsAt?: string;
  resetsAtMs?: number;
}

export interface AgentLimitAccountDto {
  provider: string;
  accountLabel: string;
  plan: string;
  signedIn: boolean;
  status: string;
  windows: AgentLimitWindowDto[];
}

export interface AgentLimitsStatusDto {
  accounts: AgentLimitAccountDto[];
}

export interface SecretDropCreateOptions {
  owner: string;
  label: string;
  secretValue: string;
  lifetimeSeconds?: number;
}

export interface SecretDropInfoDto {
  id: string;
  owner: string;
  label: string;
  filePath: string;
  createdAtMs: number;
  expiresAtMs: number;
  maskedPreview: string;
}

export type SecretDropAction = 'list' | 'discard' | 'discardAll';

export interface SecretDropListDto {
  drops: SecretDropInfoDto[];
  discardedCount: number;
}

export interface TailscalePeerDto {
  dnsName: string;
  hostName: string;
  os: string;
  online: boolean;
  isOwnDevice: boolean;
}

export interface TailscaleStatusDto {
  available: boolean;
  running: boolean;
  backendState: string;
  dnsName: string;
  hostName: string;
  ipv4?: string;
  login: string;
  displayName: string;
  tailnet: string;
  peers: TailscalePeerDto[];
  error?: string;
}

export interface AcpPairedDeviceDto {
  id: string;
  name: string;
  host: string;
  url: string;
  hasToken: boolean;
  tailnetTrusted: boolean;
  trustReason: string;
  deviceKind: string;
  scopes: string[];
  agents: string[];
  pairedAt: string;
}

export interface AcpInspectedOfferDto {
  valid: boolean;
  url: string;
  host: string;
  displayName: string;
  isTailnetHost: boolean;
  askWhois: boolean;
  serveHeader: boolean;
  trusted: boolean;
  trustReason: string;
  hasPairingCode: boolean;
  hasToken: boolean;
  agents: string[];
  error?: string;
}

export interface AcpNotebookOfferDto {
  url: string;
  host: string;
  agents: string[];
}

export type AcpDevicesAction = 'status' | 'pair' | 'remove' | 'inspectOffer';

export interface AcpDevicesManageOptions {
  action: AcpDevicesAction;
  offerOrUrl?: string;
  deviceId?: string;
  name?: string;
}

export interface AcpDevicesManageDto {
  ok: boolean;
  action: string;
  tailscale: TailscaleStatusDto;
  devices: AcpPairedDeviceDto[];
  notebookOffers: AcpNotebookOfferDto[];
  inspectedOffer?: AcpInspectedOfferDto;
  message?: string;
}

export const DEFAULT_ACP_DISCOVER_RESULT: AcpDiscoverResultDto = {
  agents: [],
};

export const DEFAULT_AGENT_USAGE_SUMMARY: AgentUsageSummaryDto = {
  days: 30,
  pricesAsOf: '',
  inputTokens: 0,
  outputTokens: 0,
  cachedTokens: 0,
  cacheReadTokens: 0,
  cacheWriteTokens: 0,
  reasoningTokens: 0,
  totalTokens: 0,
  requests: 0,
  estimatedCostUsd: 0,
  costKnown: true,
  providers: [],
  models: [],
  daily: [],
};

export const DEFAULT_AGENT_LIMITS_STATUS: AgentLimitsStatusDto = {
  accounts: [],
};

export const DEFAULT_TAILSCALE_STATUS: TailscaleStatusDto = {
  available: false,
  running: false,
  backendState: 'Offline',
  dnsName: '',
  hostName: '',
  login: '',
  displayName: '',
  tailnet: '',
  peers: [],
};

export const DEFAULT_ACP_DEVICES_MANAGE: AcpDevicesManageDto = {
  ok: false,
  action: 'status',
  tailscale: DEFAULT_TAILSCALE_STATUS,
  devices: [],
  notebookOffers: [],
};

function normalizeAcpCapabilities(
  raw: Partial<AcpCapabilitiesDto> | null | undefined,
  fallbackName = '',
): AcpCapabilitiesDto {
  return {
    agentName: typeof raw?.agentName === 'string' ? raw.agentName : fallbackName,
    agentVersion: typeof raw?.agentVersion === 'string' ? raw.agentVersion : '',
    images: Boolean(raw?.images),
    embeddedContext: Boolean(raw?.embeddedContext),
    resumes: Boolean(raw?.resumes),
    protocolVersion: typeof raw?.protocolVersion === 'number' ? raw.protocolVersion : 1,
  };
}

function normalizeTailscaleStatus(
  raw: Partial<TailscaleStatusDto> | null | undefined,
): TailscaleStatusDto {
  return {
    available: Boolean(raw?.available),
    running: Boolean(raw?.running),
    backendState: typeof raw?.backendState === 'string' ? raw.backendState : 'Offline',
    dnsName: typeof raw?.dnsName === 'string' ? raw.dnsName : '',
    hostName: typeof raw?.hostName === 'string' ? raw.hostName : '',
    ...(typeof raw?.ipv4 === 'string' && raw.ipv4.length > 0 ? { ipv4: raw.ipv4 } : {}),
    login: typeof raw?.login === 'string' ? raw.login : '',
    displayName: typeof raw?.displayName === 'string' ? raw.displayName : '',
    tailnet: typeof raw?.tailnet === 'string' ? raw.tailnet : '',
    peers: Array.isArray(raw?.peers) ? raw.peers : [],
    ...(typeof raw?.error === 'string' && raw.error.length > 0 ? { error: raw.error } : {}),
  };
}

function normalizeAcpAgents(raw: unknown): AcpAgentInfoDto[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((a): a is AcpAgentInfoDto => Boolean(a && typeof a.id === 'string'))
    .map((a) => ({
      id: a.id,
      name: typeof a.name === 'string' ? a.name : a.id,
      command: typeof a.command === 'string' ? a.command : a.id,
      args: Array.isArray(a.args)
        ? a.args.filter((arg): arg is string => typeof arg === 'string')
        : [],
      installed: Boolean(a.installed),
      ...(typeof a.resolvedPath === 'string' && a.resolvedPath.length > 0
        ? { resolvedPath: a.resolvedPath }
        : {}),
      protocol: typeof a.protocol === 'string' ? a.protocol : 'acp',
      ...(typeof a.note === 'string' && a.note.length > 0 ? { note: a.note } : {}),
    }));
}

function normalizePersistedAcpAgents(raw: unknown): PersistedAcpAgentDto[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((a): a is PersistedAcpAgentDto => Boolean(a && typeof a.id === 'string'))
    .map((a) => ({
      id: a.id,
      name: typeof a.name === 'string' ? a.name : a.id,
      command: typeof a.command === 'string' ? a.command : '',
      args: Array.isArray(a.args)
        ? a.args.filter((arg): arg is string => typeof arg === 'string')
        : [],
    }));
}

function normalizeAcpQueueResult(raw: Partial<AcpQueueResultDto> | null | undefined): AcpQueueResultDto {
  return {
    ok: Boolean(raw?.ok),
    queuedPrompts: Array.isArray(raw?.queuedPrompts)
      ? raw.queuedPrompts.filter((p): p is string => typeof p === 'string')
      : [],
    queueHeld: Boolean(raw?.queueHeld),
    status: typeof raw?.status === 'string' ? raw.status : 'stopped',
  };
}

export async function acpDiscoverAgents(): Promise<AcpDiscoverResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.discoverAgents();
  }
  if (!isTauriRuntime()) {
    return { agents: [] };
  }
  try {
    const res = await invoke<Partial<AcpDiscoverResultDto>>('acp_discover_agents', {});
    return {
      agents: normalizeAcpAgents(res?.agents),
      ...(res?.activeSession && typeof res.activeSession.sessionId === 'string'
        ? { activeSession: res.activeSession }
        : {}),
    };
  } catch {
    return { agents: [] };
  }
}

export async function acpAgentsManage(
  options: AcpAgentsManageOptions,
): Promise<AcpAgentsManageDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.manageAgents(options);
  }
  if (!isTauriRuntime()) {
    return { agents: [], customAgents: [] };
  }
  const args: Record<string, unknown> = { action: options.action };
  if (typeof options.id === 'string' && options.id.trim().length > 0) {
    args.id = options.id.trim();
  }
  if (typeof options.name === 'string' && options.name.trim().length > 0) {
    args.name = options.name.trim();
  }
  if (typeof options.command === 'string' && options.command.trim().length > 0) {
    args.command = options.command.trim();
  }
  if (Array.isArray(options.args)) {
    args.args = options.args;
  }
  const res = await invoke<Partial<AcpAgentsManageDto>>('acp_agents_manage', args);
  return {
    agents: normalizeAcpAgents(res?.agents),
    customAgents: normalizePersistedAcpAgents(res?.customAgents),
    ...(typeof res?.message === 'string' && res.message.length > 0
      ? { message: res.message }
      : {}),
  };
}

export async function acpSessionStart(
  options: AcpSessionStartOptions,
): Promise<AcpSessionStartDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.startSession(options);
  }
  if (!isTauriRuntime()) {
    throw new Error(ACP_DESKTOP_ONLY_MSG);
  }
  const args: Record<string, unknown> = {
    agentId: options.agentId,
    workingDir: options.workingDir,
  };
  if (typeof options.customCommand === 'string' && options.customCommand.trim().length > 0) {
    args.customCommand = options.customCommand.trim();
  }
  if (Array.isArray(options.customArgs) && options.customArgs.length > 0) {
    args.customArgs = options.customArgs;
  }
  if (typeof options.targetDeviceId === 'string' && options.targetDeviceId.trim().length > 0) {
    args.targetDeviceId = options.targetDeviceId.trim();
  }
  if (typeof options.notesAccess === 'boolean') {
    args.notesAccess = options.notesAccess;
  }
  if (typeof options.resumeSessionId === 'string' && options.resumeSessionId.trim().length > 0) {
    args.resumeSessionId = options.resumeSessionId.trim();
  }
  if (typeof options.project === 'string' && options.project.trim().length > 0) {
    args.project = options.project.trim();
  }
  if (typeof options.branch === 'string' && options.branch.trim().length > 0) {
    args.branch = options.branch.trim();
  }
  const res = await invoke<Partial<AcpSessionStartDto>>('acp_session_start', args);
  return {
    sessionId: typeof res?.sessionId === 'string' ? res.sessionId : '',
    agentId: typeof res?.agentId === 'string' ? res.agentId : options.agentId,
    workingDir: typeof res?.workingDir === 'string' ? res.workingDir : options.workingDir,
    capabilities: normalizeAcpCapabilities(res?.capabilities, options.agentId),
    status: typeof res?.status === 'string' ? res.status : 'starting',
    ...(typeof res?.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
    ...(typeof res?.targetDeviceId === 'string' && res.targetDeviceId.length > 0
      ? { targetDeviceId: res.targetDeviceId }
      : {}),
    ...(typeof res?.targetDeviceName === 'string' && res.targetDeviceName.length > 0
      ? { targetDeviceName: res.targetDeviceName }
      : {}),
  };
}

export async function acpSessionSend(
  sessionId: string,
  prompt: string,
  mode?: string,
): Promise<AcpSessionSendDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.sendSession(sessionId, prompt, mode);
  }
  if (!isTauriRuntime()) {
    throw new Error(ACP_DESKTOP_ONLY_MSG);
  }
  const args: Record<string, unknown> = { sessionId, prompt };
  if (typeof mode === 'string' && mode.trim().length > 0) {
    args.mode = mode.trim();
  }
  const res = await invoke<Partial<AcpSessionSendDto>>('acp_session_send', args);
  return {
    ok: Boolean(res?.ok),
    turnId: typeof res?.turnId === 'string' ? res.turnId : '',
  };
}

export async function acpSessionSetOption(
  sessionId: string,
  optionId: string,
  value: string,
): Promise<AcpSessionOptionResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.setSessionOption(sessionId, optionId, value);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AcpSessionOptionResultDto>>('acp_session_set_option', {
    sessionId,
    optionId,
    value,
  });
  return {
    ok: Boolean(res?.ok),
    ...(res?.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
  };
}

export async function acpSessionQueue(
  sessionId: string,
  prompt: string,
  steer?: boolean,
): Promise<AcpQueueResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.queueSession(sessionId, prompt, steer);
  }
  if (!isTauriRuntime()) {
    return { ok: false, queuedPrompts: [], queueHeld: false, status: 'stopped' };
  }
  const res = await invoke<Partial<AcpQueueResultDto>>('acp_session_queue', {
    sessionId,
    prompt,
    ...(typeof steer === 'boolean' ? { steer } : {}),
  });
  return normalizeAcpQueueResult(res);
}

export async function acpSessionResumeQueue(sessionId: string): Promise<AcpQueueResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.resumeSessionQueue(sessionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false, queuedPrompts: [], queueHeld: false, status: 'stopped' };
  }
  const res = await invoke<Partial<AcpQueueResultDto>>('acp_session_resume_queue', {
    sessionId,
  });
  return normalizeAcpQueueResult(res);
}

export async function acpSessionRespondPermission(
  sessionId: string,
  requestId: string,
  approved: boolean,
  optionId?: string,
): Promise<AcpOkDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.respondPermission(sessionId, requestId, approved, optionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const args: Record<string, unknown> = { sessionId, requestId, approved };
  if (typeof optionId === 'string' && optionId.trim().length > 0) {
    args.optionId = optionId.trim();
  }
  const res = await invoke<Partial<AcpOkDto>>('acp_session_respond_permission', args);
  return { ok: Boolean(res?.ok) };
}

export async function acpSessionCancel(sessionId: string): Promise<AcpOkDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.cancelSession(sessionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AcpOkDto>>('acp_session_cancel', { sessionId });
  return { ok: Boolean(res?.ok) };
}

export async function acpSessionStop(sessionId: string): Promise<AcpOkDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.stopSession(sessionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AcpOkDto>>('acp_session_stop', { sessionId });
  return { ok: Boolean(res?.ok) };
}

export async function acpSessionPoll(sessionId: string): Promise<AcpSessionPollDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.pollSession(sessionId);
  }
  if (!isTauriRuntime()) {
    return {
      sessionId,
      agentId: '',
      agentName: '',
      workingDir: '',
      status: 'stopped',
      capabilities: normalizeAcpCapabilities(undefined),
      messages: [],
      pendingApprovals: [],
      events: [],
    };
  }
  const res = await invoke<Partial<AcpSessionPollDto>>('acp_session_poll', { sessionId });
  return {
    sessionId: typeof res?.sessionId === 'string' ? res.sessionId : sessionId,
    ...(typeof res?.acpSessionId === 'string' && res.acpSessionId.length > 0
      ? { acpSessionId: res.acpSessionId }
      : {}),
    agentId: typeof res?.agentId === 'string' ? res.agentId : '',
    agentName: typeof res?.agentName === 'string' ? res.agentName : '',
    workingDir: typeof res?.workingDir === 'string' ? res.workingDir : '',
    status: typeof res?.status === 'string' ? res.status : 'stopped',
    ...(typeof res?.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
    capabilities: normalizeAcpCapabilities(res?.capabilities),
    messages: Array.isArray(res?.messages) ? res.messages : [],
    pendingApprovals: Array.isArray(res?.pendingApprovals) ? res.pendingApprovals : [],
    events: Array.isArray(res?.events) ? res.events : [],
    ...(res?.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
    ...(res?.activity ? { activity: res.activity } : {}),
    ...(Array.isArray(res?.queuedPrompts)
      ? {
          queuedPrompts: res.queuedPrompts.filter((p): p is string => typeof p === 'string'),
        }
      : {}),
    ...(typeof res?.queueHeld === 'boolean' ? { queueHeld: res.queueHeld } : {}),
    ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
  };
}

export async function subscribeAcpEvents(
  listener: (event: AcpEventDto) => void,
): Promise<() => void> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.subscribeEvents(listener);
  }
  if (!isTauriRuntime()) {
    return () => {};
  }
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  try {
    unlisten = await listen<AcpEventDto>(ACP_EVENT, (ev) => {
      if (!disposed && ev.payload && typeof ev.payload.sessionId === 'string') {
        listener(ev.payload);
      }
    });
  } catch {
    return () => {};
  }
  return () => {
    disposed = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export async function agentUsageSummary(days?: number): Promise<AgentUsageSummaryDto> {
  const fallbackDays = typeof days === 'number' && days > 0 ? Math.floor(days) : 30;
  if (!isTauriRuntime()) {
    return { ...DEFAULT_AGENT_USAGE_SUMMARY, days: fallbackDays };
  }
  try {
    const args: { days?: number } = {};
    if (typeof days === 'number' && days > 0) {
      args.days = Math.floor(days);
    }
    const res = await invoke<Partial<AgentUsageSummaryDto>>('agent_usage_summary', args);
    return {
      days: typeof res?.days === 'number' ? res.days : fallbackDays,
      pricesAsOf: typeof res?.pricesAsOf === 'string' ? res.pricesAsOf : '',
      inputTokens: typeof res?.inputTokens === 'number' ? res.inputTokens : 0,
      outputTokens: typeof res?.outputTokens === 'number' ? res.outputTokens : 0,
      cachedTokens: typeof res?.cachedTokens === 'number' ? res.cachedTokens : 0,
      cacheReadTokens: typeof res?.cacheReadTokens === 'number' ? res.cacheReadTokens : 0,
      cacheWriteTokens: typeof res?.cacheWriteTokens === 'number' ? res.cacheWriteTokens : 0,
      reasoningTokens: typeof res?.reasoningTokens === 'number' ? res.reasoningTokens : 0,
      totalTokens: typeof res?.totalTokens === 'number' ? res.totalTokens : 0,
      requests: typeof res?.requests === 'number' ? res.requests : 0,
      estimatedCostUsd: typeof res?.estimatedCostUsd === 'number' ? res.estimatedCostUsd : 0,
      costKnown: res?.costKnown !== false,
      providers: Array.isArray(res?.providers) ? res.providers : [],
      models: Array.isArray(res?.models) ? res.models : [],
      daily: Array.isArray(res?.daily) ? res.daily : [],
    };
  } catch {
    return { ...DEFAULT_AGENT_USAGE_SUMMARY, days: fallbackDays };
  }
}

export async function agentLimitsStatus(): Promise<AgentLimitsStatusDto> {
  if (!isTauriRuntime()) {
    return { accounts: [] };
  }
  try {
    const res = await invoke<Partial<AgentLimitsStatusDto>>('agent_limits_status', {});
    return {
      accounts: Array.isArray(res?.accounts) ? res.accounts : [],
    };
  } catch {
    return { accounts: [] };
  }
}

export async function secretDropCreate(
  options: SecretDropCreateOptions,
): Promise<SecretDropInfoDto> {
  if (!isTauriRuntime()) {
    throw new Error(ACP_DESKTOP_ONLY_MSG);
  }
  const args: Record<string, unknown> = {
    owner: options.owner,
    label: options.label,
    secretValue: options.secretValue,
  };
  if (typeof options.lifetimeSeconds === 'number' && options.lifetimeSeconds > 0) {
    args.lifetimeSeconds = Math.floor(options.lifetimeSeconds);
  }
  const res = await invoke<Partial<SecretDropInfoDto>>('secret_drop_create', args);
  return {
    id: typeof res?.id === 'string' ? res.id : '',
    owner: typeof res?.owner === 'string' ? res.owner : options.owner,
    label: typeof res?.label === 'string' ? res.label : options.label,
    filePath: typeof res?.filePath === 'string' ? res.filePath : '',
    createdAtMs: typeof res?.createdAtMs === 'number' ? res.createdAtMs : 0,
    expiresAtMs: typeof res?.expiresAtMs === 'number' ? res.expiresAtMs : 0,
    maskedPreview: typeof res?.maskedPreview === 'string' ? res.maskedPreview : '••••••',
  };
}

export async function secretDropListOrDiscard(
  action: SecretDropAction,
  owner?: string,
): Promise<SecretDropListDto> {
  if (!isTauriRuntime()) {
    return { drops: [], discardedCount: 0 };
  }
  const args: Record<string, unknown> = { action };
  if (typeof owner === 'string' && owner.trim().length > 0) {
    args.owner = owner.trim();
  }
  const res = await invoke<Partial<SecretDropListDto>>('secret_drop_list_or_discard', args);
  return {
    drops: Array.isArray(res?.drops) ? res.drops : [],
    discardedCount: typeof res?.discardedCount === 'number' ? res.discardedCount : 0,
  };
}

export async function acpDevicesManage(
  options: AcpDevicesManageOptions,
): Promise<AcpDevicesManageDto> {
  if (!isTauriRuntime()) {
    return {
      ...DEFAULT_ACP_DEVICES_MANAGE,
      action: options.action,
      tailscale: { ...DEFAULT_TAILSCALE_STATUS },
      devices: [],
      notebookOffers: [],
    };
  }
  const args: Record<string, unknown> = { action: options.action };
  if (typeof options.offerOrUrl === 'string' && options.offerOrUrl.trim().length > 0) {
    args.offerOrUrl = options.offerOrUrl.trim();
  }
  if (typeof options.deviceId === 'string' && options.deviceId.trim().length > 0) {
    args.deviceId = options.deviceId.trim();
  }
  if (typeof options.name === 'string' && options.name.trim().length > 0) {
    args.name = options.name.trim();
  }
  const res = await invoke<Partial<AcpDevicesManageDto>>('acp_devices_manage', args);
  return {
    ok: Boolean(res?.ok),
    action: typeof res?.action === 'string' ? res.action : options.action,
    tailscale: normalizeTailscaleStatus(res?.tailscale),
    devices: Array.isArray(res?.devices) ? res.devices : [],
    notebookOffers: Array.isArray(res?.notebookOffers) ? res.notebookOffers : [],
    ...(res?.inspectedOffer && typeof res.inspectedOffer === 'object'
      ? { inspectedOffer: res.inspectedOffer }
      : {}),
    ...(typeof res?.message === 'string' && res.message.length > 0
      ? { message: res.message }
      : {}),
  };
}

export interface AcpShareClientDto {
  id: string;
  name: string;
  lastUsed: string;
  scopes: string[];
}

export interface AcpShareStatusDto {
  running: boolean;
  state: 'stopped' | 'running' | 'error' | string;
  port: number;
  lanUrl: string;
  tailscaleUrl?: string;
  tailscaleAvailable: boolean;
  useTailscale: boolean;
  trustTailnet: boolean;
  cliAvailable: boolean;
  pairingCode?: string;
  pairingUri?: string;
  pairingExpiresAtMs?: number;
  pairingQrSvg?: string;
  pairedClients: AcpShareClientDto[];
  error?: string;
}

export const DEFAULT_ACP_SHARE_STATUS: AcpShareStatusDto = {
  running: false,
  state: 'stopped',
  port: 8790,
  lanUrl: 'http://127.0.0.1:8790',
  tailscaleAvailable: false,
  useTailscale: false,
  trustTailnet: true,
  cliAvailable: false,
  pairedClients: [],
};

function normalizeAcpShareStatus(
  raw: Partial<AcpShareStatusDto> | null | undefined,
): AcpShareStatusDto {
  if (!raw) {
    return { ...DEFAULT_ACP_SHARE_STATUS, pairedClients: [] };
  }
  return {
    ...DEFAULT_ACP_SHARE_STATUS,
    ...raw,
    pairedClients: Array.isArray(raw.pairedClients) ? raw.pairedClients : [],
  };
}

export async function acpShareStatus(options?: {
  probeTailscale?: boolean;
}): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  try {
    const res =
      typeof options?.probeTailscale === 'boolean'
        ? await invoke<Partial<AcpShareStatusDto>>('acp_share_status', {
            probeTailscale: options.probeTailscale,
          })
        : await invoke<Partial<AcpShareStatusDto>>('acp_share_status');
    return normalizeAcpShareStatus(res);
  } catch {
    return { ...DEFAULT_ACP_SHARE_STATUS };
  }
}

export async function acpShareConfigure(options: {
  port?: number;
  useTailscale?: boolean;
  trustTailnet?: boolean;
}): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_configure', {
    ...(typeof options.port === 'number' ? { port: options.port } : {}),
    ...(typeof options.useTailscale === 'boolean' ? { useTailscale: options.useTailscale } : {}),
    ...(typeof options.trustTailnet === 'boolean' ? { trustTailnet: options.trustTailnet } : {}),
  });
  return normalizeAcpShareStatus(res);
}

export async function acpShareStart(options?: {
  port?: number;
  useTailscale?: boolean;
  trustTailnet?: boolean;
}): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_start', {
    ...(typeof options?.port === 'number' ? { port: options.port } : {}),
    ...(typeof options?.useTailscale === 'boolean' ? { useTailscale: options.useTailscale } : {}),
    ...(typeof options?.trustTailnet === 'boolean' ? { trustTailnet: options.trustTailnet } : {}),
  });
  return normalizeAcpShareStatus(res);
}

export async function acpShareStop(): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_stop');
  return normalizeAcpShareStatus(res);
}

export async function acpShareCreatePairingCode(): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_create_pairing_code');
  return normalizeAcpShareStatus(res);
}

export async function acpShareRevokeDevice(deviceId: string): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_revoke_device', { deviceId });
  return normalizeAcpShareStatus(res);
}

export async function acpShareUpdateScopes(
  deviceId: string,
  scopes: string[],
): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_update_scopes', {
    deviceId,
    scopes,
  });
  return normalizeAcpShareStatus(res);
}

export interface AcpThreadSessionDto {
  linked: boolean;
  sessionId?: string;
  path?: string;
  threadId?: string;
  agentId?: string;
  agentName?: string;
  status?: string;
  notesAccess?: boolean;
  workingDir?: string;
  worktreePath?: string;
  branch?: string;
  acpSessionId?: string;
  streamingText?: string;
  streamingThoughts?: string;
  pendingApprovals: AcpApprovalRequestDto[];
  sessionInfo?: AcpSessionInfoDto;
  activity?: AcpActivityDto;
  queuedPrompts?: string[];
  queueHeld?: boolean;
  error?: string;
}

export interface AcpThreadSendResultDto {
  routed: boolean;
  sessionId?: string;
  path?: string;
  threadId?: string;
  agentId?: string;
  agentName?: string;
  status?: string;
  notesAccess?: boolean;
  workingDir?: string;
  worktreePath?: string;
  branch?: string;
  envMode?: string;
  acpSessionId?: string;
  queued?: boolean;
  queuedPrompts?: string[];
  sessionInfo?: AcpSessionInfoDto;
  needsAcpSetup?: boolean;
  setupReason?: string;
  /**
   * The agent runs on a paired computer, which may not have the message yet: `acpMessageDelivery`
   * tells what became of it.
   */
  deliveryId?: string;
}

/** What became of a message for an agent of a paired computer. */
export interface AcpDeliveryDto {
  /** It was not sent, and is in its thread no more: it belongs into its field again. */
  givenBack: boolean;
  /** Why, in the user's language; not `givenBack`: it was not sent, and its thread keeps it. */
  reason?: string;
  /** Of several messages given back, the one with the smaller number was written first. */
  order: number;
}

export interface AcpThreadSendArgs {
  threadId?: string;
  prompt: string;
  project?: string;
  mode?: string;
  model?: string;
  agentId?: string;
  notesAccess?: boolean;
  envMode?: string;
  baseBranch?: string;
  targetDeviceId?: string;
  deliveryMode?: 'send' | 'queue' | 'steer';
  autoStart?: boolean;
  sessionOptions?: Record<string, string>;
}

export interface AcpThreadNotesAccessDto {
  ok: boolean;
  threadId: string;
  notesAccess: boolean;
  sessionId?: string;
  restarted: boolean;
}

export interface AcpThreadDelegateArgs {
  parentThreadId: string;
  fromMessageId?: string;
  targetAgentId: string;
  prompt: string;
  notesAccess?: boolean;
  envMode?: 'same' | 'worktree';
  baseBranch?: string;
  targetDeviceId?: string;
}
