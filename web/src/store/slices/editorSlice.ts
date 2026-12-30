import { translate } from '@/i18n';
import { aiWritingRun, type EditorStateResult } from '@/rpc';
import { resolveExtensionPaletteId } from '@/shell/extensionShortcuts';
import { dayWithBlocks, isLockedEncryptedPage } from './securityHelpers';
import {
  editorMutationGuard,
  nextWidgetRevisionPatch,
  orNull,
  OWN_EDITOR_EVENT_TTL_MS,
  rt,
  scheduleDerivedRefresh,
} from './shared';
import type { AppState, InFlightEditorCommand, SliceCreator } from './types';
import { notebookNotRead, saveOpenEditors } from './vaultHelpers';

export const createEditorSlice: SliceCreator<Pick<
  AppState,
  'runEditorCommand' | 'captureToToday' | 'quickCapture' | 'runCommand' | 'previewReplace' | 'applyReplace' | 'undoReplace' | 'toggleVimMode' | 'feedVimKey' | 'resetVimMode' | 'loadSpellConfig' | 'setSpellConfig' | 'checkSpelling' | 'checkSpellingBatch' | 'suggestSpelling' | 'addSpellWord' | 'ignoreSpellWord' | 'loadWritingPresets' | 'runWritingAssistant' | 'openWritingDialog' | 'closeWritingDialog' | 'listBlockRefs' | 'listPageHeadings' | 'evaluateInputRule' | 'pasteHtml' | 'mutateTable' | 'exportTableCsv' | 'loadJournalDayContext'
