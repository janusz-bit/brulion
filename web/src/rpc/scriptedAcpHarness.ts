// SPDX-License-Identifier: MIT
//
// Opt-in deterministic scripted ACP harness for browser UI flow specs (`docs/UI-FLOW-SPEC.md`
// §4.1.4, Phase F3).
//
// Loaded dynamically ONLY when the UI flow test harness is explicitly opted in (`?flowHarness=1`
// on loopback or pre-boot `window.__BRULION_FLOW_HARNESS_BOOT__`) or by explicit unit tests.
// Never bundled into default production startup and never reachable outside harness mode (guarded
// inside `nativeBridge.ts::registerScriptedAcpHarness` and `getScriptedAcpHarness`).
//
// Turn scenarios intentionally mirror `scripts/ux-bench/fake-agent.mjs` so browser flows and
// desktop UX-benchmark threads exercise the exact same ACP contract shapes.

import type { AgentQuestionCard } from './protocol';
import {
  registerScriptedAcpHarness,
  type AcpActivityDto,
  type AcpAgentInfoDto,
  type AcpAgentsManageDto,
  type AcpApprovalRequestDto,
  type AcpDiffDto,
  type AcpDiscoverResultDto,
  type AcpEventDto,
  type AcpMessageDto,
  type AcpOkDto,
  type AcpPlanEntryDto,
  type AcpQueueResultDto,
  type AcpSessionInfoDto,
  type AcpSessionOptionResultDto,
  type AcpSessionPollDto,
  type AcpSessionSendDto,
  type AcpSessionStartDto,
  type AcpThreadDelegateArgs,
  type AcpThreadNotesAccessDto,
  type AcpThreadSendArgs,
  type AcpThreadSendResultDto,
  type AcpThreadSessionDto,
  type AcpToolCallDto,
  type PersistedAcpAgentDto,
  type ScriptedAcpTransport,
} from './nativeBridge';

export const SCRIPTED_ACP_GLOBAL_KEY = '__BRULION_SCRIPTED_ACP__';

/** Canonical scenario text matching `scripts/ux-bench/fake-agent.mjs`. */
export const SCRIPTED_ACP_SCENARIO_DATA = Object.freeze({
  agentId: 'bench',
  agentName: 'Bench Agent',
  agentVersion: '1.0.0',
  modelId: 'bench-large',
  planSteps: Object.freeze([
    'Read the unit converter',
    'Add tablespoons to the units',
    'Run the tests',
  ]),
  unitsPath: 'pantry/units.py',
  unitsOld: `    "ml": 1.0,
    "l": 1000.0,
    "tsp": 4.93,
    "cup": 240.0,
}`,
  unitsNew: `    "ml": 1.0,
    "l": 1000.0,
    "tsp": 4.93,
    "tbsp": 14.79,
    "cup": 240.0,
}`,
  codingThought:
    'The converter keeps its units in one table; tablespoons are missing, so I will add them and run the tests.',
  permissionCommand: 'python3 -m unittest -q',
  permissionOptions: Object.freeze([
    { id: 'allow-once', name: 'Allow once', kind: 'allow_once' },
    { id: 'allow-always', name: 'Always allow', kind: 'allow_always' },
    { id: 'reject', name: 'Reject', kind: 'reject_once' },
  ]),
  explainText: `The converter (\`pantry/units.py\`) keeps every unit as its size in millilitres:

1. \`convert(amount, from_unit, to_unit)\` turns the amount into millilitres with the first unit,
2. then divides by the second unit's size,
3. and rounds to two decimals.

An unknown unit raises \`ValueError\` with the units it knows, so a typo in a recipe is caught at once.`,
  defaultText: 'I can add a unit (try “add tablespoons”) or explain the converter.',
  errorMessage: 'Scripted agent fault: upstream tool process exited with code 1.',
  questionCard: Object.freeze<AgentQuestionCard>({
    id: 'uxb-q-1',
    prompt: 'Which rounding precision should convert() use for tablespoons?',
    allowCustom: true,
    options: [
      { id: '2dp', label: 'Two decimal places', description: 'Matches tsp and cup output' },
      { id: '3dp', label: 'Three decimal places', description: 'Preserves finer lab measurements' },
    ],
  }),
});

export type ScriptedAcpScenarioKind =
  | 'idle'
  | 'coding'
  | 'approval'
  | 'diff'
  | 'question'
  | 'error'
  | 'cancel';

export interface ScriptedAcpScenarioConfig {
  scenario?: ScriptedAcpScenarioKind;
  threadId?: string;
  sessionId?: string;
  agentId?: string;
  agentName?: string;
  workingDir?: string;
  model?: string;
  delayMs?: number;
  streamingText?: string;
  streamingThoughts?: string;
  errorMessage?: string;
  plan?: AcpPlanEntryDto[];
  tools?: AcpToolCallDto[];
  pendingApprovals?: AcpApprovalRequestDto[];
  questionCard?: AgentQuestionCard;
  diff?: AcpDiffDto;
}

