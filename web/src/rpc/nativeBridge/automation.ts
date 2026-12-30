import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { loadBrowserParity } from '../browserClient';
import { isTauriRuntime } from '../transports/tauri';
import { isWasmRuntime } from '../transports/wasm';
import { invokeTyped, extractNativeErrorMessage } from './internal';
import { safeUnlisten } from './runtime';

// Wave 11B: Scheduled AI Conversations & Webhook Automation DTOs
export type ScheduleCadenceKind = 'daily' | 'weekly' | 'monthly' | 'interval';

export type AutomationTargetMode = 'journal' | 'page';

export const DEFAULT_WEBHOOK_PORT = 39481;

export interface AutomationOkDto {
  ok: boolean;
}

export interface ScheduleRuleDto {
  id: string;
  name: string;
  enabled: boolean;
  prompt: string;
  kind: ScheduleCadenceKind;
  hour: number;
  minute: number;
  weekday: number;
  dayOfMonth: number;
  intervalMinutes: number;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
  nextRunAt: string;
  isDue: boolean;
  lastRunAt: string;
  lastStatus: string;
  lastError: string;
}

export interface ScheduleListDto {
  rules: ScheduleRuleDto[];
  dueCount: number;
}

export interface ScheduleRuleInput {
  id?: string;
  name: string;
  enabled: boolean;
  prompt: string;
  kind: ScheduleCadenceKind;
  hour: number;
  minute: number;
  weekday: number;
  dayOfMonth: number;
  intervalMinutes: number;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
}

export interface ScheduleRunResultDto {
  ok: boolean;
  outputPagePath: string;
  replyPreview: string;
  message: string;
}

export interface ScheduleDueResultDto {
  dueIds: string[];
  rules: ScheduleRuleDto[];
}

export interface WebhookRuleDto {
  id: string;
  name: string;
  enabled: boolean;
  maskedToken: string;
  endpointPreview: string;
  prompt: string;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
  minIntervalSeconds: number;
  lastTriggeredAt: string;
  triggerCount: number;
  lastStatus: string;
}

export interface WebhookListDto {
  listenerEnabled: boolean;
  listenerRunning: boolean;
  listenPort: number;
  baseUrl: string;
  hooks: WebhookRuleDto[];
}

export interface WebhookRuleInput {
  id?: string;
  name: string;
  enabled: boolean;
  prompt: string;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
  minIntervalSeconds: number;
  rotateToken?: boolean;
}

export interface WebhookSaveResultDto {
  rule: WebhookRuleDto;
  createdToken?: string;
  endpointUrl?: string;
}

export interface WebhookTriggerResultDto {
  ok: boolean;
  statusCode: number;
  outputPagePath: string;
  bodyKind: string;
  preview: string;
  message: string;
}

export const DEFAULT_SCHEDULE_LIST: ScheduleListDto = {
  rules: [],
  dueCount: 0,
};

export const DEFAULT_WEBHOOK_LIST: WebhookListDto = {
  listenerEnabled: false,
  listenerRunning: false,
  listenPort: DEFAULT_WEBHOOK_PORT,
  baseUrl: `http://127.0.0.1:${DEFAULT_WEBHOOK_PORT}`,
  hooks: [],
};

// ---------------------------------------------------------------------------
// Wave 11B: Scheduled AI Conversations & Webhook Automation bridges
// ---------------------------------------------------------------------------

function isScheduleCadenceKind(value: unknown): value is ScheduleCadenceKind {
  return value === 'daily' || value === 'weekly' || value === 'monthly' || value === 'interval';
}

function isAutomationTargetMode(value: unknown): value is AutomationTargetMode {
  return value === 'journal' || value === 'page';
}