>> = (set, get) => ({
  runEditorCommand: async (pageId, command, onSaved) => {
      const beforeState = get();
      const { client, vaultPath: expectedVaultPath } = beforeState;
      if (!client) return null;
  
      const prevPage =
        beforeState.activePage?.id === pageId
          ? beforeState.activePage
          : beforeState.splitPage?.id === pageId
            ? beforeState.splitPage
            : null;
      const prevSource = prevPage ? prevPage.content : null;
      const wasUnwritten = prevPage?.unwritten === true;
  
      editorMutationGuard.invalidate();
      const flight: InFlightEditorCommand = {
        vaultPath: expectedVaultPath ?? '',
        absorbed: false,
      };
      rt.inFlightEditorCommands.push(flight);
      let res: EditorStateResult;
      try {
        res = await client.call('editor.command', { pageId, command });
      } finally {
        const idx = rt.inFlightEditorCommands.indexOf(flight);
        if (idx >= 0) {
          rt.inFlightEditorCommands.splice(idx, 1);
        }
      }
      // Saved after the note's time was over: the answer has none of its text, and none is shown.
      if (res.locked) return res;
  
      const sourceChanged =
        command.type !== 'toggleBlockFold' &&
        (prevSource === null
          ? true
          : res.source !== prevSource || (wasUnwritten && res.source.length > 0));
      const becameWritten = wasUnwritten && sourceChanged;
  
      if (!flight.absorbed && sourceChanged && expectedVaultPath) {
        // Tauri response-first IPC ordering: the `vault.changed` event emitted by this
        // `editor.command` may arrive slightly after `invoke('rpc')` resolves. Reserve one
        // short-TTL slot so that self-emitted event does not launch a duplicate `refreshCoreData`.
        rt.pendingOwnEditorEvents.push({
          vaultPath: expectedVaultPath,
          expiresAt: Date.now() + OWN_EDITOR_EVENT_TTL_MS,
        });
      }
  
      editorMutationGuard.invalidate();
      set((state) => ({
        ...(sourceChanged ? nextWidgetRevisionPatch(state) : {}),
        activePage:
          state.activePage?.id === pageId && !isLockedEncryptedPage(state.activePage)
            ? {
                ...state.activePage,
                mode: res.mode,
                blocks: res.blocks,
                content: res.source,
                ...(becameWritten ? { unwritten: undefined } : {}),
              }
            : state.activePage,
        splitPage:
          state.splitPage?.id === pageId && !isLockedEncryptedPage(state.splitPage)
            ? {
                ...state.splitPage,
                mode: res.mode,
                blocks: res.blocks,
                content: res.source,
                ...(becameWritten ? { unwritten: undefined } : {}),
              }
            : state.splitPage,
        journalDays: state.journalDays.map((day) =>
          day.pageId === pageId ? dayWithBlocks(day, res.blocks) : day,
        ),
      }));
      onSaved?.(res);
  
      if (!sourceChanged) {
        return res;
      }
  
      // Coalesce/debounce derived index refreshes (`tree`, `tasks`, `tags`, outline/backlinks/stats)
      // WITHOUT re-fetching `page.read` or `journal.list` so rapid typing/Enter bursts issue one
      // derived refresh pass and never block `editor.command` or replace unchanged `tree`/`tags` refs.
      scheduleDerivedRefresh(client, expectedVaultPath ?? '', pageId, get, set);
      return res;
    },

  captureToToday: async (text) => {
      const { client, journalDays } = get();
      const trimmed = text.trim();
      if (!client || trimmed.length === 0) return;
      const today = journalDays.find((d) => d.isToday) ?? journalDays[0];
      if (!today) return;
      await client.call('editor.command', {
        pageId: today.pageId,
        command: { type: 'appendBlock', text: trimmed },
      });
      // The text is in the note: a caller that hears of a failure keeps it for another try.
      await get()
        .refreshCoreData()
        .catch((err: unknown) => notebookNotRead('a text for today', err));
    },

  quickCapture: async (text) => {
      const { client } = get();
      const trimmed = text.trim();
      if (!client || trimmed.length === 0) return null;
      const captured = await client.call('journal.capture', { text: trimmed });
      // (Saved: another try would write it twice.)
      await get()
        .refreshCoreData()
        .catch((err: unknown) => notebookNotRead('a quick capture', err));
      return captured;
    },

  runCommand: async (commandId, argument) => {
      const { client } = get();
      if (!client) return;
      // A command or a view of an extension (`ext.<extension>.<command>`, `extview.…`): what the
      // palette offers now runs it, as a shortcut given to it in Settings does.
      if (commandId.startsWith('ext.') || commandId.startsWith('extview.')) {
        const { extensionOverlay, extensions, restrictedMode } = get();
        const target = resolveExtensionPaletteId(commandId, {
          overlay: extensionOverlay,
          extensions,
          restrictedMode,
        });
        if (target?.kind === 'command') {
          await get().runExtensionCommand(target.extensionId, target.commandId);
        } else if (target?.kind === 'view') {
          await get().navigate({
            destination: 'extension',
            extensionId: target.extensionId,
            viewId: target.viewId,
          });
        } else {
          get().pushToast({
            id: `ext-missing-${Date.now()}`,
            message: translate(get().language, 'extCommandNotOffered', { id: commandId }),
            tone: 'warning',
          });
        }
        return;
      }
      if (commandId === 'toggle-focus') {
        get().toggleFocusMode();
        set({ paletteOpen: false });
        return;
      }
      if (commandId === 'sync-now') {
        set({ paletteOpen: false });
        await get().triggerSync();
        return;
      }
      if (commandId === 'show-shortcuts') {
        get().setShortcutsOpen(true);
        return;
      }
      if (commandId === 'resolve-conflicts') {
        void get().loadConflicts();
        get().setConflictModalOpen(true);
        return;
      }
      if (commandId === 'switch-vault') {
        get().setVaultSwitcherOpen(true);
        return;
      }
      if (commandId === 'new-folder') {
        const trimmedArg = argument?.trim();
        set({ paletteOpen: false });
        if (trimmedArg) {
          await get().createFolder(trimmedArg);
        } else {
          get().setFolderModal({ mode: 'create-folder' });
        }
        return;
      }
      if (commandId === 'move-page') {
        const pageId = get().activePageId ?? get().activePage?.id ?? null;
        set({ paletteOpen: false });
        if (pageId) {
          get().setFolderModal({ mode: 'move-page', pageId });
        } else {
          const lang = get().language;
          get().pushToast({
            id: `move-page-none-${Date.now()}`,
            message:
              lang === 'pl'
                ? 'Otwórz stronę, aby przenieść ją do folderu'
                : lang === 'de'
                  ? 'Öffne zuerst eine Seite, um sie zu verschieben'
                  : 'Open a page first to move it into a folder',
            tone: 'neutral',
          });
        }
        return;
      }
      if (commandId === 'new-tab') {
        const res = await client.call('commands.run', { commandId, argument });
        const [cmdList, tabsState] = await Promise.all([
          client.call('commands.list', {}),
          client.call('tabs.state', {}),
        ]);
        set({
          commands: cmdList.commands,
          recentCommandIds: cmdList.recentIds,
          tabs: tabsState.tabs,
          activeTabId: tabsState.activeTabId,
          paletteOpen: false,
        });
        if (res.navigate) {
          await get().navigate(res.navigate, { openTab: true, newTab: true });
        }
        return;
      }
      if (commandId === 'open-docs' || commandId === 'toggle-docs') {
        set({ paletteOpen: false });
        await get().toggleDocsVault();
        return;
      }
      if (commandId === 'open-weekly') {
        set({ paletteOpen: false });
        await get().openPeriodicNote('weekly');
        return;
      }
      if (commandId === 'open-monthly') {
        set({ paletteOpen: false });
        await get().openPeriodicNote('monthly');
        return;
      }
      if (commandId === 'global-replace') {
        get().setGlobalReplaceOpen(true);
        return;
      }
      if (commandId === 'lock-vault') {
        set({
          paletteOpen: false,
          switcherOpen: false,
          shortcutsOpen: false,
          componentGalleryOpen: false,
          conflictModalOpen: false,
          vaultSwitcherOpen: false,
          globalReplaceOpen: false,
          notificationsOpen: false,
          themePagesModalOpen: false,
        });
        await get().lockVault();
        return;
      }
      if (commandId === 'open-notifications') {
        void get().loadNotifications();
        get().setNotificationsOpen(true);
        return;
      }
      // A command that leads somewhere is told twice by the shell: in a `navigate` event (for
      // whoever ran it — an extension, an automation, the remote control) and in its answer.
      // One navigation is enough: the event's, when it came while the command ran; else the
      // answer's — and at once, before anything else is asked of the shell. Done after the list
      // of commands was read anew, it came late and threw the view back from where the user had
      // gone meanwhile.
      const eventsBefore = rt.lastNavigateEvent.count;
      const res = await client.call('commands.run', { commandId, argument });
      if (res.navigate) {
        const toldByEvent =
          rt.lastNavigateEvent.count !== eventsBefore &&
          rt.lastNavigateEvent.target === JSON.stringify(res.navigate);
        if (!toldByEvent) {
          await get().navigate(res.navigate);
        }
      }
      const cmdList = await client.call('commands.list', {});
      set({
        commands: cmdList.commands,
        recentCommandIds: cmdList.recentIds,
        paletteOpen: false,
      });
    },

  // A replace, its preview and its undo are of the notebook they were asked for: the shell answers
    // for the one that is open when the call arrives, so none is sent, and no answer is passed on,
    // once another was opened (which can happen while the open editors are saved).
    previewReplace: async (params) => {
      const { client, vaultPath: expectedVaultPath } = get();
      const nothing = { totalMatches: 0, files: [] };
      if (!client) return nothing;
      await saveOpenEditors();
      if (get().vaultPath !== expectedVaultPath) return nothing;
      const res = await client.call('replace.preview', params);
      return get().vaultPath === expectedVaultPath ? res : nothing;
    },

  applyReplace: async (params) => {
      const { client, vaultPath: expectedVaultPath } = get();
      if (!client) return null;
      await saveOpenEditors();
      if (get().vaultPath !== expectedVaultPath) return null;
      const res = await client.call('replace.apply', params);
      if (get().vaultPath !== expectedVaultPath) return null;
      await get().refreshCoreData();
      return get().vaultPath === expectedVaultPath ? res : null;
    },

  undoReplace: async (token) => {
      const { client, vaultPath: expectedVaultPath } = get();
      if (!client) return null;
      await saveOpenEditors();
      if (get().vaultPath !== expectedVaultPath) return null;
      const res = await client.call('replace.undo', { token });
      if (get().vaultPath !== expectedVaultPath) return null;
      await get().refreshCoreData();
      return get().vaultPath === expectedVaultPath ? res : null;
    },

  toggleVimMode: async (enabled) => {
      const next = enabled ?? !get().vimModeEnabled;
      set((state) => ({
        vimModeEnabled: next,
        vimMode: 'normal',
        vimStatusText: 'NORMAL',
        vimCommandBuffer: '',
        vimMessage: null,
        ...(state.settings ? { settings: { ...state.settings, vimMode: next } } : {}),
      }));
      const { client } = get();
      if (client) {
        await Promise.all([
          client.call('vim.reset', { mode: 'normal' }).catch(orNull('vim.reset')),
          client.call('settings.set', { patch: { vimMode: next } }).catch(orNull('settings.set')),
        ]);
      }
    },

  feedVimKey: async (params, isAwaited) => {
      const { client } = get();
      if (!client) return null;
      try {
        const res = await client.call('vim.feed', params);
        if (isAwaited && !isAwaited()) return null;
        set({
          vimMode: res.mode,
          vimStatusText: res.statusText,
          vimCommandBuffer: res.commandBuffer,
          vimMessage: res.message ?? null,
        });
        return res;
      } catch {
        return null;
      }
    },

  resetVimMode: async (mode) => {
      const { client } = get();
      set({
        vimMode: mode ?? 'normal',
        vimStatusText: mode === 'insert' ? '-- INSERT --' : 'NORMAL',
        vimCommandBuffer: '',
        vimMessage: null,
      });
      if (client) {
        await client.call('vim.reset', mode ? { mode } : {}).catch(orNull('vim.reset'));
      }
    },

  loadSpellConfig: async () => {
      const { client } = get();
      if (!client) return null;
      try {
        const cfg = await client.call('spell.getConfig', {});
        set({
          spellEnabled: cfg.enabled,
          spellAvailable: cfg.available,
          spellDictionaries: cfg.dictionaries,
          spellLanguages: cfg.languages,
          spellDictionary: cfg.dictionaryWords,
        });
        return cfg;
      } catch {
        return null;
      }
    },

  setSpellConfig: async (patch) => {
      const { client } = get();
      if (!client) return null;
      const cfg = await client.call('spell.setConfig', patch);
      set((s) => ({
        spellEnabled: cfg.enabled,
        spellAvailable: cfg.available,
        spellDictionaries: cfg.dictionaries,
        spellLanguages: cfg.languages,
        spellDictionary: cfg.dictionaryWords,
        spellRevision: s.spellRevision + 1,
      }));
      return cfg;
    },

  checkSpelling: async (text, languages) => {
      const { client, spellEnabled } = get();
      if (!client || !spellEnabled || !text.trim()) return null;
      try {
        return await client.call('spell.check', { text, languages });
      } catch {
        return null;
      }
    },

  checkSpellingBatch: async (texts, languages) => {
      const { client, spellEnabled } = get();
      if (!client || !spellEnabled || texts.length === 0) return null;
      try {
        return await client.call('spell.checkBatch', { texts, languages });
      } catch {
        return null;
      }
    },

  suggestSpelling: async (word) => {
      const { client, spellEnabled } = get();
      if (!client) throw new Error('No backend to ask for spelling suggestions');
      if (!spellEnabled || !word.trim()) return [];
      const res = await client.call('spell.suggest', { word });
      return res.suggestions;
    },

  addSpellWord: async (word) => {
      const { client, language } = get();
      if (!client) return null;
      const cfg = await client.call('spell.addWord', { word });
      set((s) => ({
        spellDictionary: cfg.dictionaryWords,
        spellRevision: s.spellRevision + 1,
      }));
      get().pushToast({
        id: `spell-add-${Date.now()}`,
        message: translate(language, 'spellAddedToast', { word }),
        tone: 'success',
      });
      return cfg;
    },

  ignoreSpellWord: async (word) => {
      const { client } = get();
      if (!client) return null;
      const cfg = await client.call('spell.ignoreWord', { word });
      set((s) => ({
        spellRevision: s.spellRevision + 1,
      }));
      return cfg;
    },

  loadWritingPresets: async () => {
      const { client, writingPresets } = get();
      if (writingPresets.length > 0) return writingPresets;
      if (!client) return [];
      try {
        const res = await client.call('writing.presets', {});
        set({ writingPresets: res.presets });
        return res.presets;
      } catch {
        return [];
      }
    },

  runWritingAssistant: async (payload, options) => {
      // The desktop app and the browser edition both ask the configured provider with the prompt
      // Rust builds from the preset, its target language and the instruction
      // (`brulion_writing::compose_instruction`); where neither runs, `aiWritingRun` says so.
      return await aiWritingRun(payload, options);
    },

  openWritingDialog: (opts) => set({ writingDialog: { open: true, ...opts } }),

  closeWritingDialog: () => set({ writingDialog: null }),

  listBlockRefs: async (params) => {
      const { client } = get();
      if (!client) return [];
      try {
        const res = await client.call('editor.blockRefs', params ?? {});
        return res.items;
      } catch {
        return [];
      }
    },

  listPageHeadings: async (params) => {
      const { client } = get();
      if (!client) return [];
      try {
        const res = await client.call('editor.headings', params ?? {});
        return res.items;
      } catch {
        return [];
      }
    },

  evaluateInputRule: async (text, cursor, sourceMode = false) => {
      const { client } = get();
      if (!client) return null;
      try {
        return await client.call('editor.inputRule', { text, cursor, typed: 1, sourceMode });
      } catch {
        return null;
      }
    },

  pasteHtml: async (html, text) => {
      const { client } = get();
      if (!client) throw new Error('No connection to the app shell');
      return client.call('editor.pasteHtml', { html, text });
    },

  mutateTable: async (pageId, tableIndex, op) => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('table.mutate', { pageId, tableIndex, op });
      set((s) => ({
        activePage: s.activePage?.id === pageId ? res.page : s.activePage,
        activePageRichBlocks: s.activePage?.id === pageId ? res.richBlocks : s.activePageRichBlocks,
      }));
      void get().refreshCoreData();
      return res;
    },

  exportTableCsv: async (pageId, tableIndex, separator) => {
      const { client } = get();
      if (!client) return null;
      try {
        return await client.call('table.exportCsv', {
          pageId,
          tableIndex,
          ...(separator ? { separator } : {}),
        });
      } catch {
        return null;
      }
    },

  loadJournalDayContext: async (date) => {
      const { client, vaultPath: expectedVaultPath } = get();
      if (!client) return null;
      try {
        const ctx = await client.call('journal.dayContext', date ? { date } : {});
        if (get().vaultPath !== expectedVaultPath) return null;
        set({ journalDayContext: ctx });
        return ctx;
      } catch {
        return null;
      }
    },
});
