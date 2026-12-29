import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  attachWasmSnapshotPersistence,
  BrulionClient,
  createMockTransport,
  createWasmTransport,
  isWasmPersistenceHarnessBypassed,
  setWasmPersistenceHarnessBypass,
  type ShellEvent,
  type SnapshotStorage,
  type WasmBridge,
} from '@/rpc';
import { captureText, setCaptureText } from '@/shell/captureDraft';
import {
  clearFixedDateMirror,
  FLOW_NO_MOTION_ATTR,
  getFixedDateMirror,
  getFlowHarnessHandle,
  installFixedDateMirror,
  isFlowHarnessActive,
  isFlowHarnessBootRequested,
  isFlowMotionSuppressed,
  readFlowHarnessBootConfig,
  setFlowFixedClock,
  setFlowHarnessActive,
  setFlowMotionSuppressed,
} from '@/shell/flowHarness';
import { getJsErrorSnapshot, installJsErrorLog } from '@/shell/jsErrorLog';
import {
  getQaCoverageSnapshot,
  recordQaDestination,
  recordQaMenu,
  recordQaOverlay,
  recordQaSettingsSection,
} from '@/shell/qaCoverage';
import {
  getNewTaskDraft,
  getPromptDraft,
  setPageCommentDraft,
  unsavedDrafts,
  updateNewTaskDraft,
  updatePromptDraft,
} from '@/shell/sessionDrafts';
import { getSpellCheckCacheSize, setCachedSpellMarks } from '@/shell/spellCache';
import { installStoreFlowHarness, useAppStore } from '@/store/appStore';
import { applyThemeCssVars, BORDERLESS_SHEET_STORAGE_KEY, UI_ZOOM_STORAGE_KEY } from '@/styles/theme';

const HERE = dirname(fileURLToPath(import.meta.url));
const TOKENS_CSS_PATH = resolve(HERE, '../styles/tokens.css');

const FIXED_NOW_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const NEXT_DAY_MS = Date.UTC(2026, 11, 23, 9, 30, 0);

interface SnapshotFileSpec {
  encoding: 'utf8' | 'base64';
  data: string;
}

interface TestSnapshotV1 {
  version: 1;
  vaultPath: string;
  files: Record<string, SnapshotFileSpec>;
  settings?: {
    language?: 'pl' | 'en' | 'de';
    dark?: boolean;
    themeMode?: 'dark' | 'light' | 'system';
    reduceMotion?: boolean;
  };
}

/**
 * In-memory `WasmBridge` backed by a real `createMockTransport` that rebuilds its backend state
 * cleanly on `importSnapshot`, records RPC calls and `setFixedClock` calls, and fires
 * `vault.changed` on import just like `src-wasm/src/lib.rs::install_global_bridge`.
 */
