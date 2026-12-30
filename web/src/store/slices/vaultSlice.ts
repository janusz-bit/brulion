import { loadLanguage, translate } from '@/i18n';
import {
  type CalendarViewMode,
  cancelActiveWasmPersistenceSaves,
  DEFAULT_DESKTOP_SETTINGS,
  type DesktopSettingsDto,
  getActiveVaultAssetUrls,
  getGlobalWasmBridge,
  initWebRuntime,
  isAndroidTauri,
  isDesktopTauri,
  isTauriRuntime,
  isWasmRuntime,
  normalizeRpcError,
  setWasmPersistenceHarnessBypass,
  type ShellEvent,
  subscribeAndroidActivation,
  takeAndroidActivation,
  type TasksListParams,
  type ThemeMode,
} from '@/rpc';
import { forgetCaptureDrafts, releaseCaptureDrafts } from '@/shell/captureDraft';
import { clearExtMacroCache } from '@/shell/extMacroCache';
import {
  assertFlowHarnessActive,
  getFixedDateMirror,
  parseAndValidateFlowSnapshot,
  resetScriptedAcpForFlowHarness,
  setFlowFixedClock,
  setFlowMotionSuppressed,
  validateFixedClockInputs,
} from '@/shell/flowHarness';
import { resetJsErrorLog } from '@/shell/jsErrorLog';
import { localTodayIso } from '@/shell/localDay';
import { resetQaCoverage } from '@/shell/qaCoverage';
import { clearAllSessionDrafts, forgetNotebookSessionDrafts, forgetSecretSessionDrafts } from '@/shell/sessionDrafts';
import { useUnsavedSources } from '@/shell/sourceSaves';
import { applyEditorSettingsToDom, applyThemeCssVars, applyUiZoom, systemPrefersDark } from '@/styles/theme';
import { invoke } from '@tauri-apps/api/core';
import { cleanupActiveAcpThreadStream, freeTextOfGoneThreads, withAnsweredThreads } from './agentsHelpers';
import { reconcileDisabledExtensionState } from './extensionsHelpers';
import {
  answeredLock,
  askLock,
  flushEditsOfLockedNotes,
  lockedSince,
  showNotesLocked,
  unlockedSince,
  withoutLockedText,
} from './securityHelpers';
import {
  agentsListOrder,
  aiConfigLoadGuard,
  androidReminderSyncGuard,
  attachmentsLoadGuard,
  boardOfNotebook,
  bootstrapGuard,
  calendarLoadGuard,
  calendarPickGuard,
  cancelScrollToFragment,
  canvasFollowGuard,
  canvasLoadGuard,
  canvasSaveGuard,
  clearAllToastTimers,
  clearFlowTransientLocalStorage,
  combineCleanups,
  conflictsGuard,
  consumeOwnEditorVaultEvent,
  contributionsGuard,
  coreRefreshGuard,
  currentIsoDate,
  currentMonthRange,
  currentTargetFromState,
  DEFAULT_LOCK_STATUS,
  derivedRefreshGuard,
  drawingOpenGuard,
  editorMutationGuard,
  extensionsGuard,
  extTimersGuard,
  INITIAL_DATA_STATE,
  keepQuitDraftsAgain,
  logSwallowedError,
  macrosGuard,
  monthRangeForIsoDate,
  navGuard,
  nextWidgetRevisionPatch,
  normalizeSyncStatus,
  normalizeUpcomingReminderCountdown,
  openAndroidActivation,
  orNull,
  orVoid,
  readPersistedBorderlessSheet,
  resetCoreRefreshCoordination,
  rt,
  searchGuard,
  showsTarget,
  splitPaneGuard,
  subscribeLiveUiStateReporting,
  subscribeQuit,
  syncAndroidRemindersFromBackend,
  syncBorderlessSheetAttribute,
  targetIsEnabled,
  tasksLoadGuard,
} from './shared';
import type { AppState, SliceCreator } from './types';
import {
  createVaultScopedResetState,
  followAppLock,
  followConflicts,
  followNotebook,
  hydrateBootstrapData,
  isAboutThisWindow,
  leaveNotebook,
  readOpenedNotebook,
  refreshLocalizedData,
  reloadListsOfReopenedVault,
} from './vaultHelpers';

export const createVaultSlice: SliceCreator<Pick<
  AppState,
  'bootstrap' | 'resetForFlow' | 'dispose' | 'refreshCoreData' | 'openVault' | 'createVault' | 'deleteVault' | 'openDocsVault' | 'toggleDocsVault' | 'refreshRecentVaults' | 'openOrCreateVault'
