import { translate } from '@/i18n';
import {
  desktopOpenPageWindow,
  vaultOpenExternalFile,
  vaultRevealPath,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { requestPageTitleFocus } from '@/views/PageView';
import uiCommandsCatalog from './ipcUiCommands.json';

/** All 55 frontend lifecycle/palette actions exposed in `CommandPalette.tsx`. */
export type LifecycleActionId =
  | 'new-from-template'
  | 'open-weekly'
  | 'open-monthly'
  | 'open-backups'
  | 'open-trash'
  | 'open-cleanup'
  | 'open-stats'
  | 'open-applock'
  | 'lock-all-notes'
  | 'toggle-vim'
  | 'open-themes'
  | 'open-drawing'
  | 'toggle-split'
  | 'open-gym'
  | 'logs-open'
  | 'capture-open'
  | 'tray-calendar-preview'
  | 'page-open-window'
  | 'vault-open-folder'
  | 'page-reveal-in-folder'
  | 'page-open-external'
  | 'page-copy-path'
  | 'intro-open'
  | 'component-gallery-open'
  | 'start-screen-open'
  | 'system-check-updates'
  | 'manage-macros'
  | 'scan-open'
  | 'journal-yesterday'
  | 'journal-tomorrow'
  | 'nav-back'
  | 'nav-forward'
  | 'tab-close'
  | 'tab-next'
  | 'tab-prev'
  | 'page-rename'
  | 'page-trash'
  | 'page-copy-link'
  | 'page-history'
  | 'page-export'
  | 'page-qr'
  | 'page-add-property'
  | 'page-find'
  | 'page-favorite'
  | 'page-source'
  | 'page-reading'
  | 'page-toggle-mode'
  | 'toggle-inspector'
  | 'toggle-chat-pane'
  | 'shortcuts-sheet'
  | 'theme-system'
  | 'language-settings'
  | 'sync-settings'
  | 'ai-settings'
  | 'about';

/** Additional UI-only commands handled directly by `appStore.runCommand`. */
export type StoreUiOnlyCommandId =
  | 'show-shortcuts'
  | 'resolve-conflicts'
  | 'global-replace'
  | 'lock-vault'
  | 'open-notifications';

/** Canonical union of every UI-only palette command reachable via `app command`. */
export type UiOnlyCommandId = LifecycleActionId | StoreUiOnlyCommandId;

export interface UiCommandCatalogEntry {
  id: UiOnlyCommandId;
  title: string;
  subtitle: string;
  shortcut: string;
  group: string;
  aliases: string[];
}

export const UI_ONLY_COMMANDS: readonly UiCommandCatalogEntry[] =
  uiCommandsCatalog.commands as readonly UiCommandCatalogEntry[];

const UI_COMMAND_ALIAS_MAP: ReadonlyMap<string, UiOnlyCommandId> = (() => {
  const map = new Map<string, UiOnlyCommandId>();
  for (const entry of UI_ONLY_COMMANDS) {
    map.set(entry.id, entry.id);
    for (const alias of entry.aliases) {
      map.set(alias, entry.id);
    }
  }
  return map;
})();

/** Resolves a canonical UI-only command ID or palette alias, or `null` if unknown. */
export function resolveUiCommandId(rawId: string): UiOnlyCommandId | null {
  const trimmed = rawId.trim();
  if (!trimmed) return null;
  return UI_COMMAND_ALIAS_MAP.get(trimmed) ?? null;
}

/** A day `offset` days from today as YYYY-MM-DD (local wall-clock date). */
export function isoDayFromToday(offset: number): string {
  const d = new Date();
  d.setDate(d.getDate() + offset);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function pageAction(action: string): void {
  window.dispatchEvent(new CustomEvent('brulion:page-action', { detail: { action } }));
}

function safeRun(work: Promise<unknown> | void): void {
  if (!work || typeof (work as Promise<unknown>).catch !== 'function') return;
  void (work as Promise<unknown>).catch((err: unknown) => {
    useAppStore.getState().pushToast({
      id: `palette-err-${Date.now()}`,
      message: err instanceof Error ? err.message : String(err),
      tone: 'danger',
    });
  });
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/** Reveals a vault-relative note, folder, or root (`""`) in the OS file manager, reporting errors via toast. */
export async function revealVaultPathWithToast(relPath: string): Promise<void> {
  try {
    await vaultRevealPath(relPath);
  } catch (err) {
    const store = useAppStore.getState();
    store.pushToast({
      id: `vault-reveal-err-${Date.now()}`,
      message: `${translate(store.language, 'mediaImageRevealFailed')}: ${errorMessage(err)}`,
      tone: 'danger',
    });
  }
}

/** Opens a regular vault-relative file in the OS default app, reporting errors via toast. */
export async function openVaultFileWithToast(relPath: string): Promise<void> {
  try {
    await vaultOpenExternalFile(relPath);
  } catch (err) {
    const store = useAppStore.getState();
    store.pushToast({
      id: `vault-open-err-${Date.now()}`,
      message: `${translate(store.language, 'osOpenFileFailed')}: ${errorMessage(err)}`,
      tone: 'danger',
    });
  }
}

/** Copies a vault-relative path to the clipboard, reporting both success and errors via toast. */
export async function copyRelativePathWithToast(relPath: string): Promise<void> {
  const store = useAppStore.getState();
  try {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      throw new Error('Clipboard is not available');
    }
    await navigator.clipboard.writeText(relPath);
    useAppStore.getState().pushToast({
      id: `vault-copy-path-${Date.now()}`,
      message: translate(store.language, 'osPathCopied'),
      tone: 'success',
    });
  } catch (err) {
    useAppStore.getState().pushToast({
      id: `vault-copy-path-err-${Date.now()}`,
      message: errorMessage(err),
      tone: 'danger',
    });
  }
}

/**
 * Executes a UI-only CommandPalette or store command by canonical ID or alias.
 * Returns `true` when the ID matched a known UI-only command, `false` otherwise.
 */
export function executeUiPaletteAction(
  rawId: string,
  options?: { arg?: string; closePalette?: boolean; fromIpc?: boolean },
): boolean {
  const id = resolveUiCommandId(rawId);
  if (!id) return false;

  const store = useAppStore.getState();
  if (options?.closePalette !== false) {
    store.setPaletteOpen(false);
  }
  const arg = options?.arg?.trim() || undefined;

  switch (id) {
    case 'new-from-template':
      store.setTemplatePickerOpen(true);
      return true;
    case 'open-weekly':
      safeRun(store.openPeriodicNote('weekly'));
      return true;
    case 'open-monthly':
      safeRun(store.openPeriodicNote('monthly'));
      return true;
    case 'open-backups':
      safeRun(store.openMaintenanceTab('backups'));
      return true;
    case 'open-trash':
      safeRun(store.openMaintenanceTab('trash'));
      return true;
    case 'open-cleanup':
      safeRun(store.openMaintenanceTab('cleanup'));
      return true;
    case 'open-stats':
      safeRun(store.openMaintenanceTab('stats'));
      return true;
    case 'open-applock':
      store.setAppLockModalOpen(true);
      return true;
    case 'lock-all-notes':
      safeRun(store.lockEncryptedNote());
      return true;
    case 'toggle-vim':
      safeRun(store.toggleVimMode());
      return true;
    case 'open-themes':
      store.setThemePagesModalOpen(true);
      return true;
    case 'open-drawing':
      store.openDrawingBoard({
        ...(store.activePageId ? { insertIntoPageId: store.activePageId } : {}),
        ...(options?.fromIpc
          ? arg && arg !== 'empty' && arg !== 'new' && arg !== 'fresh'
            ? { draftId: arg }
            : { fresh: true }
          : arg === 'empty' || arg === 'new' || arg === 'fresh'
            ? { fresh: true }
            : arg
              ? { draftId: arg }
              : {}),
      });
      return true;
    case 'open-gym':
      safeRun(store.openGymShortcut());
      return true;
    case 'logs-open':
      store.setLogsOpen(true);
      return true;
    case 'capture-open':
      store.openQuickCapture(arg ?? '');
      return true;
    case 'tray-calendar-preview':
      store.setTrayPreviewOpen(true);
      return true;
    case 'page-open-window': {
      const targetPageId = arg ?? store.activePageId;
      if (targetPageId) {
        const title = targetPageId === store.activePageId ? store.activePage?.title : undefined;
        safeRun(desktopOpenPageWindow(targetPageId, title));
      }
      return true;
    }
    case 'vault-open-folder':
      safeRun(revealVaultPathWithToast(''));
      return true;
    case 'page-reveal-in-folder': {
      const targetPath = arg ?? store.activePageId;
      if (targetPath) {
        safeRun(revealVaultPathWithToast(targetPath));
      }
      return true;
    }
    case 'page-open-external': {
      const targetPath = arg ?? store.activePageId;
      if (targetPath) {
        safeRun(openVaultFileWithToast(targetPath));
      }
      return true;
    }
    case 'page-copy-path': {
      const targetPath = arg ?? store.activePageId;
      if (targetPath) {
        safeRun(copyRelativePathWithToast(targetPath));
      }
      return true;
    }
    case 'intro-open':
      store.setIntroOpen(true, true);
      return true;
    case 'component-gallery-open':
      store.setComponentGalleryOpen(true);
      return true;
    case 'start-screen-open':
      store.setStartScreenOpen(true, 'switch');
      return true;
    case 'system-check-updates':
      safeRun(store.checkForUpdates());
      return true;
    case 'manage-macros':
      store.openMacroManager(arg ? { initialQuery: arg } : undefined);
      return true;
    case 'scan-open':
      store.openScanView(store.activePageId ? { insertIntoPageId: store.activePageId } : undefined);
      return true;
    case 'journal-yesterday':
      safeRun(store.openJournalDay(isoDayFromToday(-1)));
      return true;
    case 'journal-tomorrow':
      safeRun(store.openJournalDay(isoDayFromToday(1)));
      return true;
    case 'nav-back':
      safeRun(store.goBack());
      return true;
    case 'nav-forward':
      safeRun(store.goForward());
      return true;
    case 'tab-close':
      if (store.activeTabId) safeRun(store.closeTab(store.activeTabId));
      return true;
    case 'tab-next':
    case 'tab-prev': {
      const idx = store.tabs.findIndex((tab) => tab.id === store.activeTabId);
      if (store.tabs.length > 1 && idx >= 0) {
        const step = id === 'tab-next' ? 1 : -1;
        const next = store.tabs[(idx + step + store.tabs.length) % store.tabs.length];
        if (next) safeRun(store.selectTab(next.id));
      }
      return true;
    }
    case 'page-rename': {
      const pageId = store.activePageId ?? store.activePage?.id;
      if (pageId) {
        requestPageTitleFocus(pageId);
      } else {
        window.dispatchEvent(new CustomEvent('brulion:focus-page-title'));
      }
      return true;
    }
    case 'page-toggle-mode':
      if (store.activePage) {
        safeRun(
          store.runEditorCommand(store.activePage.id, {
            type: 'setMode',
            mode: store.activePage.mode === 'document' ? 'outline' : 'document',
          }),
        );
      }
      return true;
    case 'page-source':
      window.dispatchEvent(new CustomEvent('brulion:toggle-source-mode'));
      return true;
    case 'page-reading':
      window.dispatchEvent(new CustomEvent('brulion:toggle-reading-mode'));
      return true;
    case 'page-find':
      pageAction('find');
      return true;
    case 'page-add-property':
      pageAction('add-property');
      return true;
    case 'page-history':
      pageAction('history');
      return true;
    case 'page-export':
      pageAction('export');
      return true;
    case 'page-qr':
      pageAction('qr');
      return true;
    case 'page-favorite':
      if (store.activePage) safeRun(store.togglePageFavorite(store.activePage.id));
      return true;
    case 'page-copy-link':
      if (store.activePage) {
        const link = `[[${store.activePage.title}]]`;
        const msg = translate(store.language, 'palCmdCopiedPageLink', { link });
        void navigator.clipboard
          ?.writeText(link)
          .then(() =>
            useAppStore.getState().pushToast({
              id: `copied-link-${Date.now()}`,
              message: msg,
              tone: 'neutral',
            }),
          )
          .catch(() => undefined);
      }
      return true;
    case 'page-trash':
      if (store.activePage) safeRun(store.deletePage(store.activePage.id));
      return true;
    case 'toggle-inspector':
      store.toggleInspector();
      return true;
    case 'toggle-chat-pane':
      store.toggleChatSidePane();
      return true;
    case 'shortcuts-sheet':
    case 'show-shortcuts':
      store.setShortcutsOpen(true);
      return true;
    case 'theme-system':
      safeRun(store.setAppearance({ themeMode: 'system' }));
      return true;
    case 'language-settings':
      safeRun(store.openSettingsSection('language'));
      return true;
    case 'sync-settings':
      safeRun(store.openSettingsSection('sync'));
      return true;
    case 'ai-settings':
      safeRun(store.openSettingsSection('ai'));
      return true;
    case 'about':
      safeRun(store.openSettingsSection('about'));
      return true;
    case 'toggle-split': {
      if (store.splitPageId && !arg) {
        store.closeSplitPane();
      } else {
        const pages = store.tree?.folders.flatMap((f) => f.pages) ?? [];
        const candidateId =
          arg ?? (pages.find((p) => p.id !== store.activePageId) ?? pages[0])?.id;
        if (candidateId) {
          safeRun(store.openInSplitPane(candidateId));
        }
      }
      return true;
    }
    case 'resolve-conflicts':
      safeRun(store.runCommand('resolve-conflicts'));
      return true;
    case 'global-replace':
      safeRun(store.runCommand('global-replace'));
      return true;
    case 'lock-vault':
      safeRun(store.runCommand('lock-vault'));
      return true;
    case 'open-notifications':
      safeRun(store.runCommand('open-notifications'));
      return true;
    default: {
      const exhaustive: never = id;
      return Boolean(exhaustive);
    }
  }
}