function createStatefulTestWasmBridge(initialLanguage: 'pl' | 'en' | 'de' = 'pl') {
  let inner = createMockTransport({ language: initialLanguage });
  const listeners = new Set<(eventJson: string) => void>();
  let innerUnsub = inner.subscribe((ev) => {
    const raw = JSON.stringify(ev);
    for (const listener of Array.from(listeners)) {
      listener(raw);
    }
  });
  let disposed = false;
  let revision = 1;
  let lastSnapshot: TestSnapshotV1 = {
    version: 1,
    vaultPath: '/brulion-web',
    files: {},
    settings: { language: initialLanguage, dark: true, themeMode: 'dark', reduceMotion: false },
  };
  let importedNotes: Array<{ path: string; title: string; content: string }> = [];
  let fixedClock: { utcMs: number | null; tzIana: string | null } = { utcMs: null, tzIana: null };
  const fixedClockCalls: Array<{ utcMs: number | null; tzIana: string | null }> = [];
  const rpcCalls: Array<{ method: string; paramsJson: string }> = [];
  let rejectNextImportError: Error | null = null;
  let rejectNextClockError: Error | null = null;

  const swapInner = (nextLanguage: 'pl' | 'en' | 'de') => {
    innerUnsub();
    inner.dispose?.();
    inner = createMockTransport({ language: nextLanguage });
    innerUnsub = inner.subscribe((ev) => {
      const raw = JSON.stringify(ev);
      for (const listener of Array.from(listeners)) {
        listener(raw);
      }
    });
  };

  const bridge: WasmBridge = {
    rpc: async (method, paramsJson) => {
      rpcCalls.push({ method, paramsJson });
      const params = JSON.parse(paramsJson || '{}') as Record<string, unknown>;
      const res = await inner.call(method as never, params as never);
      if (method === 'app.bootstrap' && lastSnapshot.settings) {
        const boot = res as Record<string, unknown>;
        return JSON.stringify({
          ...boot,
          vaultPath: lastSnapshot.vaultPath,
          language: lastSnapshot.settings.language ?? boot.language,
          dark: lastSnapshot.settings.dark ?? boot.dark,
          themeMode:
            lastSnapshot.settings.themeMode ?? (lastSnapshot.settings.dark === false ? 'light' : 'dark'),
          reduceMotion: lastSnapshot.settings.reduceMotion ?? false,
        });
      }
      if (method === 'tree.list' && importedNotes.length > 0) {
        const tree = res as {
          folders: Array<{
            id: string;
            name: string;
            pageCount: number;
            pages: Array<Record<string, unknown>>;
          }>;
          totalPages: number;
        };
        const pages = importedNotes.map((note) => ({
          id: note.path,
          title: note.title,
          folderId: '',
          folderName: '',
          favorite: false,
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: '2026-12-22',
          isJournal: note.path.startsWith('journals/'),
          encrypted: false,
        }));
        return JSON.stringify({
          ...tree,
          totalPages: pages.length,
          folders: [
            {
              id: '',
              name: '',
              pageCount: pages.length,
              pages,
            },
          ],
        });
      }
      if (method === 'journal.list' && importedNotes.length > 0) {
        const journal = res as Record<string, unknown>;
        const journalEntries = importedNotes
          .filter((n) => n.path.startsWith('journals/'))
          .map((n) => {
            const date = n.path.replace(/^journals\//, '').replace(/\.md$/, '');
            return {
              date,
              pageId: n.path,
              heading: `wtorek, ${date}`,
              shortDate: date,
              isToday: true,
              blocks: n.content
                .split('\n')
                .filter((line) => line.trim().length > 0)
                .map((line, idx) => ({
                  id: `blk-${date}-${idx}`,
                  indent: 0,
                  text: line.replace(/^- /, ''),
                })),
            };
          });
        return JSON.stringify({
          ...journal,
          days: journalEntries,
          totalDaysWithNotes: journalEntries.length,
        });
      }
      return JSON.stringify(res);
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    exportSnapshot: () => JSON.stringify(lastSnapshot),
    importSnapshot: (snapshotJson) => {
      if (rejectNextImportError) {
        const err = rejectNextImportError;
        rejectNextImportError = null;
        throw err;
      }
      const parsed = JSON.parse(snapshotJson) as TestSnapshotV1;
      if (parsed.version !== 1) {
        throw new Error(`Unsupported vault snapshot version: ${String(parsed.version)}`);
      }
      lastSnapshot = parsed;
      const nextLang = parsed.settings?.language ?? 'pl';
      importedNotes = Object.entries(parsed.files ?? {})
        .filter(([, entry]) => entry.encoding === 'utf8')
        .map(([path, entry]) => ({
          path,
          title: path.split('/').pop()?.replace(/\.md$/, '') ?? path,
          content: entry.data,
        }));
      swapInner(nextLang);
      revision += 1;
      const ev: ShellEvent = {
        type: 'vault.changed',
        vaultPath: parsed.vaultPath,
        reason: 'opened',
      };
      const raw = JSON.stringify(ev);
      for (const listener of Array.from(listeners)) {
        listener(raw);
      }
    },
    persistenceRevision: () => revision,
    setFixedClock: (utcMs, tzIana = null) => {
      if (rejectNextClockError) {
        const err = rejectNextClockError;
        rejectNextClockError = null;
        throw err;
      }
      fixedClock = { utcMs, tzIana };
      fixedClockCalls.push({ utcMs, tzIana });
    },
    dispose: () => {
      disposed = true;
      innerUnsub();
      inner.dispose?.();
    },
  };

  return {
    bridge,
    isDisposed: () => disposed,
    getFixedClock: () => ({ ...fixedClock }),
    getFixedClockCalls: () => [...fixedClockCalls],
    getRpcCalls: () => [...rpcCalls],
    clearRpcCalls: () => {
      rpcCalls.length = 0;
    },
    rejectNextImport: (err: Error) => {
      rejectNextImportError = err;
    },
    rejectNextClock: (err: Error) => {
      rejectNextClockError = err;
    },
    emit: (ev: ShellEvent) => {
      const raw = JSON.stringify(ev);
      for (const listener of Array.from(listeners)) {
        listener(raw);
      }
    },
  };
}

describe('UI flow harness (Wave B): resetForFlow, Date mirror, and motion suppression', () => {
  const NativeDate = globalThis.Date;
  let stopJsErrors: (() => void) | null = null;

  beforeEach(() => {
    window.localStorage.clear();
    delete window.__BRULION_WASM__;
    delete window.__BRULION_FLOW_HARNESS__;
    delete window.__BRULION_FLOW_HARNESS_BOOT__;
    clearFixedDateMirror();
    setFlowMotionSuppressed(false);
    setFlowHarnessActive(false);
    setWasmPersistenceHarnessBypass(false);
    stopJsErrors = installJsErrorLog();
  });

  afterEach(() => {
    getFlowHarnessHandle()?.dispose();
    clearFixedDateMirror();
    setFlowMotionSuppressed(false);
    setFlowHarnessActive(false);
    setWasmPersistenceHarnessBypass(false);
    delete window.__BRULION_WASM__;
    delete window.__BRULION_FLOW_HARNESS__;
    delete window.__BRULION_FLOW_HARNESS_BOOT__;
    stopJsErrors?.();
    stopJsErrors = null;
    vi.restoreAllMocks();
  });

  it('stays completely inert on default/production boot and refuses resetForFlow/setFlowFixedClock explicitly', async () => {
    expect(isFlowHarnessBootRequested()).toBe(false);
    expect(readFlowHarnessBootConfig()).toBeNull();
    expect(isFlowHarnessActive()).toBe(false);
    expect(window.__BRULION_FLOW_HARNESS__).toBeUndefined();
    expect(globalThis.Date).toBe(NativeDate);
    expect(document.documentElement.hasAttribute(FLOW_NO_MOTION_ATTR)).toBe(false);
    expect(isFlowMotionSuppressed()).toBe(false);
    expect(isWasmPersistenceHarnessBypassed()).toBe(false);

    // Non-loopback production origins must NOT activate harness mode via query parameter alone.
    expect(
      isFlowHarnessBootRequested({
        search: '?flowHarness=1',
        hostname: 'janusz-bit.github.io',
      }),
    ).toBe(false);

    // Explicit loopback query parameter or explicit pre-boot global flag opts in cleanly.
    expect(
      isFlowHarnessBootRequested({
        search: '?flowHarness=1',
        hostname: '127.0.0.1',
      }),
    ).toBe(true);
    window.__BRULION_FLOW_HARNESS_BOOT__ = {
      motionSuppressed: true,
      fixedClockUtcMs: FIXED_NOW_MS,
      fixedClockTimeZone: 'Europe/Warsaw',
    };
    expect(readFlowHarnessBootConfig()).toEqual({
      motionSuppressed: true,
      fixedClockUtcMs: FIXED_NOW_MS,
      fixedClockTimeZone: 'Europe/Warsaw',
    });
    delete window.__BRULION_FLOW_HARNESS_BOOT__;

    // Even with a mounted WASM client, calling resetForFlow or setFlowFixedClock while harness is
    // inactive throws explicitly (never silently succeeding).
    const fake = createStatefulTestWasmBridge('pl');
    window.__BRULION_WASM__ = fake.bridge;
    const client = new BrulionClient(createWasmTransport(fake.bridge));
    await useAppStore.getState().bootstrap(client);

    const validSnap = JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: {} });
    await expect(useAppStore.getState().resetForFlow(validSnap)).rejects.toThrow(/harness/i);
    expect(() => setFlowFixedClock(FIXED_NOW_MS, 'UTC', fake.bridge)).toThrow(/harness/i);
    expect(globalThis.Date).toBe(NativeDate);
  });

  it('synchronizes browser Date mirror with WASM setFixedClock, preserves explicit Date forms, and restores native Date cleanly', () => {
    const fake = createStatefulTestWasmBridge('pl');
    window.__BRULION_WASM__ = fake.bridge;
    setFlowHarnessActive(true);

    expect(globalThis.Date).toBe(NativeDate);
    expect(getFixedDateMirror()).toBeNull();

    setFlowFixedClock(FIXED_NOW_MS, 'Europe/Warsaw', fake.bridge);

    expect(fake.getFixedClock()).toEqual({ utcMs: FIXED_NOW_MS, tzIana: 'Europe/Warsaw' });
    expect(getFixedDateMirror()).toEqual({ utcMs: FIXED_NOW_MS, timeZone: 'Europe/Warsaw' });
    expect(Date.now()).toBe(FIXED_NOW_MS);
    const nowInstance = new Date();
    expect(nowInstance.getTime()).toBe(FIXED_NOW_MS);
    expect(nowInstance.toISOString()).toBe('2026-12-22T12:00:00.000Z');
    expect(nowInstance instanceof Date).toBe(true);
    expect(nowInstance instanceof NativeDate).toBe(true);
    expect(Date()).toBe(new NativeDate(FIXED_NOW_MS).toString());

    // Explicit Date constructors and static helpers keep exact ECMAScript behavior.
    expect(new Date(1_700_000_000_000).getTime()).toBe(1_700_000_000_000);
    expect(new Date('2025-05-01T00:00:00.000Z').toISOString()).toBe('2025-05-01T00:00:00.000Z');
    expect(new Date(2025, 4, 1).getFullYear()).toBe(2025);
    expect(Date.parse('2026-12-22T12:00:00.000Z')).toBe(FIXED_NOW_MS);
    expect(Date.UTC(2026, 11, 22, 12, 0, 0)).toBe(FIXED_NOW_MS);

    // Updating the fixed clock moves Date.now() / new Date() without losing original NativeDate.
    setFlowFixedClock(NEXT_DAY_MS, 'UTC', fake.bridge);
    expect(Date.now()).toBe(NEXT_DAY_MS);
    expect(new Date().toISOString()).toBe('2026-12-23T09:30:00.000Z');

    // Non-ASCII timezone fails upfront before hitting WASM and keeps Date mirror unchanged.
    expect(() => setFlowFixedClock(FIXED_NOW_MS, 'Europa/Żółw', fake.bridge)).toThrow(
      /Invalid fixed clock time zone/,
    );
    expect(Date.now()).toBe(NEXT_DAY_MS);

    // Unknown ASCII IANA timezone rejected by WASM keeps JS Date mirror atomic.
    fake.rejectNextClock(new Error("Unknown IANA time zone: 'Mars/Olympus_Mons'"));
    expect(() => setFlowFixedClock(FIXED_NOW_MS, 'Mars/Olympus_Mons', fake.bridge)).toThrow(
      /Unknown IANA time zone/,
    );
    expect(Date.now()).toBe(NEXT_DAY_MS);

    // Clearing restores the exact original native Date constructor reference and clears WASM clock.
    setFlowFixedClock(null, null, fake.bridge);
    expect(globalThis.Date).toBe(NativeDate);
    expect(getFixedDateMirror()).toBeNull();
    expect(fake.getFixedClock()).toEqual({ utcMs: null, tzIana: null });
    expect(Math.abs(Date.now() - NativeDate.now())).toBeLessThan(1000);

    // Standalone mirror helper also validates inputs and restores cleanly.
    expect(() => installFixedDateMirror(Number.NaN)).toThrow(/Invalid fixed clock/);
    installFixedDateMirror(FIXED_NOW_MS, 'UTC');
    expect(Date.now()).toBe(FIXED_NOW_MS);
    clearFixedDateMirror();
    expect(globalThis.Date).toBe(NativeDate);
  });

  it('controls opt-in motion suppression attribute independently from user reduceMotion and defines zero-rgba rules in tokens.css', () => {
    expect(document.documentElement.hasAttribute(FLOW_NO_MOTION_ATTR)).toBe(false);
    setFlowMotionSuppressed(true);
    expect(document.documentElement.getAttribute(FLOW_NO_MOTION_ATTR)).toBe('true');
    expect(isFlowMotionSuppressed()).toBe(true);

    // Applying theme settings with user `reduceMotion: false` must NOT clear the harness flag.
    applyThemeCssVars({ '--brulion-bg': '#000000' }, { dark: true, reduceMotion: false });
    expect(document.documentElement.dataset.reduceMotion).toBe('false');
    expect(document.documentElement.getAttribute(FLOW_NO_MOTION_ATTR)).toBe('true');

    setFlowMotionSuppressed(false);
    expect(document.documentElement.hasAttribute(FLOW_NO_MOTION_ATTR)).toBe(false);
    expect(isFlowMotionSuppressed()).toBe(false);

    // Verify tokens.css defines opt-in harness motion-suppression rules with zero raw rgba() literals.
    const tokensCss = readFileSync(TOKENS_CSS_PATH, 'utf8');
    const ruleIdx = tokensCss.indexOf(`:root[${FLOW_NO_MOTION_ATTR}='true']`);
    expect(ruleIdx).toBeGreaterThan(0);
    const harnessSection = tokensCss.slice(ruleIdx, ruleIdx + 800);
    expect(harnessSection).toContain('--brulion-duration-instant: 0ms');
    expect(harnessSection).toContain('--brulion-duration-fast: 0ms');
    expect(harnessSection).toContain('--brulion-duration: 0ms');
    expect(harnessSection).toContain('--brulion-duration-slow: 0ms');
    expect(harnessSection).toContain('--brulion-press-scale: 1');
    expect(harnessSection).toContain('animation: none !important');
    expect(harnessSection).toContain('transition: none !important');
    expect(harnessSection).not.toMatch(/\brgba?\s*\(/i);
  });

  it('resetForFlow clears modals, drafts, tabs, toasts, extension timers, derived refresh timers, jsErrorLog, qaCoverage, and persistence without disposing client', async () => {
    const fake = createStatefulTestWasmBridge('pl');
    window.__BRULION_WASM__ = fake.bridge;

    const writeSpy = vi.fn().mockResolvedValue(1);
    const saveSpy = vi.fn().mockResolvedValue(undefined);
    const storage: SnapshotStorage = {
      load: vi.fn().mockResolvedValue(null),
      read: vi.fn().mockResolvedValue({ json: null, revision: 0 }),
      save: saveSpy,
      write: writeSpy,
      clear: vi.fn().mockResolvedValue(undefined),
    };
    const persistence = await attachWasmSnapshotPersistence(fake.bridge, storage, {
      debounceMs: 60,
    });

    const client = new BrulionClient(createWasmTransport(fake.bridge));
    await useAppStore.getState().bootstrap(client);

    setFlowHarnessActive(true);

    // Pollute Flow A across every transient slice, timer, draft, cache, and probe.
    const vaultPath = useAppStore.getState().vaultPath || '/brulion-web';

    // Schedule a debounced derived refresh timer (#1241) via runEditorCommand on a page first
    // (openPage closes navigation overlays, so we open all modals immediately afterward).
    const firstPage = useAppStore
      .getState()
      .tree?.folders.flatMap((f) => f.pages)
      .find((p) => !p.isJournal);
    expect(firstPage).toBeDefined();
    await useAppStore.getState().openPage(firstPage!.id);
    await useAppStore.getState().runEditorCommand(firstPage!.id, {
      type: 'appendBlock',
      text: 'Edycja wyzwalająca derivedRefresh',
      indent: 0,
    });

    useAppStore.setState({
      activeDestination: 'tasks',
      paletteOpen: true,
      switcherOpen: true,
      shortcutsOpen: true,
      conflictModalOpen: true,
      vaultSwitcherOpen: true,
      globalReplaceOpen: true,
      notificationsOpen: true,
      maintenanceModalOpen: true,
      templatePickerOpen: true,
      appLockModalOpen: true,
      themePagesModalOpen: true,
      drawingBoardOpen: true,
      scanViewOpen: true,
      introOpen: true,
      componentGalleryOpen: true,
      startScreenOpen: true,
      logsOpen: true,
      quickCaptureOpen: true,
      trayPreviewOpen: true,
      mobileDrawerOpen: true,
      mobileInspectorOpen: true,
      chatSidePaneOpen: true,
      dictationOpen: true,
      syncDeletionGuardOpen: true,
      folderModal: { mode: 'create-folder' },
      writingDialog: { open: true, sourceText: 'Stary szkic', scope: 'block' },
      searchQuery: 'żółw z przepływu A',
      taskFilter: 'today',
      attachmentsQuery: 'stary-plik.pdf',
      activeTag: '#stary-tag',
      historyBack: [{ destination: 'calendar' }],
      historyForward: [{ destination: 'graph' }],
      tabs: [
        { id: 'tab-stale-1', title: 'Stara karta 1', target: { destination: 'tasks' }, pinned: false },
        { id: 'tab-stale-2', title: 'Stara karta 2', target: { destination: 'search' }, pinned: true },
      ],
      activeTabId: 'tab-stale-2',
      activeTimers: [
        {
          id: 'builtin-rest-1',
          kind: 'rest',
          source: 'builtin',
          subject: 'Przerwa',
          durationSeconds: 90,
          remainingSeconds: 45,
          endAtMs: Date.now() + 45_000,
          state: 'running',
        },
      ],
      primaryTimerId: 'builtin-rest-1',
    });

    // Add extension timer + extension notify toast (#1247) and a regular toast.
    useAppStore.getState().applyExtensionTimersEvent({
      timers: [
        {
          id: 'ext:pomodoro:work',
          extensionId: 'pomodoro',
          extensionTitle: 'Pomodoro',
          timerId: 'work',
          label: 'Skupienie żółwia',
          message: 'Koniec sesji skupienia',
          totalSeconds: 1500,
          remainingSeconds: 900,
          startedAtMs: Date.now() - 600_000,
          endAtMs: Date.now() + 900_000,
          nativeArmed: false,
        },
      ],
    });
    useAppStore.getState().handleExtensionNotifyEvent({
      id: 'n-ext-1',
      extensionId: 'pomodoro',
      extensionTitle: 'Pomodoro',
      title: 'Koniec sesji',
      text: 'Zażółć gęślą jaźń',
      timestampMs: Date.now(),
      deliveredOs: false,
    });
    useAppStore.getState().pushToast({
      id: 'flow-a-toast',
      message: 'Stary komunikat przepływu A',
      tone: 'warning',
      durationMs: 0,
    });

    // Create unsaved drafts across sessionDrafts, captureDraft (memory + localStorage), spellCache,
    // localStorage UI overrides, jsErrorLog, qaCoverage, and pending wasmPersistence debounce save.
    setCaptureText(vaultPath, 'Szybki szkic żółwia ąćęłńóśźż', {
      isKnown: true,
      encryptedPage: null,
      isOpen: false,
      isForNewPage: false,
    });
    setPageCommentDraft(vaultPath, 'Notatka.md', {
      author: 'Jan',
      quote: 'Cytat',
      body: 'Niezapisany komentarz',
      selectionTarget: null,
      filterTargetDismissed: false,
      replyingToId: null,
      replyBody: '',
    });
    updatePromptDraft({ of: 'start', vaultPath, project: '' }, () => ({
      text: 'Niezapisane pytanie do agenta',
      name: 'Agent',
    }));
    updateNewTaskDraft(vaultPath, () => ({ text: 'Niezapisane zadanie', due: 'today', reminder: null }));
    setCachedSpellMarks(
      { vaultPath, spellLanguages: ['pl'], spellRevision: 0, spellDictionary: [] },
      'błędne słowo',
      [],
    );
    window.localStorage.setItem(BORDERLESS_SHEET_STORAGE_KEY, 'false');
    window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, '1.2');
    window.dispatchEvent(new ErrorEvent('error', { message: 'Stale error from Flow A' }));
    recordQaDestination('tasks');
    recordQaOverlay('palette');
    recordQaSettingsSection('appearance');
    recordQaMenu('block-context-menu');

    // Queue a pending wasmPersistence debounced write right before resetForFlow.
    fake.emit({ type: 'vault.changed', vaultPath, reason: 'pages' });

    expect(useAppStore.getState().paletteOpen).toBe(true);
    expect(useAppStore.getState().activeTimers.length).toBeGreaterThanOrEqual(2);
    expect(useAppStore.getState().toasts.length).toBeGreaterThanOrEqual(2);
    expect(getJsErrorSnapshot().count).toBeGreaterThanOrEqual(1);
    expect(getQaCoverageSnapshot().overlays).toContain('palette');
    expect(getSpellCheckCacheSize()).toBeGreaterThan(0);

    const epochBefore = useAppStore.getState().flowResetEpoch;

    // Now reset in place to Flow B snapshot carrying Polish diacritics.
    const flowBSnapshot: TestSnapshotV1 = {
      version: 1,
      vaultPath: '/brulion-web',
      files: {
        'journals/2026-12-22.md': {
          encoding: 'utf8',
          data: '- Zażółć gęślą jaźń — ąćęłńóśźż (przepływ B)\n',
        },
        'Notatka żółwia.md': {
          encoding: 'utf8',
          data: '# Notatka żółwia — ąćęłńóśźż\n\n- Świeża treść po resecie\n',
        },
      },
      settings: {
        language: 'pl',
        dark: false,
        themeMode: 'light',
        reduceMotion: false,
      },
    };

    const result = await useAppStore.getState().resetForFlow(JSON.stringify(flowBSnapshot), {
      clockUtcMs: FIXED_NOW_MS,
      timeZone: 'Europe/Warsaw',
      suppressMotion: true,
      bridge: fake.bridge,
    });

    // Clear RPC log right after resetForFlow settles and wait past both persistence debounce (60ms)
    // and derivedRefresh debounce (180ms) to confirm zero delayed Flow A timers fire in Flow B.
    fake.clearRpcCalls();
    await new Promise((r) => setTimeout(r, 240));
    expect(fake.getRpcCalls()).toEqual([]);

    expect(result.ok).toBe(true);
    expect(result.vaultPath).toBe('/brulion-web');
    expect(result.language).toBe('pl');
    expect(result.dark).toBe(false);
    expect(result.backendResetMs).toBeGreaterThanOrEqual(0);
    expect(result.totalResetMs).toBeGreaterThanOrEqual(result.backendResetMs);

    const state = useAppStore.getState();
    // Client & WASM bridge stay alive across flow switches.
    expect(state.client).toBe(client);
    expect(fake.isDisposed()).toBe(false);
    expect(state.ready).toBe(true);
    expect(state.flowResetEpoch).toBe(epochBefore + 1);

    // Modals, overlays, drawers, dialogs all closed.
    expect(state.paletteOpen).toBe(false);
    expect(state.switcherOpen).toBe(false);
    expect(state.shortcutsOpen).toBe(false);
    expect(state.conflictModalOpen).toBe(false);
    expect(state.vaultSwitcherOpen).toBe(false);
    expect(state.globalReplaceOpen).toBe(false);
    expect(state.notificationsOpen).toBe(false);
    expect(state.maintenanceModalOpen).toBe(false);
    expect(state.templatePickerOpen).toBe(false);
    expect(state.appLockModalOpen).toBe(false);
    expect(state.themePagesModalOpen).toBe(false);
    expect(state.drawingBoardOpen).toBe(false);
    expect(state.scanViewOpen).toBe(false);
    expect(state.introOpen).toBe(false);
    expect(state.componentGalleryOpen).toBe(false);
    expect(state.startScreenOpen).toBe(false);
    expect(state.logsOpen).toBe(false);
    expect(state.quickCaptureOpen).toBe(false);
    expect(state.trayPreviewOpen).toBe(false);
    expect(state.mobileDrawerOpen).toBe(false);
    expect(state.mobileInspectorOpen).toBe(false);
    expect(state.chatSidePaneOpen).toBe(false);
    expect(state.dictationOpen).toBe(false);
    expect(state.syncDeletionGuardOpen).toBe(false);
    expect(state.folderModal).toBeNull();
    expect(state.writingDialog).toBeNull();

    // Navigation, search, filters, history, and tabs reset cleanly.
    expect(state.activeDestination).toBe('journal');
    expect(state.activePageId).toBeNull();
    expect(state.searchQuery).toBe('');
    expect(state.taskFilter).toBe('all');
    expect(state.attachmentsQuery).toBe('');
    expect(state.activeTag).toBeNull();
    expect(state.historyBack).toEqual([]);
    expect(state.historyForward).toEqual([]);
    expect(state.tabs.some((tab) => tab.id.startsWith('tab-stale-'))).toBe(false);

    // Toasts (regular + ext-notify-*) and timers (builtin + extension) cleared.
    expect(state.toasts).toEqual([]);
    expect(state.activeTimers).toEqual([]);
    expect(state.primaryTimerId).toBeNull();

    // Unsaved drafts & caches cleared.
    expect(unsavedDrafts()).toEqual([]);
    expect(captureText(vaultPath)).toBe('');
    expect(getPromptDraft({ of: 'start', vaultPath, project: '' }).text).toBe('');
    expect(getNewTaskDraft(vaultPath).text).toBe('');
    expect(getSpellCheckCacheSize()).toBe(0);

    // Probes reset with deterministic fixed-clock timestamps.
    expect(getJsErrorSnapshot()).toEqual({
      since: '2026-12-22T12:00:00.000Z',
      count: 0,
      entries: [],
      ignored: 0,
    });
    expect(getQaCoverageSnapshot()).toEqual({
      destinations: [],
      settingsSections: [],
      overlays: [],
      surfaces: [],
      menus: [],
      appearances: [],
      startedAt: '2026-12-22T12:00:00.000Z',
    });

    // Persistence bypass active and zero IndexedDB writes occurred.
    expect(isWasmPersistenceHarnessBypassed()).toBe(true);
    expect(writeSpy).not.toHaveBeenCalled();
    expect(saveSpy).not.toHaveBeenCalled();

    // Motion suppression & clock applied.
    expect(isFlowMotionSuppressed()).toBe(true);
    expect(Date.now()).toBe(FIXED_NOW_MS);

    // Polish diacritics from Flow B hydrated into the live store.
    const titles = state.tree?.folders.flatMap((f) => f.pages.map((p) => p.title)) ?? [];
    expect(titles).toContain('Notatka żółwia');
    const journalText = state.journalDays.flatMap((d) => d.blocks.map((b) => b.text)).join('\n');
    expect(journalText).toContain('Zażółć gęślą jaźń — ąćęłńóśźż');

    persistence.dispose();
  });

  it('refuses malformed snapshots, non-WASM transports, and importSnapshot failures fail-closed without corrupting active state', async () => {
    setFlowHarnessActive(true);

    // 1. No mounted client -> explicit error.
    const validSnap = JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: {} });
    await expect(useAppStore.getState().resetForFlow(validSnap)).rejects.toThrow(/client/i);

    // 2. Non-WASM mock transport -> explicit error.
    const mockClient = new BrulionClient(createMockTransport({ language: 'pl' }));
    await useAppStore.getState().bootstrap(mockClient);
    await expect(useAppStore.getState().resetForFlow(validSnap)).rejects.toThrow(/wasm/i);

    // 3. Valid WASM client, but malformed snapshot inputs -> explicit error, live state preserved.
    const fake = createStatefulTestWasmBridge('pl');
    window.__BRULION_WASM__ = fake.bridge;
    const wasmClient = new BrulionClient(createWasmTransport(fake.bridge));
    await useAppStore.getState().bootstrap(wasmClient);
    useAppStore.setState({ paletteOpen: true, searchQuery: 'zachowany-stan' });

    await expect(useAppStore.getState().resetForFlow('')).rejects.toThrow(/JSON/i);
    await expect(useAppStore.getState().resetForFlow('{bad json')).rejects.toThrow(/JSON/i);
    await expect(useAppStore.getState().resetForFlow('[]')).rejects.toThrow(/object/i);
    await expect(
      useAppStore.getState().resetForFlow(JSON.stringify({ version: 99, vaultPath: '/brulion-web', files: {} })),
    ).rejects.toThrow(/version/i);
    await expect(
      useAppStore.getState().resetForFlow(JSON.stringify({ version: 1, vaultPath: '/brulion-web', files: null })),
    ).rejects.toThrow(/files/i);

    // Live state untouched after validation errors.
    expect(useAppStore.getState().paletteOpen).toBe(true);
    expect(useAppStore.getState().searchQuery).toBe('zachowany-stan');

    // 4. Bridge-level importSnapshot failure restores previous clock and preserves live state.
    setFlowFixedClock(FIXED_NOW_MS, 'UTC', fake.bridge);
    fake.rejectNextImport(new Error('Invalid base64 payload for assets/bad.png'));
    await expect(
      useAppStore.getState().resetForFlow(validSnap, {
        clockUtcMs: NEXT_DAY_MS,
        timeZone: 'Europe/Warsaw',
        bridge: fake.bridge,
      }),
    ).rejects.toThrow(/Invalid base64/);
    expect(useAppStore.getState().paletteOpen).toBe(true);
    expect(useAppStore.getState().searchQuery).toBe('zachowany-stan');
    expect(Date.now()).toBe(FIXED_NOW_MS);
    expect(fake.getFixedClock()).toEqual({ utcMs: FIXED_NOW_MS, tzIana: 'UTC' });
  });

  it('remounts mounted AppShell cleanly via flowResetEpoch without reloading and renders Polish diacritics from the new fixture', async () => {
    const fake = createStatefulTestWasmBridge('pl');
    window.__BRULION_WASM__ = fake.bridge;
    const client = new BrulionClient(createWasmTransport(fake.bridge));

    render(<App client={client} />);
    await waitFor(() => {
      expect(screen.getByTestId('journal-view')).toBeInTheDocument();
    });

    const handle = installStoreFlowHarness({ motionSuppressed: true });
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    await waitFor(() => {
      expect(document.querySelector('.b-modal--palette')).not.toBeNull();
    });

    const nextSnap = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {
        'journals/2026-12-22.md': {
          encoding: 'utf8',
          data: '- Świeży dziennik po resecie: zażółć gęślą jaźń (ąćęłńóśźż)\n',
        },
      },
      settings: { language: 'pl', dark: true, themeMode: 'dark' },
    });

    await act(async () => {
      const res = await handle.resetForFlow(nextSnap, {
        clockUtcMs: FIXED_NOW_MS,
        timeZone: 'Europe/Warsaw',
      });
      expect(res.ok).toBe(true);
    });

    await waitFor(() => {
      expect(document.querySelector('.b-modal--palette')).toBeNull();
      expect(screen.getByTestId('journal-view')).toHaveTextContent(
        'Świeży dziennik po resecie: zażółć gęślą jaźń (ąćęłńóśźż)',
      );
    });
    expect(handle.getStateSummary().flowResetEpoch).toBe(1);
    expect(handle.getStateSummary().jsErrorsCount).toBe(0);
    expect(handle.getStateSummary().toastsCount).toBe(0);
    expect(handle.getStateSummary().activeTimersCount).toBe(0);
  });

  it('installStoreFlowHarness exposes frozen window.__BRULION_FLOW_HARNESS__ API and cleans up on dispose()', async () => {
    const fake = createStatefulTestWasmBridge('pl');
    window.__BRULION_WASM__ = fake.bridge;
    const client = new BrulionClient(createWasmTransport(fake.bridge));
    await useAppStore.getState().bootstrap(client);

    const handle = installStoreFlowHarness({ motionSuppressed: true });
    expect(Object.isFrozen(handle)).toBe(true);
    expect(window.__BRULION_FLOW_HARNESS__).toBe(handle);
    expect(handle.version).toBe(1);
    expect(handle.isActive()).toBe(true);
    expect(handle.isMotionSuppressed()).toBe(true);

    const snapJson = JSON.stringify({
      version: 1,
      vaultPath: '/brulion-web',
      files: {
        'journals/2026-12-22.md': { encoding: 'utf8', data: '- Test uchwytu: ąćęłńóśźż\n' },
      },
      settings: { language: 'pl', dark: true, themeMode: 'dark' },
    });
    const res = await handle.resetForFlow(snapJson, {
      clockUtcMs: FIXED_NOW_MS,
      timeZone: 'Europe/Warsaw',
    });
    expect(res.ok).toBe(true);
    expect(handle.getStateSummary().vaultPath).toBe('/brulion-web');
    expect(handle.getStateSummary().jsErrorsCount).toBe(0);
    expect(JSON.parse(handle.exportSnapshot())).toMatchObject({ version: 1, vaultPath: '/brulion-web' });

    handle.dispose();
    expect(window.__BRULION_FLOW_HARNESS__).toBeUndefined();
    expect(isFlowHarnessActive()).toBe(false);
    expect(isFlowMotionSuppressed()).toBe(false);
    expect(globalThis.Date).toBe(NativeDate);
  });
});