>> = (set, get) => ({
  bootstrap: async (providedClient) => {
      // A page that starts has shown no view yet; a store that is set up again while it shows
      // one (the browser build after a notebook was restored from a file) keeps that view.
      const pageStarts = !get().ready;
      const myBootstrap = bootstrapGuard.begin();
      aiConfigLoadGuard.invalidate();
      get().unsubscribe?.();
      get().nativeCleanup?.();
      if (providedClient) {
        set({
          client: providedClient,
          unsubscribe: null,
          nativeCleanup: null,
          loading: true,
          error: null,
        });
      } else {
        set({ unsubscribe: null, nativeCleanup: null, loading: true, error: null });
      }
  
      let unsubscribe: (() => void) | null = null;
      try {
        const client = providedClient ?? get().client ?? (await initWebRuntime()).client;
        if (get().client !== client) {
          set({ client });
        }
        let boot = await client.call('app.bootstrap', {});
  
        let resolvedDefaultVaultDir = '';
        if (!boot.vaultPath && isTauriRuntime()) {
          try {
            const defaultDir = await invoke<string>('default_vault_dir');
            const trimmedDir = typeof defaultDir === 'string' ? defaultDir.trim() : '';
            if (trimmedDir.length > 0) {
              resolvedDefaultVaultDir = trimmedDir;
              try {
                await client.call('vault.open', { path: trimmedDir });
              } catch {
                await client.call('vault.create', { name: 'Brulion', path: trimmedDir });
              }
              boot = await client.call('app.bootstrap', {});
            }
          } catch (err) {
    logSwallowedError('vaultSlice.bootstrap: unwritable filesystem or unavailable host command; falling through to empty-vault UI', err);
  }
        }
  
        // From here on another window may open the app, or lock it.
        unsubscribe = client.onAny((event) => {
          if (event.type === 'lock.changed') followAppLock(get, set, event.locked);
        });
        // Asked before anything else of the notebook: a locked shell refuses all of it. The start
        // ends at the lock screen then, and the unlock, in whichever window, starts again.
        const lockAsked = askLock();
        const lockRes = boot.vaultPath ? await client.call('lock.status', {}) : null;
        const locked = lockRes?.locked === true;
  
        const initialThemeMode: ThemeMode = boot.themeMode ?? 'system';
        if (initialThemeMode === 'system') {
          const osDark = systemPrefersDark();
          if (!locked && osDark !== null && osDark !== boot.dark) {
            const synced = await client.call('theme.setAppearance', {
              themeMode: 'system',
              dark: osDark,
            });
            boot = {
              ...boot,
              dark: synced.dark,
              themeMode: synced.themeMode ?? 'system',
              newLook: synced.newLook,
              themeCssVars: synced.cssVars,
            };
          }
        }
  
        applyThemeCssVars(boot.themeCssVars, {
          dark: boot.dark,
          outlineStyle: boot.outlineStyle,
          reduceMotion: boot.reduceMotion,
          surface: boot.dark ? (boot.darkSurface ?? 'nocny2') : (boot.lightSurface ?? 'papier2'),
          density: boot.density ?? 'comfortable',
          interfaceScale: boot.interfaceScale ?? 100,
          uiFont: boot.uiFont ?? '',
          readingFont: boot.readingFont ?? '',
          monoFont: boot.monoFont ?? '',
        });
        const borderlessSheet = readPersistedBorderlessSheet();
        syncBorderlessSheetAttribute(borderlessSheet);
        if (typeof document !== 'undefined') {
          document.documentElement.lang = boot.language;
        }
  
        if (locked) {
          const settings = await client.call('settings.get', {});
          if (!myBootstrap.isCurrent()) {
            unsubscribe();
            return;
          }
          const lockStatus = answeredLock(get(), lockAsked, lockRes);
          if (!lockStatus.locked) {
            // Another window opened the app while this one was starting.
            unsubscribe();
            await get().bootstrap();
            return;
          }
          set({
            // Another notebook was shown until now (one that is locked was restored from a file).
            ...(pageStarts ? {} : createVaultScopedResetState(boot.vaultPath)),
            unsubscribe,
            // (What was typed into a quick capture before the lock was known is only there.)
            nativeCleanup: isDesktopTauri(boot.platform) ? subscribeQuit() : null,
            ready: false,
            loading: false,
            error: null,
            platform: boot.platform,
            language: boot.language,
            dark: boot.dark,
            themeMode: boot.themeMode ?? 'system',
            newLook: boot.newLook,
            borderlessSheet,
            accent: boot.accent,
            themeCssVars: boot.themeCssVars,
            vaultPath: boot.vaultPath,
            vaultName: boot.vaultName || 'Brulion',
            settings,
            lockStatus,
          });
          return;
        }
  
        const handleEvent = (event: ShellEvent) => {
          if (rt.flowResetSuppressingEvents) return;
          if (!isAboutThisWindow(get, set, event)) return;
          switch (event.type) {
            case 'theme.changed': {
              const surface = event.dark
                ? (event.darkSurface ?? get().darkSurface)
                : (event.lightSurface ?? get().lightSurface);
              applyThemeCssVars(event.cssVars, {
                dark: event.dark,
                outlineStyle: event.outlineStyle,
                reduceMotion: event.reduceMotion,
                surface,
                density: event.density ?? get().density,
                interfaceScale: event.interfaceScale ?? get().interfaceScale,
                uiFont: event.uiFont ?? get().uiFont,
                readingFont: event.readingFont ?? get().readingFont,
                monoFont: event.monoFont ?? get().monoFont,
              });
              set((state) => ({
                themeCssVars: event.cssVars,
                dark: event.dark,
                themeMode: event.themeMode ?? state.themeMode,
                newLook: event.newLook,
                accent: event.accent,
                customAccent: event.customAccent ?? state.customAccent,
                lightSurface: event.lightSurface ?? state.lightSurface,
                darkSurface: event.darkSurface ?? state.darkSurface,
                interfaceScale: event.interfaceScale ?? state.interfaceScale,
                density: event.density ?? state.density,
                uiFont: event.uiFont ?? state.uiFont,
                readingFont: event.readingFont ?? state.readingFont,
                monoFont: event.monoFont ?? state.monoFont,
                outlineStyle: event.outlineStyle,
                reduceMotion: event.reduceMotion,
                settings: state.settings
                  ? {
                      ...state.settings,
                      dark: event.dark,
                      themeMode: event.themeMode ?? state.settings.themeMode,
                      newLook: event.newLook,
                      accent: event.accent,
                      customAccent: event.customAccent ?? state.settings.customAccent,
                      lightSurface: event.lightSurface ?? state.settings.lightSurface,
                      darkSurface: event.darkSurface ?? state.settings.darkSurface,
                      interfaceScale: event.interfaceScale ?? state.settings.interfaceScale,
                      density: event.density ?? state.settings.density,
                      uiFont: event.uiFont ?? state.settings.uiFont,
                      readingFont: event.readingFont ?? state.settings.readingFont,
                      monoFont: event.monoFont ?? state.settings.monoFont,
                      outlineStyle: event.outlineStyle,
                      reduceMotion: event.reduceMotion,
                    }
                  : state.settings,
              }));
              break;
            }
            case 'sync.status': {
              set({ syncStatus: normalizeSyncStatus(event.status) });
              // The shell tells the status when a conflict copy or the note it is of appeared,
              // changed or went (a sync, another program, the app itself): the banner's list and
              // the bell follow it, and a change of any other note costs no reading of them.
              void followConflicts(get);
              break;
            }
            case 'reminder.upcoming': {
              set({ upcomingReminder: normalizeUpcomingReminderCountdown(event.reminder) });
              break;
            }
            case 'agent.status': {
              set({
                waitingAgentsCount: event.waitingCount,
                runningAgentsCount: event.runningCount,
              });
              const ticket = agentsListOrder.begin();
              void client
                .call('agents.list', {})
                .then((list) => {
                  if (ticket.take()) {
                    set({
                      agentThreads: withAnsweredThreads(get().agentThreads, list.threads),
                      agentDevices: list.devices,
                      waitingAgentsCount: list.waitingCount,
                      runningAgentsCount: list.runningCount,
                    });
                  }
                  freeTextOfGoneThreads(get);
                })
                .catch(orVoid('agents.list'));
              break;
            }
            case 'vault.changed': {
              if (event.reason === 'created' && event.vaultPath === get().vaultPath) {
                clearExtMacroCache();
                set((state) => ({ vaultRevision: state.vaultRevision + 1 }));
                // Told after `createVault` had its answer: what was typed since is the new notebook's.
                // (What was kept there before stays with it. The answer does not say whether the
                // folder had a notebook already, whose drafts would be lost.)
                followNotebook(get, event.vaultPath);
                break;
              }
              if (event.reason === 'deleted' || event.reason === 'created') {
                // A notebook deleted, or made anew at a path, starts without the drafts kept there.
                forgetNotebookSessionDrafts(event.vaultPath);
                clearExtMacroCache();
              }
              if (event.reason === 'closed') {
                clearExtMacroCache();
              } else if (get().vaultPath) {
                set((state) => ({ vaultRevision: state.vaultRevision + 1 }));
                if (consumeOwnEditorVaultEvent(event.vaultPath, event.reason)) {
                  break;
                }
                // (Only the board view of this window asks for that reason: `saveCanvas`.)
                const { activeDestination, vaultPath } = get();
                if (
                  event.reason === 'canvas' &&
                  event.vaultPath === vaultPath &&
                  activeDestination === 'canvas'
                ) {
                  rt.isCoreBehindCanvas = true;
                  break;
                }
                followNotebook(get, event.vaultPath);
              }
              break;
            }
            case 'encryption.locked': {
              const asked = askLock();
              const { pageId, timeOver, byHand } = event;
              const drafts = timeOver ? 'hide' : byHand ? 'drop by hand' : 'drop';
              const keys = pageId ? null : { keyringCount: 0 };
              // (Only then does the shell still take what is typed: after any other lock its keys are
              // gone, and waiting for the refusal would leave the text on the screen.)
              const saved = timeOver ? flushEditsOfLockedNotes(pageId) : Promise.resolve();
              rt.notesLockShown = saved.then(() => {
                if (get().client !== client) return;
                return showNotesLocked(get, set, asked, keys, drafts, pageId);
              });
              break;
            }
            case 'encryption.decrypted': {
              releaseCaptureDrafts({ vaultPath: get().vaultPath, pageId: event.pageId });
              break;
            }
            case 'lock.changed': {
              followAppLock(get, set, event.locked);
              break;
            }
            case 'extensions.changed': {
              const extensionsTicket = extensionsGuard.begin();
              const contributionsTicket = contributionsGuard.begin();
              // (The commands and the layout belong to the notebook that is open now, too.)
              const notebook = get().vaultPath;
              set((state) => ({ extensionsRevision: state.extensionsRevision + 1 }));
              void Promise.all([
                client.call('extensions.list', {}).catch(orNull('extensions.list')),
                client.call('commands.list', {}).catch(orNull('commands.list')),
                client.call('layout.get', {}).catch(orNull('layout.get')),
                client.call('extensions.contributions', {}).catch(orNull('extensions.contributions')),
              ]).then(([extRes, cmdsRes, layoutRes, contribRes]) => {
                if (get().client !== client || get().vaultPath !== notebook) return;
                const newest = extensionsTicket.isCurrent();
                set((state) => ({
                  ...(extRes && newest
                    ? {
                        extensions: extRes.extensions,
                        extensionOverlay: extRes.overlay ?? null,
                      }
                    : {}),
                  ...(cmdsRes
                    ? {
                        commands: cmdsRes.commands,
                        recentCommandIds: cmdsRes.recentIds,
                      }
                    : {}),
                  ...(layoutRes ? { uiLayout: layoutRes } : {}),
                  ...(contribRes && contributionsTicket.isCurrent()
                    ? { extensionContributions: contribRes.items }
                    : {}),
                  bypassedViewReplacements: state.bypassedViewReplacements,
                }));
                if (extRes && newest) {
                  void reconcileDisabledExtensionState(client, get, set);
                  get().followLuauExtensions({ changed: true });
                }
                // "Settings of Gym" changed the unit or the rest time the shown summary is in.
                if (get().gymSummary) void get().loadGymSummary(8);
              });
              break;
            }
            case 'settings.changed': {
              const next = event.settings;
              const prevLang = get().language;
              const languageChanged = Boolean(next.language && next.language !== prevLang);
              if (typeof document !== 'undefined' && next.language) {
                document.documentElement.lang = next.language;
              }
              applyEditorSettingsToDom(next);
              set((state) => {
                const prev = state.settings;
                const nextVimEnabled =
                  typeof next.vimMode === 'boolean' ? next.vimMode : state.vimModeEnabled;
                const vimChanged = state.vimModeEnabled !== nextVimEnabled;
                const widgetRelevantChanged =
                  !state.isDocsVault &&
                  Boolean(
                    languageChanged ||
                      (prev &&
                        (prev.language !== next.language ||
                          prev.remindersEnabled !== next.remindersEnabled)),
                  );
                return {
                  settings: next,
                  language: next.language ?? state.language,
                  dark: typeof next.dark === 'boolean' ? next.dark : state.dark,
                  themeMode: next.themeMode ?? state.themeMode,
                  newLook: typeof next.newLook === 'boolean' ? next.newLook : state.newLook,
                  accent: next.accent ?? state.accent,
                  customAccent: next.customAccent ?? state.customAccent,
                  lightSurface: next.lightSurface ?? state.lightSurface,
                  darkSurface: next.darkSurface ?? state.darkSurface,
                  interfaceScale: next.interfaceScale ?? state.interfaceScale,
                  density: next.density ?? state.density,
                  uiFont: next.uiFont ?? state.uiFont,
                  readingFont: next.readingFont ?? state.readingFont,
                  monoFont: next.monoFont ?? state.monoFont,
                  outlineStyle: next.outlineStyle ?? state.outlineStyle,
                  reduceMotion:
                    typeof next.reduceMotion === 'boolean' ? next.reduceMotion : state.reduceMotion,
                  vimModeEnabled: nextVimEnabled,
                  ...(vimChanged
                    ? {
                        vimMode: 'normal',
                        vimStatusText: 'NORMAL',
                        vimCommandBuffer: '',
                        vimMessage: null,
                      }
                    : {}),
                  ...(widgetRelevantChanged ? { widgetRevision: state.widgetRevision + 1 } : {}),
                };
              });
              if (languageChanged) {
                void client
                  .call('commands.list', {})
                  .then((cmdList) => {
                    if (get().client !== client) return;
                    set({
                      commands: cmdList.commands,
                      recentCommandIds: cmdList.recentIds,
                    });
                  })
                  .catch(orVoid('commands.list'));
                if (!get().isDocsVault) {
                  void refreshLocalizedData(client, get, set);
                }
              }
              break;
            }
            case 'navigate': {
              rt.lastNavigateEvent = {
                count: rt.lastNavigateEvent.count + 1,
                target: JSON.stringify(event.target),
              };
              void get().navigate(event.target);
              break;
            }
            case 'toast': {
              const actionCommandId = event.actionCommandId;
              get().pushToast({
                id: event.id,
                message: event.message,
                tone: event.tone,
                actionLabel: event.actionLabel,
                onAction: actionCommandId
                  ? () => {
                      if (actionCommandId.startsWith('ext-cmd:')) {
                        const rest = actionCommandId.slice('ext-cmd:'.length);
                        const tab = rest.indexOf('\t');
                        if (tab > 0 && tab < rest.length - 1) {
                          void get().runExtensionCommand(rest.slice(0, tab), rest.slice(tab + 1));
                          return;
                        }
                      }
                      void get().runCommand(actionCommandId);
                    }
                  : undefined,
              });
              break;
            }
          }
        };
  
        unsubscribe();
        unsubscribe = client.onAny(handleEvent);
  
        const subscribeSystemColorScheme = (): (() => void) => {
          if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
            return () => {};
          }
          const mq = window.matchMedia('(prefers-color-scheme: dark)');
          const sync = (osDark: boolean) => {
            if (get().themeMode === 'system' && osDark !== get().dark) {
              void get().setAppearance({ themeMode: 'system', dark: osDark });
            }
          };
          const onColorSchemeChange = (event: MediaQueryListEvent) => sync(event.matches);
          const onVisibilityChange = () => {
            if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
              sync(mq.matches);
            }
          };
          mq.addEventListener?.('change', onColorSchemeChange);
          if (typeof document !== 'undefined') {
            document.addEventListener('visibilitychange', onVisibilityChange);
          }
          return () => {
            mq.removeEventListener?.('change', onColorSchemeChange);
            if (typeof document !== 'undefined') {
              document.removeEventListener('visibilitychange', onVisibilityChange);
            }
          };
        };
  
        const hasAiConfigStore =
          (client.transportKind === 'tauri' && isTauriRuntime()) ||
          (client.transportKind === 'wasm' && isWasmRuntime());
  
        if (!boot.vaultPath) {
          const emptyCleanups: Array<() => void> = [subscribeSystemColorScheme()];
          if (isTauriRuntime()) {
            emptyCleanups.push(subscribeLiveUiStateReporting());
          }
          if (isDesktopTauri(boot.platform)) {
            emptyCleanups.push(subscribeQuit());
          }
          const todayIso = currentIsoDate();
          set({
            ...createVaultScopedResetState(''),
            ready: true,
            loading: false,
            error: null,
            unsubscribe,
            nativeCleanup: combineCleanups(emptyCleanups),
            platform: boot.platform,
            language: boot.language,
            dark: boot.dark,
            themeMode: boot.themeMode ?? 'system',
            newLook: boot.newLook,
            borderlessSheet,
            accent: boot.accent,
            outlineStyle: boot.outlineStyle,
            reduceMotion: boot.reduceMotion,
            themeCssVars: boot.themeCssVars,
            vaultPath: '',
            vaultName: boot.vaultName || 'Brulion',
            recentVaults: boot.recentVaults,
            isDocsVault: false,
            previousVaultPath: null,
            vaultSwitcherOpen: true,
            agentDevices: [],
            aiConfigLoading: hasAiConfigStore,
            aiConfigHydrated: !hasAiConfigStore,
            calendarToday: todayIso,
            selectedCalendarDate: todayIso,
            commands: [],
            recentCommandIds: [],
            settings: null,
            projects: [],
            ioFormats: null,
            habitsToday: todayIso,
            lockStatus: {
              ...DEFAULT_LOCK_STATUS,
              enabled: false,
              locked: false,
              encryptedVault: false,
            },
          });
          if (hasAiConfigStore) {
            await get().loadAiConfig().catch(orVoid('loadAiConfig'));
          }
          return;
        }
  
        // First phase: only what the first frame — the journal or the tab that was selected, and
        // the shell around it — is drawn from. Every call here waits behind the one before it in
        // the shell, so the rest (the data of the other views) is asked for after `ready`.
        const journalReadOn = localTodayIso();
        const [tree, journal, tabsRes, settingsRes, layoutRes] = await Promise.all([
          client.call('tree.list', {}),
          client.call('journal.list', {}),
          client.call('tabs.state', {}),
          client.call('settings.get', {}),
          client.call('layout.get', {}).catch(orNull('layout.get')),
        ]);
        // A tab of a user extension is enabled only once the extension list is known; without it
        // the tab would be taken for a disabled one and closed. Built-in extensions count as
        // enabled until the list arrives (`isExtensionEnabled`).
        const extensionsRes = tabsRes.tabs.some((tab) => tab.target.destination === 'extension')
          ? await client.call('extensions.list', {}).catch(orNull('extensions.list'))
          : null;
        if (!myBootstrap.isCurrent()) {
          // A newer start took over while this one was asking: it sets everything up itself.
          unsubscribe();
          return;
        }
        const todayIso = journal.todaySummary.date || currentIsoDate();
        const dayTicket = calendarPickGuard.begin();
  
        const nativeCleanups: Array<() => void> = [subscribeSystemColorScheme()];
        if (isTauriRuntime()) {
          nativeCleanups.push(subscribeLiveUiStateReporting());
        }
        if (isDesktopTauri(boot.platform)) {
          nativeCleanups.push(subscribeQuit());
        }
        if (isAndroidTauri(boot.platform)) {
          nativeCleanups.push(
            subscribeAndroidActivation((activation) => {
              openAndroidActivation(activation, get);
            }),
          );
        }
  
        set({
          ready: true,
          loading: false,
          error: null,
          unsubscribe,
          nativeCleanup: combineCleanups(nativeCleanups),
          platform: boot.platform,
          language: boot.language,
          dark: boot.dark,
          themeMode: boot.themeMode ?? 'system',
          newLook: boot.newLook,
          borderlessSheet,
          accent: boot.accent,
          customAccent: boot.customAccent ?? '',
          lightSurface: boot.lightSurface ?? 'papier2',
          darkSurface: boot.darkSurface ?? 'nocny2',
          interfaceScale: boot.interfaceScale ?? 100,
          density: boot.density ?? 'comfortable',
          uiFont: boot.uiFont ?? '',
          readingFont: boot.readingFont ?? '',
          monoFont: boot.monoFont ?? '',
          outlineStyle: boot.outlineStyle,
          reduceMotion: boot.reduceMotion,
          themeCssVars: boot.themeCssVars,
          vaultPath: boot.vaultPath,
          ...boardOfNotebook(boot.vaultPath),
          vaultName: boot.vaultName,
          recentVaults: boot.recentVaults,
          isDocsVault: Boolean(boot.isDocsVault),
          previousVaultPath: boot.previousVaultPath ?? null,
          vaultSwitcherOpen: false,
          tree,
          journalDays: journal.days,
          journalReadOn,
          journalDayContext: null,
          totalDaysWithNotes: journal.totalDaysWithNotes,
          todaySummary: journal.todaySummary,
          upcomingReminder: normalizeUpcomingReminderCountdown(journal.todaySummary.nextAlarm),
          tabs: tabsRes.tabs,
          activeTabId: tabsRes.activeTabId,
          calendarToday: todayIso,
          selectedCalendarDate: todayIso,
          habitsToday: todayIso,
          attachmentsKind: 'all',
          attachmentsQuery: '',
          attachmentsHydrated: false,
          aiConfigLoading: hasAiConfigStore,
          aiConfigHydrated: !hasAiConfigStore,
          settings: settingsRes,
          vimModeEnabled: Boolean(settingsRes.vimMode),
          ...(extensionsRes
            ? {
                extensions: extensionsRes.extensions,
                extensionOverlay: extensionsRes.overlay ?? null,
              }
            : {}),
          uiLayout: layoutRes ?? null,
          ...(layoutRes?.sidebarHidden ? { sidebarOpen: false } : {}),
          lockStatus: answeredLock(get(), lockAsked, lockRes),
        });
  
        // The shell outlives the page. When the page is loaded again within one run of the app
        // (the WebView's recovery, the recovery screen's "Reload") the shell still has its tabs
        // and which of them is selected, while this store starts on the journal: the view follows
        // the selected tab — its destination, page or extension view — loaded as when the tab is
        // selected by hand, and in the same turn as the state above, so the journal is not drawn
        // first. A new start of the app has the journal's tab selected: nothing to do.
        const bootState = get();
        const selectedTab = pageStarts
          ? tabsRes.tabs.find((tab) => tab.id === tabsRes.activeTabId)
          : undefined;
        const hasDisabledTab = tabsRes.tabs.some((tab) => !targetIsEnabled(bootState, tab.target));
        const currentViewDisabled = !targetIsEnabled(bootState, currentTargetFromState(bootState));
        let restoringView: Promise<void> | null = null;
        if (hasDisabledTab || currentViewDisabled) {
          if (
            selectedTab &&
            targetIsEnabled(bootState, selectedTab.target) &&
            !showsTarget(bootState, selectedTab.target)
          ) {
            // Restore the enabled selected tab synchronously first so the journal does not flash,
            // then prune any inactive disabled-extension tabs.
            const navPromise = get()
              .navigate(selectedTab.target, { openTab: false, recordHistory: false })
              .catch(orVoid('bootstrap.restoreTab'));
            restoringView = navPromise.then(() =>
              reconcileDisabledExtensionState(client, get, set, { alignActiveView: false }).catch(
                orVoid('reconcileDisabledExtensionState'),
              ),
            );
          } else {
            restoringView = reconcileDisabledExtensionState(client, get, set, {
              alignActiveView: pageStarts,
            }).catch(orVoid('reconcileDisabledExtensionState'));
          }
        } else if (selectedTab && !showsTarget(bootState, selectedTab.target)) {
          restoringView = get()
            .navigate(selectedTab.target, { openTab: false, recordHistory: false })
            // A page that cannot be read has said so itself (`navigate`); nothing here takes
            // the started app back.
            .catch(orVoid('bootstrap.restoreTab'));
        }
  
        applyEditorSettingsToDom(settingsRes);
  
        // Second phase: the data of the views that are not the first one, asked for now that the
        // first frame is on its way (and after the restored tab's own calls above).
        const hydrating = hydrateBootstrapData({
          client,
          get,
          set,
          bootstrap: myBootstrap,
          vaultPath: boot.vaultPath,
          todayIso,
          dayTicket,
          extensionsKnown: extensionsRes !== null,
          pageStarts,
          hasAiConfigStore,
        });
  
        if (resolvedDefaultVaultDir) {
          set({ defaultVaultPath: resolvedDefaultVaultDir });
        }
  
        // Query parameters allow launching directly into the welcome wizard or start screen
        // (mirroring legacy `--intro` / `--onboarding` flags).
        let forcedSurface: 'intro' | 'start' | null = null;
        if (typeof window !== 'undefined' && typeof window.location?.search === 'string') {
          const params = new URLSearchParams(window.location.search);
          if (params.get('intro') === '1' || params.has('intro')) {
            forcedSurface = 'intro';
          } else if (
            params.get('onboarding') === '1' ||
            params.get('start') === '1' ||
            params.has('onboarding')
          ) {
            forcedSurface = 'start';
          }
        }
        if (forcedSurface === 'intro') {
          set({ introOpen: true, introRerun: false, startScreenOpen: false });
        } else if (forcedSurface === 'start') {
          set({
            startScreenOpen: true,
            startScreenReason: boot.recentVaults.length > 0 ? 'switch' : 'first-run',
            introOpen: false,
          });
        }
  
        if (isTauriRuntime()) {
          if (!resolvedDefaultVaultDir) {
            void invoke<string>('default_vault_dir')
              .then((dir) => {
                const trimmed = typeof dir === 'string' ? dir.trim() : '';
                if (trimmed) set({ defaultVaultPath: trimmed });
              })
              .catch(orVoid('default_vault_dir'));
          }
          void invoke<Partial<DesktopSettingsDto>>('desktop_get_settings')
            .then((raw) => {
              if (!raw || typeof raw !== 'object') return;
              const merged: DesktopSettingsDto = {
                ...DEFAULT_DESKTOP_SETTINGS,
                ...raw,
              };
              set((state) => ({
                desktopSettings: merged,
                ...(forcedSurface === null &&
                typeof raw.onboardingCompleted === 'boolean' &&
                !raw.onboardingCompleted &&
                !state.introOpen &&
                !state.startScreenOpen
                  ? { introOpen: true, introRerun: false }
                  : {}),
              }));
            })
            .catch(orVoid('desktop_get_settings'));
        }
  
        if (isAndroidTauri(boot.platform)) {
          void syncAndroidRemindersFromBackend(
            client,
            boot.platform,
            get().settings,
            () => get().isDocsVault,
          );
          void takeAndroidActivation()
            .then((activation) => {
              if (activation) {
                openAndroidActivation(activation, get);
              }
            })
            .catch(orVoid('takeAndroidActivation'));
        }
  
        // Whoever waits for the start gets the tab's view loaded and the rest of the data in. The
        // app itself did not wait: it has been `ready` since the first phase.
        await restoringView;
        await hydrating;
      } catch (err) {
        unsubscribe?.();
        if (!myBootstrap.isCurrent()) return;
        const failure = normalizeRpcError(err);
        if (failure.code === 'locked') {
          // The lock was taken while the notebook was loading (the phone put away right after the
          // unlock): the next start asks for it first and ends at the lock screen.
          await get().bootstrap();
          return;
        }
        if (failure.code === 'other_vault') {
          // Another notebook was opened meanwhile. A note's window starts with its own or not at all.
          if (get().windowTie === 'stays') set({ notebookIsAway: true, loading: false });
          else await get().bootstrap();
          return;
        }
        set({
          ready: false,
          loading: false,
          error: failure.message,
        });
      }
    },

  resetForFlow: async (snapshotJson, opts) => {
      const tTotalStart = performance.now();
      assertFlowHarnessActive('resetForFlow');
      if (rt.flowResetInFlight) {
        throw new Error('resetForFlow is already in progress');
      }
  
      const currentClient = get().client;
      if (!currentClient) {
        throw new Error('resetForFlow requires an active mounted BrulionClient');
      }
      if (currentClient.transportKind !== 'wasm') {
        throw new Error(
          `resetForFlow requires a brulion-wasm transport (active: '${currentClient.transportKind}')`,
        );
      }
      const bridge = opts?.bridge ?? getGlobalWasmBridge();
      if (!bridge) {
        throw new Error('resetForFlow requires an initialized brulion-wasm bridge');
      }
      if (typeof bridge.importSnapshot !== 'function') {
        throw new Error('brulion-wasm bridge does not support importSnapshot');
      }
  
      const parsedHeader = parseAndValidateFlowSnapshot(snapshotJson);
      const hasClockOption = opts?.clockUtcMs !== undefined;
      if (hasClockOption) {
        validateFixedClockInputs(opts.clockUtcMs ?? null, opts.timeZone ?? null);
        if (typeof bridge.setFixedClock !== 'function') {
          throw new Error('brulion-wasm bridge does not support setFixedClock');
        }
      }
  
      rt.flowResetInFlight = true;
      const prevClock = getFixedDateMirror();
      let clockUpdated = false;
      try {
        setWasmPersistenceHarnessBypass(true);
        await cancelActiveWasmPersistenceSaves();
  
        if (hasClockOption) {
          setFlowFixedClock(opts.clockUtcMs ?? null, opts.timeZone ?? null, bridge);
          clockUpdated = true;
        }
  
        const tImportStart = performance.now();
        rt.flowResetSuppressingEvents = true;
        try {
          bridge.importSnapshot(snapshotJson);
        } catch (importErr) {
          if (clockUpdated) {
            if (prevClock) {
              setFlowFixedClock(prevClock.utcMs, prevClock.timeZone, bridge);
            } else {
              setFlowFixedClock(null, null, bridge);
            }
          }
          throw importErr;
        } finally {
          rt.flowResetSuppressingEvents = false;
        }
        const backendResetMs = performance.now() - tImportStart;
  
        if (opts?.suppressMotion !== undefined) {
          setFlowMotionSuppressed(opts.suppressMotion);
        }
  
        if (parsedHeader.language) {
          await loadLanguage(parsedHeader.language);
        }
  
        const {
          unsubscribe,
          nativeCleanup,
          windowTie: currentWindowTie,
          vaultPath: prevVaultPath,
          flowResetEpoch: prevFlowResetEpoch,
          encryptionLockRevision: prevEncryptionLockRevision,
        } = get();
  
        unsubscribe?.();
        nativeCleanup?.();
        resetScriptedAcpForFlowHarness();
  
        bootstrapGuard.invalidate();
        navGuard.invalidate();
        drawingOpenGuard.invalidate();
        calendarLoadGuard.invalidate();
        androidReminderSyncGuard.invalidate();
        canvasLoadGuard.invalidate();
        canvasSaveGuard.invalidate();
        canvasFollowGuard.invalidate();
        calendarPickGuard.invalidate();
        tasksLoadGuard.invalidate();
        searchGuard.invalidate();
        splitPaneGuard.invalidate();
        attachmentsLoadGuard.invalidate();
        aiConfigLoadGuard.invalidate();
        macrosGuard.invalidate();
        conflictsGuard.invalidate();
        extensionsGuard.invalidate();
        contributionsGuard.invalidate();
        extTimersGuard.invalidate();
        agentsListOrder.begin().take();
  
        rt.lockOrder.asked += 1;
        Object.assign(rt.lockOrder, {
          status: rt.lockOrder.asked,
          keys: rt.lockOrder.asked,
          unlocked: rt.lockOrder.asked,
          opened: rt.lockOrder.asked,
        });
        rt.textLocks.notes.clear();
        rt.textLocks.every = rt.lockOrder.asked;
  
        rt.luauFollowed = { key: '', ran: false };
        rt.docsVaultTransitionInFlight = false;
        cleanupActiveAcpThreadStream();
        resetCoreRefreshCoordination();
        clearAllToastTimers();
        cancelScrollToFragment();
        rt.recentToastSignatures.clear();
        if (prevVaultPath) {
          forgetCaptureDrafts(prevVaultPath);
        }
        if (parsedHeader.vaultPath && parsedHeader.vaultPath !== prevVaultPath) {
          forgetCaptureDrafts(parsedHeader.vaultPath);
        }
        forgetSecretSessionDrafts();
        clearAllSessionDrafts();
        keepQuitDraftsAgain();
        useUnsavedSources.getState().answer(true);
        getActiveVaultAssetUrls()?.clear();
        rt.suspendedDrawingBoard = null;
        rt.encryptedTextUsedAt = null;
        rt.listsBehindLock = null;
        rt.isJournalBehindLock = false;
        rt.refusedByLock.clear();
        rt.answeredThreadIds.clear();
        rt.deletedHere.clear();
        rt.unreadAppLockToast = '';
        rt.lastNavigateEvent = { count: 0, target: '' };
  
        clearFlowTransientLocalStorage();
        syncBorderlessSheetAttribute(true);
        applyUiZoom(1);
  
        set({
          ...INITIAL_DATA_STATE,
          windowTie: currentWindowTie,
          client: currentClient,
          borderlessSheet: true,
          restrictedMode: false,
          uiZoom: 1,
          flowResetEpoch: prevFlowResetEpoch + 1,
          encryptionLockRevision: prevEncryptionLockRevision + 1,
        });
  
        resetJsErrorLog();
        resetQaCoverage();
  
        await get().bootstrap(currentClient);
        await loadLanguage(get().language);
  
        const settled = get();
        if (settled.error) {
          throw new Error(`resetForFlow bootstrap failed: ${settled.error}`);
        }
        return {
          ok: true,
          vaultPath: settled.vaultPath,
          language: settled.language,
          dark: settled.dark,
          backendResetMs,
          totalResetMs: performance.now() - tTotalStart,
        };
      } finally {
        rt.flowResetInFlight = false;
      }
    },

  dispose: () => {
      const { unsubscribe, nativeCleanup, client } = get();
      bootstrapGuard.invalidate();
      aiConfigLoadGuard.invalidate();
      macrosGuard.invalidate();
      conflictsGuard.invalidate();
      extensionsGuard.invalidate();
      contributionsGuard.invalidate();
      extTimersGuard.invalidate();
      rt.luauFollowed = { key: '', ran: false };
      rt.docsVaultTransitionInFlight = false;
      cleanupActiveAcpThreadStream();
      resetCoreRefreshCoordination();
      clearAllToastTimers();
      cancelScrollToFragment();
      rt.recentToastSignatures.clear();
      clearAllSessionDrafts();
      keepQuitDraftsAgain();
      rt.suspendedDrawingBoard = null;
      rt.encryptedTextUsedAt = null;
      unsubscribe?.();
      nativeCleanup?.();
      client?.dispose();
      const borderlessSheet = readPersistedBorderlessSheet();
      syncBorderlessSheetAttribute(borderlessSheet);
      set({ ...INITIAL_DATA_STATE, borderlessSheet });
    },

  refreshCoreData: () => {
      if (!get().client) return Promise.resolve();
      const epoch = coreRefreshGuard.watch();
  
      if (rt.coreRefreshInFlight) {
        rt.coreRefreshQueued = true;
        if (!rt.coreRefreshQueuedPromise) {
          rt.coreRefreshQueuedPromise = new Promise<void>((resolve) => {
            rt.coreRefreshQueuedResolve = resolve;
          });
        }
        return rt.coreRefreshQueuedPromise;
      }
  
      const executePass = async (): Promise<void> => {
        if (!epoch.isCurrent()) return;
        const {
          client,
          vaultPath: expectedVaultPath,
          taskFilter,
          taskListParams,
          activePageId,
          activeDestination,
          calendarRange,
        } = get();
        if (!client) return;
        const effectiveTaskParams: TasksListParams = {
          ...taskListParams,
          filter: taskFilter,
        };
        // (Nothing that was read before a lock is shown after it: the unlock reads it again.)
        const isOver = () =>
          !epoch.isCurrent() || get().vaultPath !== expectedVaultPath || get().lockStatus.locked;
        const shouldFetchGraph = activeDestination === 'graph' || get().inspectorTab === 'graph';
        const coreEditorTicket = editorMutationGuard.watch();
        const coreDerivedTicket = derivedRefreshGuard.watch();
        const agentsTicket = agentsListOrder.begin();
        const journalReadOn = localTodayIso();
        const [tree, journal, tasksRes, tagsRes, graphRes, tabsRes, notificationsRes, agentsRes] =
          await Promise.all([
            client.call('tree.list', {}),
            client.call('journal.list', {}),
            client.call('tasks.list', effectiveTaskParams),
            client.call('tags.list', {}),
            shouldFetchGraph ? client.call('graph.data', {}) : Promise.resolve(null),
            client.call('tabs.state', {}),
            client.call('notifications.list', {}).catch(orNull('notifications.list')),
            client.call('agents.list', {}).catch(orNull('agents.list')),
          ]);
        if (isOver()) return;
  
        const todayIso = journal.days.find((d) => d.isToday)?.date ?? journal.todaySummary.date;
        const fallbackRange =
          (todayIso ? monthRangeForIsoDate(todayIso) : null) ??
          monthRangeForIsoDate(get().calendarToday) ??
          currentMonthRange();
        const calQuery = calendarRange ?? {
          start: fallbackRange.start,
          end: fallbackRange.end,
          view: 'month' as CalendarViewMode,
        };
  
        const [calRes, dayCtxRes] = await Promise.all([
          client
            .call('calendar.range', {
              start: calQuery.start,
              end: calQuery.end,
              view: calQuery.view,
            })
            .catch(orNull('calendar.range')),
          client.call('journal.dayContext', todayIso ? { date: todayIso } : {}).catch(orNull('journal.dayContext')),
        ]);
        if (isOver()) return;
  
        const editorMutatedDuringCore =
          !coreEditorTicket.isCurrent() || rt.inFlightEditorCommands.length > 0;
        const derivedStaleDuringCore = !coreDerivedTicket.isCurrent();
        const agentsListIsNewest = agentsRes !== null && agentsTicket.take();
  
        set((state) => ({
          ...nextWidgetRevisionPatch(state),
          ...(!derivedStaleDuringCore
            ? {
                tree,
                taskSections: tasksRes.sections,
                taskCounts: tasksRes.counts,
                taskAvailableTags: tasksRes.availableTags ?? state.taskAvailableTags,
                taskAvailablePages: tasksRes.availablePages ?? state.taskAvailablePages,
                tags: tagsRes.tags,
                ...(dayCtxRes ? { journalDayContext: dayCtxRes } : {}),
              }
            : {}),
          ...(!editorMutatedDuringCore
            ? {
                journalDays: journal.days,
                journalReadOn,
                totalDaysWithNotes: journal.totalDaysWithNotes,
              }
            : {}),
          todaySummary: journal.todaySummary,
          upcomingReminder: normalizeUpcomingReminderCountdown(journal.todaySummary.nextAlarm),
          ...(graphRes ? { graph: graphRes } : {}),
          tabs: tabsRes.tabs,
          activeTabId: tabsRes.activeTabId,
          ...(notificationsRes
            ? {
                notifications: notificationsRes.items,
                notificationsUnreadCount: notificationsRes.unreadCount,
              }
            : {}),
          ...(calRes
            ? {
                calendarItems: calRes.items,
                calendarToday: calRes.today,
                calendarRange: state.calendarRange ?? calQuery,
              }
            : {}),
          ...(agentsRes && agentsListIsNewest
            ? (() => {
                const streamingId = state.activeAiStream?.threadId ?? null;
                const streamingThread = streamingId
                  ? state.agentThreads.find((th) => th.id === streamingId) ?? null
                  : null;
                const nextThreads = streamingThread
                  ? [
                      streamingThread,
                      ...agentsRes.threads.filter((th) => th.id !== streamingThread.id),
                    ]
                  : agentsRes.threads;
                return {
                  agentThreads: withAnsweredThreads(state.agentThreads, nextThreads),
                  agentDevices: agentsRes.devices,
                  waitingAgentsCount: agentsRes.waitingCount,
                  runningAgentsCount: Math.max(
                    agentsRes.runningCount,
                    streamingThread ? 1 : 0,
                  ),
                };
              })()
            : {}),
        }));
        if (
          get().activeDestination === 'page' &&
          activeDestination === 'page' &&
          activePageId &&
          get().activePageId === activePageId
        ) {
          const pageReadEditorTicket = editorMutationGuard.watch();
          const pageReadDerivedTicket = derivedRefreshGuard.watch();
          const lockAsked = askLock();
          try {
            const [page, backlinks, outline, richBlocks, statsRes, encStatus, commentsRes] =
              await Promise.all([
                client.call('page.read', { pageId: activePageId }),
                client.call('page.backlinks', { pageId: activePageId }),
                client.call('page.outline', { pageId: activePageId }),
                client.call('page.richBlocks', { pageId: activePageId }).catch(orNull('page.richBlocks')),
                client.call('stats.summary', { pageId: activePageId }).catch(orNull('stats.summary')),
                client.call('encryption.status', { pageId: activePageId }).catch(orNull('encryption.status')),
                client.call('comments.list', { pageId: activePageId }).catch(orNull('comments.list')),
              ]);
            if (isOver()) return;
            if (get().activeDestination !== 'page' || get().activePageId !== activePageId) return;
            const lockedMeanwhile = withoutLockedText(get(), page, lockAsked) !== page;
            const editorMutatedDuringPageRead =
              !pageReadEditorTicket.isCurrent() ||
              rt.inFlightEditorCommands.length > 0 ||
              unlockedSince(get().activePage, page, lockAsked) ||
              lockedMeanwhile;
            const derivedStaleDuringPageRead = !pageReadDerivedTicket.isCurrent();
            set((state) => ({
              ...(!editorMutatedDuringPageRead ? { activePage: page } : {}),
              ...(!editorMutatedDuringPageRead && !derivedStaleDuringPageRead
                ? {
                    activePageBacklinks: backlinks,
                    activePageOutline: outline.items,
                    activePageRichBlocks: richBlocks,
                    activePageStats: statsRes ? (statsRes.page ?? null) : state.activePageStats,
                    vaultStats: statsRes?.vault ?? state.vaultStats,
                  }
                : {}),
              // (A lock asks for it again: these passages were read before it.)
              ...(lockedSince(activePageId, lockAsked) ? {} : { activePageEncryption: encStatus }),
              ...(lockedMeanwhile ? {} : { activePageComments: commentsRes }),
              lockStatus: answeredLock(state, lockAsked, encStatus),
            }));
          } catch (err) {
    logSwallowedError('vaultSlice.refreshCoreData: Page may have been deleted; keep current state safe', err);
  }
        }
        const currentSplitId = get().splitPageId;
        if (currentSplitId) {
          const splitReadEditorTicket = editorMutationGuard.watch();
          const splitLockAsked = askLock();
          try {
            const splitPage = await client.call('page.read', { pageId: currentSplitId });
            if (isOver()) return;
            const editorMutatedDuringSplitRead =
              !splitReadEditorTicket.isCurrent() ||
              rt.inFlightEditorCommands.length > 0 ||
              unlockedSince(get().splitPage, splitPage, splitLockAsked) ||
              withoutLockedText(get(), splitPage, splitLockAsked) !== splitPage;
            if (!editorMutatedDuringSplitRead && get().splitPageId === currentSplitId) {
              set({ splitPage });
            }
          } catch (err) {
            // (A locked shell reads no page: that one is there after the unlock.)
            if (
              epoch.isCurrent() &&
              get().splitPageId === currentSplitId &&
              normalizeRpcError(err).code !== 'locked'
            ) {
              set({ splitPageId: null, splitPage: null });
            }
          }
        }
        if (epoch.isCurrent() && isAndroidTauri(get().platform) && !get().isDocsVault) {
          await syncAndroidRemindersFromBackend(
            client,
            get().platform,
            get().settings,
            () => get().isDocsVault,
          );
        }
      };
  
      const runLoop = async (): Promise<void> => {
        // A pass that fails (a locked shell refuses it) ends neither the passes that wait behind it
        // nor the loop's own end: left "in flight", it would make every later refresh wait for good.
        const errors: unknown[] = [];
        const pass = async (): Promise<void> => {
          try {
            await executePass();
          } catch (err) {
            // (The notebook it was about is not open any more: that is read anew by whoever opened
            // another one.)
            if (normalizeRpcError(err).code !== 'other_vault') errors.push(err);
          }
        };
        await pass();
        while (rt.coreRefreshQueued && epoch.isCurrent()) {
          rt.coreRefreshQueued = false;
          const resolveQueued = rt.coreRefreshQueuedResolve;
          rt.coreRefreshQueuedPromise = null;
          rt.coreRefreshQueuedResolve = null;
          await pass();
          resolveQueued?.();
        }
        if (epoch.isCurrent()) {
          rt.coreRefreshInFlight = null;
        }
        if (errors.length > 0) throw errors[0];
      };
  
      const loopPromise = runLoop();
      rt.coreRefreshInFlight = loopPromise;
      return loopPromise;
    },

  openVault: async (path) => {
      const { client, vaultPath: openPath } = get();
      // (The same one opened again keeps its keys.)
      const isLost = path.replace(/[\\/]+$/, '') === openPath ? () => false : undefined;
      if (!client || !(await leaveNotebook(isLost))) return false;
      const needsFullHydration = get().settings === null;
      const status = await client.call('vault.open', { path });
      const dayTicket = calendarPickGuard.begin();
      const prevVaultPath = get().vaultPath;
      set({
        ...createVaultScopedResetState(status.path),
        vaultPath: status.path,
        vaultName: status.name,
        recentVaults: status.recentVaults,
        isDocsVault: Boolean(status.isDocsVault),
        previousVaultPath: status.previousVaultPath ?? null,
        vaultSwitcherOpen: false,
        mobileDrawerOpen: false,
      });
      reloadListsOfReopenedVault(prevVaultPath, get);
      if (needsFullHydration) {
        await get().bootstrap(client);
      } else {
        const isRead = await readOpenedNotebook(client, get, set, dayTicket);
        if (isRead && get().activeDestination === 'page') {
          await get().navigate({ destination: 'journal' });
        }
      }
      return true;
    },

  createVault: async (name, path) => {
      const { client } = get();
      if (!client || !(await leaveNotebook())) return false;
      const needsFullHydration = get().settings === null;
      const status = await client.call('vault.create', { name, path });
      const dayTicket = calendarPickGuard.begin();
      set({
        ...createVaultScopedResetState(status.path),
        vaultPath: status.path,
        vaultName: status.name,
        recentVaults: status.recentVaults,
        isDocsVault: false,
        previousVaultPath: null,
        vaultSwitcherOpen: false,
        mobileDrawerOpen: false,
      });
      if (needsFullHydration) {
        await get().bootstrap(client);
      } else {
        if (await readOpenedNotebook(client, get, set, dayTicket)) {
          await get().navigate({ destination: 'journal' });
        } else {
          rt.isJournalBehindLock = true;
        }
      }
      return true;
    },

  deleteVault: async (path, deleteFiles = false) => {
      const { client } = get();
      // (With its files its drafts are deleted, which was asked for. Taken off the list alone, it is
      // left as for another notebook.)
      const isLost = deleteFiles ? () => false : undefined;
      if (!client || (path === get().vaultPath && !(await leaveNotebook(isLost)))) return null;
      const needsFullHydration = get().settings === null;
      const prevActive = get().vaultPath;
      const res = await client.call('vault.delete', { path, deleteFiles });
      if (deleteFiles) forgetNotebookSessionDrafts(res.deletedPath);
      const status = res.status;
      if (!status.open || !status.path) {
        set({
          ...createVaultScopedResetState(''),
          vaultPath: '',
          vaultName: 'Brulion',
          recentVaults: status.recentVaults,
          isDocsVault: false,
          previousVaultPath: null,
          vaultSwitcherOpen: true,
        });
        return res;
      }
  
      const activeChanged = status.path !== prevActive;
      set({
        ...(activeChanged ? createVaultScopedResetState(status.path) : {}),
        vaultPath: status.path,
        vaultName: status.name,
        recentVaults: status.recentVaults,
        isDocsVault: Boolean(status.isDocsVault),
        previousVaultPath: status.previousVaultPath ?? null,
      });
      if (activeChanged) {
        const dayTicket = calendarPickGuard.begin();
        if (needsFullHydration) {
          await get().bootstrap(client);
        } else {
          const isRead = await readOpenedNotebook(client, get, set, dayTicket);
          if (isRead && get().activeDestination === 'page') {
            await get().navigate({ destination: 'journal' });
          }
        }
      }
      return res;
    },

  openDocsVault: async (options) => {
      const { client } = get();
      if (!client || !(await leaveNotebook())) return;
      const needsFullHydration = get().settings === null;
      const wasInDocs = get().isDocsVault;
      const enteringDocs = !wasInDocs || !options?.toggle;
      if (enteringDocs) {
        rt.docsVaultTransitionInFlight = true;
      }
      androidReminderSyncGuard.invalidate();
      try {
        const res = await client.call('vault.openDocs', {
          toggle: Boolean(options?.toggle),
          language: options?.language,
        });
        const status = res.status;
        if (!status.open || !status.path) {
          resetCoreRefreshCoordination();
          set({
            ...createVaultScopedResetState(''),
            vaultPath: '',
            vaultName: 'Brulion',
            recentVaults: status.recentVaults,
            isDocsVault: false,
            previousVaultPath: null,
            vaultSwitcherOpen: true,
            mobileDrawerOpen: false,
            paletteOpen: false,
          });
          rt.docsVaultTransitionInFlight = false;
          return;
        }
  
        resetCoreRefreshCoordination();
        const dayTicket = calendarPickGuard.begin();
        const prevVaultPath = get().vaultPath;
        set({
          ...createVaultScopedResetState(status.path),
          vaultPath: status.path,
          vaultName: status.name,
          recentVaults: status.recentVaults,
          isDocsVault: res.isDocsVault,
          previousVaultPath: res.previousVaultPath ?? null,
          vaultSwitcherOpen: false,
          mobileDrawerOpen: false,
          paletteOpen: false,
        });
        reloadListsOfReopenedVault(prevVaultPath, get);
        rt.docsVaultTransitionInFlight = false;
  
        let isRead = true;
        if (needsFullHydration) {
          await get().bootstrap(client);
        } else {
          isRead = await readOpenedNotebook(client, get, set, dayTicket);
        }
  
        if (res.isDocsVault && res.welcomePageId) {
          await get().openPage(res.welcomePageId);
        } else if (!isRead) {
          rt.isJournalBehindLock = true;
        } else if (!res.isDocsVault) {
          await get().navigate({ destination: 'journal' });
        }
  
        if (!options?.silent) {
          const lang = get().language;
          if (res.isDocsVault && !wasInDocs) {
            get().pushToast({
              id: `docs-open-${Date.now()}`,
              message: translate(lang, 'docsOpenedToast'),
              tone: 'neutral',
            });
          } else if (!res.isDocsVault && wasInDocs) {
            get().pushToast({
              id: `docs-return-${Date.now()}`,
              message: translate(lang, 'docsReturnedToast'),
              tone: 'success',
            });
          }
        }
      } catch (err) {
        get().pushToast({
          id: `docs-error-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      } finally {
        rt.docsVaultTransitionInFlight = false;
      }
    },

  toggleDocsVault: async () => {
      await get().openDocsVault({ toggle: true });
    },

  refreshRecentVaults: async () => {
      const { client } = get();
      if (!client) return;
      try {
        const status = await client.call('vault.status', {});
        set({ recentVaults: status.recentVaults });
      } catch (err) {
    logSwallowedError('vaultSlice.refreshRecentVaults: non-fatal', err);
  }
    },

  openOrCreateVault: async (rawPath, options) => {
      const trimmed = rawPath.trim();
      if (!trimmed) {
        throw new Error('Vault path is required');
      }
      const { client, pendingNotebookStyle } = get();
      if (!client) {
        throw new Error('Client is not ready');
      }
      let created = false;
      try {
        if (!(await get().openVault(trimmed))) return;
      } catch {
        const segments = trimmed.replace(/[\\/]+$/g, '').split(/[\\/]/).filter(Boolean);
        const fallbackName = segments[segments.length - 1] || 'Brulion';
        await get().createVault(options?.name?.trim() || fallbackName, trimmed);
        created = true;
      }
      if (options?.applyPendingStyle || created) {
        try {
          await client.call('vault.setConfig', {
            journalMode: pendingNotebookStyle,
            pageMode: pendingNotebookStyle,
          });
        } catch (err) {
    logSwallowedError('vaultSlice.openOrCreateVault: non-fatal if read-only or unavailable', err);
  }
      }
      await get().refreshCoreData();
    },
});
