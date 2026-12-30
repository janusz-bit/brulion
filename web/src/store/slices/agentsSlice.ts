import { translate } from '@/i18n';
import {
  type AcpEventDto,
  acpMessageDelivery,
  acpSessionCancel,
  acpThreadDelegate,
  acpThreadSend,
  type AcpThreadSendResultDto,
  acpThreadSetNotesAccess,
  type AgentMode,
  type AgentProposedChange,
  type AgentThread,
  aiApplyProposedChange,
  aiCancelStream,
  type AiChatMessageInput,
  aiSendMessageStream,
  type AiStreamFinalResultDto,
  getAiConfig,
  isAcpTransportAvailable,
  isTauriRuntime,
  normalizeRpcError,
  rpcConflictOf,
  subscribeAcpEvents,
  subscribeAiStream,
} from '@/rpc';
import { forgetThreadPrompts, renameThreadPrompts, updatePromptDraft } from '@/shell/sessionDrafts';
import { isThreadGone } from '@/shell/useTypedDrafts';
import {
  defaultAcpQueuedToast,
  defaultAcpSetupMessage,
  failedAiReplyText,
  giveBackToThread,
  openConversation,
  openedThread,
  startAcpTurnStream,
  withAnsweredThreads,
} from './agentsHelpers';
import {
  agentsListOrder,
  aiConfigLoadGuard,
  logSwallowedError,
  omitKey,
  orNull,
  orVoid,
  pad2,
  rt,
} from './shared';
import type { AppState, SliceCreator } from './types';

export const createAgentsSlice: SliceCreator<Pick<
  AppState,
  'selectAgentThread' | 'setActiveProjectFilter' | 'loadAiConfig' | 'setAiConfig' | 'clearAcpSetupNotice' | 'sendAgentMessage' | 'setThreadNotesAccess' | 'delegateAgentThread' | 'cancelActiveAiStream' | 'forkAgentThread' | 'renameAgentThread' | 'deleteAgentThread' | 'recordAgentTurn' | 'applyAiProposedChange' | 'refreshAiChangeConflict' | 'rejectAiProposedChange' | 'answerAiQuestion' | 'setChatSidePaneOpen' | 'setChatPaneThreadId' | 'toggleChatSidePane' | 'openAiReportDialog' | 'closeAiReportDialog' | 'loadProjects' | 'setPendingAgentPrompt'
