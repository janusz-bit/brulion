import { RpcCallError } from '../../../client';
import type {
  AgentPresetDto,
  AgentThread,
  CodeProjectSummary,
  EffectivePluginEntryDto,
  EffectiveToolsetEntryDto,
  ExtensionSummary,
  MiddlewareChainEntryDto,
  PluginManifestToolsetDto,
  PluginProfileLayerSummaryDto,
  RegisteredSeamDto,
  ResolvedPluginProfileDto,
  RpcParams,
  RpcResult,
} from '../../../protocol';
import { mockHash, mockSettingsCid, mockDeclaredSettings } from '../extensionsHelpers';
import { mockProposedChange, mockQuestionCard } from '../seedPages';
import type { MockContext, MockHandlerMap } from '../types';

type AgentsExtensionsMethod =
  | 'agents.list'
  | 'agents.send'
  | 'agents.fork'
  | 'agents.rename'
  | 'agents.delete'
  | 'agents.recordTurn'
  | 'agents.presets.list'
  | 'agents.presets.save'
  | 'agents.presets.delete'
  | 'projects.list'
  | 'extensions.list'
  | 'extensions.toggle'
  | 'extensions.runCommand'
  | 'extensions.getSource'
  | 'extensions.saveSource'
  | 'extensions.restoreBuiltIn'
  | 'extensions.approvalReview'
  | 'extensions.approveVersion'
  | 'extensions.getSettings'
  | 'extensions.setSetting'
  | 'extensions.resetSettings'
  | 'extensions.contributions'
  | 'extensions.activateContribution'
  | 'extensions.answerQuestion'
  | 'extensions.sandboxRenderView'
  | 'extensions.sandboxEvalConsole'
  | 'plugins.profile.get'
  | 'plugins.profile.setDeviceOverride'
  | 'plugins.toolsets.set'
  | 'macros.list'
  | 'macros.save'
  | 'macros.delete'
  | 'macros.expand'
  | 'media.modelsStatus'
  | 'media.modelAction'
  | 'widgets.snapshot'
  | 'widgets.applyInbox'
  | 'writing.presets'
  | 'writing.diff'
  | 'writing.request'
  | 'writing.finish'
  | 'runtime.inspect'
  | 'plugin.docs.list'
  | 'plugin.docs.read';

const MOCK_BUILTIN_PRESETS: readonly AgentPresetDto[] = [
  {
    id: 'notes-writer',
    label: 'Notes writer',
    description: 'Writing and organizing personal Markdown notes and journals.',
    mode: 'notes',
    notesAccess: true,
    source: 'builtin',
  },
  {
    id: 'researcher',
    label: 'Researcher',
    description: 'Cross-referencing notes, flashcards, and structured knowledge.',
    mode: 'plan',
    notesAccess: true,
    source: 'builtin',
  },
  {
    id: 'gym-coach',
    label: 'Gym & habits coach',
    description: 'Workout planning, progression tracking, and daily habit reviews.',
    mode: 'notes',
    notesAccess: true,
    source: 'builtin',
  },
  {
    id: 'code-focused',
    label: 'Code focused',
    description: 'Code Mode sessions isolated from personal notes by default.',
    mode: 'build',
    notesAccess: false,
    source: 'builtin',
  },
];

const MOCK_PLUGIN_TOOLSETS: Record<string, PluginManifestToolsetDto[]> = {
  silownia: [
    {
      id: 'workouts',
      label: 'Workouts',
      defaultEnabled: true,
      tools: [
        {
          name: 'list_workouts',
          description: 'List recent workouts from journal notes.',
          mutates: false,
          inputSchema: { type: 'object', properties: {} },
        },
        {
          name: 'log_set',
          description: 'Append a training set to today’s workout.',
          mutates: true,
          inputSchema: { type: 'object', properties: { exercise: { type: 'string' } } },
        },
      ],
    },
  ],
  nawyki: [
    {
      id: 'habits',
      label: 'Habits',
      defaultEnabled: true,
      tools: [
        {
          name: 'list_habits',
          description: 'List configured habits and current streaks.',
          mutates: false,
          inputSchema: { type: 'object', properties: {} },
        },
        {
          name: 'check_habit',
          description: 'Toggle a habit completion for today.',
          mutates: true,
          inputSchema: { type: 'object', properties: { habit: { type: 'string' } } },
        },
      ],
    },
  ],
};

function isValidMockToolsetKey(raw: string): boolean {
  const trimmed = raw.trim();
  const idx = trimmed.lastIndexOf(':');
  return idx > 0 && idx < trimmed.length - 1;
}

function isValidMockPresetId(raw: string): boolean {
  const trimmed = raw.trim();
  return trimmed.length > 0 && trimmed.length <= 64 && /^[a-z0-9][a-z0-9._-]*$/.test(trimmed);
}

