import type { ToastItem } from '@/components';
import { translate } from '@/i18n';
import {
  DEFAULT_WEBHOOK_LIST,
  diagLogEvent,
  type ExtCommandResultDto,
  type ExtensionQuestionDto,
  extVmAnswerQuestion,
  extVmEvalMacro,
  extVmList,
  extVmRunCommand,
  ipcReportUiState,
  isTauriRuntime,
  normalizeRpcError,
  scheduleList,
  webhookList,
} from '@/rpc';
import { canonicalExtensionId, luauExtensionsKey } from '@/shell/destinations';
import {
  extensionToastTone,
  openExtensionPage,
  reconcileDisabledExtensionState,
  whileExtensionWorks,
} from './extensionsHelpers';
import {
  buildLiveUiStatePayload,
  contributionPageName,
  contributionsGuard,
  extensionsGuard,
  logSwallowedError,
  macrosGuard,
  orNull,
  rt,
} from './shared';
import type { AppState, SliceCreator } from './types';

export const createExtensionsSlice: SliceCreator<Pick<
  AppState,
  'loadAutomations' | 'setScheduledList' | 'setWebhookState' | 'clearPreferredExtensionId' | 'loadUserMacros' | 'saveUserMacro' | 'deleteUserMacro' | 'expandMacro' | 'openMacroManager' | 'openExtMacroDialog' | 'closeMacroDialog' | 'openExtensionApproval' | 'openEphemeralPluginApproval' | 'closeExtensionApproval' | 'openExtensionQuestion' | 'answerExtensionQuestion' | 'closeExtensionQuestion' | 'openExtensionSettings' | 'closeExtensionSettings' | 'loadExtensionContributions' | 'activateExtensionContribution' | 'loadExtensions' | 'refreshExtensionList' | 'followLuauExtensions' | 'bypassViewReplacement' | 'toggleExtension' | 'runExtensionCommand' | 'refreshExtensions'