function normalizeScheduleRule(raw: Partial<ScheduleRuleDto> | null | undefined): ScheduleRuleDto {
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    name: typeof raw?.name === 'string' ? raw.name : '',
    enabled: raw?.enabled !== false,
    prompt: typeof raw?.prompt === 'string' ? raw.prompt : '',
    kind: isScheduleCadenceKind(raw?.kind) ? raw.kind : 'daily',
    hour: typeof raw?.hour === 'number' ? raw.hour : 9,
    minute: typeof raw?.minute === 'number' ? raw.minute : 0,
    weekday: typeof raw?.weekday === 'number' ? raw.weekday : 1,
    dayOfMonth: typeof raw?.dayOfMonth === 'number' ? raw.dayOfMonth : 1,
    intervalMinutes: typeof raw?.intervalMinutes === 'number' ? raw.intervalMinutes : 60,
    targetMode: isAutomationTargetMode(raw?.targetMode) ? raw.targetMode : 'journal',
    targetPageTitle: typeof raw?.targetPageTitle === 'string' ? raw.targetPageTitle : '',
    nextRunAt: typeof raw?.nextRunAt === 'string' ? raw.nextRunAt : '',
    isDue: Boolean(raw?.isDue),
    lastRunAt: typeof raw?.lastRunAt === 'string' ? raw.lastRunAt : '',
    lastStatus: typeof raw?.lastStatus === 'string' ? raw.lastStatus : '',
    lastError: typeof raw?.lastError === 'string' ? raw.lastError : '',
  };
}

function normalizeWebhookRule(
  raw: Partial<WebhookRuleDto> | null | undefined,
  port: number,
): WebhookRuleDto {
  const maskedToken = typeof raw?.maskedToken === 'string' ? raw.maskedToken : '…';
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    name: typeof raw?.name === 'string' ? raw.name : '',
    enabled: raw?.enabled !== false,
    maskedToken,
    endpointPreview:
      typeof raw?.endpointPreview === 'string' && raw.endpointPreview.length > 0
        ? raw.endpointPreview
        : `http://127.0.0.1:${port}/hooks/${maskedToken}`,
    prompt: typeof raw?.prompt === 'string' ? raw.prompt : '',
    targetMode: isAutomationTargetMode(raw?.targetMode) ? raw.targetMode : 'journal',
    targetPageTitle: typeof raw?.targetPageTitle === 'string' ? raw.targetPageTitle : '',
    minIntervalSeconds: typeof raw?.minIntervalSeconds === 'number' ? raw.minIntervalSeconds : 60,
    lastTriggeredAt: typeof raw?.lastTriggeredAt === 'string' ? raw.lastTriggeredAt : '',
    triggerCount: typeof raw?.triggerCount === 'number' ? raw.triggerCount : 0,
    lastStatus: typeof raw?.lastStatus === 'string' ? raw.lastStatus : '',
  };
}

function normalizeWebhookList(raw: Partial<WebhookListDto> | null | undefined): WebhookListDto {
  const listenPort =
    typeof raw?.listenPort === 'number' && raw.listenPort > 0
      ? raw.listenPort
      : DEFAULT_WEBHOOK_PORT;
  const hooks = Array.isArray(raw?.hooks)
    ? raw.hooks
        .filter((h): h is WebhookRuleDto => Boolean(h && typeof h.id === 'string'))
        .map((h) => normalizeWebhookRule(h, listenPort))
    : [];
  return {
    listenerEnabled: Boolean(raw?.listenerEnabled),
    listenerRunning: Boolean(raw?.listenerRunning),
    listenPort,
    baseUrl:
      typeof raw?.baseUrl === 'string' && raw.baseUrl.length > 0
        ? raw.baseUrl
        : `http://127.0.0.1:${listenPort}`,
    hooks,
  };
}

export async function scheduleList(): Promise<ScheduleListDto> {
  if (!isTauriRuntime()) {
    return { rules: [], dueCount: 0 };
  }
  try {
    const res = await invokeTyped('schedule_list');
    const rules = Array.isArray(res?.rules)
      ? res.rules
          .filter((r): r is ScheduleRuleDto => Boolean(r && typeof r.id === 'string'))
          .map(normalizeScheduleRule)
      : [];
    const dueCount =
      typeof res?.dueCount === 'number'
        ? res.dueCount
        : rules.filter((r) => r.isDue).length;
    return { rules, dueCount };
  } catch {
    return { rules: [], dueCount: 0 };
  }
}