export interface ScriptedAcpCallRecord {
  method: string;
  sessionId?: string;
  threadId?: string;
  requestId?: string;
  approved?: boolean;
  optionId?: string;
  prompt?: string;
  timestampMs: number;
}

interface InternalSessionState {
  sessionId: string;
  acpSessionId: string;
  threadId: string;
  agentId: string;
  agentName: string;
  workingDir: string;
  model: string;
  status: 'ready' | 'working' | 'waiting_approval' | 'stopped' | 'error';
  notesAccess: boolean;
  streamingText: string;
  streamingThoughts: string;
  messages: AcpMessageDto[];
  pendingApprovals: AcpApprovalRequestDto[];
  activity: AcpActivityDto;
  events: AcpEventDto[];
  queuedPrompts: string[];
  queueHeld: boolean;
  error?: string;
  cancelled: boolean;
  activeTurnId?: string;
  questionCard?: AgentQuestionCard;
}

export interface ScriptedAcpHarnessController {
  readonly version: 1;
  readonly transport: ScriptedAcpTransport;
  readonly configure: (config?: ScriptedAcpScenarioConfig) => AcpThreadSessionDto;
  readonly reset: () => void;
  readonly dispose: () => void;
  readonly emitEvent: (event: AcpEventDto) => void;
  readonly emitTurnError: (sessionId: string, errorMessage?: string) => void;
  readonly answerQuestion: (
    sessionId: string,
    answer: { optionId?: string; customAnswer?: string },
  ) => AgentQuestionCard | null;
  readonly getSession: (sessionId: string) => AcpSessionPollDto | null;
  readonly getThreadSession: (threadId: string) => AcpThreadSessionDto;
  readonly getQuestionCard: (sessionId?: string) => AgentQuestionCard | null;
  readonly getLog: () => ScriptedAcpCallRecord[];
}

declare global {
  interface Window {
    __BRULION_SCRIPTED_ACP__?: ScriptedAcpHarnessController;
  }
}

export function classifyScriptedAcpPrompt(
  prompt: string,
): 'coding' | 'explain' | 'error' | 'question' | 'default' {
  const lower = String(prompt ?? '').toLowerCase();
  if (/tablespoon|tbsp/.test(lower)) return 'coding';
  if (/explain/.test(lower)) return 'explain';
  if (/\berror\b|\bfault\b|\bfail\b/.test(lower)) return 'error';
  if (/\bquestion\b|\bask\b/.test(lower)) return 'question';
  return 'default';
}

function buildDefaultPlan(statuses: Array<'completed' | 'in_progress' | 'pending' | 'failed'>): AcpPlanEntryDto[] {
  return SCRIPTED_ACP_SCENARIO_DATA.planSteps.map((content, idx) => ({
    content,
    priority: 'medium',
    status: statuses[idx] ?? 'pending',
  }));
}

function buildDefaultDiff(override?: AcpDiffDto): AcpDiffDto {
  return override
    ? { ...override }
    : {
        path: SCRIPTED_ACP_SCENARIO_DATA.unitsPath,
        oldText: SCRIPTED_ACP_SCENARIO_DATA.unitsOld,
        newText: SCRIPTED_ACP_SCENARIO_DATA.unitsNew,
      };
}

function buildDefaultApproval(diff: AcpDiffDto, requestId = 'perm-run-1'): AcpApprovalRequestDto {
  return {
    requestId,
    title: SCRIPTED_ACP_SCENARIO_DATA.permissionCommand,
    kind: 'execute',
    details: JSON.stringify({
      command: SCRIPTED_ACP_SCENARIO_DATA.permissionCommand,
      description: 'Run the unit tests after adding tablespoons',
      path: diff.path,
    }),
    plan: 'Run unit tests to verify `tbsp` converts at 14.79 ml.',
    options: SCRIPTED_ACP_SCENARIO_DATA.permissionOptions.map((o) => ({ ...o })),
    diffs: [{ ...diff }],
  };
}

function buildDefaultTools(diff: AcpDiffDto, status: 'completed' | 'pending' = 'pending'): AcpToolCallDto[] {
  return [
    {
      id: 'read-1',
      title: `Read ${diff.path}`,
      kind: 'read',
      status: 'completed',
      paths: [diff.path],
      output: diff.oldText,
    },
    {
      id: 'edit-1',
      title: `Edit ${diff.path}`,
      kind: 'edit',
      status: 'completed',
      paths: [diff.path],
      diff: { ...diff },
    },
    {
      id: 'run-1',
      title: SCRIPTED_ACP_SCENARIO_DATA.permissionCommand,
      kind: 'execute',
      status,
      ...(status === 'completed' ? { output: 'Ran 3 tests in 0.01s\nOK' } : {}),
    },
  ];
}

function cloneQuestionCard(card: AgentQuestionCard): AgentQuestionCard {
  return {
    ...card,
    options: card.options.map((opt) => ({ ...opt })),
  };
}