export function createAgentsExtensionsHandlers(ctx: MockContext): Pick<MockHandlerMap, AgentsExtensionsMethod> {
  const devicePlugins: Record<string, boolean> = {};
  const deviceToolsets: Record<string, boolean> = {};
  const projectToolsets: Record<string, Record<string, boolean>> = {};
  const devicePresets = new Map<string, AgentPresetDto>();
  const notebookPlugins: Record<string, boolean> = {};
  const notebookToolsets: Record<string, boolean> = {};
  const notebookPresets = new Map<string, AgentPresetDto>();
  const notebookWarnings: string[] = [];

  const resolveMockProfile = (
    scope: RpcParams<'plugins.profile.get'> = {},
  ): ResolvedPluginProfileDto => {
    const restrictedMode = Boolean(scope.restrictedMode);
    const readOnly = Boolean(scope.readOnly);
    const thread = scope.threadId
      ? ctx.threads.find((th) => th.id === scope.threadId)
      : undefined;
    const notesAccess =
      typeof scope.notesAccess === 'boolean'
        ? scope.notesAccess
        : thread
          ? (thread.notesAccess ?? thread.mode === 'notes')
          : true;
    const projectId = scope.projectId?.trim() || thread?.project?.trim() || undefined;
    const activePresetId =
      scope.presetId?.trim() || thread?.presetId?.trim() || undefined;

    const presetsMap = new Map<string, AgentPresetDto>();
    const builtinPresetIds: string[] = [];
    for (const preset of MOCK_BUILTIN_PRESETS) {
      builtinPresetIds.push(preset.id);
      presetsMap.set(preset.id, { ...preset });
    }
    const notebookPresetIds: string[] = [];
    for (const [id, preset] of notebookPresets.entries()) {
      notebookPresetIds.push(id);
      presetsMap.set(id, { ...preset, source: 'notebook' });
    }
    const devicePresetIds: string[] = [];
    for (const [id, preset] of devicePresets.entries()) {
      devicePresetIds.push(id);
      presetsMap.set(id, { ...preset, source: 'device' });
    }

    const warnings = [...notebookWarnings];
    const activePreset = activePresetId ? presetsMap.get(activePresetId) : undefined;
    if (activePresetId && !activePreset) {
      warnings.push(`active preset \`${activePresetId}\` not found in any profile layer`);
    }

    const builtinPluginsMap: Record<string, boolean> = {};
    const builtinToolsetsMap: Record<string, boolean> = {};
    const effectivePlugins: EffectivePluginEntryDto[] = [];
    const pluginState = new Map<string, { enabled: boolean; lock?: string }>();

    for (const ext of ctx.extensions) {
      const cid = mockSettingsCid(ext.id);
      const approved = ext.builtIn || ext.trusted;
      if (ext.builtIn) {
        builtinPluginsMap[cid] = true;
      }
      const toolsets = MOCK_PLUGIN_TOOLSETS[cid] ?? [];
      for (const ts of toolsets) {
        builtinToolsetsMap[`${cid}:${ts.id}`] = ts.defaultEnabled;
      }

      let enabled = ext.enabled;
      let source = 'builtin';
      let lockedReason: string | undefined;

      if (restrictedMode && !ext.builtIn) {
        enabled = false;
        source = 'veto';
        lockedReason = 'restricted_mode';
      } else if (!ext.builtIn && !approved) {
        enabled = false;
        source = 'veto';
        lockedReason = 'unapproved';
      } else if (devicePlugins[cid] === false || (!ext.enabled && devicePlugins[cid] !== true)) {
        enabled = false;
        source = 'device';
        lockedReason = 'device_disabled';
      } else {
        if (cid in notebookPlugins) {
          enabled = Boolean(notebookPlugins[cid]);
          source = 'notebook';
        }
        if (cid in devicePlugins) {
          enabled = Boolean(devicePlugins[cid]);
          source = 'device';
        }
      }

      pluginState.set(cid, { enabled, lock: lockedReason });
      effectivePlugins.push({
        id: cid,
        name: ext.name,
        enabled,
        builtIn: ext.builtIn,
        approved,
        source,
        ...(lockedReason ? { lockedReason } : {}),
      });
    }

    const projectMap = projectId ? projectToolsets[projectId] : undefined;
    const threadSwitched = thread?.switchedTools ?? {};
    const effectiveToolsets: EffectiveToolsetEntryDto[] = [];

    for (const ext of ctx.extensions) {
      const cid = mockSettingsCid(ext.id);
      const pState = pluginState.get(cid) ?? { enabled: false, lock: 'plugin_disabled' };
      const toolsets = MOCK_PLUGIN_TOOLSETS[cid] ?? [];

      for (const ts of toolsets) {
        const key = `${cid}:${ts.id}`;
        const exposedTools = readOnly ? ts.tools.filter((tool) => !tool.mutates) : [...ts.tools];
        const allMutatingBlocked = readOnly && ts.tools.length > 0 && exposedTools.length === 0;

        let enabled: boolean;
        let source: string;
        let lockedReason: string | undefined;

        if (!pState.enabled) {
          enabled = false;
          source = 'veto';
          lockedReason = pState.lock ?? 'plugin_disabled';
        } else if (!notesAccess) {
          enabled = false;
          source = 'veto';
          lockedReason = 'notes_access_disabled';
        } else if (allMutatingBlocked) {
          enabled = false;
          source = 'veto';
          lockedReason = 'read_only';
        } else if (deviceToolsets[key] === false) {
          enabled = false;
          source = 'device';
          lockedReason = 'device_disabled';
        } else {
          enabled = ts.defaultEnabled;
          source = 'builtin';
          if (deviceToolsets[key] === true) {
            enabled = true;
            source = 'device';
          }
          const nbVal = key in notebookToolsets ? notebookToolsets[key] : undefined;
          if (nbVal !== undefined) {
            enabled = nbVal;
            source = 'notebook';
          }
          const prVal = activePreset?.toolsets?.[key];
          if (prVal !== undefined) {
            if (!prVal) {
              enabled = false;
              source = 'preset';
            } else if (nbVal !== false) {
              enabled = true;
              source = 'preset';
            }
          }
          if (projectMap && key in projectMap) {
            enabled = Boolean(projectMap[key]);
            source = 'project';
          }
          if (key in threadSwitched) {
            enabled = Boolean(threadSwitched[key]);
            source = 'thread';
          }
        }

        effectiveToolsets.push({
          key,
          pluginId: cid,
          toolsetId: ts.id,
          label: ts.label,
          enabled,
          source,
          ...(lockedReason ? { lockedReason } : {}),
          tools: exposedTools,
        });
      }
    }

    const seams: RegisteredSeamDto[] = [];
    const asystentState = pluginState.get('asystent');
    if (asystentState) {
      seams.push({
        pluginId: 'asystent',
        pluginName: ctx.extensions.find((e) => mockSettingsCid(e.id) === 'asystent')?.name ?? 'Asystent',
        generation: asystentState.enabled ? 1 : 0,
        seam: 'prompt-sections',
        key: 'vault-context',
        label: 'Vault context',
        enabled: asystentState.enabled,
      });
    }

    const middleware: MiddlewareChainEntryDto[] = [];
    const layers: PluginProfileLayerSummaryDto[] = [
      {
        layer: 'builtin',
        label: 'Built-in defaults',
        pluginOverrides: builtinPluginsMap,
        toolsetOverrides: builtinToolsetsMap,
        presetIds: builtinPresetIds,
        warnings: [],
      },
      {
        layer: 'notebook',
        label: 'Notebook profile',
        pluginOverrides: { ...notebookPlugins },
        toolsetOverrides: { ...notebookToolsets },
        presetIds: notebookPresetIds,
        warnings: [...notebookWarnings],
      },
      {
        layer: 'device',
        label: 'Device overrides',
        pluginOverrides: { ...devicePlugins },
        toolsetOverrides: { ...deviceToolsets },
        presetIds: devicePresetIds,
        warnings: [],
      },
      {
        layer: 'session',
        label: 'Session & thread overrides',
        pluginOverrides: {},
        toolsetOverrides: { ...threadSwitched },
        presetIds: [],
        warnings: [],
      },
    ];

    return {
      layers,
      effectivePlugins,
      effectiveToolsets,
      presets: Array.from(presetsMap.values()),
      seams,
      middleware,
      ...(activePresetId ? { activePresetId } : {}),
      warnings,
    };
  };

  return {
    'agents.list': () => {
    const counts = ctx.countAgents();
    return {
      threads: ctx.threads.map((th) => ({ ...th, messages: th.messages.map((m) => ({ ...m })) })),
      waitingCount: counts.waitingCount,
      runningCount: counts.runningCount,
      devices: [...ctx.devices],
    };
    },

    'agents.send': (params) => {
    const p = params as RpcParams<'agents.send'>;
    const nonEmptyTrimmed = (raw?: string): string | undefined => {
      if (raw === undefined) return undefined;
      const t = raw.trim();
      return t.length > 0 ? t : undefined;
    };
    const applyOptTrimmed = <
      K extends
        | 'branch'
        | 'acpAgentId'
        | 'acpSessionId'
        | 'worktreePath'
        | 'envMode'
        | 'targetDeviceId'
        | 'presetId',
    >(
      target: AgentThread,
      key: K,
      incoming: string | undefined,
    ) => {
      if (incoming === undefined) return;
      const trimmed = incoming.trim();
      if (trimmed.length > 0) {
        target[key] = trimmed;
      } else {
        delete target[key];
      }
    };
    let thread = p.threadId ? ctx.threads.find((th) => th.id === p.threadId) : undefined;
    if (thread) {
      const nextProject = nonEmptyTrimmed(p.project);
      if (nextProject) thread.project = nextProject;
      const nextModel = nonEmptyTrimmed(p.model);
      if (nextModel) thread.model = nextModel;
      if (p.mode !== undefined) thread.mode = p.mode;
      if (p.notesAccess !== undefined) thread.notesAccess = p.notesAccess;
      applyOptTrimmed(thread, 'branch', p.branch);
      applyOptTrimmed(thread, 'acpAgentId', p.acpAgentId);
      applyOptTrimmed(thread, 'acpSessionId', p.acpSessionId);
      applyOptTrimmed(thread, 'worktreePath', p.worktreePath);
      applyOptTrimmed(thread, 'envMode', p.envMode);
      applyOptTrimmed(thread, 'targetDeviceId', p.targetDeviceId);
      applyOptTrimmed(thread, 'presetId', p.presetId);
      if (p.switchedTools) {
        thread.switchedTools = { ...thread.switchedTools, ...p.switchedTools };
      }
    } else {
      const mode = p.mode ?? 'notes';
      const notesAccess =
        p.notesAccess !== undefined ? p.notesAccess : mode === 'notes' ? true : undefined;
      const branch = nonEmptyTrimmed(p.branch);
      const acpAgentId = nonEmptyTrimmed(p.acpAgentId);
      const acpSessionId = nonEmptyTrimmed(p.acpSessionId);
      const worktreePath = nonEmptyTrimmed(p.worktreePath);
      const envMode = nonEmptyTrimmed(p.envMode);
      const targetDeviceId = nonEmptyTrimmed(p.targetDeviceId);
      const presetId = nonEmptyTrimmed(p.presetId);
      thread = {
        id: ctx.nextId('thread'),
        title: (p.message ?? 'Nowy wątek').slice(0, 48),
        project: nonEmptyTrimmed(p.project) ?? 'Notatki',
        model: nonEmptyTrimmed(p.model) ?? 'Claude Sonnet',
        mode,
        state: 'idle',
        updatedAgo: 'teraz',
        updatedAtMs: Date.now(),
        changedFilesCount: 0,
        messages: [],
        ...(notesAccess !== undefined ? { notesAccess } : {}),
        ...(branch ? { branch } : {}),
        ...(acpAgentId ? { acpAgentId } : {}),
        ...(acpSessionId ? { acpSessionId } : {}),
        ...(worktreePath ? { worktreePath } : {}),
        ...(envMode ? { envMode } : {}),
        ...(targetDeviceId ? { targetDeviceId } : {}),
        ...(presetId ? { presetId } : {}),
        ...(p.switchedTools && Object.keys(p.switchedTools).length > 0
          ? { switchedTools: { ...p.switchedTools } }
          : {}),
      };
      ctx.threads.unshift(thread);
    }

    if (p.approvalDecision) {
      const { approvalId, decision } = p.approvalDecision;
      thread.messages = thread.messages.map((msg) => {
        if (msg.approval?.id !== approvalId) return msg;
        return {
          ...msg,
          approval: { ...msg.approval, resolved: decision },
          plan: msg.plan?.map((step) =>
            step.status === 'waiting'
              ? { ...step, status: decision === 'reject' ? 'failed' : 'done' }
              : step,
          ),
        };
      });
      thread.state = 'idle';
      thread.unread = false;
      thread.updatedAgo = 'teraz';
      thread.messages.push({
        id: ctx.nextId('msg'),
        role: 'assistant',
        text:
          decision === 'reject'
            ? 'Zatrzymałem polecenie zgodnie z decyzją użytkownika.'
            : 'Polecenie zakończyło się powodzeniem: wszystkie testy i budowanie przeszły bez błędów.',
        timestamp: 'teraz',
        workLog: decision === 'reject' ? 'Anulowano' : 'Pracował przez 6 s · uruchomiono check',
      });
    } else if (p.message && p.message.trim().length > 0) {
      const text = p.message.trim();
      thread.messages.push({
        id: ctx.nextId('msg'),
        role: 'user',
        text,
        timestamp: 'teraz',
      });
      thread.messages.push({
        id: ctx.nextId('msg'),
        role: 'assistant',
        text: `Przyjąłem polecenie w kontekście „${thread.project}”: ${text}`,
        timestamp: 'teraz',
        workLog: 'Pracował przez 2 s',
      });
      thread.state = 'idle';
      thread.unread = false;
      thread.updatedAgo = 'teraz';
    }

    const counts = ctx.countAgents();
    ctx.emit({
      type: 'agent.status',
      threadId: thread.id,
      state: thread.state,
      waitingCount: counts.waitingCount,
      runningCount: counts.runningCount,
    });
    return { thread: { ...thread, messages: [...thread.messages] } };
    },

    'agents.fork': (params) => {
    const p = params as RpcParams<'agents.fork'>;
    const parent = ctx.threads.find((th) => th.id === p.threadId);
    if (!parent) {
      throw new Error(`Thread not found: ${p.threadId}`);
    }
    let messages = parent.messages.map((m) => ({ ...m }));
    if (p.fromMessageId) {
      const idx = messages.findIndex((m) => m.id === p.fromMessageId);
      if (idx >= 0) {
        messages = messages.slice(0, idx + 1);
      }
    }
    const forked: AgentThread = {
      ...parent,
      id: ctx.nextId('thread'),
      title: p.title?.trim() || `${parent.title} (fork)`,
      state: 'idle',
      updatedAgo: 'teraz',
      unread: false,
      messages,
      parentThreadId: parent.id,
      ...(p.fromMessageId ? { forkFromMessageId: p.fromMessageId } : {}),
      branchLabel: parent.title,
      updatedAtMs: Date.now(),
    };
    ctx.threads.unshift(forked);
    return { thread: { ...forked, messages: [...forked.messages] } };
    },

    'agents.rename': (params) => {
    const p = params as RpcParams<'agents.rename'>;
    const thread = ctx.threads.find((th) => th.id === p.threadId);
    if (!thread) {
      throw new Error(`Thread not found: ${p.threadId}`);
    }
    const nextTitle = p.title.trim();
    if (nextTitle) {
      thread.title = nextTitle;
      thread.updatedAtMs = Date.now();
    }
    return { thread: { ...thread, messages: [...thread.messages] } };
    },

    'agents.delete': (params) => {
    const p = params as RpcParams<'agents.delete'>;
    const idx = ctx.threads.findIndex((th) => th.id === p.threadId);
    const deleted = idx >= 0;
    if (deleted) {
      ctx.threads.splice(idx, 1);
    }
    return { deleted, threadId: p.threadId };
    },

    'agents.recordTurn': (params) => {
    const p = params as RpcParams<'agents.recordTurn'>;
    const nonEmptyTrimmed = (raw?: string): string | undefined => {
      if (raw === undefined) return undefined;
      const t = raw.trim();
      return t.length > 0 ? t : undefined;
    };
    const applyOptTrimmed = <
      K extends
        | 'acpAgentId'
        | 'acpSessionId'
        | 'worktreePath'
        | 'branch'
        | 'envMode'
        | 'targetDeviceId'
        | 'parentThreadId'
        | 'forkFromMessageId'
        | 'branchLabel'
        | 'presetId',
    >(
      target: AgentThread,
      key: K,
      incoming: string | undefined,
    ) => {
      if (incoming === undefined) return;
      const trimmed = incoming.trim();
      if (trimmed.length > 0) {
        target[key] = trimmed;
      } else {
        delete target[key];
      }
    };
    let thread = p.threadId ? ctx.threads.find((th) => th.id === p.threadId) : undefined;
    if (thread) {
      const nextTitle = nonEmptyTrimmed(p.title);
      if (nextTitle) thread.title = nextTitle.slice(0, 80);
      const nextProject = nonEmptyTrimmed(p.project);
      if (nextProject) thread.project = nextProject;
      const nextModel = nonEmptyTrimmed(p.model);
      if (nextModel) thread.model = nextModel;
      if (p.mode !== undefined) thread.mode = p.mode;
      if (p.notesAccess !== undefined) thread.notesAccess = p.notesAccess;
      applyOptTrimmed(thread, 'acpAgentId', p.acpAgentId);
      applyOptTrimmed(thread, 'acpSessionId', p.acpSessionId);
      applyOptTrimmed(thread, 'worktreePath', p.worktreePath);
      applyOptTrimmed(thread, 'branch', p.branch);
      applyOptTrimmed(thread, 'envMode', p.envMode);
      applyOptTrimmed(thread, 'targetDeviceId', p.targetDeviceId);
      applyOptTrimmed(thread, 'parentThreadId', p.parentThreadId);
      applyOptTrimmed(thread, 'forkFromMessageId', p.forkFromMessageId);
      applyOptTrimmed(thread, 'branchLabel', p.branchLabel);
      applyOptTrimmed(thread, 'presetId', p.presetId);
      if (p.switchedTools) {
        thread.switchedTools = { ...thread.switchedTools, ...p.switchedTools };
      }
    } else {
      const mode = p.mode ?? 'notes';
      const notesAccess =
        p.notesAccess !== undefined ? p.notesAccess : mode === 'notes' ? true : undefined;
      const acpAgentId = nonEmptyTrimmed(p.acpAgentId);
      const acpSessionId = nonEmptyTrimmed(p.acpSessionId);
      const worktreePath = nonEmptyTrimmed(p.worktreePath);
      const branch = nonEmptyTrimmed(p.branch);
      const envMode = nonEmptyTrimmed(p.envMode);
      const targetDeviceId = nonEmptyTrimmed(p.targetDeviceId);
      const parentThreadId = nonEmptyTrimmed(p.parentThreadId);
      const forkFromMessageId = nonEmptyTrimmed(p.forkFromMessageId);
      const branchLabel = nonEmptyTrimmed(p.branchLabel);
      const presetId = nonEmptyTrimmed(p.presetId);
      thread = {
        id: nonEmptyTrimmed(p.threadId) ?? ctx.nextId('thread'),
        title: (nonEmptyTrimmed(p.title) ?? nonEmptyTrimmed(p.userMessage) ?? 'Nowy wątek').slice(
          0,
          80,
        ),
        project: nonEmptyTrimmed(p.project) ?? 'Notatki',
        model: nonEmptyTrimmed(p.model) ?? 'Claude Sonnet',
        mode,
        state: 'idle',
        updatedAgo: 'teraz',
        changedFilesCount: 0,
        messages: [],
        updatedAtMs: Date.now(),
        ...(notesAccess !== undefined ? { notesAccess } : {}),
        ...(acpAgentId ? { acpAgentId } : {}),
        ...(acpSessionId ? { acpSessionId } : {}),
        ...(worktreePath ? { worktreePath } : {}),
        ...(branch ? { branch } : {}),
        ...(envMode ? { envMode } : {}),
        ...(targetDeviceId ? { targetDeviceId } : {}),
        ...(parentThreadId ? { parentThreadId } : {}),
        ...(forkFromMessageId ? { forkFromMessageId } : {}),
        ...(branchLabel ? { branchLabel } : {}),
        ...(presetId ? { presetId } : {}),
        ...(p.switchedTools && Object.keys(p.switchedTools).length > 0
          ? { switchedTools: { ...p.switchedTools } }
          : {}),
      };
      ctx.threads.unshift(thread);
    }
    if (p.userMessage && p.userMessage.trim().length > 0) {
      thread.messages.push({
        id: ctx.nextId('msg'),
        role: 'user',
        text: p.userMessage.trim(),
        timestamp: 'teraz',
      });
    }
    if (
      p.assistantMessage !== undefined ||
      (p.proposedChanges && p.proposedChanges.length > 0) ||
      p.question ||
      (p.drawings && p.drawings.length > 0) ||
      (p.pluginEvents && p.pluginEvents.length > 0)
    ) {
      thread.messages.push({
        id: ctx.nextId('msg'),
        role: 'assistant',
        text: p.assistantMessage ?? '',
        timestamp: 'teraz',
        ...(p.thinking ? { thinking: p.thinking } : {}),
        ...(p.workLog ? { workLog: p.workLog } : {}),
        ...(p.changedFiles ? { changedFiles: p.changedFiles } : {}),
        ...(p.proposedChanges ? { proposedChanges: p.proposedChanges.map(mockProposedChange) } : {}),
        ...(p.question ? { question: mockQuestionCard(p.question) } : {}),
        ...(p.drawings ? { drawings: p.drawings } : {}),
        ...(p.pluginEvents && p.pluginEvents.length > 0 ? { pluginEvents: p.pluginEvents } : {}),
      });
    }
    if (p.changeStatusUpdate) {
      const upd = p.changeStatusUpdate;
      for (const m of thread.messages) {
        if (m.id === upd.messageId && m.proposedChanges) {
          m.proposedChanges = m.proposedChanges.map((c) =>
            c.id === upd.changeId ? { ...c, status: upd.status } : c,
          );
        }
      }
    }
    if (p.questionAnswerUpdate) {
      const upd = p.questionAnswerUpdate;
      for (const m of thread.messages) {
        if (m.id === upd.messageId && m.question) {
          m.question = {
            ...m.question,
            ...(upd.optionId !== undefined ? { selectedOptionId: upd.optionId } : {}),
            ...(upd.customAnswer !== undefined ? { customAnswer: upd.customAnswer } : {}),
          };
        }
      }
    }
    thread.state = p.question ? 'waiting' : 'idle';
    thread.updatedAgo = 'teraz';
    thread.updatedAtMs = Date.now();
    return { thread: { ...thread, messages: [...thread.messages] } };
    },

    'projects.list': () => {
    const projects: CodeProjectSummary[] = ctx.seedProjects.map((proj) => ({
      ...proj,
      openThreads: ctx.threads.filter((th) => th.project === proj.name).length,
    }));
    return { projects };
    },

    'extensions.list': () => {
    return {
      extensions: ctx.extensions.map((ext) => ({
        ...ext,
        ...(ctx.mockExtSources.has(ext.id) ? { customized: true } : {}),
        commands: ext.commands.map((c) => ({ ...c })),
      })),
      overlay: {
        revision: 1,
        destinations: [],
        commands: ctx.extensions
          .filter((ext) => !ext.builtIn && ext.enabled && ext.trusted)
          .flatMap((ext) =>
            ext.commands.map((c) => ({
              extension: ext.id,
              extensionTitle: ext.name,
              commandId: c.id,
              label: c.title,
            })),
          ),
        live: [],
        replaced: [],
        contributions: [],
        decorators: [],
        themeVars: {},
        inputRules: [],
        tagStyles: [],
        viewReplacements: [],
        runtimePlugins: [],
      },
    };
    },

    'extensions.toggle': (params) => {
    const p = params as RpcParams<'extensions.toggle'>;
    let updated: ExtensionSummary | null = null;
    ctx.extensions = ctx.extensions.map((ext) => {
      if (ext.id !== p.id) return ext;
      updated = { ...ext, enabled: p.enabled, commands: ext.commands.map((c) => ({ ...c })) };
      return updated;
    });
    if (!updated) {
      throw new Error(`Extension not found: ${p.id}`);
    }
    ctx.emit({ type: 'extensions.changed', revision: Date.now() });
    return { extension: updated };
    },

    'extensions.runCommand': (params) => {
    const p = params as RpcParams<'extensions.runCommand'>;
    const ext = ctx.extensions.find((item) => item.id === p.extensionId);
    if (!ext) {
      return { ok: false, message: `Unknown extension: ${p.extensionId}` };
    }
    if (!ext.enabled) {
      return {
        ok: false,
        message:
          ctx.settings.language === 'en'
            ? `${ext.name} is disabled`
            : ctx.settings.language === 'de'
              ? `${ext.name} ist deaktiviert`
              : `Rozszerzenie ${ext.name} jest wyłączone`,
      };
    }
    const cmd = ext.commands.find((c) => c.id === p.commandId);
    if (!cmd) {
      return { ok: false, message: `Unknown command: ${p.commandId}` };
    }
    const message =
      ctx.settings.language === 'en'
        ? `${ext.name}: ran “${cmd.title}”`
        : ctx.settings.language === 'de'
          ? `${ext.name}: „${cmd.title}” ausgeführt`
          : `${ext.name}: wykonano „${cmd.title}”`;
    return { ok: true, message };
    },

    'extensions.getSource': (params) => {
    const p = params as RpcParams<'extensions.getSource'>;
    const ext = ctx.extensions.find((e) => e.id === p.id);
    if (!ext) {
      throw new Error(`Extension not found: ${p.id}`);
    }
    if (ext.builtIn) {
      return {
        id: ext.id,
        name: ext.name,
        builtIn: true,
        customized: false,
        source: '',
        defaultSource: '',
        filePath: undefined,
      };
    }
    const source = ctx.mockExtSources.get(ext.id) ?? `# ${ext.name}\n`;
    return {
      id: ext.id,
      name: ext.name,
      builtIn: false,
      customized: false,
      source,
      defaultSource: source,
      filePath: `Plugins/${ext.id}.md`,
    };
    },

    'extensions.saveSource': (params) => {
    const p = params as RpcParams<'extensions.saveSource'>;
    const ext = ctx.extensions.find((e) => e.id === p.id);
    if (!ext) {
      throw new Error(`Extension not found: ${p.id}`);
    }
    if (!p.source.trim()) {
      throw new Error('Extension source cannot be empty');
    }
    if (ext.builtIn) {
      throw new Error(
        'Luau source overrides for built-in plugins were removed in Plugin Kernel Stage 2; built-ins run as compiled WebAssembly plugins.',
      );
    }
    ctx.mockExtSources.set(ext.id, p.source);
    return {
      id: ext.id,
      name: ext.name,
      builtIn: false,
      customized: false,
      source: p.source,
      defaultSource: p.source,
      filePath: `Plugins/${ext.id}.md`,
    };
    },

    'extensions.restoreBuiltIn': (params) => {
    const p = params as RpcParams<'extensions.restoreBuiltIn'>;
    const ext = ctx.extensions.find((e) => e.id === p.id);
    if (!ext || !ext.builtIn) {
      throw new Error(`Extension "${p.id}" is not a built-in extension`);
    }
    throw new Error(
      'Luau source overrides for built-in plugins were removed in Plugin Kernel Stage 2; built-ins run as compiled WebAssembly plugins.',
    );
    },

    'extensions.approvalReview': (params) => {
    const p = params as RpcParams<'extensions.approvalReview'>;
    const ext = ctx.extensions.find((e) => e.id === p.id);
    const src = ctx.mockExtSources.get(p.id) ?? `# ${ext?.name ?? p.id}\npermissions: [read]\n`;
    const hash = mockHash(src);
    const prev = ctx.mockExtApprovals.get(p.id);
    const diffLines = src.split('\n').map((text, idx) => ({
      kind: prev ? ('context' as const) : ('add' as const),
      ...(prev ? { oldLine: idx + 1 } : {}),
      newLine: idx + 1,
      text,
    }));
    return {
      id: p.id,
      path: p.path ?? `Plugins/${p.id}.md`,
      title: ext?.name ?? p.id,
      hash,
      before: Boolean(prev),
      builtin: ext?.builtIn && ctx.mockExtSources.has(p.id) ? ext.name : '',
      added: prev ? 0 : diffLines.length,
      removed: 0,
      permissions: ['read'],
      newPermissions: prev ? [] : ['read'],
      diffLines,
      approved: prev?.hash === hash || Boolean(ext?.builtIn && !ctx.mockExtSources.has(p.id)),
    };
    },

    'extensions.approveVersion': (params) => {
    const p = params as RpcParams<'extensions.approveVersion'>;
    const ext = ctx.extensions.find((e) => e.id === p.id);
    const src = ctx.mockExtSources.get(p.id) ?? `# ${ext?.name ?? p.id}\npermissions: [read]\n`;
    const liveHash = mockHash(src);
    if (p.expectedHash && p.expectedHash !== liveHash) {
      return {
        outcome: 'changed',
        hash: liveHash,
        state: 'approval',
        message: 'Code changed while reading.',
      };
    }
    ctx.mockExtApprovals.set(p.id, { hash: liveHash, source: src });
    ctx.extensions = ctx.extensions.map((e) =>
      e.id === p.id ? { ...e, trusted: true, enabled: p.enable ? true : e.enabled } : e,
    );
    ctx.emit({ type: 'extensions.changed', revision: Date.now() });
    return {
      outcome: 'ok',
      hash: liveHash,
      state: p.enable ? 'on' : 'approved',
      message: `Approved ${ext?.name ?? p.id}`,
    };
    },

    'extensions.getSettings': (params) => {
    const p = params as RpcParams<'extensions.getSettings'>;
    return ctx.mockSettingRowsFor(p.extensionId);
    },

    'extensions.setSetting': (params) => {
    const p = params as RpcParams<'extensions.setSetting'>;
    const cid = mockSettingsCid(p.extensionId);
    ctx.mockCheckSetting(cid, p.key, p.value);
    const prev = { ...ctx.mockExtSettings.get(cid) };
    if (p.value === null) delete prev[p.key];
    else prev[p.key] = p.value;
    ctx.mockExtSettings.set(cid, prev);
    return ctx.mockSettingRowsFor(cid);
    },

    'extensions.resetSettings': (params) => {
    const p = params as RpcParams<'extensions.resetSettings'>;
    const cid = mockSettingsCid(p.extensionId);
    mockDeclaredSettings(cid);
    ctx.mockExtSettings.delete(cid);
    return ctx.mockSettingRowsFor(cid);
    },

    'extensions.contributions': (params) => {
    const p = params as RpcParams<'extensions.contributions'>;
    const canonicalMockExt = (raw: string) => {
      switch (raw.trim()) {
        case 'ext-gym':
        case 'gym':
          return 'silownia';
        case 'ext-habits':
        case 'habits':
          return 'nawyki';
        case 'ext-flashcards':
        case 'flashcards':
          return 'fiszki';
        case 'ext-assistant':
        case 'assistant':
          return 'asystent';
        default:
          return raw.trim();
      }
    };
    const isMockEnabled = (extId: string) => {
      const target = canonicalMockExt(extId);
      const found = ctx.extensions.find((ext) => canonicalMockExt(ext.id) === target);
      return found ? found.enabled : true;
    };
    const all = [
      { extension: 'silownia', extensionTitle: 'Gym', id: 'quick-log-set', slot: 'sidebar' as const, label: 'Log workout set', icon: 'dumbbell', title: 'Gym', actionKind: 'app', target: 'quick-log-set' },
      { extension: 'nawyki', extensionTitle: 'Habits', id: 'quick-checkin', slot: 'pageMenu' as const, label: 'Check in habit', icon: 'flame', title: 'Habits', actionKind: 'command', target: 'tick' },
    ].filter((item) => isMockEnabled(item.extension));
    const items = p.slot ? all.filter((i) => i.slot === p.slot) : all;
    return { revision: ctx.mockQuestionSerial, items };
    },

    'extensions.activateContribution': (params) => {
    const p = params as RpcParams<'extensions.activateContribution'>;
    const targetCanonical =
      p.extension === 'ext-gym' || p.extension === 'gym'
        ? 'silownia'
        : p.extension === 'ext-habits' || p.extension === 'habits'
          ? 'nawyki'
          : p.extension === 'ext-flashcards' || p.extension === 'flashcards'
            ? 'fiszki'
            : p.extension === 'ext-assistant' || p.extension === 'assistant'
              ? 'asystent'
              : p.extension;
    const foundExt = ctx.extensions.find((ext) => {
      const cid =
        ext.id === 'ext-gym'
          ? 'silownia'
          : ext.id === 'ext-habits'
            ? 'nawyki'
            : ext.id === 'ext-flashcards'
              ? 'fiszki'
              : ext.id === 'ext-assistant'
                ? 'asystent'
                : ext.id;
      return cid === targetCanonical;
    });
    if (foundExt && !foundExt.enabled) {
      return {
        ok: false,
        message: `Extension ${foundExt.name} is disabled.`,
      };
    }
    const item = `${targetCanonical}/${p.id}`;
    if (item !== 'silownia/quick-log-set' && item !== 'nawyki/quick-checkin') {
      throw new Error(`There is no command “${item}”.`);
    }
    const gym = targetCanonical === 'silownia';
    const names = gym
      ? ctx.mockGymWorkouts.toReversed().flatMap((w) => w.exercises.map((e) => e.name))
      : ctx.habits.map((h) => h.name);
    ctx.mockQuestionSerial += 1;
    ctx.mockQuestion = { serial: ctx.mockQuestionSerial, asks: gym ? 'exercise' : 'habit' };
    return {
      ok: true,
      message: '',
      question: {
        serial: ctx.mockQuestionSerial,
        extensionId: targetCanonical,
        extensionTitle: gym ? 'Gym' : 'Habits',
        kind: 'choose',
        title: gym ? 'Choose an exercise' : 'Choose a habit',
        details: '',
        placeholder: '',
        options: [...new Set(names)],
        fields: [],
      },
    };
    },

    'extensions.answerQuestion': async (params) => {
    const p = params as RpcParams<'extensions.answerQuestion'>;
    const asked = ctx.mockQuestion;
    if (!asked || asked.serial !== p.serial) {
      throw new Error('This question is no longer waiting for an answer. Nothing was saved.');
    }
    ctx.mockQuestion = null;
    if (p.cancelled) return { ok: true, message: '' };
    if (asked.asks === 'habit') {
      const habit = ctx.habits.find((h) => h.name === p.choice);
      if (!habit) throw new Error('No habit was chosen. Nothing was saved.');
      if (!habit.completedToday) await ctx.call('habits.toggle', { habitId: habit.id });
      return { ok: true, message: `Done: ${habit.name}` };
    }
    if (asked.asks === 'exercise') {
      const exercise = p.choice ?? '';
      const last = ctx.mockGymWorkouts
        .flatMap((w) => w.exercises)
        .findLast((e) => e.name === exercise);
      if (!last) throw new Error('No exercise was chosen. Nothing was saved.');
      ctx.mockQuestionSerial += 1;
      ctx.mockQuestion = { serial: ctx.mockQuestionSerial, asks: 'set', exercise };
      const number = { kind: 'number' as const, placeholder: '', textValue: '', max: 1000 };
      return {
        ok: true,
        message: '',
        nextQuestion: {
          serial: ctx.mockQuestionSerial,
          extensionId: 'silownia',
          extensionTitle: 'Gym',
          kind: 'form',
          title: `New set: ${exercise}`,
          details: '',
          placeholder: '',
          options: [],
          fields: [
            { ...number, key: 'weight', label: 'Weight', unit: ctx.mockGymUnit(), numberValue: last.lastWeight ?? 0, step: 2.5, min: 0 },
            { ...number, key: 'reps', label: 'Reps', unit: '', numberValue: last.lastReps ?? 8, step: 1, min: 1 },
          ],
        },
      };
    }
    const weight = Number(p.formValues?.weight);
    const reps = Number(p.formValues?.reps);
    if (!(weight >= 0 && reps >= 1)) throw new Error('Nothing was saved.');
    await ctx.call('gym.logSet', { exercise: asked.exercise, weight, reps });
    return {
      ok: true,
      message: `Set logged: ${asked.exercise} ${weight} ${ctx.mockGymUnit()} × ${reps}`,
    };
    },

    'extensions.sandboxRenderView': (params) => {
    const p = params as RpcParams<'extensions.sandboxRenderView'>;
    const targetCanonical =
      p.extensionId === 'ext-gym' || p.extensionId === 'gym'
        ? 'silownia'
        : p.extensionId === 'ext-habits' || p.extensionId === 'habits'
          ? 'nawyki'
          : p.extensionId === 'ext-flashcards' || p.extensionId === 'flashcards'
            ? 'fiszki'
            : p.extensionId === 'ext-assistant' || p.extensionId === 'assistant'
              ? 'asystent'
              : p.extensionId;
    const foundExt = ctx.extensions.find((ext) => {
      const cid =
        ext.id === 'ext-gym'
          ? 'silownia'
          : ext.id === 'ext-habits'
            ? 'nawyki'
            : ext.id === 'ext-flashcards'
              ? 'fiszki'
              : ext.id === 'ext-assistant'
                ? 'asystent'
                : ext.id;
      return cid === targetCanonical;
    });
    if (foundExt && !foundExt.enabled) {
      const msg = `Extension ${foundExt.name} is disabled.`;
      return {
        ok: false,
        extensionId: p.extensionId,
        viewId: p.viewId ?? 'main',
        title: foundExt.name,
        runtime: 'wasm-sandbox',
        root: {
          type: 'stack',
          children: [{ type: 'alert', title: foundExt.name, text: msg, tone: 'warning' }],
        },
        logs: [`sandbox render blocked: ${p.extensionId} is disabled`],
        durationMs: 0,
        error: msg,
      };
    }
    return {
      ok: true,
      extensionId: p.extensionId,
      viewId: p.viewId ?? 'main',
      title: p.extensionId,
      runtime: 'wasm-sandbox',
      root: {
        kind: 'stack',
        gap: 12,
        children: [
          { kind: 'heading', level: 2, text: `Sandbox: ${p.extensionId}` },
          { kind: 'stats', items: [{ label: 'Pages', value: String(ctx.pages.size), tone: 'accent' }] },
          { kind: 'button', label: 'Refresh', action: 'refresh', primary: true },
        ],
      },
      logs: [`sandbox render ${p.extensionId}`],
      durationMs: 1,
    };
    },

    'extensions.sandboxEvalConsole': (params) => {
    const p = params as RpcParams<'extensions.sandboxEvalConsole'>;
    if (p.extensionId) {
      const targetCanonical =
        p.extensionId === 'ext-gym' || p.extensionId === 'gym'
          ? 'silownia'
          : p.extensionId === 'ext-habits' || p.extensionId === 'habits'
            ? 'nawyki'
            : p.extensionId === 'ext-flashcards' || p.extensionId === 'flashcards'
              ? 'fiszki'
              : p.extensionId === 'ext-assistant' || p.extensionId === 'assistant'
                ? 'asystent'
                : p.extensionId;
      const foundExt = ctx.extensions.find((ext) => {
        const cid =
          ext.id === 'ext-gym'
            ? 'silownia'
            : ext.id === 'ext-habits'
              ? 'nawyki'
              : ext.id === 'ext-flashcards'
                ? 'fiszki'
                : ext.id === 'ext-assistant'
                  ? 'asystent'
                  : ext.id;
        return cid === targetCanonical;
      });
      if (foundExt && !foundExt.enabled) {
        return {
          ok: false,
          output: '',
          logs: [],
          durationMs: 0,
          mutatedPaths: [],
          error: `Extension ${foundExt.name} is disabled.`,
        };
      }
    }
    const code = (p.code ?? '').trim();
    if (!code) {
      return {
        ok: false,
        output: '',
        logs: [],
        durationMs: 0,
        mutatedPaths: [],
        error: 'Console input is empty.',
      };
    }
    return {
      ok: false,
      output: '',
      logs: [],
      durationMs: 0,
      mutatedPaths: [],
      error: 'Luau scripting was removed in Plugin Kernel Stage 2. Use WebAssembly plugins (Blood or Rust) instead.',
    };
    },

    'macros.list': () => {
    return { macros: ctx.mockUserMacros.map((m) => ({ ...m })) };
    },

    'macros.save': (params) => {
    const p = params as RpcParams<'macros.save'>;
    const name = (p.name ?? '').trim();
    if (!name) throw new Error('Macro name is required');
    const trigger = ((p.trigger ?? name)
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, '-')
      .replace(/^-+|-+$/g, '')) || 'macro';
    const existingIdx = ctx.mockUserMacros.findIndex(
      (m) => (!m.builtIn && p.id && m.id === p.id) || (!m.builtIn && m.trigger === trigger),
    );
    const entry = {
      id: existingIdx >= 0 ? ctx.mockUserMacros[existingIdx]!.id : `macro-${trigger}-${Date.now()}`,
      name,
      trigger,
      body: p.body ?? '',
      description: (p.description ?? '').trim(),
      builtIn: false,
      updatedAtMs: Date.now(),
    };
    if (existingIdx >= 0) {
      ctx.mockUserMacros[existingIdx] = entry;
    } else {
      ctx.mockUserMacros.unshift(entry);
    }
    return {
      macro: { ...entry },
      macros: ctx.mockUserMacros.map((m) => ({ ...m })),
    };
    },

    'macros.delete': (params) => {
    const p = params as RpcParams<'macros.delete'>;
    const idx = ctx.mockUserMacros.findIndex((m) => !m.builtIn && (m.id === p.id || m.trigger === p.id));
    const deleted = idx >= 0;
    if (deleted) ctx.mockUserMacros.splice(idx, 1);
    return {
      deleted,
      id: p.id,
      macros: ctx.mockUserMacros.map((m) => ({ ...m })),
    };
    },

    'macros.expand': (params) => {
    const p = params as RpcParams<'macros.expand'>;
    const raw = (p.source ?? '').trim();
    const inner = raw.replace(/^\{\{/, '').replace(/\}\}$/, '').trim();
    const todayIso = new Date().toISOString().slice(0, 10);
    const timeHm = new Date().toTimeString().slice(0, 5);
    if (inner.startsWith('ext:')) {
      const rest = inner.slice(4).trim();
      const [target, ...argParts] = rest.split(/\s+/);
      const [extId = '', macroName = ''] = (target ?? '').split('/');
      const ext = ctx.extensions.find((e) => e.id === extId || e.id === `ext-${extId}` || e.name.toLowerCase() === extId.toLowerCase());
      if (!ext) {
        return {
          ok: false,
          expanded: raw,
          state: 'unknown',
          extensionId: extId,
          extensionTitle: extId,
          builtIn: false,
          message: `No extension '${extId}' installed`,
        };
      }
      if (!ext.enabled) {
        return {
          ok: false,
          expanded: raw,
          state: 'off',
          extensionId: ext.id,
          extensionTitle: ext.name,
          builtIn: ext.builtIn,
          message: `Extension '${ext.name}' is off`,
        };
      }
      const args = argParts.join(' ');
      return {
        ok: true,
        expanded: args ? `${extId}/${macroName}: ${args}` : `${extId}/${macroName} (${todayIso})`,
        state: 'ok',
        extensionId: ext.id,
        extensionTitle: ext.name,
        builtIn: ext.builtIn,
      };
    }
    const [head = '', ...restParts] = inner.split(/\s+/);
    const argsStr = restParts.join(' ');
    const found = ctx.mockUserMacros.find(
      (m) => m.trigger === head.toLowerCase() || m.name.toLowerCase() === head.toLowerCase(),
    );
    if (!found) {
      return {
        ok: false,
        expanded: raw,
        state: 'unknown',
        builtIn: false,
        message: `Unknown macro '${head}'`,
      };
    }
    const expanded = found.body
      .replaceAll('{{date}}', todayIso)
      .replaceAll('{{time}}', timeHm)
      .replaceAll('{{title}}', p.pageTitle ?? '')
      .replaceAll('{{args}}', argsStr)
      .replaceAll('{{arg1}}', restParts[0] ?? '')
      .replaceAll('{{selection}}', p.selection ?? '');
    return {
      ok: true,
      expanded,
      state: 'ok',
      builtIn: found.builtIn,
    };
    },

    'media.modelsStatus': () => {
    return {
      semanticModels: [
        {
          id: 'bge-small-en-v1.5-q4',
          kind: 'semantic',
          name: 'BGE Small v1.5 (Q4 GGUF)',
          sizeMb: 24,
          installed: ctx.mockInstalledSemantic.has('bge-small-en-v1.5-q4'),
          active: ctx.settings.semanticModel === 'bge-small-en-v1.5-q4',
          languages: 'en',
        },
        {
          id: 'multilingual-e5-small-q4',
          kind: 'semantic',
          name: 'Multilingual E5 Small (Q4 GGUF)',
          sizeMb: 82,
          installed: ctx.mockInstalledSemantic.has('multilingual-e5-small-q4'),
          active: ctx.settings.semanticModel === 'multilingual-e5-small-q4',
          languages: 'pl, en, de, 90+',
        },
        {
          id: 'nomic-embed-text-v1.5-q4',
          kind: 'semantic',
          name: 'Nomic Embed Text v1.5 (Q4 GGUF)',
          sizeMb: 84,
          installed: ctx.mockInstalledSemantic.has('nomic-embed-text-v1.5-q4'),
          active: ctx.settings.semanticModel === 'nomic-embed-text-v1.5-q4',
          languages: 'en, pl, de',
        },
      ],
      whisperModels: [
        {
          id: 'tiny',
          kind: 'whisper',
          name: 'Whisper Tiny (ggml-tiny.bin)',
          sizeMb: 75,
          installed: ctx.mockInstalledWhisper.has('tiny'),
          active: ctx.settings.whisperModel === 'tiny',
          languages: 'multilingual',
        },
        {
          id: 'base',
          kind: 'whisper',
          name: 'Whisper Base (ggml-base.bin)',
          sizeMb: 142,
          installed: ctx.mockInstalledWhisper.has('base'),
          active: ctx.settings.whisperModel === 'base',
          languages: 'multilingual',
        },
        {
          id: 'small',
          kind: 'whisper',
          name: 'Whisper Small (ggml-small.bin)',
          sizeMb: 466,
          installed: ctx.mockInstalledWhisper.has('small'),
          active: ctx.settings.whisperModel === 'small',
          languages: 'multilingual',
        },
        {
          id: 'medium',
          kind: 'whisper',
          name: 'Whisper Medium (ggml-medium.bin)',
          sizeMb: 1530,
          installed: ctx.mockInstalledWhisper.has('medium'),
          active: ctx.settings.whisperModel === 'medium',
          languages: 'multilingual',
        },
      ],
      ocrIndexedCount: ctx.mockOcrIndexed,
      semanticIndexedCount: ctx.mockSemanticIndexed,
      totalNotes: ctx.pages.size,
      message: '',
    };
    },

    'media.modelAction': async (params) => {
    const p = params as RpcParams<'media.modelAction'>;
    let msg = '';
    if (p.kind === 'semantic') {
      const id = p.modelId || ctx.settings.semanticModel || 'bge-small-en-v1.5-q4';
      if (p.action === 'download') {
        ctx.mockInstalledSemantic.add(id);
        ctx.mockSemanticIndexed = ctx.pages.size;
        msg = `Model ${id} ready`;
      } else if (p.action === 'delete') {
        ctx.mockInstalledSemantic.delete(id);
        if (ctx.mockInstalledSemantic.size === 0) ctx.mockSemanticIndexed = 0;
        msg = `Removed model ${id}`;
      } else {
        ctx.mockSemanticIndexed = ctx.pages.size;
        msg = `Indexed ${ctx.pages.size} notes`;
      }
    } else if (p.kind === 'whisper') {
      const id = p.modelId || ctx.settings.whisperModel || 'small';
      if (p.action === 'download') {
        ctx.mockInstalledWhisper.add(id);
        msg = `Speech model ${id} ready`;
      } else if (p.action === 'delete') {
        ctx.mockInstalledWhisper.delete(id);
        msg = `Removed speech model ${id}`;
      }
    } else if (p.kind === 'ocr') {
      ctx.mockOcrIndexed = 2;
      msg = 'Scanned 2 attachments for OCR';
    }
    const status = (await ctx.call('media.modelsStatus', {})) as RpcResult<'media.modelsStatus'>;
    return { ...status, message: msg };
    },

    'widgets.snapshot': (params) => {
    const p = params as RpcParams<'widgets.snapshot'>;
    const locked = Boolean(p.locked ?? ctx.isLocked);
    const built = new Date().toISOString();
    const today = built.slice(0, 10);
    const openTasks = locked
      ? []
      : Array.from(ctx.pages.values()).flatMap((pg) =>
          pg.blocks
            .filter((b) => b.isTask && !b.done && b.taskStatus !== 'done')
            .map((b, idx) => ({
              key: `${pg.id}:${b.line ?? idx + 1}`,
              text: b.text,
              status: b.taskStatus ?? 'todo',
              priority: 0,
              path: pg.id,
              line: b.line ?? idx + 1,
              page: pg.title,
              due: b.dueIso ?? b.due ?? '',
              scheduled: b.scheduledIso ?? b.scheduled ?? '',
              start: b.startIso ?? b.start ?? '',
              reminder: b.reminderIso ?? b.reminder ?? '',
              alarm: Boolean(b.reminderAlarm),
              recurring: Boolean(b.recurrence),
              section: 'today',
            })),
        );
    const snapshot = {
      version: 1,
      built,
      today,
      weekStart: 1,
      locale: ctx.settings.language,
      locked,
      reminders: ctx.settings.remindersEnabled,
      vault: locked
        ? null
        : { id: 'mock-vault', name: ctx.vaultName, root: ctx.vaultPath },
      tasks: openTasks,
      calendar: { from: today, to: today, days: {} },
      notes: {
        favorites: locked
          ? []
          : Array.from(ctx.pages.values())
              .filter((pg) => pg.favorite)
              .slice(0, 8)
              .map((pg) => ({ path: pg.id, title: pg.title })),
        recent: locked
          ? []
          : Array.from(ctx.pages.values())
              .slice(0, 8)
              .map((pg) => ({ path: pg.id, title: pg.title })),
      },
      capture: { days: [] },
    };
    return {
      snapshotJson: JSON.stringify(snapshot),
      version: 1,
      builtAt: built,
      locked,
      taskCount: openTasks.length,
      overdueCount: 0,
      todayCount: openTasks.length,
      calendarDayCount: 0,
      favoritesCount: snapshot.notes.favorites.length,
      recentCount: snapshot.notes.recent.length,
    };
    },

    'widgets.applyInbox': (params) => {
    const p = params as RpcParams<'widgets.applyInbox'>;
    let parsedActions: Array<{ id?: string; kind?: string; text?: string }> = [];
    try {
      const raw = p.actionsJson ? JSON.parse(p.actionsJson) : [];
      if (Array.isArray(raw)) {
        parsedActions = raw as Array<{ id?: string; kind?: string; text?: string }>;
      }
    } catch {
      parsedActions = [];
    }
    const addedIds = parsedActions
      .filter((item) => (item.text ?? '').trim())
      .map((item) => item.id ?? '');
    const added = addedIds.length;
    const doneIds = [
      ...(p.doneItems ?? []).map((item) => item.id),
      ...(p.doneKeys ?? []).filter((k) => k.trim().length > 0),
    ];
    const doneToggled = doneIds.length;
    return {
      applied: added,
      doneToggled,
      failed: 0,
      message:
        added > 0 || doneToggled > 0
          ? `Applied ${added + doneToggled} widget items`
          : '',
      modifiedPaths: [],
      appliedIds: [...addedIds, ...doneIds],
      failedIds: [],
    };
    },

    'writing.presets': () => {
    return {
      presets: [
        { id: 'shorter', instruction: 'Make it shorter: say the same in fewer words.' },
        { id: 'clearer', instruction: 'Make it clearer and easier to read, without changing what it says.' },
        { id: 'grammar', instruction: 'Fix its spelling, grammar and punctuation; change nothing else.' },
        { id: 'formal', instruction: 'Make its tone more formal.' },
        { id: 'casual', instruction: 'Make its tone more casual and friendly.' },
        { id: 'english', instruction: 'Translate it into English.' },
        { id: 'polish', instruction: 'Translate it into Polish.' },
      ],
      maxText: 20000,
      maxContext: 1500,
    };
    },

    'writing.diff': (params) => {
    const p = params as RpcParams<'writing.diff'>;
    const changes: Array<{ kind: 'same' | 'removed' | 'added'; text: string }> = [];
    if (p.before === p.after) {
      if (p.before) changes.push({ kind: 'same', text: p.before });
    } else {
      if (p.before) changes.push({ kind: 'removed', text: p.before });
      if (p.after) changes.push({ kind: 'added', text: p.after });
    }
    return { changes };
    },

    'writing.request': (params) => {
    // The mock has no prompt builder (it lives in Rust, `brulion-writing`): it names the
    // one problem a request can have and hands the text on, so nothing here looks like a
    // model's work.
    const p = params as RpcParams<'writing.request'>;
    return {
      problem: (p.text ?? '').trim() ? '' : 'there is no text to work on',
      system: 'mock transport: no writing prompt',
      message: p.text ?? '',
      maxTokens: 1000,
      effort: 'low',
    };
    },

    'writing.finish': (params) => {
    const p = params as RpcParams<'writing.finish'>;
    const result = (p.answer ?? '').trim();
    const text = p.text ?? '';
    return {
      problem: '',
      result,
      replacement: p.action === 'continue' && result ? `${text} ${result}` : result || text,
      diff: result ? [{ kind: 'added', text: result }] : [],
    };
    },

    'runtime.inspect': () => {
      const profile = resolveMockProfile({});
      return {
        runtime: 'wasmi 2.0 (ABI v1/v2)',
        abiSupported: [1, 2],
        plugins: ctx.extensions.map((ext) => {
          const cid = mockSettingsCid(ext.id);
          const toolsets = MOCK_PLUGIN_TOOLSETS[cid] ?? [];
          return {
            id: cid,
            name: ext.name,
            version: '',
            generation: ext.enabled ? 1 : 0,
            abiVersion: 2,
            ephemeral: false,
            sourceLang: ext.builtIn ? 'rust' : 'wasm',
            declaredCaps: [],
            permissions: [],
            requires: [],
            missingRequires: [],
            status: ext.enabled ? 'active' : 'disabled',
            effects: ext.commands.map((c) => ({
              pluginId: cid,
              generation: ext.enabled ? 1 : 0,
              kind: 'command',
              key: c.id,
            })),
            docsTopics: [],
            toolsetIds: toolsets.map((ts) => ts.id),
            ...(toolsets.length > 0 ? { toolsets } : {}),
            seamKeys: cid === 'asystent' ? ['prompt-sections:vault-context'] : [],
            middleware: [],
          };
        }),
        seams: profile.seams,
        middlewareChains: profile.middleware,
        ...(profile.activePresetId ? { activePresetId: profile.activePresetId } : {}),
        profileWarnings: profile.warnings,
      };
    },

    'plugins.profile.get': (params) => {
      return resolveMockProfile(params as RpcParams<'plugins.profile.get'>);
    },

    'plugins.profile.setDeviceOverride': (params) => {
      const p = params as RpcParams<'plugins.profile.setDeviceOverride'>;
      if (p.plugins) {
        for (const [rawId, val] of Object.entries(p.plugins)) {
          const id = rawId.trim();
          if (!id) continue;
          if (val === null || val === undefined) {
            delete devicePlugins[id];
          } else {
            devicePlugins[id] = Boolean(val);
          }
        }
      }
      if (p.toolsets) {
        for (const [rawKey, val] of Object.entries(p.toolsets)) {
          const key = rawKey.trim();
          if (!isValidMockToolsetKey(key)) {
            throw new RpcCallError(
              `Invalid toolset key \`${key}\` (expected \`<plugin_id>:<toolset_id>\`)`,
              'invalid_params',
            );
          }
          if (val === null || val === undefined) {
            delete deviceToolsets[key];
          } else {
            deviceToolsets[key] = Boolean(val);
          }
        }
      }
      if (p.projectToolsets) {
        const projId = p.projectId?.trim();
        if (!projId) {
          throw new RpcCallError(
            'projectId is required when setting projectToolsets',
            'invalid_params',
          );
        }
        const entry = (projectToolsets[projId] ??= {});
        for (const [rawKey, val] of Object.entries(p.projectToolsets)) {
          const key = rawKey.trim();
          if (!isValidMockToolsetKey(key)) {
            throw new RpcCallError(
              `Invalid toolset key \`${key}\` (expected \`<plugin_id>:<toolset_id>\`)`,
              'invalid_params',
            );
          }
          if (val === null || val === undefined) {
            delete entry[key];
          } else {
            entry[key] = Boolean(val);
          }
        }
      }
      ctx.emit({ type: 'extensions.changed', revision: Date.now() });
      return resolveMockProfile(p.scope ?? {});
    },

    'plugins.toolsets.set': (params) => {
      const p = params as RpcParams<'plugins.toolsets.set'>;
      const key = p.toolsetKey.trim();
      if (!isValidMockToolsetKey(key)) {
        throw new RpcCallError(
          `Invalid toolsetKey \`${key}\` (expected \`<plugin_id>:<toolset_id>\`)`,
          'invalid_params',
        );
      }
      const scope = p.scope.trim();
      const resolveScope: RpcParams<'plugins.profile.get'> = {};
      if (scope === 'global') {
        if (typeof p.enabled === 'boolean') {
          deviceToolsets[key] = p.enabled;
        } else {
          delete deviceToolsets[key];
        }
      } else if (scope === 'notebook') {
        if (typeof p.enabled === 'boolean') {
          notebookToolsets[key] = p.enabled;
        } else {
          delete notebookToolsets[key];
        }
      } else if (scope === 'project') {
        const projId = p.scopeId?.trim();
        if (!projId) {
          throw new RpcCallError('scopeId (projectId) is required for project scope', 'invalid_params');
        }
        const entry = (projectToolsets[projId] ??= {});
        if (typeof p.enabled === 'boolean') {
          entry[key] = p.enabled;
        } else {
          delete entry[key];
        }
        resolveScope.projectId = projId;
      } else if (scope === 'thread') {
        const threadId = p.scopeId?.trim();
        if (!threadId) {
          throw new RpcCallError('scopeId (threadId) is required for thread scope', 'invalid_params');
        }
        const thread = ctx.threads.find((th) => th.id === threadId);
        if (!thread) {
          throw new RpcCallError(`Agent thread not found: ${threadId}`, 'not_found');
        }
        const nextMap = { ...thread.switchedTools };
        if (typeof p.enabled === 'boolean') {
          nextMap[key] = p.enabled;
        } else {
          delete nextMap[key];
        }
        if (Object.keys(nextMap).length > 0) {
          thread.switchedTools = nextMap;
        } else {
          delete thread.switchedTools;
        }
        thread.updatedAtMs = Date.now();
        resolveScope.threadId = threadId;
      } else {
        throw new RpcCallError(
          `Invalid scope \`${scope}\` (expected global, notebook, project, or thread)`,
          'invalid_params',
        );
      }
      ctx.emit({ type: 'extensions.changed', revision: Date.now() });
      return { profile: resolveMockProfile(resolveScope) };
    },

    'agents.presets.list': () => {
      const profile = resolveMockProfile({});
      return { presets: profile.presets, warnings: profile.warnings };
    },

    'agents.presets.save': (params) => {
      const p = params as RpcParams<'agents.presets.save'>;
      const scope = p.scope.trim();
      const id = p.preset.id.trim();
      if (!isValidMockPresetId(id)) {
        throw new RpcCallError(`Invalid preset id \`${id}\``, 'invalid_params');
      }
      const normalized: AgentPresetDto = {
        id,
        label: p.preset.label?.trim() || id,
        description: p.preset.description ?? '',
        ...(p.preset.mode ? { mode: p.preset.mode } : {}),
        ...(p.preset.model ? { model: p.preset.model } : {}),
        ...(typeof p.preset.notesAccess === 'boolean' ? { notesAccess: p.preset.notesAccess } : {}),
        ...(p.preset.toolsets ? { toolsets: { ...p.preset.toolsets } } : {}),
        ...(p.preset.promptSections ? { promptSections: [...p.preset.promptSections] } : {}),
        ...(p.preset.middleware ? { middleware: [...p.preset.middleware] } : {}),
        source: scope,
      };
      if (scope === 'device') {
        devicePresets.set(id, normalized);
      } else if (scope === 'notebook') {
        notebookPresets.set(id, normalized);
      } else {
        throw new RpcCallError(
          `Invalid scope \`${scope}\` (expected device or notebook)`,
          'invalid_params',
        );
      }
      const profile = resolveMockProfile({});
      return { presets: profile.presets, warnings: profile.warnings };
    },

    'agents.presets.delete': (params) => {
      const p = params as RpcParams<'agents.presets.delete'>;
      const scope = p.scope.trim();
      const id = p.id.trim();
      if (!isValidMockPresetId(id)) {
        throw new RpcCallError(`Invalid preset id \`${id}\``, 'invalid_params');
      }
      if (scope === 'device') {
        devicePresets.delete(id);
      } else if (scope === 'notebook') {
        notebookPresets.delete(id);
      } else {
        throw new RpcCallError(
          `Invalid scope \`${scope}\` (expected device or notebook)`,
          'invalid_params',
        );
      }
      const profile = resolveMockProfile({});
      return { presets: profile.presets, warnings: profile.warnings };
    },

    'plugin.docs.list': () => ({
      plugins: ctx.extensions.map((ext) => ({
        id: mockSettingsCid(ext.id),
        name: ext.name,
        description: ext.description,
        hasReadme: true,
        topics: [],
      })),
    }),

    'plugin.docs.read': (params) => {
      const p = params as RpcParams<'plugin.docs.read'>;
      const id = (p.id ?? '').trim();
      if (!id) throw new Error('plugin.docs.read requires non-empty id');
      const topic = (p.topic ?? 'README').trim() || 'README';
      if (topic.includes('..') || topic.includes('/') || topic.includes('\\')) {
        throw new Error(`invalid doc topic ${topic}`);
      }
      const cid = mockSettingsCid(id);
      const ext = ctx.extensions.find((item) => item.id === id || mockSettingsCid(item.id) === cid);
      if (!ext) throw new Error(`Plugin not found: ${id}`);
      const markdown = `# ${ext.name}\n\n${ext.description}\n`;
      const outline = [{ level: 1, title: ext.name, line: 1 }];
      return {
        id: cid,
        topic,
        title: ext.name,
        content: p.outline ? '' : markdown,
        outline,
      };
    },
  };
}