export async function scheduleSave(rule: ScheduleRuleInput): Promise<ScheduleRuleDto> {
  if (!isTauriRuntime()) {
    throw new Error('Scheduled AI conversations are available only in the desktop or Android app.');
  }
  const res = await invokeTyped('schedule_save', { rule });
  return normalizeScheduleRule(res);
}

export async function scheduleDelete(id: string): Promise<AutomationOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invokeTyped('schedule_delete', { id });
  return { ok: Boolean(res?.ok) };
}

export async function scheduleRunNow(id: string): Promise<ScheduleRunResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      outputPagePath: '',
      replyPreview: '',
      message: 'Scheduled AI conversations are available only in the desktop or Android app.',
    };
  }
  try {
    const res = await invokeTyped('schedule_run_now', { id });
    return {
      ok: Boolean(res?.ok),
      outputPagePath: typeof res?.outputPagePath === 'string' ? res.outputPagePath : '',
      replyPreview: typeof res?.replyPreview === 'string' ? res.replyPreview : '',
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      outputPagePath: '',
      replyPreview: '',
      message: extractNativeErrorMessage(err),
    };
  }
}

export async function scheduleCheckDue(): Promise<ScheduleDueResultDto> {
  if (!isTauriRuntime()) {
    return { dueIds: [], rules: [] };
  }
  try {
    const res = await invokeTyped('schedule_check_due');
    const rules = Array.isArray(res?.rules)
      ? res.rules
          .filter((r): r is ScheduleRuleDto => Boolean(r && typeof r.id === 'string'))
          .map(normalizeScheduleRule)
      : [];
    const dueIds = Array.isArray(res?.dueIds)
      ? res.dueIds.filter((id): id is string => typeof id === 'string')
      : rules.filter((r) => r.isDue).map((r) => r.id);
    return { dueIds, rules };
  } catch {
    return { dueIds: [], rules: [] };
  }
}

export async function webhookList(): Promise<WebhookListDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_WEBHOOK_LIST, hooks: [] };
  }
  try {
    const res = await invokeTyped('webhook_list');
    return normalizeWebhookList(res);
  } catch {
    return { ...DEFAULT_WEBHOOK_LIST, hooks: [] };
  }
}

export async function webhookSave(input: WebhookRuleInput): Promise<WebhookSaveResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Webhook automation is available only in the desktop or Android app.');
  }
  const res = await invokeTyped('webhook_save', { input });
  const portMatch =
    typeof res?.endpointUrl === 'string' ? /:(\d+)\/hooks\//.exec(res.endpointUrl) : null;
  const port = portMatch ? Number(portMatch[1]) : DEFAULT_WEBHOOK_PORT;
  return {
    rule: normalizeWebhookRule(res?.rule, port),
    ...(typeof res?.createdToken === 'string' && res.createdToken.length > 0
      ? { createdToken: res.createdToken }
      : {}),
    ...(typeof res?.endpointUrl === 'string' && res.endpointUrl.length > 0
      ? { endpointUrl: res.endpointUrl }
      : {}),
  };
}

export async function webhookDelete(id: string): Promise<AutomationOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invokeTyped('webhook_delete', { id });
  return { ok: Boolean(res?.ok) };
}

export async function webhookSetListener(
  enabled: boolean,
  port: number,
): Promise<WebhookListDto> {
  if (!isTauriRuntime()) {
    throw new Error('Webhook listener is available only in the desktop or Android app.');
  }
  const res = await invokeTyped('webhook_set_listener', { enabled, port });
  return normalizeWebhookList(res);
}

export async function webhookTestTrigger(
  id: string,
  payload: string,
  contentType?: string,
): Promise<WebhookTriggerResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      statusCode: 0,
      outputPagePath: '',
      bodyKind: '',
      preview: '',
      message: 'Webhook automation is available only in the desktop or Android app.',
    };
  }
  try {
    const args: { id: string; payload: string; contentType?: string } = { id, payload };
    if (typeof contentType === 'string' && contentType.trim().length > 0) {
      args.contentType = contentType.trim();
    }
    const res = await invokeTyped('webhook_test_trigger', args);
    return {
      ok: Boolean(res?.ok),
      statusCode: typeof res?.statusCode === 'number' ? res.statusCode : 0,
      outputPagePath: typeof res?.outputPagePath === 'string' ? res.outputPagePath : '',
      bodyKind: typeof res?.bodyKind === 'string' ? res.bodyKind : '',
      preview: typeof res?.preview === 'string' ? res.preview : '',
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      statusCode: 500,
      outputPagePath: '',
      bodyKind: '',
      preview: '',
      message: extractNativeErrorMessage(err),
    };
  }
}

