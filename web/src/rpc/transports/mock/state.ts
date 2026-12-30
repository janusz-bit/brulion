import { RpcCallError } from '../../client';
import type {
  AppSettingsSnapshot,
  CommentListResult,
  CommentThreadDto,
  GymSummaryResult,
  GymUnit,
  JournalDay,
  LockStatus,
  PageDetail,
  RichBaseBlock,
  RpcMethodName,
  RpcParams,
  RpcResult,
  ShellEvent,
  TaskCounts,
  VaultPropertySummaryDto,
  TaskFilter,
  TaskItem,
  TaskPageOption,
  TaskSection,
  TaskSectionKey,
  TasksListParams,
  TreeFolder,
  TreePageRef,
} from '../../protocol';
import {
  blocksToMarkdown,
  cloneBlocks,
  markdownToBlocks,
  normalizeForMatch,
  recomputeBlockMeta,
} from './blocks';
import { buildMockCommands } from './commands';
import { mockDeclaredSettings, mockSettingsCid } from './extensionsHelpers';
import {
  createSeedBackups,
  createSeedBases,
  createSeedBookmarks,
  createSeedComments,
  createSeedConflicts,
  createSeedDrawings,
  createSeedDueFlashcards,
  createSeedExportFormats,
  createSeedFlashcardsSettings,
  createSeedGraphConfig,
  createSeedGymCatalog,
  createSeedGymPlans,
  createSeedGymWeighIns,
  createSeedGymWorkouts,
  createSeedHabits,
  createSeedImportFormats,
  createSeedOcclusionImages,
  createSeedPeriodicEntries,
  createSeedProjects,
  createSeedPropertyTypes,
  createSeedSavedSearches,
  createSeedSavedTaskQueries,
  createSeedSnippets,
  createSeedTemplates,
  createSeedThemePages,
  createSeedTrashRecords,
  createSeedWorkspaces,
  createSeedCanvases,
  populatePeriodicPages,
} from './seedFeatures';
import {
  createSeedAttachments,
  createSeedCalendarItems,
  createSeedDevices,
  createSeedExtensions,
  createSeedNextAlarm,
  createSeedNotifications,
  createSeedRecentVaults,
  createSeedSyncStatus,
  createSeedTabs,
  createSeedTasks,
  createSeedThreads,
  createSeedUserMacros,
  populateInitialPages,
} from './seedPages';
import {
  createDefaultMockLayout,
  mockAppSettings,
  PERIODIC_PATH,
} from './theme';
import type {
  MockContext,
  MockEncryptedNote,
  MockInlineSecret,
  MockTransportOptions,
  UndoSnapshot,
} from './types';

