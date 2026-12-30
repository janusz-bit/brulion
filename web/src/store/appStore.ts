import { create } from 'zustand';
import { boardsFollowStore } from '@/shell/canvasSaves';
import { isLockedEncryptedPage, lockSecretDrafts, openSecretPages, showSecretDrafts } from './slices/securityHelpers';
import { bindStore, INITIAL_DATA_STATE, rt } from './slices/shared';
import type { AppState } from './slices/types';
import { createVaultSlice } from './slices/vaultSlice';
import { createNavigationSlice } from './slices/navigationSlice';
import { createPagesSlice } from './slices/pagesSlice';
import { createEditorSlice } from './slices/editorSlice';
import { createPlanningSlice } from './slices/planningSlice';
import { createSearchSlice } from './slices/searchSlice';
import { createAgentsSlice } from './slices/agentsSlice';
import { createExtensionsSlice } from './slices/extensionsSlice';
import { createSyncSlice } from './slices/syncSlice';
import { createSettingsSlice } from './slices/settingsSlice';
import { createSecuritySlice } from './slices/securitySlice';
import { createMediaSlice } from './slices/mediaSlice';
import { createUiSlice } from './slices/uiSlice';

export {
  isStillOpen,
  openConversation,
} from './slices/agentsHelpers';

export {
  extensionToastTone,
  whileExtensionWorks,
} from './slices/extensionsHelpers';

export {
  finalizeFlowHarnessBoot,
  installStoreFlowHarness,
} from './slices/flowHarness';

export {
  isOpenEncryptedPage,
  markEncryptedTextUsed,
  moveDrawingBoard,
  noteIsSecret,
  secretIsOpen,
  showsEncryptedText,
} from './slices/securityHelpers';

export {
  buildLiveUiStatePayload,
  canvasIsRead,
  contributionPageName,
  currentMonthRange,
  isAiConfigConfigured,
  isLocalSyncProvider,
  leaveWindow,
  normalizeSyncStatus,
} from './slices/shared';

export type {
  ActiveAiStreamState,
  ActiveAiToolStep,
  AiReportTarget,
  AppState,
  CommentsBlockFilter,
  ContributionContext,
  ExtensionQuestionNativeContext,
  FolderModalState,
  GlobalMediaTrack,
  GlobalTimerItem,
  InspectorTab,
  MaintenanceTab,
  OpenConversation,
  PendingCommentBlock,
  StackedSidebarPage,
  StartScreenReason,
  WindowTie,
} from './slices/types';

export type SettingsSectionId =
  | 'appearance'
  | 'editor'
  | 'layout'
  | 'shortcuts'
  | 'language'
  | 'vault'
  | 'sync'
  | 'ai'
  | 'media'
  | 'security'
  | 'reminders'
  | 'backups'
  | 'system'
  | 'about'
  | 'integrations'
  | 'automation'
  | 'io'
  | 'publish'
  | 'extensions'
  | 'android';

export const useAppStore = create<AppState>((set, get) => ({
  ...INITIAL_DATA_STATE,
  ...createVaultSlice(set, get),
  ...createNavigationSlice(set, get),
  ...createPagesSlice(set, get),
  ...createEditorSlice(set, get),
  ...createPlanningSlice(set, get),
  ...createSearchSlice(set, get),
  ...createAgentsSlice(set, get),
  ...createExtensionsSlice(set, get),
  ...createSyncSlice(set, get),
  ...createSettingsSlice(set, get),
  ...createSecuritySlice(set, get),
  ...createMediaSlice(set, get),
  ...createUiSlice(set, get),
}));

bindStore(useAppStore);

// An encrypted note's text can leave the store, and come back, in more ways than one: an answer that
// the note is locked may come before `encryption.locked` does, and another window may unlock it.
// What is written about it goes and comes with the text, before the parts that show it are drawn.
// (Whether it is dropped is said by the lock itself.)
useAppStore.subscribe((state, prev) => {
  const { getState: get, setState: set } = useAppStore;
  const { activePage: page, lastPageRename: renamed } = state;
  // The old name of a renamed page is free: a page shown under it is another one, and from there to
  // the renamed page is a way between two pages.
  if (renamed && [state.activePageId, state.splitPageId].includes(renamed.from)) {
    set({ lastPageRename: null });
  }
  // What was made of a locked note's text can be on its way too (the outline after an edit, a QR
  // code), and says itself nothing of the lock.
  if (page && isLockedEncryptedPage(page)) {
    const madeOfText = {
      ...(state.activePageOutline.length > 0 ? { activePageOutline: [] } : {}),
      ...(state.activePageRichBlocks ? { activePageRichBlocks: null } : {}),
      ...(state.pageQr?.pageId === page.id ? { pageQr: null } : {}),
    };
    if (Object.keys(madeOfText).length > 0) set(madeOfText);
  }
  const hide = (pageId?: string) => {
    const hidden = lockSecretDrafts('hide', state, pageId, prev);
    if (Object.keys(hidden).length > 0) set(hidden);
  };
  if (prev.lockStatus.keyringCount > 0 && state.lockStatus.keyringCount === 0) hide();
  if (
    state.activePage === prev.activePage &&
    state.splitPage === prev.splitPage &&
    state.activePageEncryption === prev.activePageEncryption
  ) {
    return;
  }
  const open = openSecretPages(state);
  const wasOpen = openSecretPages(prev);
  for (const pageId of wasOpen) {
    const isShown = state.activePage?.id === pageId || state.splitPage?.id === pageId;
    if (!open.has(pageId) && isShown) hide(pageId);
  }
  for (const pageId of open) {
    if (!wasOpen.has(pageId)) showSecretDrafts(get, set, pageId);
  }
});

// A notebook that opened without the PIN it may have says so once, whichever answer brings it
// first (the start's, or that of another notebook opened): it is state in the shell, as an event
// of the start would find nobody listening. The toast stays until it is closed, no longer true, or
// in the way: the App Lock window says the same, and on a phone the toast lies on its buttons.
useAppStore.subscribe((state, prev) => {
  const { fileProblem } = state.lockStatus;
  if (fileProblem && !prev.lockStatus.fileProblem) {
    rt.unreadAppLockToast = `app-lock-unread-${Date.now()}`;
    state.pushToast({
      id: rt.unreadAppLockToast,
      message: fileProblem,
      tone: 'warning',
      durationMs: 0,
    });
  } else if (rt.unreadAppLockToast && (!fileProblem || state.appLockModalOpen)) {
    const told = rt.unreadAppLockToast;
    rt.unreadAppLockToast = '';
    state.dismissToast(told);
  }
});

useAppStore.subscribe(boardsFollowStore);

useAppStore.subscribe((now, before) => {
  if (!rt.isCoreBehindCanvas || now.activeDestination === 'canvas') return;
  if (before.activeDestination !== 'canvas' || now.lockStatus.locked) return;
  rt.isCoreBehindCanvas = false;
  void now.refreshCoreData();
});