// ---------------------------------------------------------------------------
// Milestone 9B: Reactive Vault Rules, `brulion://` URI Automation,
// Native Extension Macro/Question VM, MCP Server Supervisor & Chat Hooks Server
// ---------------------------------------------------------------------------

export type VaultRuleTriggerKind =
  | 'note_created'
  | 'note_edited'
  | 'tag_added'
  | 'task_completed'
  | 'app_start';

export type VaultRuleActionKind =
  | 'append_daily'
  | 'append_to_page'
  | 'add_tag'
  | 'create_task'
  | 'run_ai_prompt'
  | 'run_extension_command'
  | 'notify';

export interface VaultAutomationRuleDto {
  id: string;
  name: string;
  enabled: boolean;
  trigger: VaultRuleTriggerKind;
  filterFolder: string;
  filterTag: string;
  filterContains: string;
  action: VaultRuleActionKind;
  actionTarget: string;
  actionPayload: string;
  cooldownSeconds: number;
  runCount: number;
  lastTriggeredAt: string;
  lastStatus: string;
  lastError: string;
}

export interface VaultAutomationRuleInput {
  id?: string | null;
  name: string;
  enabled: boolean;
  trigger: VaultRuleTriggerKind;
  filterFolder?: string;
  filterTag?: string;
  filterContains?: string;
  action: VaultRuleActionKind;
  actionTarget?: string;
  actionPayload?: string;
  cooldownSeconds?: number;
}

export interface VaultAutomationRuleListDto {
  rules: VaultAutomationRuleDto[];
  backgroundLoopActive: boolean;
  lastScheduleCheckAt: string;
}

export interface VaultEventInput {
  trigger: VaultRuleTriggerKind;
  pagePath?: string;
  pageTitle?: string;
  tag?: string;
  text?: string;
}

export interface VaultRuleFireResultDto {
  ruleId: string;
  ruleName: string;
  trigger: VaultRuleTriggerKind;
  action: VaultRuleActionKind;
  ok: boolean;
  targetPath: string;
  summary: string;
  timestampMs: number;
}

export interface AutomationUriStatusDto {
  policy: 'ask' | 'key' | 'off';
  hasKey: boolean;
  key: string;
  vaultPath: string;
}

export interface AutomationUriBuildInput {
  action: string;
  page?: string;
  title?: string;
  heading?: string;
  text?: string;
  remind?: string;
  includeKey?: boolean;
}

export interface AutomationUriBuildResultDto {
  uri: string;
  redactedUri: string;
}

export interface AutomationUriPreviewDto {
  ok: boolean;
  action: string;
  verdict: 'allow' | 'confirm' | 'refuse';
  targetPath: string;
  previewText: string;
  line: number | null;
  error: string;
  redactedUri: string;
}

export interface AutomationUriExecuteDto {
  ok: boolean;
  action: string;
  path: string;
  line: number | null;
  routeJson: string;
  message: string;
}

export interface McpSupervisorStatusDto {
  available: boolean;
  enabled: boolean;
  state: 'off' | 'starting' | 'running' | 'restarting' | 'error';
  port: number;
  publicUrl: string;
  endpoint: string;
  readOnly: boolean;
  hasPassword: boolean;
  vaultPath: string;
  failures: number;
  maxFailures: number;
  nextRestartDelayMs: number;
  cliCommandPreview: string;
  error: string;
  log: string[];
}

export interface McpSupervisorConfigInput {
  enabled?: boolean;
  port?: number;
  publicUrl?: string;
  readOnly?: boolean;
  password?: string;
  clearPassword?: boolean;
}