export function createMockContext(
  options: MockTransportOptions,
  call: <M extends RpcMethodName>(method: M, params: RpcParams<M>) => Promise<RpcResult<M>>,
): MockContext {
  const listeners = new Set<(event: ShellEvent) => void>();

  const initialSettings: AppSettingsSnapshot = mockAppSettings({
    language: options.language ?? 'pl',
    dark: options.dark ?? true,
    outlineStyle: options.outlineStyle ?? 'dots',
    themeMode: options.dark !== undefined ? (options.dark ? 'dark' : 'light') : 'system',
  });

  const initialSyncStatus = createSeedSyncStatus();
  const ctx: MockContext = {
    options,
    call,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    dispose() {
      listeners.clear();
    },
    emit: () => {},
    settings: initialSettings,
    mockVaultConfig: {
      journalsFolder: 'journals',
      journalFileFormat: 'yyyy-MM-dd',
      journalTemplate: 'templates/journal.md',
      weeklyFolder: 'journals',
      weeklyFileFormat: "yyyy-'W'ww",
      weeklyTemplate: 'templates/weekly.md',
      monthlyFolder: 'journals',
      monthlyFileFormat: 'yyyy-MM',
      monthlyTemplate: 'templates/monthly.md',
      templatesFolder: 'templates',
      attachmentsFolder: 'assets',
      newPagesFolder: '',
      defaultReminderTime: '09:00',
      weekStartsOn: 1,
      journalMode: 'outline',
      pageMode: 'document',
      saveObsidianSettings: false,
      followsOutsideLinks: false,
      skippedOutsideLinks: false,
      adoptedFromObsidian: [],
      warnings: [],
      journalPreview: 'journals/2026-12-09.md',
      weeklyPreview: 'journals/2026-W50.md',
      monthlyPreview: 'journals/2026-12.md',
    },
    mockLayout: createDefaultMockLayout(),
    mockExtSources: new Map<string, string>(),
    mockExtApprovals: new Map<string, { hash: string; source: string }>(),
    mockExtSettings: new Map<string, Record<string, unknown>>(),
    mockQuestionSerial: 1,
    mockQuestion: null,
    mockUserMacros: createSeedUserMacros(),
    mockSettingRowsFor: () => { throw new Error('uninitialized'); },
    mockCheckSetting: () => {},
    mockInstalledSemantic: new Set<string>(),
    mockInstalledWhisper: new Set<string>(),
    mockSemanticIndexed: 0,
    mockOcrIndexed: 0,
    mockSpellEnabled: true,
    mockSpellLangs: ['en', 'pl', 'de'],
    mockSpellDict: new Set<string>(),
    mockSpellIgnored: new Set<string>(),
    mockCheckSpellText: () => [],
    mockSavedSearches: createSeedSavedSearches(),
    vaultOpen: true,
    vaultPath: '~/Brulion',
    vaultName: 'Brulion roboczy',
    isDocsVault: false,
    previousUserVaultPath: '~/Brulion',
    savedUserPages: null,
    recentVaults: createSeedRecentVaults(),
    syncStatus: initialSyncStatus,
    nextAlarm: createSeedNextAlarm(),
    pages: new Map<string, PageDetail>(),
    undoStacks: new Map<string, UndoSnapshot[]>(),
    redoStacks: new Map<string, UndoSnapshot[]>(),
    replaceUndo: null,
    pushUndoSnapshot: () => {},
    tasks: createSeedTasks(),
    calendarItems: createSeedCalendarItems(),
    devices: createSeedDevices(),
    threads: createSeedThreads(),
    tabs: createSeedTabs(),
    activeTabId: 'tab-journal',
    recentCommandIds: ['go-tasks', 'toggle-theme'],
    idCounter: 100,
    customFolders: [],
    validateRelativeFolderPath: (r) => r,
    resolveMockFolder: () => { throw new Error('uninitialized'); },
    extensions: createSeedExtensions(),
    backupsEnabled: true,
    backupsFolder: '~/Brulion/.brulion-backups',
    backupsKeep: 14,
    backupsInterval: 'daily',
    backupsSkipIfUnchanged: true,
    backupsLastAt: '2026-12-07 03:00',
    backupSeq: 0,
    backups: createSeedBackups(),
    importFormats: createSeedImportFormats(),
    exportFormats: createSeedExportFormats(),
    seedProjects: createSeedProjects(),
    trashRecords: createSeedTrashRecords(),
    historyStore: new Map(),
    recordPageHistory: () => {},
    cleanupOrphanAttachments: [
      {
        path: 'attachments/nieuzywany-zrzut.png',
        title: 'nieuzywany-zrzut.png',
        kind: 'attachment',
        sizeBytes: 48240,
      },
    ],
    periodicEntries: createSeedPeriodicEntries(),
    templateStore: createSeedTemplates(),
    mockVimMode: 'normal',
    mockVimPending: '',
    mockComments: createSeedComments(),
    buildMockCommentList: () => { throw new Error('uninitialized'); },
    activeThemePath: undefined,
    mockThemePages: createSeedThemePages(),
    mockDrawings: createSeedDrawings(),
    mockDrawingVersion: 2,
    flashcardsReviewedToday: 3,
    flashcardsSettings: createSeedFlashcardsSettings(),
    savedTaskQueries: createSeedSavedTaskQueries(),
    mockGymUnit: () => 'kg',
    mockGymRest: () => 120,
    mockGymCatalog: createSeedGymCatalog(),
    mockGymPlans: createSeedGymPlans(),
    mockGymWorkouts: createSeedGymWorkouts(),
    mockGymWeighIns: createSeedGymWeighIns(),
    buildMockGymSummary: () => { throw new Error('uninitialized'); },
    occlusionImages: createSeedOcclusionImages(),
    dueFlashcards: createSeedDueFlashcards(),
    habits: createSeedHabits(),
    canvases: createSeedCanvases(),
    mockBases: createSeedBases(),
    mockPropertyTypes: createSeedPropertyTypes(),
    mockBookmarks: createSeedBookmarks(),
    mockSnippets: createSeedSnippets(),
    mockHotkeys: new Map<string, string>(),
    mockWorkspaces: createSeedWorkspaces(),
    mockGraphConfig: createSeedGraphConfig(),
    buildMockBaseBlock: () => { throw new Error('uninitialized'); },
    buildMockPropertySummaries: () => [],
    conflicts: createSeedConflicts(),
    mockPassphrase: 'brulion',
    lockEnabled: true,
    isLocked: Boolean(options.startLocked),
    encryptedVault: true,
    autoLockMinutes: 15,
    lockOnBackground: false,
    lockHint: undefined,
    failedAttempts: 0,
    retryUntilMs: 0,
    inBackground: false,
    lastActivityMs: Date.now(),
    encryptedNotes: new Map<string, MockEncryptedNote>(),
    unlockedNotes: new Set<string>(),
    dismissedMissedIds: new Set<string>(),
    sessionKeyring: new Map<string, string>(),
    inlineSecrets: new Map<string, MockInlineSecret>(),
    revealedFragments: new Map<string, string>(),
    inlinePayloadSeq: 1,
    makeMockPayload: () => '',
    buildInlineFragment: () => '',
    findMockInlineSpans: () => [],
    holdsSecrets: () => false,
    windowsHideDrafts: false,
    lockEveryNote: () => {},
    setLocked: () => {},
    buildLockStatus: () => { throw new Error('uninitialized'); },
    attachments: createSeedAttachments(),
    notifications: createSeedNotifications(),
    nextId: () => '',
    computeTaskCounts: () => ({ all: 0, open: 0, overdue: 0, today: 0, reminder: 0, done: 0 }),
    countAgents: () => ({ waitingCount: 0, runningCount: 0 }),
    buildTree: () => { throw new Error('uninitialized'); },
    buildJournal: () => { throw new Error('uninitialized'); },
    buildTasksList: () => { throw new Error('uninitialized'); },
    buildCommands: () => buildMockCommands(ctx),
    lookFields: () => { throw new Error('uninitialized'); },
    getPageOrThrow: () => { throw new Error('uninitialized'); },
    unwrittenDay: () => null,
    notePeriodicWritten: () => {},
    getPageOrUnwrittenDay: () => { throw new Error('uninitialized'); },
  };

  ctx.emit = (event: ShellEvent) => {
    for (const listener of listeners) {
      listener(event);
    }
  };

  ctx.mockSettingRowsFor = (extId: string) => {
    const cid = mockSettingsCid(extId);
    const { title, rows } = mockDeclaredSettings(cid);
    const saved = ctx.mockExtSettings.get(cid) ?? {};
    return {
      extensionId: cid,
      title,
      rows: rows.map((r) => ({ ...r, value: r.key in saved ? saved[r.key] : r.defaultValue })),
    };
  };

  ctx.mockCheckSetting = (extId: string, key: string, value: unknown) => {
    const cid = mockSettingsCid(extId);
    const { title, rows } = mockDeclaredSettings(cid);
    const row = rows.find((r) => r.key === key && r.kind !== 'heading');
    if (!row) throw new RpcCallError(`“${key}” is not a setting of ${title}.`, 'invalid_params');
    if (value === null) return;
    const fits =
      row.kind === 'number'
        ? typeof value === 'number' && Number.isFinite(value)
          && (row.min === undefined || value >= row.min) && (row.max === undefined || value <= row.max)
        : row.kind === 'toggle'
          ? typeof value === 'boolean'
          : row.kind === 'choice'
            ? row.choices.some((c) => c.value === value)
            : typeof value === 'string';
    if (!fits) throw new RpcCallError(`${row.label}: the value does not fit this setting.`, 'invalid_params');
  };

  ctx.mockCheckSpellText = (
    text: string,
  ): Array<{ from: number; to: number; word: string }> => {
    const known = new Set<string>([
      'hello',
      'world',
      'brulion',
      'note',
      'notes',
      'page',
      'task',
      'tasks',
      'project',
      'today',
      'tomorrow',
      'plan',
      'kitchen',
      'call',
      'dentist',
      'quick',
      'brown',
      'fox',
      'the',
      'and',
      'for',
      'with',
      'this',
      'that',
      'from',
      'have',
      'notatka',
      'zadanie',
      'dziennik',
      'strona',
      'projekt',
      'dziś',
      'jutro',
      'aufgabe',
      'notiz',
      'heute',
      ...ctx.mockSpellDict,
      ...ctx.mockSpellIgnored,
    ]);
    const marks: Array<{ from: number; to: number; word: string }> = [];
    if (ctx.mockSpellEnabled && text) {
      const re = /\b([A-Za-zÀ-ž]{3,})\b/g;
      let m: RegExpExecArray | null;
      while ((m = re.exec(text)) !== null) {
        const word = m[1]!;
        const lower = word.toLowerCase();
        if (!known.has(lower) && /^[a-z]+$/i.test(word)) {
          marks.push({ from: m.index, to: m.index + word.length, word });
        }
      }
    }
    return marks;
  };

  ctx.pushUndoSnapshot = (page: PageDetail) => {
    const stack = ctx.undoStacks.get(page.id) ?? [];
    stack.push({
      blocks: cloneBlocks(page.blocks),
      content: page.content,
      mode: page.mode,
    });
    if (stack.length > 50) {
      stack.shift();
    }
    ctx.undoStacks.set(page.id, stack);
    ctx.redoStacks.set(page.id, []);
  };

  ctx.validateRelativeFolderPath = (raw: string): string => {
    const trimmed = raw.trim();
    if (trimmed.startsWith('/') || trimmed.startsWith('\\')) {
      throw new Error('Folder path must be relative to the vault root');
    }
    const unified = trimmed.replace(/\\/g, '/');
    const segments = unified
      .split('/')
      .map((s) => s.trim())
      .filter((s) => s.length > 0 && s !== '.');
    if (segments.some((s) => s === '..')) {
      throw new Error("Folder path cannot contain '..' segments");
    }
    if (segments.some((s) => s.startsWith('.'))) {
      throw new Error('Hidden folder names are not allowed');
    }
    return segments.join('/');
  };

  ctx.resolveMockFolder = (rawFolderId: string): { id: string; name: string; path: string } => {
    const trimmed = rawFolderId.trim();
    const stripped = trimmed.startsWith('folder:') ? trimmed.slice('folder:'.length).trim() : trimmed;
    if (
      stripped === '' ||
      stripped === 'root' ||
      stripped === 'pages' ||
      stripped === 'folder-pages' ||
      stripped === 'folder-notes'
    ) {
      return { id: 'folder-notes', name: 'Notatki', path: '' };
    }
    if (stripped === 'folder-projects') {
      return { id: 'folder-projects', name: 'Projekty', path: 'Projekty' };
    }
    if (stripped === 'folder-journals' || stripped === 'journals') {
      return { id: 'folder-journals', name: 'Dziennik', path: 'journals' };
    }
    if (stripped === 'folder-templates' || stripped === 'templates') {
      return { id: 'folder-templates', name: 'Szablony', path: 'templates' };
    }
    const existing = ctx.customFolders.find((f) => f.id === stripped || f.path === stripped);
    if (existing) {
      return existing;
    }
    const normalized = ctx.validateRelativeFolderPath(stripped);
    if (!normalized) {
      return { id: 'folder-notes', name: 'Notatki', path: '' };
    }
    return { id: normalized, name: normalized, path: normalized };
  };

  ctx.recordPageHistory = (pageId: string, content: string, reason: string) => {
    const existing = ctx.historyStore.get(pageId) ?? [];
    if (existing[0]?.content === content) return;
    const snapId = `snap-${ctx.nextId('h')}`;
    existing.unshift({
      entry: {
        id: snapId,
        timestampMs: Date.now(),
        sizeBytes: content.length,
        reason,
      },
      content,
    });
    ctx.historyStore.set(pageId, existing.slice(0, 50));
  };

  ctx.buildMockCommentList = (pageId: string): CommentListResult => {
    const items = ctx.mockComments.get(pageId) ?? [];
    const rootById = new Map<string, string>();
    const threadsById = new Map<string, CommentThreadDto>();
    const threads: CommentThreadDto[] = [];
    for (const item of items) {
      const rootId = item.parentId ? rootById.get(item.parentId) : undefined;
      if (!rootId) {
        const thread: CommentThreadDto = {
          root: { ...item },
          replies: [],
          resolved: item.resolved,
        };
        rootById.set(item.id, item.id);
        threadsById.set(item.id, thread);
        threads.push(thread);
      } else {
        rootById.set(item.id, rootId);
        threadsById.get(rootId)?.replies.push({ ...item });
      }
    }
    return {
      pageId,
      openCount: threads.filter((th) => !th.resolved).length,
      threads,
    };
  };

  ctx.mockGymUnit = (): GymUnit =>
    ctx.mockExtSettings.get('silownia')?.unit === 'lb' ? 'lb' : 'kg';

  ctx.mockGymRest = (): number => Number(ctx.mockExtSettings.get('silownia')?.rest ?? 120);

  ctx.buildMockGymSummary = (unit: GymUnit = ctx.mockGymUnit()): GymSummaryResult => {
    const todayIso = '2026-12-07';
    const todayWorkouts = ctx.mockGymWorkouts.filter((w) => w.date === todayIso);
    return {
      today: todayIso,
      unit,
      restSeconds: ctx.mockGymRest(),
      todayWorkouts: todayWorkouts.map((w) => ({
        ...w,
        exercises: w.exercises.map((e) => ({ ...e, sets: [...e.sets], muscles: [...e.muscles] })),
      })),
      recentWorkouts: ctx.mockGymWorkouts.map((w) => ({
        ...w,
        exercises: w.exercises.map((e) => ({ ...e, sets: [...e.sets], muscles: [...e.muscles] })),
      })),
      plans: ctx.mockGymPlans,
      progress: [
        {
          name: 'Przysiad ze sztangą',
          prWeight: 100,
          pr1rm: 116.7,
          sessions: ctx.mockGymWorkouts.length,
          lastDate: ctx.mockGymWorkouts[ctx.mockGymWorkouts.length - 1]?.date ?? '2026-12-05',
          history: ctx.mockGymWorkouts.map((w) => ({
            date: w.date,
            topWeight: w.exercises[0]?.lastWeight ?? 100,
            est1rm: w.exercises[0]?.est1rm ?? 116.7,
            volume: w.totalVolume,
            sets: w.totalSets,
            summary: w.exercises[0]?.rawSummary ?? '100 kg 3×5',
          })),
        },
      ],
      volume: [
        {
          muscle: 'Quads',
          thisWeekSets: 6,
          thisWeekVolume: 3000,
          avgWeeklySets: 5,
          avgWeeklyVolume: 2500,
          weeks: [
            { weekLabel: '11-23', sets: 4, volume: 2000 },
            { weekLabel: '11-30', sets: 5, volume: 2500 },
            { weekLabel: '12-07', sets: 6, volume: 3000 },
          ],
        },
      ],
      weighIns: ctx.mockGymWeighIns.map((w) => ({ ...w })),
      catalog: ctx.mockGymCatalog,
    };
  };

  ctx.buildMockBaseBlock = (path: string | undefined, yaml: string, viewIndex = 0): RichBaseBlock => {
    const allPages = Array.from(ctx.pages.values());
    const hasKanban = /type:\s*(kanban|board)/i.test(yaml);
    const kind = viewIndex === 1 && hasKanban ? 'board' : /type:\s*(cards|gallery)/i.test(yaml) ? 'gallery' : /type:\s*list/i.test(yaml) ? 'list' : /type:\s*calendar/i.test(yaml) ? 'calendar' : hasKanban && viewIndex === 0 && !/type:\s*table/i.test(yaml) ? 'board' : 'table';
    const rows = allPages.slice(0, 12).map((p) => {
      const statusProp = p.properties.find((pr) => pr.key.toLowerCase() === 'status')?.value ?? 'active';
      return {
        path: p.id,
        title: p.title,
        cells: [
          { text: p.title, markdown: `[[${p.title}]]`, empty: false, error: false, pageId: p.id },
          { text: statusProp, markdown: statusProp, empty: false, error: false },
          { text: p.tags.join(', '), markdown: p.tags.map((t) => `#${t}`).join(' '), empty: p.tags.length === 0, error: false },
        ],
      };
    });
    const statusBuckets = new Map<string, number[]>();
    rows.forEach((r, idx) => {
      const st = r.cells[1]?.text || 'active';
      const arr = statusBuckets.get(st) ?? [];
      arr.push(idx);
      statusBuckets.set(st, arr);
    });
    const groups = Array.from(statusBuckets.entries()).map(([k, rIdxs]) => ({
      key: k.toLowerCase(),
      label: k,
      value: k,
      rows: rIdxs,
      droppable: true,
    }));
    return {
      index: 0,
      startLine: 0,
      title: path ? path.replace(/\.base$/i, '') : 'All Notes',
      ...(path ? { path } : {}),
      activeView: viewIndex,
      views: [
        { index: 0, name: 'Tabela', kind: 'table' },
        { index: 1, name: 'Tablica', kind: 'board' },
      ],
      kind,
      columns: [
        { id: 'file.name', label: 'Strona', property: 'file.name', typeName: '', editable: false },
        { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
        { id: 'file.tags', label: 'Tagi', property: 'tags', typeName: 'tags', editable: true },
      ],
      rows,
      groups,
      total: rows.length,
      limited: false,
      groupProperty: 'status',
    };
  };

  ctx.buildMockPropertySummaries = (): VaultPropertySummaryDto[] => {
    const acc = new Map<string, { key: string; pages: string[] }>();
    for (const p of ctx.pages.values()) {
      for (const prop of p.properties) {
        const lower = prop.key.toLowerCase();
        const cur = acc.get(lower) ?? { key: prop.key, pages: [] };
        if (!cur.pages.includes(p.id)) cur.pages.push(p.id);
        acc.set(lower, cur);
      }
    }
    for (const k of ctx.mockPropertyTypes.keys()) {
      if (!acc.has(k)) acc.set(k, { key: k, pages: [] });
    }
    return Array.from(acc.entries()).map(([lower, v]) => ({
      key: v.key,
      valueType: ctx.mockPropertyTypes.get(lower) ?? 'text',
      count: v.pages.length,
      pageIds: v.pages,
    }));
  };

  ctx.makeMockPayload = (): string => {
    const seq = String(ctx.inlinePayloadSeq++).padStart(4, '0');
    return `AQADW2AA${seq}QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVowMTIzNDU2Nzg5QUJDREVGR0hJSktMTU5P`;
  };

  ctx.buildInlineFragment = (
    payload: string,
    hint: string,
    hidden: boolean,
  ): string => {
    const cleanHint = hint.trim();
    const hintPart = cleanHint ? `💡${cleanHint}💡` : '';
    return hidden ? `%%🔐γ ${hintPart}${payload} 🔐%%` : `🔐γ ${hintPart}${payload} 🔐`;
  };

  ctx.findMockInlineSpans = (content: string) => {
    const regex =
      /(%%🔐γ\s+(?:💡([^💡\r\n]*)💡)?([A-Za-z0-9+/=]{16,})\s+🔐%%)|(🔐γ\s+(?:💡([^💡\r\n]*)💡)?([A-Za-z0-9+/=]{16,})\s+🔐)/gu;
    const found: Array<{
      index: number;
      start: number;
      end: number;
      hint: string;
      payload: string;
      hidden: boolean;
    }> = [];
    let match: RegExpExecArray | null;
    while ((match = regex.exec(content)) !== null) {
      const hidden = Boolean(match[1]);
      const hint = (hidden ? match[2] : match[5]) ?? '';
      const payload = (hidden ? match[3] : match[6]) ?? '';
      found.push({
        index: found.length,
        start: match.index,
        end: match.index + match[0].length,
        hint,
        payload,
        hidden,
      });
    }
    return found;
  };

  ctx.holdsSecrets = () =>
    ctx.sessionKeyring.size > 0 || ctx.unlockedNotes.size > 0 || ctx.revealedFragments.size > 0;

  ctx.lockEveryNote = (byHand = false) => {
    const held = ctx.holdsSecrets() || (byHand && ctx.windowsHideDrafts);
    ctx.windowsHideDrafts = !byHand && (held || ctx.windowsHideDrafts);
    ctx.unlockedNotes.clear();
    ctx.sessionKeyring.clear();
    ctx.revealedFragments.clear();
    if (held) ctx.emit({ type: 'encryption.locked', ...(byHand ? { byHand } : {}) });
  };

  ctx.setLocked = (locked: boolean) => {
    const changed = ctx.isLocked !== locked;
    ctx.isLocked = locked;
    if (locked) ctx.lockEveryNote();
    if (changed) ctx.emit({ type: 'lock.changed', locked });
  };

  ctx.buildLockStatus = (): LockStatus => {
    const now = Date.now();
    const retryAfterMs = ctx.retryUntilMs > now ? ctx.retryUntilMs - now : 0;
    const pinConfigured = ctx.mockPassphrase !== null;
    return {
      enabled: ctx.lockEnabled || pinConfigured || ctx.isLocked,
      locked: ctx.isLocked,
      encryptedVault: ctx.encryptedVault || ctx.encryptedNotes.size > 0,
      autoLockMinutes: ctx.autoLockMinutes,
      configured: pinConfigured,
      pinConfigured,
      idleTimeoutMinutes: ctx.autoLockMinutes,
      lockOnBackground: ctx.lockOnBackground,
      retryAfterMs,
      failedAttempts: ctx.failedAttempts,
      ...(ctx.lockHint ? { hint: ctx.lockHint } : {}),
      keyringCount: ctx.sessionKeyring.size,
      encryptedNotesOpen: ctx.holdsSecrets(),
    };
  };

  ctx.nextId = (prefix: string) => {
    ctx.idCounter += 1;
    return `${prefix}-${ctx.idCounter}`;
  };

  ctx.computeTaskCounts = (): TaskCounts => {
    const open = ctx.tasks.filter((t) => !t.done);
    return {
      all: ctx.tasks.length,
      open: open.length,
      overdue: open.filter((t) => t.overdue).length,
      today: open.filter((t) => t.section === 'today').length,
      reminder: open.filter((t) => Boolean(t.reminderLabel)).length,
      done: ctx.tasks.filter((t) => t.done).length,
    };
  };

  ctx.countAgents = () => ({
    waitingCount: ctx.threads.filter((th) => th.state === 'waiting').length,
    runningCount: ctx.threads.filter((th) => th.state === 'working').length,
  });

  ctx.buildTree = (): RpcResult<'tree.list'> => {
    const pageToRef = (p: PageDetail): TreePageRef => {
      const isEnc = ctx.encryptedNotes.has(p.id);
      const pageTasks = isEnc ? [] : ctx.tasks.filter((t) => t.pageId === p.id && !t.done);
      return {
        id: p.id,
        title: p.title,
        folderId: p.folderId,
        folderName: p.folderName,
        favorite: p.favorite,
        openTasks: pageTasks.length,
        overdueTasks: pageTasks.filter((t) => t.overdue).length,
        updatedAt: p.updatedAt,
        isJournal: p.folderId === 'folder-journals',
        ...(isEnc ? { encrypted: true } : {}),
      };
    };

    const folderOrder: Array<{
      id: string;
      name: string;
      systemKind?: TreeFolder['systemKind'];
    }> = [
      { id: 'folder-projects', name: 'Projekty', systemKind: 'pages' },
      { id: 'folder-notes', name: 'Notatki', systemKind: 'pages' },
      ...ctx.customFolders
        .filter(
          (cf) =>
            cf.id !== 'folder-projects' &&
            cf.id !== 'folder-notes' &&
            cf.id !== 'folder-journals' &&
            cf.id !== 'folder-templates',
        )
        .map((cf) => ({ id: cf.id, name: cf.name })),
      { id: 'folder-journals', name: 'Dziennik', systemKind: 'journals' },
      { id: 'folder-templates', name: 'Szablony', systemKind: 'templates' },
    ];

    const allRefs = Array.from(ctx.pages.values()).map(pageToRef);
    if (ctx.settings.showAllFileTypes) {
      allRefs.push(
        {
          id: 'Projekty/Board.canvas',
          title: 'Board.canvas',
          folderId: 'folder-projects',
          folderName: 'Projekty',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: 'dziś',
          fileKind: 'canvas',
        },
        {
          id: 'Projekty/Books.base',
          title: 'Books.base',
          folderId: 'folder-projects',
          folderName: 'Projekty',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: 'dziś',
          fileKind: 'base',
        },
        {
          id: 'Projekty/Spec.pdf',
          title: 'Spec.pdf',
          folderId: 'folder-projects',
          folderName: 'Projekty',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: 'dziś',
          fileKind: 'pdf',
        },
        {
          id: 'Projekty/Sketch.excalidraw.md',
          title: 'Sketch',
          folderId: 'folder-projects',
          folderName: 'Projekty',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: 'dziś',
          fileKind: 'excalidraw',
        },
        {
          id: 'assets/logo.png',
          title: 'logo.png',
          folderId: 'assets',
          folderName: 'assets',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: 'dziś',
          fileKind: 'attachment',
        },
      );
      if (!folderOrder.some((f) => f.id === 'assets')) {
        folderOrder.push({ id: 'assets', name: 'assets' });
      }
    }
    const folders: TreeFolder[] = folderOrder.map((f) => {
      const folderPages = allRefs.filter((p) => p.folderId === f.id);
      return {
        id: f.id,
        name: f.name,
        systemKind: f.systemKind,
        pageCount: folderPages.length,
        pages: folderPages,
      };
    });

    const counts = ctx.computeTaskCounts();
    return {
      folders,
      favorites: allRefs.filter((p) => p.favorite),
      recent: allRefs.filter((p) => !p.isJournal && !p.fileKind).slice(0, 4),
      totalPages: allRefs.length,
      openTasks: counts.open,
      overdueTasks: counts.overdue,
    };
  };

  ctx.buildJournal = (): RpcResult<'journal.list'> => {
    const journalIds = ['journal-2026-12-07', 'journal-2026-12-06', 'journal-2026-12-04'];
    const shortDates: Record<string, string> = {
      'journal-2026-12-07': '2026-12-07',
      'journal-2026-12-06': '2026-12-06',
      'journal-2026-12-04': '2026-12-04',
    };
    const days: JournalDay[] = [];
    for (const id of journalIds) {
      const page = ctx.pages.get(id);
      if (!page) continue;
      const date = shortDates[id] ?? '2026-12-07';
      days.push({
        date,
        pageId: page.id,
        heading: page.title,
        shortDate: date,
        isToday: id === 'journal-2026-12-07',
        blocks: page.blocks.map((b) => ({ ...b })),
      });
    }
    const counts = ctx.computeTaskCounts();
    const agentCounts = ctx.countAgents();
    return {
      days,
      totalDaysWithNotes: 42,
      todaySummary: {
        date: '2026-12-07',
        nextAlarm: ctx.nextAlarm,
        overdueCount: counts.overdue,
        waitingAgentsCount: agentCounts.waitingCount,
      },
    };
  };

  ctx.buildTasksList = (p: TasksListParams = {}): RpcResult<'tasks.list'> => {
    const filter: TaskFilter = p.filter ?? 'all';
    const query = p.query ?? '';
    const normQuery = normalizeForMatch(query.trim());
    const availableTags = Array.from(new Set(ctx.tasks.flatMap((t) => t.tags))).sort();
    const pageMap = new Map<string, TaskPageOption>();
    for (const item of ctx.tasks) {
      const existing = pageMap.get(item.pageId);
      if (existing) {
        existing.count += 1;
      } else {
        pageMap.set(item.pageId, { id: item.pageId, title: item.pageTitle, count: 1 });
      }
    }
    const availablePages = Array.from(pageMap.values());

    const filtered = ctx.tasks.filter((item) => {
      const status = item.status ?? (item.done ? 'done' : 'todo');
      if (p.statuses && p.statuses.length > 0) {
        if (!p.statuses.includes(status)) return false;
      } else if (filter === 'done') {
        if (!item.done) return false;
      } else {
        if (item.done) return false;
        if (filter === 'overdue' && !item.overdue) return false;
        if (filter === 'today' && item.section !== 'today') return false;
        if (filter === 'reminder' && !item.reminderLabel) return false;
      }
      if (p.priorities && p.priorities.length > 0) {
        if (!item.priority || !p.priorities.includes(item.priority)) return false;
      }
      if (p.tags && p.tags.length > 0) {
        const hit = p.tags.some((wt) => item.tags.some((t) => t.toLowerCase() === wt.toLowerCase()));
        if (!hit) return false;
      }
      if (p.pages && p.pages.length > 0 && !p.pages.includes(item.pageId)) {
        return false;
      }
      if (normQuery.length > 0) {
        const hay = normalizeForMatch(`${item.text} ${item.pageTitle} ${item.tags.join(' ')}`);
        if (!hay.includes(normQuery)) return false;
      }
      return true;
    });

    const sectionOrder: Array<{ key: TaskSectionKey; dateRange?: string }> = [
      { key: 'overdue' },
      { key: 'today', dateRange: 'pon 7 gru' },
      { key: 'tomorrow', dateRange: 'wt 8 gru' },
      { key: 'thisWeek', dateRange: 'śr 9 gru – nd 13 gru' },
      { key: 'later', dateRange: 'od pon 14 gru' },
    ];

    let sections: TaskSection[];
    if (p.groupBy === 'page') {
      const byPage = new Map<string, TaskItem[]>();
      for (const item of filtered) {
        const arr = byPage.get(item.pageTitle) ?? [];
        arr.push(item);
        byPage.set(item.pageTitle, arr);
      }
      sections = Array.from(byPage.entries()).map(([label, items]) => ({
        key: 'later',
        label,
        items,
      }));
    } else if (p.groupBy === 'priority') {
      const order: Array<{ val: TaskItem['priority']; label: string }> = [
        { val: 'high', label: 'High priority' },
        { val: 'medium', label: 'Medium priority' },
        { val: 'low', label: 'Low priority' },
        { val: undefined, label: 'No priority' },
      ];
      sections = order
        .map((o) => ({
          key: 'later' as TaskSectionKey,
          label: o.label,
          items: filtered.filter((item) => item.priority === o.val),
        }))
        .filter((s) => s.items.length > 0);
    } else if (p.groupBy === 'tag') {
      const byTag = new Map<string, TaskItem[]>();
      for (const item of filtered) {
        if (item.tags.length === 0) {
          const arr = byTag.get('Untagged') ?? [];
          arr.push(item);
          byTag.set('Untagged', arr);
        } else {
          for (const tag of item.tags) {
            const arr = byTag.get(`#${tag}`) ?? [];
            arr.push(item);
            byTag.set(`#${tag}`, arr);
          }
        }
      }
      sections = Array.from(byTag.entries()).map(([label, items]) => ({
        key: 'later',
        label,
        items,
      }));
    } else {
      sections = sectionOrder
        .map((s) => ({
          key: s.key,
          dateRange: s.dateRange,
          items: filtered.filter((item) => item.section === s.key),
        }))
        .filter((s) => s.items.length > 0);
    }

    const qParts = ['type:tasks', filter === 'done' ? 'status:done' : 'status:open'];
    if (filter === 'overdue') qParts.push('due:overdue');
    if (filter === 'today') qParts.push('due:today');
    if (filter === 'reminder') qParts.push('has:reminder');
    for (const pr of p.priorities ?? []) qParts.push(`priority:${pr}`);
    for (const tg of p.tags ?? []) qParts.push(`tag:${tg}`);
    if (query.trim()) qParts.push(query.trim());

    return {
      sections,
      counts: ctx.computeTaskCounts(),
      availableTags,
      availablePages,
      queryText: qParts.join(' '),
    };
  };

  ctx.lookFields = () => ({
    dark: ctx.settings.dark,
    newLook: ctx.settings.newLook,
    accent: ctx.settings.accent,
    outlineStyle: ctx.settings.outlineStyle,
    reduceMotion: ctx.settings.reduceMotion,
    themeMode: ctx.settings.themeMode,
    customAccent: ctx.settings.customAccent,
    lightSurface: ctx.settings.lightSurface,
    darkSurface: ctx.settings.darkSurface,
    interfaceScale: ctx.settings.interfaceScale,
    density: ctx.settings.density,
    uiFont: ctx.settings.uiFont,
    readingFont: ctx.settings.readingFont,
    monoFont: ctx.settings.monoFont,
  });

  ctx.getPageOrThrow = (pageId: string): PageDetail => {
    const page = ctx.pages.get(pageId);
    if (!page) {
      throw new Error(`Page not found: ${pageId}`);
    }
    return page;
  };

  ctx.unwrittenDay = (pageId: string): PageDetail | null => {
    const date =
      /^journal-(\d{4}-\d{2}-\d{2})$/.exec(pageId)?.[1] ??
      (PERIODIC_PATH.test(pageId) ? pageId.slice('journals/'.length, -'.md'.length) : undefined);
    if (!date) return null;
    return {
      id: pageId,
      title: date,
      folderId: 'folder-journals',
      folderName: 'Dziennik',
      mode: 'outline',
      favorite: false,
      updatedAt: '',
      properties: [],
      tags: [],
      blocks: [],
      content: '',
      unwritten: true,
    };
  };

  ctx.notePeriodicWritten = (path: string) => {
    const match = PERIODIC_PATH.exec(path);
    if (!match || ctx.periodicEntries.some((entry) => entry.path === path)) return;
    const [, year, week, month] = match;
    ctx.periodicEntries.unshift({
      period: week ? 'weekly' : 'monthly',
      date: week ? (path === 'journals/2026-W50.md' ? '2026-12-07' : `${year}-01-01`) : `${year}-${month}-01`,
      label: path.slice('journals/'.length, -'.md'.length),
      path,
      exists: true,
      pageId: path,
    });
  };

  ctx.getPageOrUnwrittenDay = (pageId: string): PageDetail => {
    const page = ctx.pages.get(pageId) ?? ctx.unwrittenDay(pageId);
    if (!page) {
      throw new Error(`Page not found: ${pageId}`);
    }
    return page;
  };

const seedPage = (detail: Omit<PageDetail, 'content'> & { content?: string }) => {
  const normalizedBlocks = recomputeBlockMeta(detail.blocks, true);
  ctx.pages.set(detail.id, {
    ...detail,
    blocks: normalizedBlocks,
    content: detail.content ?? blocksToMarkdown(normalizedBlocks),
  });
};

  populateInitialPages(seedPage);
  populatePeriodicPages(seedPage);

ctx.historyStore.set('page-nocny2', [
  {
    entry: {
      id: 'snap-nocny2-2',
      timestampMs: Date.UTC(2026, 11, 7, 10, 45, 0),
      sizeBytes: 420,
      reason: 'edit',
    },
    content: [
      '## Jedno ciepłe światło i żywy margines',
      '- Prawdziwa czerń pod treścią notatki (`#000000`), pięć stopni powierzchni.',
      '  - Trzy głosy typografii: Literata, Inter i JetBrains Mono.',
      '## Powiązane dokumenty',
      '- Kontrakt powłoki opisany w [[Architektura Tauri]] #design/nocny2',
    ].join('\n'),
  },
  {
    entry: {
      id: 'snap-nocny2-1',
      timestampMs: Date.UTC(2026, 11, 6, 19, 10, 0),
      sizeBytes: 245,
      reason: 'edit',
    },
    content: [
      '## Jedno ciepłe światło',
      '- Wstępny szkic palety Nocny 2 z akcentem koralowym.',
      '- Brak obramowań 1 px — wyłącznie stopnie powierzchni.',
    ].join('\n'),
  },
]);

const seededMdencId = 'page-secret.mdenc';
const seededMdencPlaintext =
  '# Sejf haseł\n\n- Klucz odzyskiwania: BRULION-VAULT-2026\n- Szyfrowane w formacie Meld Encrypt 3.0\n';
ctx.encryptedNotes.set(seededMdencId, {
  password: 'brulion',
  hint: 'Hasło demo',
  plaintext: seededMdencPlaintext,
});
ctx.pages.set(seededMdencId, {
  id: seededMdencId,
  title: 'Sejf haseł',
  folderId: 'folder-notes',
  folderName: 'Notatki',
  mode: 'document',
  favorite: false,
  updatedAt: 'dzisiaj',
  properties: [],
  tags: [],
  blocks: [],
  content: '',
  encrypted: true,
  unlocked: false,
  encryptionHint: 'Hasło demo',
});

const seededInlinePayload = ctx.makeMockPayload();
ctx.inlineSecrets.set(seededInlinePayload, {
  password: 'brulion',
  plaintext: 'Poufny kod dostępu: 4829',
  hint: 'demo',
  hidden: true,
});
const seededInlineFrag = ctx.buildInlineFragment(seededInlinePayload, 'demo', true);
const seededInlineContent = `- Publiczny wstęp do notatki\n- ${seededInlineFrag}\n`;
ctx.pages.set('page-inline-secret', {
  id: 'page-inline-secret',
  title: 'Notatki prywatne',
  folderId: 'folder-notes',
  folderName: 'Notatki',
  mode: 'outline',
  favorite: false,
  updatedAt: 'dzisiaj',
  properties: [],
  tags: [],
  blocks: recomputeBlockMeta(markdownToBlocks('page-inline-secret', seededInlineContent)),
  content: seededInlineContent,
});

  if (options.seedConflictStatus) {
    ctx.syncStatus = {
      ...ctx.syncStatus,
      state: 'conflict',
      conflictCount: ctx.conflicts.length,
    };
  }

  return ctx;
}