>> = (set, get) => ({
  selectAgentThread: (threadId) => set({ activeThreadId: threadId }),

  setActiveProjectFilter: (project) => set({ activeProjectFilter: project }),

  loadAiConfig: async () => {
      const ticket = aiConfigLoadGuard.begin();
      set({ aiConfigLoading: true });
      try {
        const cfg = await getAiConfig();
        if (!ticket.isCurrent()) return;
        set({ aiConfig: cfg, aiConfigLoading: false, aiConfigHydrated: true });
      } catch (err) {
        if (ticket.isCurrent()) {
          set({ aiConfigLoading: false, aiConfigHydrated: true });
        }
        throw err;
      }
    },

  setAiConfig: (config) => {
      aiConfigLoadGuard.invalidate();
      set({ aiConfig: config, aiConfigLoading: false, aiConfigHydrated: true });
    },

  clearAcpSetupNotice: () => set({ acpSetupNotice: null }),

  sendAgentMessage: async (params) => {
      const { openedAtSend = openConversation() } = params;
      const { client, language, vaultPath: notebook } = get();
      if (!client) return;
      // (What is written to a file from here on goes into the notebook that is open by then.)
      const stayInNotebook = () => {
        if (get().vaultPath !== notebook) throw new Error(translate(get().language, 'notebookNotOpen'));
      };
  
      const trimmedMessage = params.message?.trim() ?? '';
      if (trimmedMessage.length > 0 && !params.approvalDecision) {
        if (isAcpTransportAvailable()) {
          const existingThread = params.threadId
            ? get().agentThreads.find((th) => th.id === params.threadId) ?? null
            : null;
          const effectiveProject = params.project ?? existingThread?.project;
          const effectiveMode = params.mode ?? existingThread?.mode;
          const effectiveModel = params.model ?? existingThread?.model;
          const effectiveAgentId = params.agentId ?? existingThread?.acpAgentId;
          const effectiveNotesAccess = params.notesAccess ?? existingThread?.notesAccess;
          const effectiveEnvMode = params.envMode ?? existingThread?.envMode;
          const effectiveTargetDeviceId = params.targetDeviceId ?? existingThread?.targetDeviceId;
  
          let targetSessionId: string | null = null;
          let onAcpEvent: ((ev: AcpEventDto) => void) | null = null;
          const earlyEvents: AcpEventDto[] = [];
          const unsubAcp = await subscribeAcpEvents((ev) => {
            if (!targetSessionId || !onAcpEvent) {
              earlyEvents.push(ev);
              return;
            }
            onAcpEvent(ev);
          });
  
          let acpRouted: AcpThreadSendResultDto;
          try {
            acpRouted = await acpThreadSend({
              ...(params.threadId ? { threadId: params.threadId } : {}),
              prompt: trimmedMessage,
              ...(effectiveProject ? { project: effectiveProject } : {}),
              ...(effectiveMode ? { mode: effectiveMode } : {}),
              ...(effectiveModel ? { model: effectiveModel } : {}),
              ...(effectiveAgentId ? { agentId: effectiveAgentId } : {}),
              ...(typeof effectiveNotesAccess === 'boolean'
                ? { notesAccess: effectiveNotesAccess }
                : {}),
              ...(effectiveEnvMode ? { envMode: effectiveEnvMode } : {}),
              ...(params.baseBranch ? { baseBranch: params.baseBranch } : {}),
              ...(effectiveTargetDeviceId ? { targetDeviceId: effectiveTargetDeviceId } : {}),
              ...(params.deliveryMode ? { deliveryMode: params.deliveryMode } : {}),
              ...(params.sessionOptions && Object.keys(params.sessionOptions).length > 0
                ? { sessionOptions: params.sessionOptions }
                : {}),
            });
          } catch (err) {
            unsubAcp();
            throw err;
          }
  
          const delivery = acpRouted.deliveryId ? acpMessageDelivery(acpRouted.deliveryId) : null;
          if (acpRouted.routed && acpRouted.queued) {
            unsubAcp();
            if (delivery && acpRouted.threadId) {
              giveBackToThread(get, notebook, acpRouted.threadId, trimmedMessage, delivery);
            }
            set({ acpSetupNotice: null });
            const ticket = agentsListOrder.begin();
            void client
              .call('agents.list', {})
              .then((refreshed) => {
                if (!ticket.take()) return;
                set({
                  agentThreads: refreshed.threads,
                  agentDevices: refreshed.devices,
                  waitingAgentsCount: refreshed.waitingCount,
                  runningAgentsCount: Math.max(
                    refreshed.runningCount,
                    get().activeAiStream ? 1 : 0,
                  ),
                });
              })
              .catch(orVoid('agents.list'));
            get().pushToast({
              id: `acp-queued-${Date.now()}`,
              message: defaultAcpQueuedToast(
                get().language,
                acpRouted.agentName || acpRouted.agentId,
              ),
              tone: 'neutral',
            });
            return;
          }
  
          if (acpRouted.routed && acpRouted.sessionId) {
            await startAcpTurnStream({
              get,
              set,
              acpRouted: { ...acpRouted, sessionId: acpRouted.sessionId },
              trimmedMessage,
              knownMessageIds: new Set(existingThread?.messages.map((msg) => msg.id)),
              notebook,
              openedAtSend,
              onThread: params.onThread,
              fallbackThreadId: params.threadId,
              effectiveProject,
              effectiveMode,
              effectiveModel,
              explicitAgentId: effectiveAgentId,
              explicitNotesAccess: effectiveNotesAccess,
              explicitEnvMode: effectiveEnvMode,
              explicitTargetDeviceId: effectiveTargetDeviceId,
              delivery,
              unsubAcp,
              earlyEvents,
              bindSubscription: (sid, handler) => {
                targetSessionId = sid;
                onAcpEvent = handler;
              },
            });
            const outcome = await delivery;
            if (outcome?.givenBack) throw new Error(outcome.reason);
            if (outcome?.reason) {
              // (Its thread keeps it, and says the same.)
              const id = `agents-not-sent-${acpRouted.threadId ?? params.threadId}`;
              get().pushToast({ id, message: outcome.reason, tone: 'danger' });
            }
            return;
          }
  
          unsubAcp();
  
          if (acpRouted.needsAcpSetup || params.agentId) {
            const reason = defaultAcpSetupMessage(get().language, acpRouted.setupReason);
            set({ acpSetupNotice: reason });
            get().pushToast({
              id: `acp-setup-${Date.now()}`,
              message: reason,
              tone: 'warning',
            });
            throw new Error(reason);
          }
        }
  
        const aiCfg = await getAiConfig();
        aiConfigLoadGuard.invalidate();
        set({ aiConfig: aiCfg, aiConfigLoading: false, aiConfigHydrated: true });
        stayInNotebook();
        if (aiCfg.provider !== 'none') {
          const now = new Date();
          const timestamp = `${pad2(now.getHours())}:${pad2(now.getMinutes())}`;
          const activeModelLabel =
            params.model ||
            aiCfg.effectiveModel ||
            aiCfg.model ||
            (aiCfg.provider === 'anthropic'
              ? 'Anthropic'
              : aiCfg.provider === 'local'
                ? 'Local'
                : 'OpenAI');
          const userMessageId = `ai-user-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
          const userMessage = {
            id: userMessageId,
            role: 'user' as const,
            text: trimmedMessage,
            timestamp,
          };
  
          const existingThreads = get().agentThreads;
          const targetIndex = params.threadId
            ? existingThreads.findIndex((th) => th.id === params.threadId)
            : -1;
          let targetThreadId: string;
          let targetMode: AgentMode;
          let threadHistory: AiChatMessageInput[];
          let workingThreads: AgentThread[];
  
          if (targetIndex >= 0) {
            const existing = existingThreads[targetIndex]!;
            targetThreadId = existing.id;
            targetMode = params.mode ?? existing.mode;
            const nextMessages = [...existing.messages, userMessage];
            threadHistory = nextMessages
              .filter((m) => m.text.trim().length > 0)
              .map((m) => ({ role: m.role, text: m.text }));
            const updatedThread: AgentThread = {
              ...existing,
              model: activeModelLabel,
              mode: targetMode,
              state: 'working',
              updatedAgo: timestamp,
              unread: false,
              messages: nextMessages,
            };
            workingThreads = existingThreads.map((th, idx) =>
              idx === targetIndex ? updatedThread : th,
            );
          } else {
            targetThreadId =
              params.threadId || `ai-thread-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
            targetMode = params.mode ?? 'notes';
            threadHistory = [{ role: 'user', text: trimmedMessage }];
            const createdThread: AgentThread = {
              id: targetThreadId,
              title:
                trimmedMessage.length > 48
                  ? `${trimmedMessage.slice(0, 48).trimEnd()}…`
                  : trimmedMessage,
              project: params.project ?? translate(language, 'agentsUnifiedSectionNotes'),
              model: activeModelLabel,
              mode: targetMode,
              state: 'working',
              updatedAgo: timestamp,
              updatedAtMs: Date.now(),
              unread: false,
              changedFilesCount: 0,
              messages: [userMessage],
            };
            workingThreads = [createdThread, ...existingThreads];
          }
  
          rt.answeredThreadIds.add(targetThreadId);
          set({
            ...openedThread(openedAtSend, targetThreadId),
            agentThreads: workingThreads,
            runningAgentsCount: workingThreads.filter((th) => th.state === 'working').length,
          });
          params.onThread?.(targetThreadId, true);
  
          const activePageId = get().activePageId ?? get().activePage?.id ?? undefined;
          const streamId = `stream-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
          const replyMessageId = `ai-assistant-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
          const startedAtMs = Date.now();
  
          set({
            activeAiStream: {
              streamId,
              threadId: targetThreadId,
              messageId: replyMessageId,
              status: 'connecting',
              text: '',
              thinking: '',
              toolSteps: [],
              proposedChanges: [],
              drawings: [],
              startedAtMs,
            },
          });
  
          const unsubStream = subscribeAiStream((ev) => {
            if (ev.streamId !== streamId) return;
            set((state) => {
              const cur = state.activeAiStream;
              if (!cur || cur.streamId !== streamId) return {};
              const nowMs = Date.now();
              switch (ev.kind) {
                case 'delta':
                  return {
                    activeAiStream: {
                      ...cur,
                      status: 'streaming',
                      text: cur.text + (ev.text ?? ''),
                    },
                  };
                case 'thinking':
                  return {
                    activeAiStream: {
                      ...cur,
                      status: 'streaming',
                      thinking: cur.thinking + (ev.thinking ?? ''),
                    },
                  };
                case 'tool_call':
                  return {
                    activeAiStream: {
                      ...cur,
                      status: 'tool',
                      toolSteps: [
                        ...cur.toolSteps,
                        {
                          id: `step-${cur.toolSteps.length + 1}`,
                          toolName: ev.toolName ?? 'tool',
                          summary: ev.toolSummary ?? ev.toolName ?? 'Running…',
                          status: 'running',
                          startedAtMs: nowMs,
                        },
                      ],
                    },
                  };
                case 'tool_result': {
                  const steps = [...cur.toolSteps];
                  for (let i = steps.length - 1; i >= 0; i -= 1) {
                    if (steps[i]!.status === 'running') {
                      steps[i] = {
                        ...steps[i]!,
                        status: ev.error ? 'failed' : 'done',
                        summary: ev.toolSummary || steps[i]!.summary,
                        finishedAtMs: nowMs,
                      };
                      break;
                    }
                  }
                  return {
                    activeAiStream: {
                      ...cur,
                      status: 'streaming',
                      toolSteps: steps,
                    },
                  };
                }
                case 'proposal':
                  return ev.proposal
                    ? {
                        activeAiStream: {
                          ...cur,
                          proposedChanges: [...cur.proposedChanges, ev.proposal],
                        },
                      }
                    : {};
                case 'question':
                  return ev.question
                    ? {
                        activeAiStream: {
                          ...cur,
                          question: ev.question,
                        },
                      }
                    : {};
                case 'drawing':
                  return ev.drawing
                    ? {
                        activeAiStream: {
                          ...cur,
                          drawings: [...cur.drawings, ev.drawing],
                        },
                      }
                    : {};
                case 'error':
                  return {
                    activeAiStream: {
                      ...cur,
                      status: 'error',
                      error: ev.error ?? 'Stream interrupted',
                    },
                  };
                default:
                  return {};
              }
            });
          });
  
          let res: AiStreamFinalResultDto;
          try {
            res = await aiSendMessageStream({
              streamId,
              threadId: targetThreadId,
              messages: threadHistory,
              activePageId,
              mode: targetMode,
              ...(params.model ? { model: params.model } : {}),
              enableTools: true,
            });
          } catch (err) {
            res = {
              ok: false,
              streamId,
              text: '',
              thinking: '',
              model: activeModelLabel,
              inputTokens: 0,
              outputTokens: 0,
              workLog: activeModelLabel,
              proposedChanges: [],
              drawings: [],
              error: normalizeRpcError(err).message,
            };
          } finally {
            unsubStream();
          }
  
          const replyTime = new Date();
          const replyTimestamp = `${pad2(replyTime.getHours())}:${pad2(replyTime.getMinutes())}`;
          const activeStream = get().activeAiStream;
          const streamSnapshot = activeStream?.streamId === streamId ? activeStream : null;
          const wasStopped = streamSnapshot?.status === 'stopped';
          if (streamSnapshot) set({ activeAiStream: null });
          try {
            stayInNotebook();
          } catch (err) {
            rt.answeredThreadIds.delete(targetThreadId);
            throw err;
          }
  
          const answered = res.ok || (wasStopped && Boolean(res.text || streamSnapshot?.text));
          const errMsg = res.error || streamSnapshot?.error || 'Unknown AI provider error';
  
          if (!answered) {
            get().pushToast({
              id: `ai-error-${Date.now()}`,
              message: translate(language, 'agentsAiErrorToast', { message: errMsg }),
              tone: 'danger',
            });
          }
  
          // Keep and persist every turn — including failures before any token arrived — so
          // follow-up turns and thread reloads never wipe the user's question or error reply.
          const resolvedModel = res.model || activeModelLabel;
          const tokenSuffix =
            res.inputTokens > 0 || res.outputTokens > 0
              ? ` · ${res.inputTokens} in / ${res.outputTokens} out`
              : '';
          const replyText = res.text.trim() ? res.text : streamSnapshot?.text || '';
          const finalText = answered ? replyText : failedAiReplyText(language, replyText, errMsg);
          const finalState: AgentThread['state'] = answered ? 'idle' : 'failed';
          const streamedThinking = res.thinking.trim()
            ? res.thinking
            : streamSnapshot?.thinking ?? '';
          const finalThinking = streamedThinking.trim() ? streamedThinking : undefined;
          const finalWorkLog = res.workLog || `${resolvedModel}${tokenSuffix}`;
          const streamStatusByChangeId = new Map<string, AgentProposedChange['status']>();
          for (const sc of streamSnapshot?.proposedChanges ?? []) {
            if (sc.status && sc.status !== 'pending') {
              streamStatusByChangeId.set(sc.id, sc.status);
            }
          }
          const rawProposals =
            res.proposedChanges.length > 0
              ? res.proposedChanges
              : streamSnapshot?.proposedChanges ?? [];
          const finalProposals = rawProposals.map((c) => {
            const decided = streamStatusByChangeId.get(c.id);
            return decided ? { ...c, status: decided } : c;
          });
          const finalQuestion = res.question ?? streamSnapshot?.question;
          const finalDrawings =
            res.drawings.length > 0 ? res.drawings : streamSnapshot?.drawings ?? [];
          const changedFiles = finalProposals.map((c) => c.pageId);
  
          const assistantMessage = {
            id: replyMessageId,
            role: 'assistant' as const,
            text: finalText,
            timestamp: replyTimestamp,
            ...(finalThinking ? { thinking: finalThinking } : {}),
            workLog: finalWorkLog,
            ...(changedFiles.length > 0 ? { changedFiles } : {}),
            ...(finalProposals.length > 0 ? { proposedChanges: finalProposals } : {}),
            ...(finalQuestion ? { question: finalQuestion } : {}),
            ...(finalDrawings.length > 0 ? { drawings: finalDrawings } : {}),
          };
  
          set((state) => {
            const nextThreads = state.agentThreads.map((th) =>
              th.id === targetThreadId
                ? {
                    ...th,
                    model: resolvedModel,
                    state: finalState,
                    updatedAgo: replyTimestamp,
                    changedFilesCount: changedFiles.length || th.changedFilesCount,
                    messages: [...th.messages, assistantMessage],
                  }
                : th,
            );
            return {
              agentThreads: nextThreads,
              runningAgentsCount: nextThreads.filter((th) => th.state === 'working').length,
            };
          });
  
          // Persist the turn (completed, partial, or empty failure) into
          // `<vault>/.brulion/chats/<threadId>.json`
          try {
            const persisted = await client.call('agents.recordTurn', {
              threadId: targetThreadId,
              title: workingThreads.find((th) => th.id === targetThreadId)?.title,
              project: params.project ?? translate(language, 'agentsUnifiedSectionNotes'),
              model: resolvedModel,
              mode: targetMode,
              userMessage: trimmedMessage,
              assistantMessage: finalText,
              ...(finalThinking ? { thinking: finalThinking } : {}),
              workLog: finalWorkLog,
              ...(changedFiles.length > 0 ? { changedFiles } : {}),
              ...(finalProposals.length > 0 ? { proposedChanges: finalProposals } : {}),
              ...(finalQuestion ? { question: finalQuestion } : {}),
              ...(finalDrawings.length > 0 ? { drawings: finalDrawings } : {}),
            });
            const statusUpdatesToSync: Array<{
              messageId: string;
              changeId: string;
              status: 'applied' | 'rejected';
            }> = [];
            set((state) => {
              // Preserve any Apply/Reject statuses clicked on ephemeral messages while recordTurn was in flight.
              const decidedByChangeId = new Map<string, 'applied' | 'rejected'>();
              const prevThread = state.agentThreads.find(
                (th) => th.id === targetThreadId || th.id === persisted.thread.id,
              );
              for (const msg of prevThread?.messages ?? []) {
                for (const ch of msg.proposedChanges ?? []) {
                  if (ch.status === 'applied' || ch.status === 'rejected') {
                    decidedByChangeId.set(ch.id, ch.status);
                  }
                }
              }
              const persistedThread: AgentThread = answered
                ? persisted.thread
                : { ...persisted.thread, state: finalState };
              const mergedThread: AgentThread =
                decidedByChangeId.size === 0
                  ? persistedThread
                  : {
                      ...persistedThread,
                      messages: persisted.thread.messages.map((msg) => {
                        if (!msg.proposedChanges || msg.proposedChanges.length === 0) return msg;
                        let changed = false;
                        const nextChanges = msg.proposedChanges.map((ch) => {
                          const decided = decidedByChangeId.get(ch.id);
                          if (decided && ch.status !== decided) {
                            changed = true;
                            statusUpdatesToSync.push({
                              messageId: msg.id,
                              changeId: ch.id,
                              status: decided,
                            });
                            return { ...ch, status: decided };
                          }
                          return ch;
                        });
                        return changed ? { ...msg, proposedChanges: nextChanges } : msg;
                      }),
                    };
              const hasTarget = state.agentThreads.some(
                (th) => th.id === mergedThread.id || th.id === targetThreadId,
              );
              const replaced = hasTarget
                ? state.agentThreads
                    .map((th) =>
                      th.id === mergedThread.id || th.id === targetThreadId ? mergedThread : th,
                    )
                    .filter(
                      (th, idx, arr) => arr.findIndex((item) => item.id === th.id) === idx,
                    )
                : [mergedThread, ...state.agentThreads];
              return {
                ...(state.activeThreadId === targetThreadId
                  ? { activeThreadId: mergedThread.id }
                  : {}),
                agentThreads: replaced,
              };
            });
            for (const upd of statusUpdatesToSync) {
              void client
                .call('agents.recordTurn', {
                  threadId: persisted.thread.id,
                  changeStatusUpdate: upd,
                })
                .catch(orVoid('agents.recordTurn'));
            }
          } catch {
            if (get().lockStatus.locked) {
              // (The threads are read anew after the unlock: a turn kept here alone would be gone.)
              const before = existingThreads.filter((th) => th.id === targetThreadId);
              set((state) => ({
                agentThreads: state.agentThreads.flatMap((th) =>
                  th.id === targetThreadId ? before : [th],
                ),
              }));
              throw new Error(translate(get().language, 'agentsLockedBeforeSaved'));
            }
            // Keep in-memory thread if vault isn't writable
          } finally {
            rt.answeredThreadIds.delete(targetThreadId);
          }
          return;
        }
      }
  
      const sendPayload = {
        ...(params.threadId ? { threadId: params.threadId } : {}),
        ...(params.message !== undefined ? { message: params.message } : {}),
        ...(params.project ? { project: params.project } : {}),
        ...(params.model ? { model: params.model } : {}),
        ...(params.mode ? { mode: params.mode } : {}),
        ...(params.approvalDecision ? { approvalDecision: params.approvalDecision } : {}),
        ...(params.agentId ? { acpAgentId: params.agentId } : {}),
        ...(typeof params.notesAccess === 'boolean' ? { notesAccess: params.notesAccess } : {}),
        ...(params.envMode ? { envMode: params.envMode } : {}),
        ...(params.baseBranch ? { branch: params.baseBranch } : {}),
        ...(params.targetDeviceId ? { targetDeviceId: params.targetDeviceId } : {}),
      };
      const res = await client.call('agents.send', sendPayload);
      const ticket = agentsListOrder.begin();
      const list = await client.call('agents.list', {}).catch(orNull('agents.list'));
      if (list && ticket.take()) {
        set({
          ...openedThread(openedAtSend, res.thread.id),
          agentThreads: withAnsweredThreads(get().agentThreads, list.threads),
          agentDevices: list.devices,
          waitingAgentsCount: list.waitingCount,
          runningAgentsCount: list.runningCount,
        });
      } else {
        set((state) => ({
          ...openedThread(openedAtSend, res.thread.id),
          agentThreads: state.agentThreads.some((th) => th.id === res.thread.id)
            ? state.agentThreads.map((th) => (th.id === res.thread.id ? res.thread : th))
            : [res.thread, ...state.agentThreads],
        }));
      }
      params.onThread?.(res.thread.id, true);
    },

  setThreadNotesAccess: async (threadId, notesAccess) => {
      const trimmedId = threadId.trim();
      if (!trimmedId) return null;
      if (isTauriRuntime()) {
        const res = await acpThreadSetNotesAccess(trimmedId, notesAccess);
        if (res.ok) {
          set((state) => ({
            agentThreads: state.agentThreads.map((th) =>
              th.id === trimmedId
                ? {
                    ...th,
                    notesAccess: res.notesAccess,
                    ...(res.sessionId ? { acpSessionId: res.sessionId } : {}),
                  }
                : th,
            ),
          }));
          const currentClient = get().client;
          if (currentClient) {
            const ticket = agentsListOrder.begin();
            void currentClient
              .call('agents.list', {})
              .then((refreshed) => {
                if (!refreshed.threads.some((th) => th.id === trimmedId) || !ticket.take()) return;
                set({
                  agentThreads: refreshed.threads,
                  agentDevices: refreshed.devices,
                  waitingAgentsCount: refreshed.waitingCount,
                  runningAgentsCount: refreshed.runningCount,
                });
              })
              .catch(orVoid('agents.list'));
          }
        }
        return res;
      }
  
      const { client } = get();
      let updatedThread: AgentThread | null = null;
      if (client) {
        const recorded = await client
          .call('agents.recordTurn', { threadId: trimmedId, notesAccess })
          .catch(orNull('agents.recordTurn'));
        updatedThread = recorded?.thread ?? null;
      }
      set((state) => ({
        agentThreads: state.agentThreads.map((th) =>
          th.id === trimmedId
            ? updatedThread
              ? { ...updatedThread, notesAccess }
              : { ...th, notesAccess }
            : th,
        ),
      }));
      return {
        ok: true,
        threadId: trimmedId,
        notesAccess,
        restarted: false,
      };
    },

  delegateAgentThread: async (args) => {
      if (!isTauriRuntime()) return null;
      const openedAtSend = openConversation();
      const { vaultPath: notebook } = openedAtSend;
      const trimmedPrompt = args.prompt.trim();
      if (!args.parentThreadId.trim() || !trimmedPrompt) return null;
  
      const parentThread =
        get().agentThreads.find((th) => th.id === args.parentThreadId) ?? null;
  
      let targetSessionId: string | null = null;
      let onAcpEvent: ((ev: AcpEventDto) => void) | null = null;
      const earlyEvents: AcpEventDto[] = [];
      const unsubAcp = await subscribeAcpEvents((ev) => {
        if (!targetSessionId || !onAcpEvent) {
          earlyEvents.push(ev);
          return;
        }
        onAcpEvent(ev);
      });
  
      let acpRouted: AcpThreadSendResultDto;
      try {
        acpRouted = await acpThreadDelegate(args);
      } catch (err) {
        unsubAcp();
        throw err;
      }
  
      if (acpRouted.needsAcpSetup) {
        unsubAcp();
        const reason = defaultAcpSetupMessage(get().language, acpRouted.setupReason);
        set({ acpSetupNotice: reason });
        get().pushToast({
          id: `acp-setup-${Date.now()}`,
          message: reason,
          tone: 'warning',
        });
        throw new Error(reason);
      }
  
      if (acpRouted.routed && acpRouted.sessionId) {
        const delivery = acpRouted.deliveryId ? acpMessageDelivery(acpRouted.deliveryId) : null;
        if (delivery && acpRouted.threadId) {
          // (The dialog the task was written in is closed by then: it goes to the thread made for it.)
          giveBackToThread(get, notebook, acpRouted.threadId, trimmedPrompt, delivery);
        }
        await startAcpTurnStream({
          get,
          set,
          acpRouted: { ...acpRouted, sessionId: acpRouted.sessionId },
          trimmedMessage: trimmedPrompt,
          knownMessageIds: new Set(),
          notebook,
          openedAtSend,
          fallbackThreadId: acpRouted.threadId,
          effectiveProject: parentThread?.project,
          effectiveMode: parentThread?.mode ?? 'build',
          explicitAgentId: acpRouted.agentId ?? args.targetAgentId,
          explicitNotesAccess: acpRouted.notesAccess ?? args.notesAccess,
          explicitEnvMode:
            acpRouted.envMode ?? (args.envMode === 'worktree' ? 'worktree' : parentThread?.envMode),
          explicitTargetDeviceId: args.targetDeviceId ?? parentThread?.targetDeviceId,
          delivery,
          unsubAcp,
          earlyEvents,
          bindSubscription: (sid, handler) => {
            targetSessionId = sid;
            onAcpEvent = handler;
          },
        });
        return acpRouted;
      }
  
      unsubAcp();
      return acpRouted;
    },

  cancelActiveAiStream: async () => {
      const active = get().activeAiStream;
      if (!active) return;
      set({
        activeAiStream: {
          ...active,
          status: 'stopped',
        },
      });
      try {
        if (active.acpSessionId) {
          await acpSessionCancel(active.acpSessionId);
        } else {
          await aiCancelStream(active.streamId);
        }
      } catch (err) {
    logSwallowedError('agentsSlice.cancelActiveAiStream: ignore cancellation race', err);
  }
    },

  forkAgentThread: async (threadId, fromMessageId, title) => {
      const { client, language } = get();
      if (!client) return null;
      try {
        const res = await client.call('agents.fork', {
          threadId,
          ...(fromMessageId ? { fromMessageId } : {}),
          ...(title ? { title } : {}),
        });
        const ticket = agentsListOrder.begin();
        const list = await client.call('agents.list', {});
        set({
          activeThreadId: res.thread.id,
          ...(ticket.take()
            ? {
                agentThreads: withAnsweredThreads(get().agentThreads, list.threads),
                agentDevices: list.devices,
                waitingAgentsCount: list.waitingCount,
                runningAgentsCount: list.runningCount,
              }
            : {}),
        });
        get().pushToast({
          id: `ai-fork-${Date.now()}`,
          message: translate(language, 'aiChatForked'),
          tone: 'success',
        });
        return res.thread;
      } catch {
        return null;
      }
    },

  renameAgentThread: async (threadId, title) => {
      const { client, vaultPath } = get();
      if (!client || !title.trim()) return null;
      try {
        const res = await client.call('agents.rename', { threadId, title: title.trim() });
        renameThreadPrompts(vaultPath, res.thread.id, res.thread.title);
        set((state) => ({
          agentThreads: state.agentThreads.map((th) =>
            th.id === res.thread.id ? res.thread : th,
          ),
        }));
        return res.thread;
      } catch {
        return null;
      }
    },

  deleteAgentThread: async (threadId) => {
      const { client, vaultPath } = get();
      if (!client) return false;
      rt.deletedHere.add(threadId);
      try {
        const res = await client.call('agents.delete', { threadId });
        if (res.deleted) {
          // What was being written to it goes with it.
          forgetThreadPrompts(vaultPath, threadId);
          const ticket = agentsListOrder.begin();
          const list = await client.call('agents.list', {});
          const isNewest = ticket.take();
          set((state) => ({
            // (A newer list may have come first, with the thread that the built-in AI still answers.)
            agentThreads: state.agentThreads.filter((th) => th.id !== threadId),
            ...(isNewest
              ? {
                  agentThreads: withAnsweredThreads(
                    state.agentThreads.filter((th) => th.id !== threadId),
                    list.threads,
                  ),
                  agentDevices: list.devices,
                  waitingAgentsCount: list.waitingCount,
                  runningAgentsCount: list.runningCount,
                }
              : {}),
            activeThreadId:
              state.activeThreadId === threadId ? (list.threads[0]?.id ?? null) : state.activeThreadId,
          }));
        }
        return res.deleted;
      } catch {
        return false;
      } finally {
        rt.deletedHere.delete(threadId);
      }
    },

  recordAgentTurn: async (params) => {
      const { client } = get();
      if (!client) return null;
      try {
        const res = await client.call('agents.recordTurn', params);
        set((state) => ({
          activeThreadId: res.thread.id,
          agentThreads: state.agentThreads.some((th) => th.id === res.thread.id)
            ? state.agentThreads.map((th) => (th.id === res.thread.id ? res.thread : th))
            : [res.thread, ...state.agentThreads],
        }));
        return res.thread;
      } catch {
        return null;
      }
    },

  applyAiProposedChange: async (threadId, messageId, change, options) => {
      const { client } = get();
      const isCreate = change.action === 'create';
      // An edit is made from the note as it was when proposed: write it only over that text.
      const baseContent = isCreate ? undefined : (options?.baseContent ?? change.before);
      const markConflict = (currentContent: string) =>
        set((state) => ({
          aiChangeConflicts: { ...state.aiChangeConflicts, [change.id]: currentContent },
        }));
      try {
        if (isTauriRuntime()) {
          const res = await aiApplyProposedChange({
            pageId: change.pageId,
            title: change.title,
            action: change.action,
            content: change.after,
            ...(baseContent !== undefined ? { baseContent } : {}),
          });
          if (res.conflict) {
            markConflict(res.currentContent ?? '');
            return false;
          }
          if (!res.ok) return false;
        } else if (client) {
          if (isCreate) {
            const created = await client.call('page.create', { title: change.title || change.pageId });
            // The answer is a note already there when only the letter case differs: it is not this
            // proposal's to write, as on the desktop (`apply_proposed_change_on_backend`).
            if (created.existing) {
              markConflict(created.content);
              return false;
            }
            await client.call('page.write', {
              pageId: created.id,
              content: change.after,
              baseContent: created.content,
            });
          } else {
            try {
              await client.call('page.write', {
                pageId: change.pageId,
                content: change.after,
                ...(baseContent !== undefined ? { baseContent } : {}),
              });
            } catch (err) {
              const conflict = rpcConflictOf(err);
              if (conflict) {
                markConflict(conflict.currentContent);
                return false;
              }
              throw err;
            }
          }
        }
        set((state) => ({ aiChangeConflicts: omitKey(state.aiChangeConflicts, change.id) }));
        set((state) => ({
          activeAiStream:
            state.activeAiStream && state.activeAiStream.messageId === messageId
              ? {
                  ...state.activeAiStream,
                  proposedChanges: state.activeAiStream.proposedChanges.map((c) =>
                    c.id === change.id ? { ...c, status: 'applied' } : c,
                  ),
                }
              : state.activeAiStream,
          agentThreads: state.agentThreads.map((th) =>
            th.id !== threadId
              ? th
              : {
                  ...th,
                  messages: th.messages.map((m) =>
                    m.id !== messageId || !m.proposedChanges
                      ? m
                      : {
                          ...m,
                          proposedChanges: m.proposedChanges.map((c) =>
                            c.id === change.id ? { ...c, status: 'applied' } : c,
                          ),
                        },
                  ),
                },
          ),
        }));
        if (client) {
          await client
            .call('agents.recordTurn', {
              threadId,
              changeStatusUpdate: { messageId, changeId: change.id, status: 'applied' },
            })
            .catch(orVoid('agents.recordTurn'));
          await get().refreshCoreData();
        }
        return true;
      } catch {
        return false;
      }
    },

  refreshAiChangeConflict: async (change) => {
      const { client } = get();
      if (!client || !(change.id in get().aiChangeConflicts)) return;
      try {
        const page = await client.call('page.read', { pageId: change.pageId });
        set((state) =>
          change.id in state.aiChangeConflicts
            ? { aiChangeConflicts: { ...state.aiChangeConflicts, [change.id]: page.content } }
            : {},
        );
      } catch (err) {
    logSwallowedError('agentsSlice.refreshAiChangeConflict: The note is gone or unreadable: keep the text last seen', err);
  }
    },

  rejectAiProposedChange: async (threadId, messageId, changeId) => {
      const { client } = get();
      set((state) => ({ aiChangeConflicts: omitKey(state.aiChangeConflicts, changeId) }));
      set((state) => ({
        activeAiStream:
          state.activeAiStream && state.activeAiStream.messageId === messageId
            ? {
                ...state.activeAiStream,
                proposedChanges: state.activeAiStream.proposedChanges.map((c) =>
                  c.id === changeId ? { ...c, status: 'rejected' } : c,
                ),
              }
            : state.activeAiStream,
        agentThreads: state.agentThreads.map((th) =>
          th.id !== threadId
            ? th
            : {
                ...th,
                messages: th.messages.map((m) =>
                  m.id !== messageId || !m.proposedChanges
                    ? m
                    : {
                        ...m,
                        proposedChanges: m.proposedChanges.map((c) =>
                          c.id === changeId ? { ...c, status: 'rejected' } : c,
                        ),
                      },
                ),
              },
        ),
      }));
      if (client) {
        await client
          .call('agents.recordTurn', {
            threadId,
            changeStatusUpdate: { messageId, changeId, status: 'rejected' },
          })
          .catch(orVoid('agents.recordTurn'));
      }
    },

  answerAiQuestion: async (threadId, messageId, answer) => {
      const { client, vaultPath: notebook, agentThreads } = get();
      const name = agentThreads.find((th) => th.id === threadId)?.title ?? '';
      set((state) => ({
        agentThreads: state.agentThreads.map((th) =>
          th.id !== threadId
            ? th
            : {
                ...th,
                messages: th.messages.map((m) =>
                  m.id !== messageId || !m.question
                    ? m
                    : {
                        ...m,
                        question: {
                          ...m.question,
                          ...(answer.optionId ? { selectedOptionId: answer.optionId } : {}),
                          ...(answer.customAnswer ? { customAnswer: answer.customAnswer } : {}),
                        },
                      },
                ),
              },
        ),
      }));
      if (client) {
        await client
          .call('agents.recordTurn', {
            threadId,
            questionAnswerUpdate: {
              messageId,
              ...(answer.optionId ? { optionId: answer.optionId } : {}),
              ...(answer.customAnswer ? { customAnswer: answer.customAnswer } : {}),
            },
          })
          .catch(orVoid('agents.recordTurn'));
      }
      try {
        await get().sendAgentMessage({
          threadId,
          message: answer.displayLabel,
          openedAtSend: null,
        });
      } catch (err) {
        // (The question takes one answer: what did not go waits in the composer of its thread, and
        // nowhere once that is deleted.)
        if (!(await isThreadGone(notebook, threadId))) {
          updatePromptDraft({ of: 'thread', vaultPath: notebook, threadId }, (now) => ({
            text: [now.text, answer.displayLabel].filter((text) => text.trim()).join('\n\n'),
            name: now.name || name,
          }));
        }
        get().pushToast({
          id: `agents-not-sent-${threadId}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      }
    },

  setChatSidePaneOpen: (open) =>
      set((s) => ({
        chatSidePaneOpen: open,
        inspectorOpen: open ? false : s.inspectorOpen,
      })),

  setChatPaneThreadId: (threadId) => set({ chatPaneThreadId: threadId }),

  toggleChatSidePane: () =>
      set((s) => {
        const next = !s.chatSidePaneOpen;
        return {
          chatSidePaneOpen: next,
          inspectorOpen: next ? false : s.inspectorOpen,
        };
      }),

  openAiReportDialog: (target) => set({ aiReportTarget: target }),

  closeAiReportDialog: () => set({ aiReportTarget: null }),

  loadProjects: async () => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('projects.list', {});
      set({ projects: res.projects });
    },

  setPendingAgentPrompt: (prompt) => set({ pendingAgentPrompt: prompt }),
});