export interface HookServerStatusDto {
  available: boolean;
  enabled: boolean;
  state: 'off' | 'starting' | 'running' | 'error';
  address: 'local' | 'tailnet';
  port: number;
  publicUrl: string;
  baseUrl: string;
  tailnetName: string;
  tokenEnvVar: string;
  maskedToken: string;
  revealedToken?: string;
  cliCommandPreview: string;
  error: string;
  log: string[];
}

export interface HookServerConfigInput {
  enabled?: boolean;
  address?: 'local' | 'tailnet';
  port?: number;
  publicUrl?: string;
}

const DEFAULT_VAULT_RULES_LIST: VaultAutomationRuleListDto = {
  rules: [],
  backgroundLoopActive: false,
  lastScheduleCheckAt: '',
};

const DEFAULT_AUTOMATION_URI_STATUS: AutomationUriStatusDto = {
  policy: 'ask',
  hasKey: false,
  key: '',
  vaultPath: '',
};

const DEFAULT_MCP_SUPERVISOR_STATUS: McpSupervisorStatusDto = {
  available: false,
  enabled: false,
  state: 'off',
  port: 8780,
  publicUrl: '',
  endpoint: 'http://127.0.0.1:8780/mcp',
  readOnly: false,
  hasPassword: false,
  vaultPath: '',
  failures: 0,
  maxFailures: 5,
  nextRestartDelayMs: 0,
  cliCommandPreview: '',
  error: '',
  log: [],
};

const DEFAULT_HOOK_SERVER_STATUS: HookServerStatusDto = {
  available: false,
  enabled: false,
  state: 'off',
  address: 'local',
  port: 8791,
  publicUrl: '',
  baseUrl: 'http://127.0.0.1:8791',
  tailnetName: '',
  tokenEnvVar: 'BRULION_APP_HOOK_TOKEN',
  maskedToken: '',
  cliCommandPreview: '',
  error: '',
  log: [],
};

function normalizeVaultRulesList(
  raw: Partial<VaultAutomationRuleListDto> | null | undefined,
): VaultAutomationRuleListDto {
  if (!raw) return { ...DEFAULT_VAULT_RULES_LIST, rules: [] };
  return {
    ...DEFAULT_VAULT_RULES_LIST,
    ...raw,
    rules: Array.isArray(raw.rules) ? raw.rules : [],
  };
}

function normalizeAutomationUriStatus(
  raw: (Omit<Partial<AutomationUriStatusDto>, 'policy'> & { policy?: string }) | null | undefined,
): AutomationUriStatusDto {
  if (!raw) return { ...DEFAULT_AUTOMATION_URI_STATUS };
  const policy: AutomationUriStatusDto['policy'] =
    raw.policy === 'off' || raw.policy === 'ask' || raw.policy === 'key'
      ? raw.policy
      : DEFAULT_AUTOMATION_URI_STATUS.policy;
  return {
    ...DEFAULT_AUTOMATION_URI_STATUS,
    ...raw,
    policy,
  };
}

function normalizeMcpStatus(
  raw: (Omit<Partial<McpSupervisorStatusDto>, 'state'> & { state?: string }) | null | undefined,
): McpSupervisorStatusDto {
  if (!raw) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const state: McpSupervisorStatusDto['state'] =
    raw.state === 'off' ||
    raw.state === 'starting' ||
    raw.state === 'running' ||
    raw.state === 'restarting' ||
    raw.state === 'error'
      ? raw.state
      : DEFAULT_MCP_SUPERVISOR_STATUS.state;
  return {
    ...DEFAULT_MCP_SUPERVISOR_STATUS,
    ...raw,
    state,
    log: Array.isArray(raw.log) ? raw.log : [],
  };
}

function normalizeHookServerStatus(
  raw:
    | (Omit<Partial<HookServerStatusDto>, 'state' | 'address'> & {
        state?: string;
        address?: string;
      })
    | null
    | undefined,
): HookServerStatusDto {
  if (!raw) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const state: HookServerStatusDto['state'] =
    raw.state === 'off' || raw.state === 'starting' || raw.state === 'running' || raw.state === 'error'
      ? raw.state
      : DEFAULT_HOOK_SERVER_STATUS.state;
  const address: HookServerStatusDto['address'] =
    raw.address === 'tailnet' ? 'tailnet' : 'local';
  return {
    ...DEFAULT_HOOK_SERVER_STATUS,
    ...raw,
    state,
    address,
    log: Array.isArray(raw.log) ? raw.log : [],
  };
}