function buildSessionInfo(model: string): AcpSessionInfoDto {
  return {
    title: SCRIPTED_ACP_SCENARIO_DATA.agentName,
    options: [
      {
        id: 'model',
        name: 'Model',
        category: 'model',
        boolean: false,
        currentValue: model,
        via: 'configOption',
        choices: [
          {
            value: 'bench-large',
            name: 'Bench Large',
            description: 'The scripted benchmark model',
          },
          {
            value: 'bench-small',
            name: 'Bench Small',
            description: 'The same script, smaller name',
          },
        ],
      },
    ],
    commands: [{ name: 'review', description: 'Review the changes' }],
  };
}

/**
 * Builds an isolated, deterministic in-memory scripted ACP harness controller.
 * Call `register()` (or pass `{ autoRegister: true }`) ONLY inside an explicitly opted-in flow
 * harness runtime.
 */
export function createScriptedAcpHarness(options?: {
  autoRegister?: boolean;
  defaultDelayMs?: number;
  now?: () => number;
}): ScriptedAcpHarnessController {
  const now = options?.now ?? (() => Date.now());
  const defaultDelayMs = options?.defaultDelayMs ?? 0;

  let disposed = false;
  let sessionCounter = 0;
  let turnCounter = 0;
  let configuredDelayMs = defaultDelayMs;

  const listeners = new Set<(event: AcpEventDto) => void>();
  const sessions = new Map<string, InternalSessionState>();
  const threadToSession = new Map<string, string>();
  const customAgents: PersistedAcpAgentDto[] = [];
  const callLog: ScriptedAcpCallRecord[] = [];
  const pendingTimers = new Set<ReturnType<typeof setTimeout>>();

  const clearTimers = () => {
    for (const timer of pendingTimers) {
      clearTimeout(timer);
    }
    pendingTimers.clear();
  };

  const schedule = (fn: () => void, ms: number) => {
    if (disposed) return;
    if (ms <= 0) {
      fn();
      return;
    }
    const timer = setTimeout(() => {
      pendingTimers.delete(timer);
      if (!disposed) fn();
    }, ms);
    pendingTimers.add(timer);
  };

  const emitEvent = (event: AcpEventDto) => {
    if (disposed) return;
    const session = sessions.get(event.sessionId);
    if (session) {
      session.events.push(event);
      if (event.kind === 'delta') {
        if (typeof event.text === 'string') {
          session.streamingText = event.text;
        } else if (typeof event.delta === 'string') {
          session.streamingText += event.delta;
        }
        if (typeof event.thoughts === 'string') {
          session.streamingThoughts = event.thoughts;
        }
      } else if (event.kind === 'activity' && event.activity) {
        session.activity = event.activity;
      } else if (event.kind === 'toolApproval' && event.approval) {
        if (!session.pendingApprovals.some((a) => a.requestId === event.approval!.requestId)) {
          session.pendingApprovals = [...session.pendingApprovals, event.approval];
        }
        session.status = 'waiting_approval';
      } else if (event.kind === 'error') {
        session.status = 'error';
        session.error = event.error ?? SCRIPTED_ACP_SCENARIO_DATA.errorMessage;
      } else if (event.kind === 'status' && event.status) {
        if (
          event.status === 'ready' ||
          event.status === 'working' ||
          event.status === 'waiting_approval' ||
          event.status === 'stopped' ||
          event.status === 'error'
        ) {
          session.status = event.status;
        }
      } else if (event.kind === 'done') {
        session.status = session.cancelled ? 'stopped' : 'ready';
        if (typeof event.text === 'string') {
          session.streamingText = event.text;
        }
      }
    }
    for (const listener of Array.from(listeners)) {
      listener(event);
    }
  };

  const toThreadSessionDto = (session: InternalSessionState): AcpThreadSessionDto => ({
    linked: true,
    sessionId: session.sessionId,
    acpSessionId: session.acpSessionId,
    threadId: session.threadId,
    agentId: session.agentId,
    agentName: session.agentName,
    status: session.status,
    notesAccess: session.notesAccess,
    workingDir: session.workingDir,
    ...(session.streamingText ? { streamingText: session.streamingText } : {}),
    ...(session.streamingThoughts ? { streamingThoughts: session.streamingThoughts } : {}),
    pendingApprovals: session.pendingApprovals.map((a) => ({
      ...a,
      options: a.options.map((o) => ({ ...o })),
      diffs: a.diffs.map((d) => ({ ...d })),
    })),
    sessionInfo: buildSessionInfo(session.model),
    activity: {
      ...(session.activity.status ? { status: session.activity.status } : {}),
      tools: session.activity.tools.map((tool) => ({
        ...tool,
        ...(tool.diff ? { diff: { ...tool.diff } } : {}),
        ...(tool.paths ? { paths: [...tool.paths] } : {}),
      })),
      plan: session.activity.plan.map((p) => ({ ...p })),
    },
    queuedPrompts: [...session.queuedPrompts],
    queueHeld: session.queueHeld,
    ...(session.error ? { error: session.error } : {}),
  });

  const toPollDto = (session: InternalSessionState): AcpSessionPollDto => ({
    sessionId: session.sessionId,
    acpSessionId: session.acpSessionId,
    agentId: session.agentId,
    agentName: session.agentName,
    workingDir: session.workingDir,
    status: session.status,
    notesAccess: session.notesAccess,
    capabilities: {
      agentName: session.agentName,
      agentVersion: SCRIPTED_ACP_SCENARIO_DATA.agentVersion,
      images: false,
      embeddedContext: true,
      resumes: true,
      protocolVersion: 1,
    },
    messages: session.messages.map((m) => ({ ...m })),
    pendingApprovals: session.pendingApprovals.map((a) => ({
      ...a,
      options: a.options.map((o) => ({ ...o })),
      diffs: a.diffs.map((d) => ({ ...d })),
    })),
    events: [...session.events],
    sessionInfo: buildSessionInfo(session.model),
    activity: {
      ...(session.activity.status ? { status: session.activity.status } : {}),
      tools: session.activity.tools.map((tool) => ({
        ...tool,
        ...(tool.diff ? { diff: { ...tool.diff } } : {}),
        ...(tool.paths ? { paths: [...tool.paths] } : {}),
      })),
      plan: session.activity.plan.map((p) => ({ ...p })),
    },
    queuedPrompts: [...session.queuedPrompts],
    queueHeld: session.queueHeld,
    ...(session.error ? { error: session.error } : {}),
  });

  const ensureSession = (opts: {
    sessionId?: string;
    threadId?: string;
    agentId?: string;
    agentName?: string;
    workingDir?: string;
    model?: string;
    notesAccess?: boolean;
  }): InternalSessionState => {
    const existingByThread = opts.threadId ? threadToSession.get(opts.threadId) : undefined;
    const key = opts.sessionId ?? existingByThread;
    if (key && sessions.has(key)) {
      const existing = sessions.get(key)!;
      if (opts.threadId && existing.threadId !== opts.threadId) {
        threadToSession.set(opts.threadId, existing.sessionId);
      }
      return existing;
    }
    const sessionId = opts.sessionId ?? `scripted-acp-${++sessionCounter}`;
    const threadId = opts.threadId ?? `thread-${sessionId}`;
    const session: InternalSessionState = {
      sessionId,
      acpSessionId: `acp-${sessionId}`,
      threadId,
      agentId: opts.agentId ?? SCRIPTED_ACP_SCENARIO_DATA.agentId,
      agentName: opts.agentName ?? SCRIPTED_ACP_SCENARIO_DATA.agentName,
      workingDir: opts.workingDir ?? '/brulion-web',
      model: opts.model ?? SCRIPTED_ACP_SCENARIO_DATA.modelId,
      status: 'ready',
      notesAccess: opts.notesAccess ?? true,
      streamingText: '',
      streamingThoughts: '',
      messages: [],
      pendingApprovals: [],
      activity: { tools: [], plan: [] },
      events: [],
      queuedPrompts: [],
      queueHeld: false,
      cancelled: false,
    };
    sessions.set(sessionId, session);
    threadToSession.set(threadId, sessionId);
    return session;
  };

  const listAgents = (): AcpAgentInfoDto[] => [
    {
      id: SCRIPTED_ACP_SCENARIO_DATA.agentId,
      name: SCRIPTED_ACP_SCENARIO_DATA.agentName,
      command: 'node',
      args: ['scripts/ux-bench/fake-agent.mjs'],
      installed: true,
      resolvedPath: 'scripts/ux-bench/fake-agent.mjs',
      protocol: 'acp',
    },
    ...customAgents.map((a) => ({
      id: a.id,
      name: a.name,
      command: a.command,
      args: [...a.args],
      installed: true,
      protocol: 'acp',
    })),
  ];

  const runPromptScenario = (session: InternalSessionState, prompt: string, turnId: string) => {
    const scenario = classifyScriptedAcpPrompt(prompt);
    session.cancelled = false;
    session.activeTurnId = turnId;
    session.error = undefined;
    session.status = 'working';
    session.messages.push({
      id: `${turnId}-user`,
      role: 'user',
      text: prompt,
      turnId,
      timestampMs: now(),
    });

    if (scenario === 'coding') {
      const diff = buildDefaultDiff();
      const approval = buildDefaultApproval(diff, `perm-${turnId}`);
      emitEvent({
        sessionId: session.sessionId,
        kind: 'delta',
        turnId,
        thoughts: SCRIPTED_ACP_SCENARIO_DATA.codingThought,
        text: '',
        timestampMs: now(),
      });
      emitEvent({
        sessionId: session.sessionId,
        kind: 'activity',
        turnId,
        activity: {
          status: 'waiting_approval',
          plan: buildDefaultPlan(['completed', 'completed', 'in_progress']),
          tools: buildDefaultTools(diff, 'pending'),
        },
        timestampMs: now(),
      });
      schedule(() => {
        if (session.cancelled) return;
        emitEvent({
          sessionId: session.sessionId,
          kind: 'toolApproval',
          turnId,
          approval,
          timestampMs: now(),
        });
      }, configuredDelayMs);
      return;
    }

    if (scenario === 'error') {
      emitEvent({
        sessionId: session.sessionId,
        kind: 'delta',
        turnId,
        thoughts: 'Running scripted failing check before reporting an error…',
        text: '',
        timestampMs: now(),
      });
      schedule(() => {
        if (session.cancelled) return;
        emitEvent({
          sessionId: session.sessionId,
          kind: 'error',
          turnId,
          error: SCRIPTED_ACP_SCENARIO_DATA.errorMessage,
          timestampMs: now(),
        });
      }, configuredDelayMs);
      return;
    }

    if (scenario === 'question') {
      const card = cloneQuestionCard(SCRIPTED_ACP_SCENARIO_DATA.questionCard);
      session.questionCard = card;
      const choices = card.options.map((o) => `- ${o.label}`).join('\n');
      const fullText = `${card.prompt}\n\n${choices}`;
      emitEvent({
        sessionId: session.sessionId,
        kind: 'delta',
        turnId,
        text: fullText,
        timestampMs: now(),
      });
      schedule(() => {
        if (session.cancelled) return;
        session.messages.push({
          id: `${turnId}-assistant`,
          role: 'assistant',
          text: fullText,
          turnId,
          timestampMs: now(),
        });
        emitEvent({
          sessionId: session.sessionId,
          kind: 'done',
          turnId,
          text: fullText,
          stopReason: 'end_turn',
          timestampMs: now(),
        });
      }, configuredDelayMs);
      return;
    }

    const answer =
      scenario === 'explain'
        ? SCRIPTED_ACP_SCENARIO_DATA.explainText
        : SCRIPTED_ACP_SCENARIO_DATA.defaultText;
    emitEvent({
      sessionId: session.sessionId,
      kind: 'delta',
      turnId,
      text: answer,
      timestampMs: now(),
    });
    schedule(() => {
      if (session.cancelled) return;
      session.messages.push({
        id: `${turnId}-assistant`,
        role: 'assistant',
        text: answer,
        turnId,
        timestampMs: now(),
      });
      emitEvent({
        sessionId: session.sessionId,
        kind: 'done',
        turnId,
        text: answer,
        stopReason: 'end_turn',
        timestampMs: now(),
      });
    }, configuredDelayMs);
  };

  const configure = (config: ScriptedAcpScenarioConfig = {}): AcpThreadSessionDto => {
    configuredDelayMs = config.delayMs ?? defaultDelayMs;
    const diff = buildDefaultDiff(config.diff);
    const session = ensureSession({
      sessionId: config.sessionId ?? 'scripted-acp-1',
      threadId: config.threadId ?? 'acp-flow-thread',
      agentId: config.agentId,
      agentName: config.agentName,
      workingDir: config.workingDir,
      model: config.model,
    });

    session.error = undefined;
    session.cancelled = false;
    session.pendingApprovals = [];
    session.questionCard = undefined;
    session.streamingText = config.streamingText ?? '';
    session.streamingThoughts = config.streamingThoughts ?? '';

    const kind = config.scenario ?? 'idle';
    if (kind === 'approval' || kind === 'coding') {
      session.status = 'waiting_approval';
      session.streamingThoughts = config.streamingThoughts ?? SCRIPTED_ACP_SCENARIO_DATA.codingThought;
      session.activity = {
        status: 'waiting_approval',
        plan: config.plan ?? buildDefaultPlan(['completed', 'completed', 'in_progress']),
        tools: config.tools ?? buildDefaultTools(diff, 'pending'),
      };
      session.pendingApprovals = config.pendingApprovals
        ? config.pendingApprovals.map((a) => ({ ...a }))
        : [buildDefaultApproval(diff)];
    } else if (kind === 'diff') {
      session.status = 'ready';
      session.streamingThoughts = config.streamingThoughts ?? SCRIPTED_ACP_SCENARIO_DATA.codingThought;
      session.streamingText =
        config.streamingText ??
        `Added tablespoons (\`14.79 ml\`) to \`${diff.path}\` and updated the unit table.`;
      session.activity = {
        status: 'completed',
        plan: config.plan ?? buildDefaultPlan(['completed', 'completed', 'completed']),
        tools: config.tools ?? buildDefaultTools(diff, 'completed'),
      };
    } else if (kind === 'question') {
      session.status = 'ready';
      session.questionCard = cloneQuestionCard(
        config.questionCard ?? SCRIPTED_ACP_SCENARIO_DATA.questionCard,
      );
      session.streamingText = config.streamingText ?? session.questionCard.prompt;
      session.activity = {
        status: 'completed',
        plan: config.plan ?? buildDefaultPlan(['completed', 'in_progress', 'pending']),
        tools: config.tools ?? [],
      };
    } else if (kind === 'error') {
      session.status = 'error';
      session.error = config.errorMessage ?? SCRIPTED_ACP_SCENARIO_DATA.errorMessage;
      session.streamingThoughts =
        config.streamingThoughts ?? 'Running scripted failing check before reporting an error…';
      session.activity = {
        status: 'failed',
        plan: config.plan ?? buildDefaultPlan(['completed', 'completed', 'failed']),
        tools: config.tools ?? buildDefaultTools(diff, 'pending'),
      };
    } else if (kind === 'cancel') {
      session.status = 'working';
      session.streamingThoughts = config.streamingThoughts ?? SCRIPTED_ACP_SCENARIO_DATA.codingThought;
      session.streamingText = config.streamingText ?? 'Streaming partial answer before cancel…';
      session.activity = {
        status: 'working',
        plan: config.plan ?? buildDefaultPlan(['completed', 'in_progress', 'pending']),
        tools: config.tools ?? buildDefaultTools(diff, 'pending'),
      };
    } else {
      session.status = 'ready';
      session.activity = {
        plan: config.plan ?? [],
        tools: config.tools ?? [],
      };
      if (config.pendingApprovals) {
        session.pendingApprovals = config.pendingApprovals.map((a) => ({ ...a }));
        if (session.pendingApprovals.length > 0) {
          session.status = 'waiting_approval';
        }
      }
      if (config.questionCard) {
        session.questionCard = cloneQuestionCard(config.questionCard);
      }
    }

    return toThreadSessionDto(session);
  };

  const transport: ScriptedAcpTransport = {
    async discoverAgents(): Promise<AcpDiscoverResultDto> {
      callLog.push({ method: 'discoverAgents', timestampMs: now() });
      const active = Array.from(sessions.values()).find((s) => s.status !== 'stopped');
      return {
        agents: listAgents(),
        ...(active
          ? {
              activeSession: {
                sessionId: active.sessionId,
                agentId: active.agentId,
                agentName: active.agentName,
                workingDir: active.workingDir,
                status: active.status,
              },
            }
          : {}),
      };
    },

    async manageAgents(opts): Promise<AcpAgentsManageDto> {
      callLog.push({ method: 'manageAgents', timestampMs: now() });
      if (opts.action === 'add' && opts.id && opts.command) {
        const entry: PersistedAcpAgentDto = {
          id: opts.id,
          name: opts.name || opts.id,
          command: opts.command,
          args: opts.args ? [...opts.args] : [],
        };
        const idx = customAgents.findIndex((a) => a.id === entry.id);
        if (idx >= 0) customAgents[idx] = entry;
        else customAgents.push(entry);
      } else if (opts.action === 'remove' && opts.id) {
        const idx = customAgents.findIndex((a) => a.id === opts.id);
        if (idx >= 0) customAgents.splice(idx, 1);
      }
      return { agents: listAgents(), customAgents: customAgents.map((a) => ({ ...a })) };
    },

    async startSession(opts): Promise<AcpSessionStartDto> {
      const session = ensureSession({
        agentId: opts.agentId,
        workingDir: opts.workingDir,
        notesAccess: opts.notesAccess,
      });
      callLog.push({ method: 'startSession', sessionId: session.sessionId, timestampMs: now() });
      return {
        sessionId: session.sessionId,
        agentId: session.agentId,
        workingDir: session.workingDir,
        status: session.status,
        notesAccess: session.notesAccess,
        capabilities: {
          agentName: session.agentName,
          agentVersion: SCRIPTED_ACP_SCENARIO_DATA.agentVersion,
          images: false,
          embeddedContext: true,
          resumes: true,
          protocolVersion: 1,
        },
      };
    },

    async sendSession(sessionId, prompt): Promise<AcpSessionSendDto> {
      const session = sessions.get(sessionId);
      if (!session) {
        return { ok: false, turnId: '' };
      }
      const turnId = `scripted-turn-${++turnCounter}`;
      callLog.push({ method: 'sendSession', sessionId, prompt, timestampMs: now() });
      runPromptScenario(session, prompt, turnId);
      return { ok: true, turnId };
    },

    async setSessionOption(sessionId, optionId, value): Promise<AcpSessionOptionResultDto> {
      const session = sessions.get(sessionId);
      callLog.push({ method: 'setSessionOption', sessionId, timestampMs: now() });
      if (!session) return { ok: false };
      if (optionId === 'model') session.model = value;
      const info = buildSessionInfo(session.model);
      emitEvent({
        sessionId,
        kind: 'sessionInfo',
        sessionInfo: info,
        timestampMs: now(),
      });
      return { ok: true, sessionInfo: info };
    },

    async queueSession(sessionId, prompt): Promise<AcpQueueResultDto> {
      const session = sessions.get(sessionId);
      callLog.push({ method: 'queueSession', sessionId, prompt, timestampMs: now() });
      if (!session) {
        return { ok: false, queuedPrompts: [], queueHeld: false, status: 'stopped' };
      }
      session.queuedPrompts.push(prompt);
      return {
        ok: true,
        queuedPrompts: [...session.queuedPrompts],
        queueHeld: session.queueHeld,
        status: session.status,
      };
    },

    async resumeSessionQueue(sessionId): Promise<AcpQueueResultDto> {
      const session = sessions.get(sessionId);
      callLog.push({ method: 'resumeSessionQueue', sessionId, timestampMs: now() });
      if (!session) {
        return { ok: false, queuedPrompts: [], queueHeld: false, status: 'stopped' };
      }
      session.queueHeld = false;
      const next = session.queuedPrompts.shift();
      if (next) {
        runPromptScenario(session, next, `scripted-turn-${++turnCounter}`);
      }
      return {
        ok: true,
        queuedPrompts: [...session.queuedPrompts],
        queueHeld: session.queueHeld,
        status: session.status,
      };
    },

    async respondPermission(sessionId, requestId, approved, optionId): Promise<AcpOkDto> {
      const session = sessions.get(sessionId);
      callLog.push({
        method: 'respondPermission',
        sessionId,
        requestId,
        approved,
        optionId,
        timestampMs: now(),
      });
      if (!session) return { ok: false };
      const idx = session.pendingApprovals.findIndex((a) => a.requestId === requestId);
      if (idx < 0) return { ok: false };
      const [resolved] = session.pendingApprovals.splice(idx, 1);

      const tools = session.activity.tools.map((tool) => {
        if (tool.id !== 'run-1') return tool;
        return approved
          ? { ...tool, status: 'completed', output: 'Ran 3 tests in 0.01s\nOK' }
          : { ...tool, status: 'failed', output: 'Not run: the permission was refused.' };
      });
      const plan = buildDefaultPlan(['completed', 'completed', approved ? 'completed' : 'failed']);
      session.activity = { status: approved ? 'completed' : 'failed', tools, plan };
      session.status = session.pendingApprovals.length > 0 ? 'waiting_approval' : 'ready';

      emitEvent({
        sessionId,
        kind: 'toolApprovalResolved',
        approval: resolved,
        timestampMs: now(),
      });
      emitEvent({
        sessionId,
        kind: 'activity',
        activity: session.activity,
        timestampMs: now(),
      });
      const summary = approved
        ? 'All tests pass after adding tablespoons (`14.79 ml`).'
        : 'I did not run the tests, since running commands was refused.';
      session.streamingText = summary;
      session.messages.push({
        id: `msg-${++turnCounter}`,
        role: 'assistant',
        text: summary,
        turnId: session.activeTurnId,
        timestampMs: now(),
      });
      emitEvent({
        sessionId,
        kind: 'done',
        turnId: session.activeTurnId,
        text: summary,
        stopReason: 'end_turn',
        timestampMs: now(),
      });
      return { ok: true };
    },

    async cancelSession(sessionId): Promise<AcpOkDto> {
      const session = sessions.get(sessionId);
      callLog.push({ method: 'cancelSession', sessionId, timestampMs: now() });
      if (!session) return { ok: false };
      session.cancelled = true;
      session.pendingApprovals = [];
      session.status = 'stopped';
      emitEvent({
        sessionId,
        kind: 'status',
        status: 'stopped',
        timestampMs: now(),
      });
      emitEvent({
        sessionId,
        kind: 'done',
        turnId: session.activeTurnId,
        text: session.streamingText,
        stopReason: 'cancelled',
        timestampMs: now(),
      });
      return { ok: true };
    },

    async stopSession(sessionId): Promise<AcpOkDto> {
      const session = sessions.get(sessionId);
      callLog.push({ method: 'stopSession', sessionId, timestampMs: now() });
      if (!session) return { ok: false };
      session.cancelled = true;
      session.status = 'stopped';
      session.pendingApprovals = [];
      emitEvent({
        sessionId,
        kind: 'status',
        status: 'stopped',
        timestampMs: now(),
      });
      return { ok: true };
    },

    async pollSession(sessionId): Promise<AcpSessionPollDto> {
      callLog.push({ method: 'pollSession', sessionId, timestampMs: now() });
      const session = sessions.get(sessionId);
      if (!session) {
        return {
          sessionId,
          agentId: '',
          agentName: '',
          workingDir: '',
          status: 'stopped',
          capabilities: {
            agentName: '',
            agentVersion: '',
            images: false,
            embeddedContext: false,
            resumes: false,
            protocolVersion: 1,
          },
          messages: [],
          pendingApprovals: [],
          events: [],
        };
      }
      return toPollDto(session);
    },

    async subscribeEvents(listener): Promise<() => void> {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },

    async threadSession(args): Promise<AcpThreadSessionDto> {
      callLog.push({ method: 'threadSession', threadId: args.threadId, timestampMs: now() });
      const sessionId = threadToSession.get(args.threadId);
      if (!sessionId || !sessions.has(sessionId)) {
        return { linked: false, pendingApprovals: [] };
      }
      return toThreadSessionDto(sessions.get(sessionId)!);
    },

    async threadSend(args: AcpThreadSendArgs): Promise<AcpThreadSendResultDto> {
      const threadId = args.threadId?.trim() || 'acp-flow-thread';
      const session = ensureSession({
        threadId,
        agentId: args.agentId,
        model: args.model,
        notesAccess: args.notesAccess,
      });
      callLog.push({
        method: 'threadSend',
        threadId,
        sessionId: session.sessionId,
        prompt: args.prompt,
        timestampMs: now(),
      });
      if (args.deliveryMode === 'queue' && session.status === 'working') {
        session.queuedPrompts.push(args.prompt);
        return {
          routed: true,
          queued: true,
          sessionId: session.sessionId,
          acpSessionId: session.acpSessionId,
          threadId,
          agentId: session.agentId,
          agentName: session.agentName,
          status: session.status,
          queuedPrompts: [...session.queuedPrompts],
        };
      }
      const turnId = `scripted-turn-${++turnCounter}`;
      runPromptScenario(session, args.prompt, turnId);
      return {
        routed: true,
        sessionId: session.sessionId,
        acpSessionId: session.acpSessionId,
        threadId,
        agentId: session.agentId,
        agentName: session.agentName,
        status: session.status,
        notesAccess: session.notesAccess,
        workingDir: session.workingDir,
        sessionInfo: buildSessionInfo(session.model),
      };
    },

    async threadSetNotesAccess(threadId, notesAccess): Promise<AcpThreadNotesAccessDto> {
      const sessionId = threadToSession.get(threadId);
      callLog.push({ method: 'threadSetNotesAccess', threadId, sessionId, timestampMs: now() });
      const session = sessionId ? sessions.get(sessionId) : undefined;
      if (session) session.notesAccess = notesAccess;
      return {
        ok: true,
        threadId,
        notesAccess,
        ...(session ? { sessionId: session.sessionId } : {}),
        restarted: false,
      };
    },

    async threadDelegate(args: AcpThreadDelegateArgs): Promise<AcpThreadSendResultDto> {
      const childThreadId = `${args.parentThreadId}-delegate-${++turnCounter}`;
      return transport.threadSend({
        threadId: childThreadId,
        agentId: args.targetAgentId,
        prompt: args.prompt,
        notesAccess: args.notesAccess,
      });
    },
  };

  const reset = () => {
    clearTimers();
    sessions.clear();
    threadToSession.clear();
    callLog.length = 0;
    customAgents.length = 0;
    configuredDelayMs = defaultDelayMs;
  };

  const controller: ScriptedAcpHarnessController = Object.freeze({
    version: 1,
    transport,
    configure,
    reset,
    dispose: () => {
      disposed = true;
      clearTimers();
      listeners.clear();
      sessions.clear();
      threadToSession.clear();
      registerScriptedAcpHarness(null);
      if (typeof window !== 'undefined' && window.__BRULION_SCRIPTED_ACP__ === controller) {
        delete window.__BRULION_SCRIPTED_ACP__;
      }
    },
    emitEvent,
    emitTurnError: (sessionId: string, errorMessage?: string) => {
      emitEvent({
        sessionId,
        kind: 'error',
        error: errorMessage ?? SCRIPTED_ACP_SCENARIO_DATA.errorMessage,
        timestampMs: now(),
      });
    },
    answerQuestion: (
      sessionId: string,
      answer: { optionId?: string; customAnswer?: string },
    ) => {
      const session = sessions.get(sessionId);
      if (!session || !session.questionCard) return null;
      const updated: AgentQuestionCard = {
        ...cloneQuestionCard(session.questionCard),
        ...(answer.optionId ? { selectedOptionId: answer.optionId } : {}),
        ...(answer.customAnswer ? { customAnswer: answer.customAnswer } : {}),
      };
      session.questionCard = updated;
      return cloneQuestionCard(updated);
    },
    getSession: (sessionId: string) => {
      const session = sessions.get(sessionId);
      return session ? toPollDto(session) : null;
    },
    getThreadSession: (threadId: string) => {
      const sessionId = threadToSession.get(threadId);
      if (!sessionId || !sessions.has(sessionId)) {
        return { linked: false, pendingApprovals: [] };
      }
      return toThreadSessionDto(sessions.get(sessionId)!);
    },
    getQuestionCard: (sessionId?: string) => {
      if (sessionId) {
        const card = sessions.get(sessionId)?.questionCard;
        return card ? cloneQuestionCard(card) : null;
      }
      for (const session of sessions.values()) {
        if (session.questionCard) return cloneQuestionCard(session.questionCard);
      }
      return null;
    },
    getLog: () => [...callLog],
  });

  if (options?.autoRegister) {
    registerScriptedAcpHarness(transport);
    if (typeof window !== 'undefined') {
      window.__BRULION_SCRIPTED_ACP__ = controller;
    }
  }

  return controller;
}

/** Lazily creates, registers, and attaches the global scripted ACP harness inside flow harness mode. */
export function installGlobalScriptedAcpHarness(
  initialScenario?: ScriptedAcpScenarioConfig,
): ScriptedAcpHarnessController {
  if (typeof window !== 'undefined' && window.__BRULION_SCRIPTED_ACP__) {
    if (initialScenario) {
      window.__BRULION_SCRIPTED_ACP__.configure(initialScenario);
    }
    return window.__BRULION_SCRIPTED_ACP__;
  }
  const controller = createScriptedAcpHarness({ autoRegister: true });
  if (initialScenario) {
    controller.configure(initialScenario);
  }
  return controller;
}
