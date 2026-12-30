import { translate, translatePlural } from '@/i18n';
import {
  appCheckUpdate,
  appDismissUpdate,
  type AppUpdateStatusDto,
  desktopGetSettings,
  desktopSaveSettings,
  ioListCapabilities,
  ipcGetStatus,
  ipcSetEnabled,
  isDesktopTauri,
  normalizeRpcError,
  type ThemeMode,
} from '@/rpc';
import {
  applyEditorSettingsToDom,
  applyThemeCssVars,
  applyUiZoom,
  clampUiZoom,
  readUiZoom,
  systemPrefersDark,
  UI_ZOOM_STORAGE_KEY,
} from '@/styles/theme';
import {
  BORDERLESS_SHEET_STORAGE_KEY,
  logSwallowedError,
  orNull,
  orVoid,
  RESTRICTED_MODE_STORAGE_KEY,
  syncAndroidRemindersFromBackend,
  syncBorderlessSheetAttribute,
} from './shared';
import type { AppState, SliceCreator } from './types';
import { refreshLocalizedData } from './vaultHelpers';

export const createSettingsSlice: SliceCreator<Pick<
  AppState,
  'openSettingsSection' | 'clearPreferredSettingsSection' | 'setSettingsMobileSection' | 'setSettingsSearchOpen' | 'loadBackups' | 'createBackup' | 'saveBackupsConfig' | 'deleteBackup' | 'restoreBackupFromFile' | 'runScheduledBackup' | 'loadIoFormats' | 'loadIoCapabilities' | 'previewExportPlan' | 'setAppearance' | 'resetLook' | 'loadUiLayout' | 'updateUiLayout' | 'resetUiLayout' | 'loadHotkeys' | 'setHotkey' | 'resetAllHotkeys' | 'setBorderlessSheet' | 'restoreUiZoom' | 'setUiZoom' | 'updateSettings' | 'analyzeCsvMemory' | 'importMemoryFiles' | 'exportSinglePage' | 'setRestrictedMode' | 'loadThemePages' | 'applyThemePage' | 'setThemePagesModalOpen' | 'loadDesktopSettings' | 'saveDesktopSettings' | 'loadIpcStatus' | 'setIpcEnabled' | 'checkForUpdates' | 'dismissUpdateLater' | 'skipUpdateVersion' | 'unskipUpdateVersion'