export async function automationRulesList(): Promise<VaultAutomationRuleListDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserListVaultRules();
    }
    return { ...DEFAULT_VAULT_RULES_LIST, rules: [] };
  }
  const raw = await invokeTyped(
    'automation_rules_list',
    {},
  );
  return normalizeVaultRulesList(raw);
}

export async function automationRulesSave(
  rule: VaultAutomationRuleInput,
): Promise<VaultAutomationRuleDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSaveVaultRule(rule);
    }
    return {
      id: rule.id || `rule-preview-${Date.now()}`,
      name: rule.name,
      enabled: rule.enabled,
      trigger: rule.trigger,
      filterFolder: rule.filterFolder ?? '',
      filterTag: rule.filterTag ?? '',
      filterContains: rule.filterContains ?? '',
      action: rule.action,
      actionTarget: rule.actionTarget ?? '',
      actionPayload: rule.actionPayload ?? '',
      cooldownSeconds: rule.cooldownSeconds ?? 0,
      runCount: 0,
      lastTriggeredAt: '',
      lastStatus: 'idle',
      lastError: '',
    };
  }
  return invokeTyped('automation_rules_save', { rule });
}

export async function automationRulesDelete(id: string): Promise<{ ok: boolean }> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserDeleteVaultRule(id);
    }
    return { ok: true };
  }
  const res = await invokeTyped('automation_rules_delete', { id });
  return { ok: Boolean(res?.ok) };
}

export async function automationRulesTestFire(
  id: string,
  sampleEvent?: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestFireVaultRule(id, sampleEvent);
    }
    return {
      ruleId: id,
      ruleName: id,
      trigger: sampleEvent?.trigger ?? 'note_edited',
      action: 'notify',
      ok: true,
      targetPath: sampleEvent?.pagePath ?? '',
      summary: 'Preview test fire',
      timestampMs: Date.now(),
    };
  }
  return invokeTyped('automation_rules_test_fire', {
    id,
    ...(sampleEvent ? { sampleEvent } : {}),
  });
}

export async function automationRulesDispatchEvent(
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto[]> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserFireVaultEvent(event);
    }
    return [];
  }
  const res = await invokeTyped(
    'automation_rules_dispatch_event',
    { event },
  );
  return Array.isArray(res) ? res : [];
}

export async function automationUriStatus(): Promise<AutomationUriStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_AUTOMATION_URI_STATUS };
  const raw = await invokeTyped(
    'automation_uri_status',
    {},
  );
  return normalizeAutomationUriStatus(raw);
}

export async function automationUriSetPolicy(
  policy: 'ask' | 'key' | 'off',
): Promise<AutomationUriStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_AUTOMATION_URI_STATUS, policy };
  const raw = await invokeTyped(
    'automation_uri_set_policy',
    { policy },
  );
  return normalizeAutomationUriStatus(raw);
}

export async function automationUriKeyAction(
  action: 'create' | 'renew' | 'remove',
): Promise<AutomationUriStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_AUTOMATION_URI_STATUS };
  const raw = await invokeTyped(
    'automation_uri_key_action',
    { action },
  );
  return normalizeAutomationUriStatus(raw);
}

export async function automationUriBuild(
  input: AutomationUriBuildInput,
): Promise<AutomationUriBuildResultDto> {
  if (!isTauriRuntime()) {
    const params = new URLSearchParams();
    if (input.page) params.set('page', input.page);
    if (input.title) params.set('title', input.title);
    if (input.heading) params.set('heading', input.heading);
    if (input.text) params.set('text', input.text);
    if (input.remind) params.set('remind', input.remind);
    const qs = params.toString();
    const uri = `brulion://${input.action}${qs ? `?${qs}` : ''}`;
    return { uri, redactedUri: uri };
  }
  const raw = await invokeTyped('automation_uri_build', {
    input,
  });
  return raw ?? { uri: `brulion://${input.action}`, redactedUri: `brulion://${input.action}` };
}