>> = (set, get) => ({
  loadAutomations: async () => {
      if (!isTauriRuntime()) {
        set({
          scheduledRules: [],
          scheduledDueCount: 0,
          webhookState: { ...DEFAULT_WEBHOOK_LIST, hooks: [] },
        });
        return;
      }
      const [schedules, webhooks] = await Promise.all([scheduleList(), webhookList()]);
      set({
        scheduledRules: schedules.rules,
        scheduledDueCount: schedules.dueCount,
        webhookState: webhooks,
      });
    },

  setScheduledList: (list) =>
      set({
        scheduledRules: list.rules,
        scheduledDueCount: list.dueCount,
      }),

  setWebhookState: (state) => set({ webhookState: state }),

  clearPreferredExtensionId: () => set({ preferredExtensionId: null }),

  loadUserMacros: async () => {
      const { client } = get();
      if (!client) return get().userMacros;
      // The engine names the built-in macros in the language it has when it is asked, so an answer
      // sent before a language change must not put the old names back (nor one for another notebook).
      const ticket = macrosGuard.begin();
      try {
        const res = await client.call('macros.list', {});
        if (!ticket.isCurrent()) return get().userMacros;
        if (get().lockStatus.locked) {
          rt.refusedByLock.add('loadUserMacros');
          return get().userMacros;
        }
        set({ userMacros: res.macros, macrosFileProblem: res.fileProblem ?? null });
        return res.macros;
      } catch (err) {
        if (normalizeRpcError(err).code === 'locked') rt.refusedByLock.add('loadUserMacros');
        return get().userMacros;
      }
    },

  saveUserMacro: async (params) => {
      const { client } = get();
      if (!client) return null;
      const ticket = macrosGuard.begin();
      const res = await client.call('macros.save', params);
      if (ticket.isCurrent()) set({ userMacros: res.macros, macrosFileProblem: null });
      // A list asked for meanwhile may have been read before the save, or may have failed.
      else void get().loadUserMacros();
      return res.macro;
    },

  deleteUserMacro: async (id) => {
      const { client } = get();
      if (!client) return false;
      const ticket = macrosGuard.begin();
      const res = await client.call('macros.delete', { id });
      if (ticket.isCurrent()) set({ userMacros: res.macros, macrosFileProblem: null });
      else void get().loadUserMacros();
      return res.deleted;
    },

  expandMacro: async (source, opts) => {
      const extMatch = /^\{\{\s*ext:([^/\s}]+)(?:\/([^\s}]+))?(?:\s+([\s\S]*?))?\s*\}\}$/i.exec(
        source.trim(),
      );
      if (extMatch && isTauriRuntime()) {
        const extId = extMatch[1]!;
        const macroName = extMatch[2] || 'default';
        const args = extMatch[3]?.trim() ?? '';
        try {
          const vmRes = await extVmEvalMacro(extId, macroName, args, opts?.pagePath);
          if (vmRes.ok || vmRes.state !== 'unknown') {
            return {
              ok: vmRes.ok,
              expanded: vmRes.ok ? vmRes.text : source,
              state: vmRes.state,
              builtIn: false,
              ...(vmRes.error ? { error: vmRes.error } : {}),
            };
          }
        } catch (err) {
    logSwallowedError('extensionsSlice.expandMacro: Fall through to RPC macros.expand when native VM evaluation fails', err);
  }
      }
      const { client } = get();
      if (!client) {
        return { ok: false, expanded: source, state: 'unknown', builtIn: false };
      }
      return client.call('macros.expand', {
        source,
        ...(opts?.pagePath ? { pagePath: opts.pagePath } : {}),
        ...(opts?.pageTitle ? { pageTitle: opts.pageTitle } : {}),
        ...(opts?.selection ? { selection: opts.selection } : {}),
      });
    },

  openMacroManager: (opts) => {
      void get().loadUserMacros();
      set({
        macroDialog: {
          mode: 'manage',
          ...(opts?.initialQuery ? { initialQuery: opts.initialQuery } : {}),
          ...(opts?.initialMacroId ? { initialMacroId: opts.initialMacroId } : {}),
        },
      });
    },

  openExtMacroDialog: (opts) => set({ macroDialog: { mode: 'extension', ...opts } }),

  closeMacroDialog: () => set({ macroDialog: null }),

  openExtensionApproval: (extensionId, path) =>
      set({
        extensionApprovalTarget: { kind: 'vault', extensionId, ...(path ? { path } : {}) },
      }),

  openEphemeralPluginApproval: (pending) =>
      set({
        extensionApprovalTarget: { kind: 'ephemeral', extensionId: pending.id, pending },
      }),

  closeExtensionApproval: () => set({ extensionApprovalTarget: null }),

  openExtensionQuestion: (q, nativeCtx) =>
      set({ extensionQuestion: q, extensionQuestionNative: nativeCtx ?? null }),

  answerExtensionQuestion: async (payload) => {
      const { client, extensionQuestion, extensionQuestionNative, pushToast } = get();
      if (!extensionQuestion) {
        set({ extensionQuestion: null, extensionQuestionNative: null });
        return;
      }
      if (extensionQuestionNative?.nativeVm) {
        if (rt.answeringQuestions.has(extensionQuestion)) return;
        rt.answeringQuestions.add(extensionQuestion);
        const answer = payload.cancelled
          ? undefined
          : payload.choice !== undefined
            ? payload.choice
            : payload.text !== undefined
              ? payload.text
              : payload.formValues;
        const closeIfShown = () => {
          if (get().extensionQuestion === extensionQuestion) {
            set({ extensionQuestion: null, extensionQuestionNative: null });
          }
        };
        let res: ExtCommandResultDto;
        try {
          res = await whileExtensionWorks(
            get,
            extensionQuestion.extensionTitle || extensionQuestion.extensionId,
            () =>
              extVmAnswerQuestion({
                callId: extensionQuestion.serial,
                isWasm: extensionQuestionNative.isWasm,
                cancelled: Boolean(payload.cancelled),
                ...(answer !== undefined ? { answer } : {}),
              }),
            // The command went on to something long: its question is answered and goes.
            closeIfShown,
          );
        } finally {
          rt.answeringQuestions.delete(extensionQuestion);
        }
        if (res.question) {
          set({
            extensionQuestion: res.question,
            extensionQuestionNative: {
              ...extensionQuestionNative,
              isWasm: res.question.isWasm ?? extensionQuestionNative.isWasm,
            },
          });
          return;
        }
        closeIfShown();
        if (!payload.cancelled) {
          if (res.toast) {
            const { openPage } = res;
            pushToast({
              id: `ext-q-${Date.now()}`,
              message: res.toast,
              tone: res.toastTone
                ? extensionToastTone(res.toastTone, res.ok)
                : res.ok
                  ? 'success'
                  : 'warning',
              ...(openPage
                ? { actionLabel: openPage, onAction: () => openExtensionPage(get, openPage) }
                : {}),
            });
          } else if (res.error) {
            pushToast({
              id: `ext-q-err-${Date.now()}`,
              message: res.error,
              tone: 'danger',
            });
          }
        }
        extensionQuestionNative.onResolved?.(res);
        return;
      }
      if (!client) {
        set({ extensionQuestion: null, extensionQuestionNative: null });
        return;
      }
      if (rt.answeringQuestions.has(extensionQuestion)) return;
      rt.answeringQuestions.add(extensionQuestion);
      let next: ExtensionQuestionDto | null = null;
      try {
        const res = await client.call('extensions.answerQuestion', {
          serial: extensionQuestion.serial,
          ...payload,
        });
        next = res.nextQuestion ?? null;
        if (!payload.cancelled && res.message) {
          pushToast({
            id: `ext-q-${Date.now()}`,
            message: res.message,
            tone: res.ok ? 'success' : 'warning',
          });
        }
      } catch (err) {
        // Nothing was written, and the shell waits for no answer to this question any more.
        const message = err instanceof Error ? err.message : String(err);
        if (payload.cancelled) {
          void diagLogEvent('app', 'warning', `an extension's question: ${message}`);
        } else {
          pushToast({ id: `ext-q-err-${Date.now()}`, message, tone: 'danger' });
        }
      } finally {
        rt.answeringQuestions.delete(extensionQuestion);
      }
      if (get().extensionQuestion === extensionQuestion) {
        set({ extensionQuestion: next, extensionQuestionNative: null });
      }
    },

  closeExtensionQuestion: () => {
      void get().answerExtensionQuestion({ cancelled: true });
    },

  openExtensionSettings: (extensionId, extensionName) =>
      set({
        extensionSettingsTarget: {
          extensionId,
          ...(extensionName ? { extensionName } : {}),
        },
      }),

  closeExtensionSettings: () => set({ extensionSettingsTarget: null }),

  loadExtensionContributions: async () => {
      const { client } = get();
      if (!client) return get().extensionContributions;
      const ticket = contributionsGuard.begin();
      try {
        const res = await client.call('extensions.contributions', {});
        if (!ticket.isCurrent()) return get().extensionContributions;
        if (get().lockStatus.locked) {
          rt.refusedByLock.add('loadExtensionContributions');
          return get().extensionContributions;
        }
        set({ extensionContributions: res.items });
        return res.items;
      } catch (err) {
        if (normalizeRpcError(err).code === 'locked') rt.refusedByLock.add('loadExtensionContributions');
        return get().extensionContributions;
      }
    },

  activateExtensionContribution: async (item, ctx) => {
      const { client, pushToast, navigate } = get();
      if (!client) return null;
      try {
        // A command of the palette, the app's or another extension's: the window runs it.
        if (item.actionKind === 'run' && item.target) {
          await get().runCommand(item.target);
          return null;
        }
        // The app's VM runs the commands of every extension, the built-in ones too. It is told
        // the page the item was used on (`ctx.page`); the rest of the item's context reaches the
        // commands the shell runs (docs/EXTENSIONS.md "Items of the UI").
        if (item.actionKind === 'command' && isTauriRuntime()) {
          const page = contributionPageName(item.slot, ctx);
          await get().runExtensionCommand(
            item.extension,
            item.target ?? item.id,
            page !== undefined ? { page } : undefined,
          );
          return null;
        }
        // An item with no page of its own runs on the page on screen (`ctx.page`); a place that
        // shows no page says so with ''.
        const { activeDestination, activePage } = get();
        const pagePath =
          ctx?.pagePath !== undefined
            ? ctx.pagePath
            : activeDestination === 'page'
              ? activePage?.id
              : undefined;
        const res = await client.call('extensions.activateContribution', {
          extension: item.extension,
          id: item.id,
          slot: item.slot,
          ...(pagePath ? { pagePath } : {}),
          ...(ctx?.line !== undefined ? { line: ctx.line } : {}),
          ...(ctx?.selection ? { selection: ctx.selection } : {}),
          ...(ctx?.path !== undefined ? { path: ctx.path, folder: ctx.folder === true } : {}),
          ...(ctx?.shared ? { shared: ctx.shared } : {}),
        });
        if (res.question) {
          set({ extensionQuestion: res.question, extensionQuestionNative: null });
        }
        if (res.openPageId) {
          await get().openPage(res.openPageId);
        } else if (res.openDestination) {
          if (res.openDestination.startsWith('extension:')) {
            const rest = res.openDestination.slice('extension:'.length);
            const lastColon = rest.lastIndexOf(':');
            const extensionId = lastColon > 0 ? rest.slice(0, lastColon) : rest;
            const viewId = lastColon > 0 ? rest.slice(lastColon + 1) : 'main';
            await navigate({ destination: 'extension', extensionId, viewId });
          } else {
            await navigate({ destination: res.openDestination as never });
          }
        }
        if (res.message && !res.question) {
          pushToast({
            id: `ext-contrib-${Date.now()}`,
            message: res.message,
            tone: res.ok ? 'success' : 'warning',
          });
        }
        return res.insertText ?? null;
      } catch (err) {
        pushToast({
          id: `ext-contrib-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
        return null;
      }
    },

  loadExtensions: async () => {
      const { client } = get();
      if (!client) return;
      const ticket = extensionsGuard.begin();
      const res = await client.call('extensions.list', {});
      if (!ticket.isCurrent()) return;
      set({ extensions: res.extensions, extensionOverlay: res.overlay ?? null });
    },

  refreshExtensionList: async () => {
      try {
        await get().loadExtensions();
      } catch (err) {
        // The list there is stays: running what it offers is checked again by the VM and the shell.
        void diagLogEvent(
          'app',
          'warning',
          `extensions could not be listed: ${err instanceof Error ? err.message : String(err)}`,
        );
      }
    },

  followLuauExtensions: (options) => {
      const { vaultPath, language, restrictedMode, activeDestination, extensions } = get();
      // Restricted mode offers nothing of the notebook's, so there is nothing to know.
      if (!isTauriRuntime() || !vaultPath || restrictedMode) return;
      const wanted = luauExtensionsKey(extensions);
      const key = `${vaultPath}\n${language}\n${wanted}`;
      // A notebook without Luau of its own never starts the VM, which would read all its notes.
      if (!wanted && !rt.luauFollowed.ran) return;
      if (!options?.changed && key === rt.luauFollowed.key) return;
      rt.luauFollowed = { key, ran: wanted !== '' };
      // What it registers comes back in `extensions.list` after an `extensions.changed`, which the
      // VM's answer brings when it is news. (The Extensions page asks the VM itself.)
      if (activeDestination !== 'extensions') void extVmList(language);
    },

  bypassViewReplacement: (builtin) => {
      set((state) => ({
        bypassedViewReplacements: {
          ...state.bypassedViewReplacements,
          [builtin]: true,
        },
      }));
    },

  toggleExtension: async (id, enabled) => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('extensions.toggle', { id, enabled });
      const toggledCanonical = canonicalExtensionId(res.extension.id);
      set((state) => {
        const nextExtensions = state.extensions.map((ext) =>
          ext.id === id || canonicalExtensionId(ext.id) === toggledCanonical ? res.extension : ext,
        );
        const shouldCloseQuestion =
          !res.extension.enabled &&
          state.extensionQuestion !== null &&
          canonicalExtensionId(state.extensionQuestion.extensionId) === toggledCanonical;
        return {
          extensions: nextExtensions,
          ...(shouldCloseQuestion
            ? { extensionQuestion: null, extensionQuestionNative: null }
            : {}),
        };
      });
      const ticket = extensionsGuard.begin();
      const [extList, cmdsRes, layoutRes] = await Promise.all([
        client.call('extensions.list', {}).catch(orNull('extensions.list')),
        client.call('commands.list', {}).catch(orNull('commands.list')),
        client.call('layout.get', {}).catch(orNull('layout.get')),
        get().loadExtensionContributions(),
      ]);
      set((state) => ({
        ...(extList && ticket.isCurrent()
          ? {
              extensions: extList.extensions,
              extensionOverlay: extList.overlay ?? null,
            }
          : {}),
        ...(cmdsRes
          ? {
              commands: cmdsRes.commands,
              recentCommandIds: cmdsRes.recentIds,
            }
          : {}),
        ...(layoutRes ? { uiLayout: layoutRes } : {}),
        bypassedViewReplacements: enabled ? {} : state.bypassedViewReplacements,
      }));
      if (!res.extension.enabled) {
        await reconcileDisabledExtensionState(client, get, set);
      }
    },

  runExtensionCommand: async (extensionId, commandId, options) => {
      const { client, activeDestination, activePage, extensions, extensionOverlay } = get();
      // `ctx.page`: the page it is run on, else the page on screen, none in a view that is no page.
      const page =
        options && 'page' in options
          ? options.page || undefined
          : activeDestination === 'page'
            ? activePage?.title
            : undefined;
      const name =
        extensions.find((ext) => ext.id === extensionId)?.name ??
        extensionOverlay?.commands?.find((cmd) => cmd.extension === extensionId)?.extensionTitle ??
        extensionId;
      const say = (message: string, tone: ToastItem['tone'], openPage?: string) =>
        get().pushToast({
          id: `ext-${extensionId}-${commandId}-${Date.now()}`,
          message,
          tone,
          ...(openPage
            ? { actionLabel: openPage, onAction: () => openExtensionPage(get, openPage) }
            : {}),
        });
  
      if (isTauriRuntime()) {
        await ipcReportUiState(buildLiveUiStatePayload(get()));
        // The app's VM runs every extension; what it answers is the answer, an error too.
        const res = await whileExtensionWorks(get, name, () =>
          extVmRunCommand({ extensionId, commandId, ...(page ? { page } : {}) }),
        );
        if (res.mutatedPaths.length > 0) await get().refreshCoreData();
        if (res.question) {
          get().openExtensionQuestion(res.question, {
            nativeVm: true,
            isWasm: Boolean(res.question.isWasm),
            onResolved: (resolved) => {
              if (resolved.mutatedPaths.length > 0) void get().refreshCoreData();
            },
          });
        } else if (!res.ok) {
          say(res.error ?? translate(get().language, 'extCommandFailed', { name }), 'danger');
        } else if (res.toast) {
          say(res.toast, extensionToastTone(res.toastTone, true), res.openPage);
        }
        return;
      }
  
      if (!client) return;
      const res = await client.call('extensions.runCommand', {
        extensionId,
        commandId,
        ...(page ? { page } : {}),
      });
      if (res.question) {
        get().openExtensionQuestion(res.question);
      } else if (res.message) {
        say(res.message, res.ok ? 'success' : 'warning');
      }
    },

  refreshExtensions: async () => {
      const { client } = get();
      if (!client) return;
      const ticket = extensionsGuard.begin();
      const res = await client.call('extensions.list', {});
      if (!ticket.isCurrent()) return;
      set({ extensions: res.extensions, extensionOverlay: res.overlay ?? null });
      await reconcileDisabledExtensionState(client, get, set);
    },
});