>> = (set, get) => ({
  openSettingsSection: async (section) => {
      set({
        preferredSettingsSection: section,
        settingsMobileSection: section,
        settingsSearchOpen: false,
      });
      await get().navigate({ destination: 'settings' });
    },

  clearPreferredSettingsSection: () => set({ preferredSettingsSection: null }),

  setSettingsMobileSection: (section) => set({ settingsMobileSection: section }),

  setSettingsSearchOpen: (open) => set({ settingsSearchOpen: open }),

  loadBackups: async () => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('backups.list', {});
      set({ backupsInfo: res });
    },

  createBackup: async () => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('backups.create', {});
      const list = await client.call('backups.list', {});
      set({ backupsInfo: list });
      if (res.message) {
        get().pushToast({
          id: `backup-${Date.now()}`,
          message: res.message,
          tone: res.created ? 'success' : 'warning',
        });
      }
    },

  saveBackupsConfig: async (patch) => {
      const { client } = get();
      if (!client) return null;
      const list = await client.call('backups.saveConfig', patch);
      set({ backupsInfo: list });
      return list;
    },

  deleteBackup: async (backupName) => {
      const { client, language } = get();
      if (!client) return null;
      const res = await client.call('backups.delete', { backupName });
      set({ backupsInfo: res.list });
      if (res.deleted) {
        get().pushToast({
          id: `backup-del-${Date.now()}`,
          message: translate(language, 'lifecycleBackupsDeletedToast', { name: backupName }),
          tone: 'neutral',
        });
      }
      return res;
    },

  restoreBackupFromFile: async (params) => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('backups.restoreFromFile', params);
      if (res.ok && !res.dryRun) {
        await Promise.all([get().refreshCoreData(), get().loadBackups()]);
      }
      return res;
    },

  runScheduledBackup: async () => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('backups.runScheduled', {});
      if (res.created) {
        await get().loadBackups();
      }
      return res;
    },

  loadIoFormats: async () => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('io.formats', {});
      set({ ioFormats: res });
    },

  loadIoCapabilities: async () => {
      const caps = await ioListCapabilities();
      set({
        ioCapabilities:
          caps.importers.length > 0 || caps.exporters.length > 0 ? caps : null,
      });
    },

  previewExportPlan: async (params) => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('io.exportPlan', params);
      set({ ioExportPlan: res });
    },

  setAppearance: async (params) => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('theme.setAppearance', params);
      const activeSurface = res.dark
        ? (res.darkSurface ?? get().darkSurface)
        : (res.lightSurface ?? get().lightSurface);
      try {
        if (params.uiFont === '') window.localStorage.removeItem('brulion.fontUi');
        if (params.readingFont === '') window.localStorage.removeItem('brulion.fontReading');
        if (params.monoFont === '') window.localStorage.removeItem('brulion.fontMono');
      } catch (err) {
    logSwallowedError('settingsSlice.setAppearance: Ignore storage restriction errors', err);
  }
      applyThemeCssVars(res.cssVars, {
        dark: res.dark,
        outlineStyle: res.outlineStyle,
        reduceMotion: res.reduceMotion,
        surface: activeSurface,
        density: res.density ?? get().density,
        interfaceScale: res.interfaceScale ?? get().interfaceScale,
        uiFont: res.uiFont ?? get().uiFont,
        readingFont: res.readingFont ?? get().readingFont,
        monoFont: res.monoFont ?? get().monoFont,
      });
      const cmdList = await client.call('commands.list', {});
      set((state) => ({
        themeCssVars: res.cssVars,
        dark: res.dark,
        themeMode: res.themeMode ?? state.themeMode,
        newLook: res.newLook,
        accent: res.accent,
        customAccent: res.customAccent ?? state.customAccent,
        lightSurface: res.lightSurface ?? state.lightSurface,
        darkSurface: res.darkSurface ?? state.darkSurface,
        interfaceScale: res.interfaceScale ?? state.interfaceScale,
        density: res.density ?? state.density,
        uiFont: res.uiFont ?? state.uiFont,
        readingFont: res.readingFont ?? state.readingFont,
        monoFont: res.monoFont ?? state.monoFont,
        outlineStyle: res.outlineStyle,
        reduceMotion: res.reduceMotion,
        commands: cmdList.commands,
        settings: state.settings
          ? {
              ...state.settings,
              dark: res.dark,
              themeMode: res.themeMode ?? state.settings.themeMode,
              newLook: res.newLook,
              accent: res.accent,
              customAccent: res.customAccent ?? state.settings.customAccent,
              lightSurface: res.lightSurface ?? state.settings.lightSurface,
              darkSurface: res.darkSurface ?? state.settings.darkSurface,
              interfaceScale: res.interfaceScale ?? state.settings.interfaceScale,
              density: res.density ?? state.settings.density,
              uiFont: res.uiFont ?? state.settings.uiFont,
              readingFont: res.readingFont ?? state.settings.readingFont,
              monoFont: res.monoFont ?? state.settings.monoFont,
              outlineStyle: res.outlineStyle,
              reduceMotion: res.reduceMotion,
            }
          : state.settings,
      }));
      const { activeDestination, activePageId } = get();
      if (activeDestination === 'page' && activePageId) {
        void get().loadPageRichBlocks(activePageId);
      }
    },

  resetLook: async () => {
      const { client } = get();
      if (!client) return;
      let res = await client.call('theme.resetLook', {});
      const resetMode: ThemeMode = res.themeMode ?? 'system';
      if (resetMode === 'system') {
        const osDark = systemPrefersDark();
        if (osDark !== null && osDark !== res.dark) {
          res = await client.call('theme.setAppearance', { themeMode: 'system', dark: osDark });
        }
      }
      try {
        window.localStorage.removeItem('brulion.fontUi');
        window.localStorage.removeItem('brulion.fontReading');
        window.localStorage.removeItem('brulion.fontMono');
        window.localStorage.removeItem(UI_ZOOM_STORAGE_KEY);
      } catch (err) {
    logSwallowedError('settingsSlice.resetLook: Ignore storage restriction errors', err);
  }
      applyThemeCssVars(res.cssVars, {
        dark: res.dark,
        outlineStyle: res.outlineStyle,
        reduceMotion: res.reduceMotion,
        surface: res.dark ? (res.darkSurface ?? 'nocny2') : (res.lightSurface ?? 'papier2'),
        density: res.density ?? 'comfortable',
        interfaceScale: res.interfaceScale ?? 100,
        uiFont: '',
        readingFont: '',
        monoFont: '',
      });
      applyUiZoom(1);
      set({ uiZoom: 1 }); // with the page: the slider can be moved while the commands are awaited
      const cmdList = await client.call('commands.list', {});
      set((state) => ({
        themeCssVars: res.cssVars,
        dark: res.dark,
        themeMode: res.themeMode ?? 'system',
        newLook: res.newLook,
        accent: res.accent,
        customAccent: res.customAccent ?? '',
        lightSurface: res.lightSurface ?? 'papier2',
        darkSurface: res.darkSurface ?? 'nocny2',
        interfaceScale: res.interfaceScale ?? 100,
        density: res.density ?? 'comfortable',
        uiFont: '',
        readingFont: '',
        monoFont: '',
        outlineStyle: res.outlineStyle,
        reduceMotion: res.reduceMotion,
        commands: cmdList.commands,
        settings: state.settings
          ? {
              ...state.settings,
              dark: res.dark,
              themeMode: res.themeMode ?? 'system',
              newLook: res.newLook,
              accent: res.accent,
              customAccent: '',
              lightSurface: res.lightSurface ?? 'papier2',
              darkSurface: res.darkSurface ?? 'nocny2',
              interfaceScale: 100,
              density: 'comfortable',
              uiFont: '',
              readingFont: '',
              monoFont: '',
              outlineStyle: res.outlineStyle,
              reduceMotion: res.reduceMotion,
            }
          : state.settings,
      }));
    },

  loadUiLayout: async () => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('layout.get', {});
      set({ uiLayout: res, sidebarOpen: !res.sidebarHidden });
      return res;
    },

  updateUiLayout: async (patch) => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('layout.set', patch);
      set((state) => ({
        uiLayout: res,
        sidebarOpen: patch.sidebarHidden !== undefined ? !res.sidebarHidden : state.sidebarOpen,
      }));
      return res;
    },

  resetUiLayout: async () => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('layout.reset', {});
      set({ uiLayout: res, sidebarOpen: !res.sidebarHidden });
      return res;
    },

  loadHotkeys: async () => {
      const { client } = get();
      if (!client) return [];
      const res = await client.call('hotkeys.list', {});
      set({ hotkeys: res.bindings });
      return res.bindings;
    },

  setHotkey: async (commandId, keys) => {
      const { client } = get();
      if (!client) return [];
      const res = await client.call('hotkeys.set', {
        commandId,
        keys: keys ?? undefined,
      });
      set({ hotkeys: res.bindings });
      if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent('brulion-hotkeys-changed'));
      }
      return res.bindings;
    },

  resetAllHotkeys: async () => {
      const { client } = get();
      if (!client) return [];
      const res = await client.call('hotkeys.resetAll', {});
      set({ hotkeys: res.bindings });
      if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent('brulion-hotkeys-changed'));
      }
      return res.bindings;
    },

  setBorderlessSheet: (enabled) => {
      try {
        if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
          window.localStorage.setItem(BORDERLESS_SHEET_STORAGE_KEY, enabled ? 'true' : 'false');
        }
      } catch (err) {
    logSwallowedError('settingsSlice.setBorderlessSheet: Ignore storage quota or private-mode restrictions', err);
  }
      syncBorderlessSheetAttribute(enabled);
      set({ borderlessSheet: enabled });
    },

  restoreUiZoom: () => {
      const uiZoom = readUiZoom();
      applyUiZoom(uiZoom);
      set({ uiZoom });
    },

  setUiZoom: (zoom) => {
      const uiZoom = clampUiZoom(zoom);
      try {
        window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, String(uiZoom));
      } catch (err) {
        console.warn('zoom: not stored, it holds until the next start', err);
      }
      applyUiZoom(uiZoom);
      set({ uiZoom });
    },

  updateSettings: async (patch) => {
      const { client, isDocsVault } = get();
      if (!client) return;
      const prevLang = get().language;
      const prevRemindersEnabled = get().settings?.remindersEnabled;
      const next = await client.call('settings.set', { patch });
      if (typeof document !== 'undefined') {
        document.documentElement.lang = next.language;
      }
      applyEditorSettingsToDom(next);
      const cmdList = await client.call('commands.list', {});
      const widgetRelevantChanged =
        !isDocsVault &&
        (next.language !== prevLang ||
          (prevRemindersEnabled !== undefined && next.remindersEnabled !== prevRemindersEnabled) ||
          patch.remindersEnabled !== undefined);
      const prevVimEnabled = get().vimModeEnabled;
      const nextVimEnabled =
        typeof next.vimMode === 'boolean' ? next.vimMode : prevVimEnabled;
      const vimChanged = prevVimEnabled !== nextVimEnabled;
      set((state) => ({
        ...(widgetRelevantChanged ? { widgetRevision: state.widgetRevision + 1 } : {}),
        settings: next,
        vimModeEnabled: nextVimEnabled,
        ...(vimChanged
          ? {
              vimMode: 'normal',
              vimStatusText: 'NORMAL',
              vimCommandBuffer: '',
              vimMessage: null,
            }
          : {}),
        language: next.language,
        dark: next.dark,
        themeMode: next.themeMode ?? 'system',
        newLook: next.newLook,
        accent: next.accent,
        customAccent: next.customAccent ?? '',
        lightSurface: next.lightSurface ?? 'papier2',
        darkSurface: next.darkSurface ?? 'nocny2',
        interfaceScale: next.interfaceScale ?? 100,
        density: next.density ?? 'comfortable',
        uiFont: next.uiFont ?? '',
        readingFont: next.readingFont ?? '',
        monoFont: next.monoFont ?? '',
        outlineStyle: next.outlineStyle,
        reduceMotion: next.reduceMotion,
        commands: cmdList.commands,
        recentCommandIds: cmdList.recentIds,
      }));
      const languageChanged = next.language !== prevLang;
      if (isDocsVault && languageChanged) {
        await get().openDocsVault({ language: next.language, silent: true });
      } else if (languageChanged) {
        await refreshLocalizedData(client, get, set);
      }
      if (languageChanged && isDesktopTauri(get().platform)) {
        void desktopSaveSettings({ trayLanguage: next.language })
          .then((cfg) => set({ desktopSettings: cfg }))
          .catch(orVoid('desktopSaveSettings'));
      }
      // What the phone's own scheduler and notifications apply: told at once, with the schedule.
      if (
        patch.remindersEnabled !== undefined ||
        patch.alarmRingMinutes !== undefined ||
        patch.snoozeMinutes !== undefined ||
        patch.notifyMissed !== undefined ||
        patch.reminderSound !== undefined ||
        patch.alarmSound !== undefined
      ) {
        void syncAndroidRemindersFromBackend(
          client,
          get().platform,
          next,
          () => get().isDocsVault,
        );
      }
    },

  analyzeCsvMemory: async (params) => {
      const { client } = get();
      if (!client) return null;
      return client.call('io.analyzeCsv', params);
    },

  importMemoryFiles: async (params) => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('io.importFiles', params);
      if (!res.dryRun && (res.importedPages > 0 || res.importedAssets > 0)) {
        await get().refreshCoreData();
      }
      return res;
    },

  exportSinglePage: async (params) => {
      const { client } = get();
      if (!client) return null;
      return client.call('io.exportPage', params);
    },

  setRestrictedMode: (enabled) => {
      try {
        if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
          window.localStorage.setItem(RESTRICTED_MODE_STORAGE_KEY, enabled ? 'true' : 'false');
        }
      } catch (err) {
    logSwallowedError('settingsSlice.setRestrictedMode: Ignore storage quota or private-mode restrictions', err);
  }
      set({ restrictedMode: enabled });
      get().followLuauExtensions();
    },

  loadThemePages: async () => {
      const { client } = get();
      if (!client) return;
      try {
        const res = await client.call('themes.list', {});
        set({ themePages: res.pages, activeThemePath: res.activeThemePath ?? null });
      } catch {
        set({ themePages: [] });
      }
    },

  applyThemePage: async (themePath) => {
      const { client, dark, outlineStyle, reduceMotion, language } = get();
      if (!client) return;
      const res = await client.call('themes.apply', themePath ? { themePath } : {});
      applyThemeCssVars(res.cssVariables, { dark, outlineStyle, reduceMotion });
      set({
        themeCssVars: res.cssVariables,
        activeThemePath: res.activeThemePath ?? null,
      });
      get().pushToast({
        id: `theme-apply-${Date.now()}`,
        message: res.activeThemePath
          ? translatePlural(language, 'themePagesAppliedToast', res.appliedTokens)
          : translate(language, 'themePagesResetToast'),
        tone: 'success',
      });
    },

  setThemePagesModalOpen: (open) => {
      set((s) => ({
        themePagesModalOpen: open,
        paletteOpen: open ? false : s.paletteOpen,
        switcherOpen: open ? false : s.switcherOpen,
        shortcutsOpen: open ? false : s.shortcutsOpen,
        conflictModalOpen: open ? false : s.conflictModalOpen,
        vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
        globalReplaceOpen: open ? false : s.globalReplaceOpen,
        notificationsOpen: open ? false : s.notificationsOpen,
        maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
        templatePickerOpen: open ? false : s.templatePickerOpen,
        appLockModalOpen: open ? false : s.appLockModalOpen,
        drawingBoardOpen: open ? false : s.drawingBoardOpen,
      }));
      if (open) {
        void get().loadThemePages();
      }
    },

  loadDesktopSettings: async () => {
      try {
        const cfg = await desktopGetSettings();
        set({ desktopSettings: cfg });
        return cfg;
      } catch {
        return null;
      }
    },

  saveDesktopSettings: async (patch) => {
      try {
        const cfg = await desktopSaveSettings(patch);
        set({ desktopSettings: cfg });
        return cfg;
      } catch {
        return null;
      }
    },

  loadIpcStatus: async () => {
      try {
        const status = await ipcGetStatus();
        set({ ipcStatus: status });
        return status;
      } catch {
        return null;
      }
    },

  setIpcEnabled: async (enabled) => {
      try {
        const status = await ipcSetEnabled(enabled);
        set((s) => ({
          ipcStatus: status,
          desktopSettings: s.desktopSettings
            ? { ...s.desktopSettings, remoteControl: status.enabled }
            : s.desktopSettings,
        }));
        return status;
      } catch (err) {
        const msg = normalizeRpcError(err).message;
        set((s) => ({
          ipcStatus: s.ipcStatus ? { ...s.ipcStatus, error: msg } : null,
        }));
        return null;
      }
    },

  checkForUpdates: async (opts) => {
      set({ checkingUpdate: true });
      try {
        const status = await appCheckUpdate();
        set({
          updateStatus: status,
          updateDismissedSession: false,
          checkingUpdate: false,
        });
        return status;
      } catch (err) {
        const msg = normalizeRpcError(err).message;
        const prev = get().updateStatus;
        const failed: AppUpdateStatusDto = {
          currentVersion: prev?.currentVersion ?? get().desktopSettings?.appVersion ?? '0.54.0',
          latestVersion: prev?.latestVersion ?? '',
          updateAvailable: false,
          releaseUrl: prev?.releaseUrl ?? 'https://github.com/janusz-bit/brulion/releases',
          dismissedVersion: prev?.dismissedVersion ?? get().desktopSettings?.dismissedUpdateVersion ?? '',
          checkedAt: new Date().toISOString(),
          error: msg,
        };
        set({ updateStatus: failed, checkingUpdate: false });
        if (!opts?.silent) {
          get().pushToast({
            id: `update-check-err-${Date.now()}`,
            message: `${translate(get().language, 'settingsSystemUpdateError')}: ${msg}`,
            tone: 'danger',
          });
        }
        return failed;
      }
    },

  dismissUpdateLater: () => set({ updateDismissedSession: true }),

  skipUpdateVersion: async (version) => {
      const prevDismissed = get().desktopSettings?.dismissedUpdateVersion ?? '';
      const cfg = await appDismissUpdate(version).catch(orNull('appDismissUpdate'));
      set((s) => ({
        desktopSettings: cfg ?? (s.desktopSettings ? { ...s.desktopSettings, dismissedUpdateVersion: version } : null),
        updateStatus: s.updateStatus ? { ...s.updateStatus, dismissedVersion: version } : s.updateStatus,
      }));
      const lang = get().language;
      get().pushToast({
        id: `update-skip-${version}`,
        message: translate(lang, 'shellUpdateSkippedToast', { version: version.startsWith('v') ? version : `v${version}` }),
        tone: 'neutral',
        actionLabel: translate(lang, 'trayTaskUndo'),
        onAction: () => {
          void (async () => {
            const restored = await appDismissUpdate(prevDismissed).catch(orNull('appDismissUpdate'));
            set((st) => ({
              desktopSettings:
                restored ??
                (st.desktopSettings ? { ...st.desktopSettings, dismissedUpdateVersion: prevDismissed } : null),
              updateStatus: st.updateStatus
                ? { ...st.updateStatus, dismissedVersion: prevDismissed }
                : st.updateStatus,
              updateDismissedSession: false,
            }));
          })();
        },
      });
    },

  unskipUpdateVersion: async () => {
      const cfg = await appDismissUpdate('').catch(orNull('appDismissUpdate'));
      set((s) => ({
        desktopSettings: cfg ?? (s.desktopSettings ? { ...s.desktopSettings, dismissedUpdateVersion: '' } : null),
        updateStatus: s.updateStatus ? { ...s.updateStatus, dismissedVersion: '' } : s.updateStatus,
        updateDismissedSession: false,
      }));
    },
});