export async function automationUriPreview(uri: string): Promise<AutomationUriPreviewDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      action: '',
      verdict: 'refuse',
      targetPath: '',
      previewText: '',
      line: null,
      error: 'Available in desktop/Android app',
      redactedUri: uri,
    };
  }
  const raw = await invokeTyped('automation_uri_preview', { uri });
  if (!raw) {
    return {
      ok: false,
      action: '',
      verdict: 'refuse',
      targetPath: '',
      previewText: '',
      line: null,
      error: 'Preview unavailable',
      redactedUri: uri,
    };
  }
  const verdict: AutomationUriPreviewDto['verdict'] =
    raw.verdict === 'allow' || raw.verdict === 'confirm' ? raw.verdict : 'refuse';
  return {
    ...raw,
    verdict,
    line: typeof raw.line === 'number' ? raw.line : null,
  };
}

export async function automationUriExecute(
  uri: string,
  confirmed: boolean,
): Promise<AutomationUriExecuteDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      action: '',
      path: '',
      line: null,
      routeJson: '{}',
      message: 'Available in desktop/Android app',
    };
  }
  const raw = await invokeTyped('automation_uri_execute', {
    uri,
    confirmed,
  });
  if (!raw) {
    return {
      ok: false,
      action: '',
      path: '',
      line: null,
      routeJson: '{}',
      message: 'Execution unavailable',
    };
  }
  return {
    ...raw,
    line: typeof raw.line === 'number' ? raw.line : null,
  };
}

export async function mcpSupervisorStatus(): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invokeTyped(
    'mcp_supervisor_status',
    {},
  );
  return normalizeMcpStatus(raw);
}

export async function mcpSupervisorConfigure(
  input: McpSupervisorConfigInput,
): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invokeTyped(
    'mcp_supervisor_configure',
    { input },
  );
  return normalizeMcpStatus(raw);
}

export async function mcpSupervisorRestart(): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invokeTyped(
    'mcp_supervisor_restart',
    {},
  );
  return normalizeMcpStatus(raw);
}

export async function mcpSupervisorClearLog(): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invokeTyped(
    'mcp_supervisor_clear_log',
    {},
  );
  return normalizeMcpStatus(raw);
}

export async function hookServerStatus(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invokeTyped('hook_server_status', {});
  return normalizeHookServerStatus(raw);
}

export async function hookServerConfigure(
  input: HookServerConfigInput,
): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invokeTyped('hook_server_configure', {
    input,
  });
  return normalizeHookServerStatus(raw);
}

export async function hookServerRestart(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invokeTyped('hook_server_restart', {});
  return normalizeHookServerStatus(raw);
}

export async function hookServerRotateToken(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invokeTyped(
    'hook_server_rotate_token',
    {},
  );
  return normalizeHookServerStatus(raw);
}

export async function hookServerClearLog(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invokeTyped('hook_server_clear_log', {});
  return normalizeHookServerStatus(raw);
}

export function subscribeAutomationRuleFired(
  cb: (ev: VaultRuleFireResultDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<VaultRuleFireResultDto>('brulion://automation-rule-fired', (ev) => {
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

export function subscribeScheduleRan(
  cb: (ev: { ruleId: string; ok: boolean; outputPagePath: string; message: string }) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<{ ruleId: string; ok: boolean; outputPagePath: string; message: string }>(
    'brulion://schedule-ran',
    (ev) => {
      if (!cancelled && ev.payload) cb(ev.payload);
    },
  )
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

export function subscribeMcpStatus(cb: (ev: McpSupervisorStatusDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<Partial<McpSupervisorStatusDto>>('brulion://mcp-status', (ev) => {
    if (!cancelled && ev.payload) cb(normalizeMcpStatus(ev.payload));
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

export function subscribeHookServerStatus(cb: (ev: HookServerStatusDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<Partial<HookServerStatusDto>>('brulion://hook-server-status', (ev) => {
    if (!cancelled && ev.payload) cb(normalizeHookServerStatus(ev.payload));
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
