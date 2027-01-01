import { act, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { useAppStore } from '@/store/appStore';
import {
  BrulionClient,
  createMockTransport,
  RPC_METHOD_NAMES,
  type DestinationKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
} from './index';

type RpcContractSpec<M extends RpcMethodName> = {
  params: RpcParams<M>;
  /** Calls that must come first, giving the params (a token of theirs) in place of `params`. */
  prepare?: (client: BrulionClient) => Promise<RpcParams<M>>;
  validate?: (result: RpcResult<M>) => void;
  expectError?: RegExp;
};

type RpcContractMatrix = {
  [M in RpcMethodName]: RpcContractSpec<M>;
};

const RPC_CONTRACT_MATRIX: RpcContractMatrix = {
  'app.bootstrap': {
    params: {},
    validate: (res) => {
      expect(typeof res.platform).toBe('string');
      expect(['pl', 'en', 'de']).toContain(res.language);
      expect(typeof res.dark).toBe('boolean');
      expect(res.themeCssVars['--brulion-bg']).toBeTruthy();
      expect(Array.isArray(res.recentVaults)).toBe(true);
    },
  },
  'theme.getCssVariables': {
    params: { dark: true, newLook: true, accent: 'coral' },
    validate: (res) => {
      expect(res.dark).toBe(true);
      expect(res.accent).toBe('coral');
      expect(res.cssVars['--brulion-accent']).toBeTruthy();
    },
  },
  'theme.setAppearance': {
    params: { dark: false, outlineStyle: 'lines', accent: 'blue' },
    validate: (res) => {
      expect(res.dark).toBe(false);
      expect(res.outlineStyle).toBe('lines');
      expect(res.accent).toBe('blue');
      expect(res.cssVars['--brulion-bg']).toBeTruthy();
    },
  },
  'theme.resetLook': {
    params: {},
    validate: (res) => {
      expect(res.dark).toBe(true);
      expect(res.accent).toBe('coral');
      expect(res.cssVars['--brulion-bg']).toBeTruthy();
    },
  },
  'vault.status': {
    params: {},
    validate: (res) => {
      expect(typeof res.open).toBe('boolean');
      expect(res.name.length).toBeGreaterThan(0);
      expect(res.pageCount).toBeGreaterThan(0);
      expect(Array.isArray(res.recentVaults)).toBe(true);
    },
  },
  'vault.open': {
    params: { path: '~/Dokumenty/Prywatne' },
    validate: (res) => {
      expect(res.open).toBe(true);
      expect(res.path).toBe('~/Dokumenty/Prywatne');
    },
  },
  'vault.create': {
    params: { name: 'Parity Vault', path: '~/Brulion/parity-vault' },
    validate: (res) => {
      expect(res.open).toBe(true);
      expect(res.name).toBe('Parity Vault');
      expect(res.path).toBe('~/Brulion/parity-vault');
    },
  },
  'vault.close': {
    params: {},
    validate: (res) => {
      expect(res.closed).toBe(true);
    },
  },
  'vault.delete': {
    params: { path: '~/Dokumenty/Prywatne', deleteFiles: false },
    validate: (res) => {
      expect(res.deletedPath).toBe('~/Dokumenty/Prywatne');
      expect(res.filesDeleted).toBe(false);
      expect(Array.isArray(res.status.recentVaults)).toBe(true);
    },
  },
  'vault.openDocs': {
    params: {},
    validate: (res) => {
      expect(res.isDocsVault).toBe(true);
      expect(res.welcomePageId).toBeTruthy();
      expect(res.status.open).toBe(true);
    },
  },
  'tree.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.folders)).toBe(true);
      expect(res.folders.length).toBeGreaterThan(0);
      expect(res.totalPages).toBeGreaterThan(0);
    },
  },
  'folder.create': {
    params: { name: 'Projekty ąćęłńóśźż' },
    validate: (res) => {
      expect(res.folderId).toBe('Projekty ąćęłńóśźż');
      expect(res.folderName).toBe('Projekty ąćęłńóśźż');
      expect(res.path).toBe('Projekty ąćęłńóśźż');
    },
  },
  'folder.rename': {
    params: { folderId: 'folder-projects', name: 'Żółw' },
    validate: (res) => {
      expect(res.oldPath).toBe('Projekty');
      expect(res.path).toBe('Żółw');
      expect(res.folderId).toBe('Żółw');
      expect(Array.isArray(res.rewritten)).toBe(true);
    },
  },
  'folder.move': {
    params: { folderId: 'folder-projects', targetFolderId: 'folder-pages' },
    validate: (res) => {
      expect(res.oldPath).toBe('Projekty');
      expect(res.path).toBe('Projekty');
      expect(Array.isArray(res.rewritten)).toBe(true);
    },
  },
  'folder.delete': {
    params: { folderId: 'folder-projects' },
    validate: (res) => {
      expect(res.deleted).toBe(true);
      expect(res.path).toBe('Projekty');
      expect(res.trashPath.startsWith('.trash/')).toBe(true);
    },
  },
  'journal.list': {
    params: { limit: 10 },
    validate: (res) => {
      expect(Array.isArray(res.days)).toBe(true);
      expect(res.days.length).toBeGreaterThan(0);
      expect(res.todaySummary.date).toBeTruthy();
    },
  },
  'journal.dayPage': {
    params: { date: '2026-12-01' },
    validate: (res) => {
      // A day without a note: where its note will be, and that it is not there yet.
      expect(res).toEqual({ date: '2026-12-01', pageId: 'journal-2026-12-01', exists: false });
    },
  },
  'page.read': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.id).toBe('page-nocny2');
      expect(res.title.length).toBeGreaterThan(0);
      expect(Array.isArray(res.blocks)).toBe(true);
    },
  },
  'page.write': {
    params: { pageId: 'page-nocny2', content: '- Parity check block #parity' },
    validate: (res) => {
      expect(res.id).toBe('page-nocny2');
      expect(res.content).toContain('Parity check block');
      expect(res.blocks.length).toBeGreaterThan(0);
    },
  },
  'page.append': {
    params: { pageId: 'page-nocny2', text: 'Parity appended paragraph', separator: 'blankLine' },
    validate: (res) => {
      expect(res.page.id).toBe('page-nocny2');
      expect(res.page.content).toMatch(/\n\nParity appended paragraph\n$/);
      expect(res.created).toBe(false);
      expect(res.undo.appended).toBe('\n\nParity appended paragraph\n');
    },
  },
  'page.unappend': {
    params: {
      pageId: 'page-nocny2',
      appended: ' oraz harmonogram w [[Plan wydania 0.35]]',
      replaced: '',
    },
    validate: (res) => {
      expect(res.deleted).toBe(false);
      expect(res.page?.content).toContain('Kontrakt powłoki opisany w [[Architektura Tauri]] #design');
      expect(res.page?.content).not.toContain('Plan wydania 0.35');
    },
  },
  'page.create': {
    params: { title: 'Parity Created Page' },
    validate: (res) => {
      expect(res.id).toBeTruthy();
      expect(res.title).toBe('Parity Created Page');
      expect(Array.isArray(res.blocks)).toBe(true);
    },
  },
  'page.followLink': {
    params: { target: 'Nowa strona z linku|alias', fromPageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBeTruthy();
      expect(res.title).toBe('Nowa strona z linku');
      expect(res.created).toBe(true);
    },
  },
  'page.rename': {
    params: { pageId: 'page-release', title: 'Renamed Release Page' },
    validate: (res) => {
      expect(res.id).toBe('page-release');
      expect(res.title).toBe('Renamed Release Page');
    },
  },
  'page.move': {
    params: { pageId: 'page-release', folderId: 'folder-projects' },
    validate: (res) => {
      expect(res.id).toBe('page-release');
      expect(res.folderId).toBe('folder-projects');
      expect(res.folderName).toBe('Projekty');
    },
  },
  'page.delete': {
    params: { pageId: 'page-release' },
    validate: (res) => {
      expect(res.deleted).toBe(true);
      expect(res.pageId).toBe('page-release');
    },
  },
  'page.backlinks': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(Array.isArray(res.linked)).toBe(true);
      expect(Array.isArray(res.unlinked)).toBe(true);
    },
  },
  'page.outline': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'page.richBlocks': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(Array.isArray(res.calcBlocks)).toBe(true);
      expect(Array.isArray(res.inlineCalcs)).toBe(true);
      expect(Array.isArray(res.tables)).toBe(true);
      expect(Array.isArray(res.dataviews)).toBe(true);
      expect(Array.isArray(res.diagrams)).toBe(true);
      expect(Array.isArray(res.charts)).toBe(true);
      expect(Array.isArray(res.transclusions)).toBe(true);
    },
  },
  'page.toggleFavorite': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(typeof res.favorite).toBe('boolean');
    },
  },
  'page.setProperty': {
    params: { pageId: 'page-nocny2', key: 'status', value: 'verified' },
    validate: (res) => {
      expect(res.properties).toContainEqual({ key: 'status', value: 'verified' });
    },
  },
  'page.deleteProperty': {
    params: { pageId: 'page-nocny2', key: 'status' },
    validate: (res) => {
      expect(Array.isArray(res.properties)).toBe(true);
      expect(res.properties.some((p) => p.key === 'status')).toBe(false);
    },
  },
  'editor.open': {
    params: { pageId: 'page-nocny2', mode: 'outline' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(res.mode).toBe('outline');
      expect(Array.isArray(res.blocks)).toBe(true);
    },
  },
  'editor.command': {
    params: {
      pageId: 'page-nocny2',
      command: { type: 'appendBlock', text: 'Parity appended line' },
    },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(res.blocks.some((b) => b.text === 'Parity appended line')).toBe(true);
    },
  },
  'editor.blocks': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(Array.isArray(res.blocks)).toBe(true);
    },
  },
  'tasks.list': {
    params: { filter: 'all' },
    validate: (res) => {
      expect(Array.isArray(res.sections)).toBe(true);
      expect(typeof res.counts.open).toBe('number');
    },
  },
  'tasks.toggle': {
    params: { taskId: 'task-1' },
    validate: (res) => {
      expect(res.task.id).toBe('task-1');
      expect(typeof res.task.done).toBe('boolean');
    },
  },
  'tasks.add': {
    params: { text: 'Parity task item', due: 'today' },
    validate: (res) => {
      expect(res.task.text).toBe('Parity task item');
      expect(typeof res.counts.all).toBe('number');
    },
  },
  'calendar.range': {
    params: { start: '2026-12-01', end: '2026-12-31', view: 'month' },
    validate: (res) => {
      expect(res.start).toBe('2026-12-01');
      expect(res.end).toBe('2026-12-31');
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'search.query': {
    params: { query: 'Nocny' },
    validate: (res) => {
      expect(res.query).toBe('Nocny');
      expect(Array.isArray(res.results)).toBe(true);
    },
  },
  'tags.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.tags)).toBe(true);
      expect(res.tags.length).toBeGreaterThan(0);
    },
  },
  'graph.data': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.nodes)).toBe(true);
      expect(Array.isArray(res.edges)).toBe(true);
    },
  },
  'commands.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.commands)).toBe(true);
      expect(res.commands.length).toBeGreaterThan(0);
      expect(Array.isArray(res.recentIds)).toBe(true);
      const goTasks = res.commands.find((c) => c.id === 'go-tasks');
      expect(goTasks?.shortcut).toBeUndefined();
      const newTab = res.commands.find((c) => c.id === 'new-tab');
      expect(newTab?.shortcut).toBe('Ctrl+T');
      expect(res.commands.some((c) => c.id === 'new-folder')).toBe(true);
      expect(res.commands.some((c) => c.id === 'move-page')).toBe(true);
    },
  },
  'commands.run': {
    params: { commandId: 'go-tasks' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.navigate?.destination).toBe('tasks');
    },
  },
  'tabs.state': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.tabs)).toBe(true);
      expect(res.tabs.length).toBeGreaterThan(0);
      expect(res.activeTabId).toBeTruthy();
    },
  },
  'tabs.open': {
    params: { target: { destination: 'tasks' }, title: 'Zadania', activate: true },
    validate: (res) => {
      expect(res.tabs.some((tab) => tab.target.destination === 'tasks')).toBe(true);
    },
  },
  'tabs.select': {
    params: { tabId: 'tab-journal' },
    validate: (res) => {
      expect(res.activeTabId).toBe('tab-journal');
    },
  },
  'tabs.close': {
    params: { tabId: 'tab-nocny2' },
    validate: (res) => {
      expect(res.tabs.some((tab) => tab.id === 'tab-nocny2')).toBe(false);
    },
  },
  'sync.status': {
    params: {},
    validate: (res) => {
      expect(typeof res.state).toBe('string');
      expect(typeof res.conflictCount).toBe('number');
    },
  },
  'sync.trigger': {
    params: {},
    validate: (res) => {
      expect(res.state).toBe('synced');
    },
  },
  'agents.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.threads)).toBe(true);
      expect(Array.isArray(res.devices)).toBe(true);
    },
  },
  'agents.send': {
    params: { message: 'Parity agent check', mode: 'notes' },
    validate: (res) => {
      expect(res.thread.id).toBeTruthy();
      expect(res.thread.messages.length).toBeGreaterThan(0);
    },
  },
  'agents.recordTurn': {
    params: {
      threadId: 'thread-parity-m9a',
      title: 'Parity M9A Thread',
      userMessage: 'Hello',
      assistantMessage: 'Hi there',
    },
    validate: (res) => {
      expect(res.thread.id).toBe('thread-parity-m9a');
      expect(res.thread.messages.length).toBeGreaterThanOrEqual(2);
    },
  },
  'agents.fork': {
    params: { threadId: 'thread-1', title: 'Forked Parity Thread' },
    validate: (res) => {
      expect(res.thread.id).toBeTruthy();
      expect(res.thread.parentThreadId).toBe('thread-1');
    },
  },
  'agents.rename': {
    params: { threadId: 'thread-2', title: 'Renamed Parity Thread' },
    validate: (res) => {
      expect(res.thread.title).toBe('Renamed Parity Thread');
    },
  },
  'agents.delete': {
    params: { threadId: 'thread-3' },
    validate: (res) => {
      expect(res.deleted).toBe(true);
      expect(res.threadId).toBe('thread-3');
    },
  },
  'settings.get': {
    params: {},
    validate: (res) => {
      expect(['pl', 'en', 'de']).toContain(res.language);
      expect(typeof res.dark).toBe('boolean');
    },
  },
  'settings.set': {
    params: { patch: { language: 'en' } },
    validate: (res) => {
      expect(res.language).toBe('en');
    },
  },
  'extensions.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.extensions)).toBe(true);
      expect(res.extensions.length).toBeGreaterThan(0);
    },
  },
  'extensions.toggle': {
    params: { id: 'ext-gym', enabled: false },
    validate: (res) => {
      expect(res.extension.id).toBe('ext-gym');
      expect(res.extension.enabled).toBe(false);
    },
  },
  'extensions.runCommand': {
    params: { extensionId: 'ext-gym', commandId: 'start' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.message).toBeTruthy();
    },
  },
  'backups.list': {
    params: {},
    validate: (res) => {
      expect(typeof res.enabled).toBe('boolean');
      expect(Array.isArray(res.backups)).toBe(true);
    },
  },
  'backups.create': {
    params: {},
    validate: (res) => {
      expect(res.created).toBe(true);
      expect(res.backup?.name).toBeTruthy();
    },
  },
  'backups.saveConfig': {
    params: { enabled: true, interval: 'weekly', keep: 7, skipIfUnchanged: true },
    validate: (res) => {
      expect(res.enabled).toBe(true);
      expect(res.interval).toBe('weekly');
      expect(res.keep).toBe(7);
    },
  },
  'backups.delete': {
    params: { backupName: 'brulion-2026-12-07-0800.tar.zst' },
    validate: (res) => {
      expect(typeof res.deleted).toBe('boolean');
      expect(Array.isArray(res.list.backups)).toBe(true);
    },
  },
  'backups.runScheduled': {
    params: {},
    validate: (res) => {
      expect(typeof res.decision).toBe('string');
      expect(typeof res.created).toBe('boolean');
    },
  },
  'backups.restoreFromFile': {
    params: { filePath: '/tmp/brulion-backup.zip', dryRun: true },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.dryRun).toBe(true);
    },
  },
  'io.formats': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.importFormats)).toBe(true);
      expect(Array.isArray(res.exportFormats)).toBe(true);
    },
  },
  'io.exportPlan': {
    params: { format: 'markdown', scope: 'vault' },
    validate: (res) => {
      expect(res.fileCount).toBeGreaterThan(0);
      expect(res.previewPath.length).toBeGreaterThan(0);
    },
  },
  'projects.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.projects)).toBe(true);
      expect(res.projects.length).toBeGreaterThan(0);
    },
  },
  'flashcards.due': {
    params: {},
    validate: (res) => {
      expect(typeof res.dueCount).toBe('number');
      expect(Array.isArray(res.cards)).toBe(true);
    },
  },
  'flashcards.review': {
    params: { cardId: 'fc-1', rating: 3 },
    validate: (res) => {
      expect(res.cardId).toBe('fc-1');
      expect(res.nextIntervalDays).toBeGreaterThan(0);
    },
  },
  'flashcards.undo': {
    params: { steps: [] },
    validate: (res) => {
      expect(typeof res.undone).toBe('boolean');
      expect(typeof res.stepsUndone).toBe('number');
    },
  },
  'habits.summary': {
    params: {},
    validate: (res) => {
      expect(res.today).toBeTruthy();
      expect(Array.isArray(res.habits)).toBe(true);
    },
  },
  'habits.toggle': {
    params: { habitId: 'hab-gym' },
    validate: (res) => {
      expect(res.habit.id).toBe('hab-gym');
      expect(typeof res.habit.completedToday).toBe('boolean');
    },
  },
  'canvas.read': {
    params: { canvasId: 'canvas-main' },
    validate: (res) => {
      expect(res.id).toBe('canvas-main');
      expect(Array.isArray(res.nodes)).toBe(true);
      expect(Array.isArray(res.edges)).toBe(true);
    },
  },
  'canvas.save': {
    params: {
      canvas: {
        id: 'canvas-main',
        title: 'Parity Canvas',
        nodes: [{ id: 'n1', x: 0, y: 0, width: 160, height: 80, text: 'Card' }],
        edges: [],
      },
    },
    validate: (res) => {
      expect(res.canvas.id).toBe('canvas-main');
      expect(res.change).toBe('changed');
      expect(res.canvas.nodes).toHaveLength(1);
    },
  },
  'conflicts.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.conflicts)).toBe(true);
      expect(res.conflicts.length).toBeGreaterThan(0);
    },
  },
  'conflicts.resolve': {
    params: { conflictId: 'conf-1', choice: 'local' },
    validate: (res) => {
      expect(res.resolved).toBe(true);
      expect(typeof res.remaining).toBe('number');
    },
  },
  'replace.preview': {
    params: { find: 'Tauri', replace: 'Tauri2' },
    validate: (res) => {
      expect(typeof res.totalMatches).toBe('number');
      expect(Array.isArray(res.files)).toBe(true);
    },
  },
  'replace.apply': {
    params: { find: 'Tauri', replace: 'Tauri2', pageIds: ['page-tauri'] },
    validate: (res) => {
      expect(res.replacedCount).toBeGreaterThan(0);
      expect(res.modifiedPages).toBe(1);
      expect(res.changed).toEqual([]);
      expect(res.failed).toEqual([]);
      expect(typeof res.undoToken).toBe('string');
    },
  },
  'replace.undo': {
    params: { token: 'replace-1' },
    prepare: async (client) => {
      const done = await client.call('replace.apply', { find: 'Tauri', replace: 'Tauri2' });
      return { token: done.undoToken ?? '' };
    },
    validate: (res) => {
      expect(res.restoredPages).toBeGreaterThan(0);
      expect(res.changed).toEqual([]);
      expect(res.failed).toEqual([]);
    },
  },
  'attachments.list': {
    params: { kind: 'all' },
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
      expect(res.items.length).toBeGreaterThan(0);
      expect(res.totalBytes).toBeGreaterThan(0);
    },
  },
  'lock.status': {
    params: {},
    validate: (res) => {
      expect(typeof res.enabled).toBe('boolean');
      expect(typeof res.locked).toBe('boolean');
    },
  },
  'lock.lock': {
    params: {},
    validate: (res) => {
      expect(res.locked).toBe(true);
    },
  },
  'lock.unlock': {
    params: { passphrase: 'brulion' },
    validate: (res) => {
      expect(res.unlocked).toBe(true);
    },
  },
  'notifications.list': {
    params: {},
    validate: (res) => {
      expect(typeof res.unreadCount).toBe('number');
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'notifications.markAllRead': {
    params: {},
    validate: (res) => {
      expect(res.unreadCount).toBe(0);
    },
  },
  'trash.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
      expect(res.items.length).toBeGreaterThan(0);
      expect(res.items[0]?.trashPath.startsWith('.trash/')).toBe(true);
    },
  },
  'trash.restore': {
    params: { trashPath: '.trash/Stary szkic (20261206-181500).md' },
    validate: (res) => {
      expect(res.restoredPath.length).toBeGreaterThan(0);
      expect(res.pageId).toBeTruthy();
    },
  },
  'trash.deletePermanent': {
    params: { trashPath: '.trash/Stary szkic (20261206-181500).md' },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'trash.empty': {
    params: {},
    validate: (res) => {
      expect(typeof res.removedCount).toBe('number');
    },
  },
  'history.list': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(res.entries.length).toBeGreaterThan(0);
    },
  },
  'history.read': {
    params: { pageId: 'page-nocny2', snapshotId: 'snap-nocny2-1' },
    validate: (res) => {
      expect(res.snapshotId).toBe('snap-nocny2-1');
      expect(Array.isArray(res.diffLines)).toBe(true);
      expect(res.diffLines.length).toBeGreaterThan(0);
    },
  },
  'history.restore': {
    params: { pageId: 'page-nocny2', snapshotId: 'snap-nocny2-1' },
    validate: (res) => {
      expect(res.id).toBe('page-nocny2');
      expect(res.content.length).toBeGreaterThan(0);
    },
  },
  'cleanup.scan': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
      expect(typeof res.totalBytes).toBe('number');
    },
  },
  'cleanup.trash': {
    params: { paths: ['attachments/nieuzywany-zrzut.png'], evenIfUncertain: false },
    validate: (res) => {
      expect(res.trashedCount).toBe(1);
      expect(res.trashedPaths).toEqual(['attachments/nieuzywany-zrzut.png']);
    },
  },
  'periodic.list': {
    params: {},
    validate: (res) => {
      expect(res.currentWeekly.period).toBe('weekly');
      expect(res.currentMonthly.period).toBe('monthly');
      expect(Array.isArray(res.weekly)).toBe(true);
      expect(Array.isArray(res.monthly)).toBe(true);
    },
  },
  'periodic.open': {
    params: { period: 'weekly' },
    validate: (res) => {
      expect(res.period).toBe('weekly');
      expect(res.pageId.length).toBeGreaterThan(0);
      expect(res.label.length).toBeGreaterThan(0);
    },
  },
  'templates.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.templates)).toBe(true);
      expect(res.templates.length).toBeGreaterThan(0);
    },
  },
  'templates.createPage': {
    params: { templatePath: 'templates/Spotkanie.md', title: 'Przegląd Q1' },
    validate: (res) => {
      expect(res.pageId.length).toBeGreaterThan(0);
      expect(res.path.length).toBeGreaterThan(0);
    },
  },
  'templates.saveFromPage': {
    params: { pageId: 'page-nocny2', templateName: 'Szablon projektu' },
    validate: (res) => {
      expect(res.name).toBe('Szablon projektu');
      expect(res.templatePath).toContain('templates/');
    },
  },
  'stats.summary': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.page?.pageId).toBe('page-nocny2');
      expect(res.page?.words).toBeGreaterThan(0);
      expect(res.vault.totalPages).toBeGreaterThan(0);
      expect(typeof res.vault.currentJournalStreakDays).toBe('number');
    },
  },
  'page.qr': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(res.parts.length).toBeGreaterThan(0);
      expect(res.parts[0]?.rows.length).toBe(res.parts[0]?.size);
    },
  },
  'lock.configure': {
    params: { idleTimeoutMinutes: 10, lockOnBackground: true },
    validate: (res) => {
      expect(res.idleTimeoutMinutes).toBe(10);
      expect(res.lockOnBackground).toBe(true);
      expect(typeof res.pinConfigured).toBe('boolean');
    },
  },
  'lock.activity': {
    params: { event: 'activity' },
    validate: (res) => {
      expect(typeof res.locked).toBe('boolean');
      expect(typeof res.retryAfterMs).toBe('number');
    },
  },
  'encryption.status': {
    params: { pageId: 'page-secret.mdenc' },
    validate: (res) => {
      expect(res.pageId).toBe('page-secret.mdenc');
      expect(res.isEncryptedNote).toBe(true);
      expect(res.isUnlocked).toBe(false);
      expect(Array.isArray(res.inlineSpans)).toBe(true);
    },
  },
  'encryption.unlockNote': {
    params: { pageId: 'page-secret.mdenc', password: 'brulion' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.page?.id).toBe('page-secret.mdenc');
      expect(res.page?.unlocked).toBe(true);
    },
  },
  'encryption.lockNote': {
    params: {},
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.keyringCount).toBe(0);
    },
  },
  'encryption.encryptNote': {
    params: { pageId: 'page-nocny2', password: 'secret-pass', hint: 'podpowiedz' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.pageId).toContain('.mdenc');
      expect(res.page?.encrypted).toBe(true);
    },
  },
  'encryption.decryptNotePermanently': {
    params: { pageId: 'page-secret.mdenc', password: 'brulion' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.pageId).not.toContain('.mdenc');
      expect(res.page?.content.length).toBeGreaterThan(0);
    },
  },
  'encryption.encryptInline': {
    params: {
      pageId: 'page-nocny2',
      text: 'Tajny tekst',
      password: 'inline-secret',
      hint: 'klucz',
      hidden: true,
    },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.fragment).toContain('🔐γ');
      expect(res.page.id).toBe('page-nocny2');
    },
  },
  'encryption.decryptInline': {
    params: {
      pageId: 'page-inline-secret',
      spanIndex: 0,
      password: 'brulion',
      permanent: false,
    },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.plaintext).toBeTruthy();
    },
  },
  'dates.parse': {
    params: { phrase: 'jutro o 9', locale: 'pl' },
    validate: (res) => {
      expect(res.matched).toBe(true);
      expect(res.isoDate).toBe('2026-12-08');
      expect(res.time).toBe('09:00');
      expect(res.alarmToken).toContain('⏰!');
    },
  },
  'vim.feed': {
    params: { text: 'hello world', line: 0, column: 0, key: 'w' },
    validate: (res) => {
      expect(res.handled).toBe(true);
      expect(res.mode).toBe('normal');
      expect(res.column).toBeGreaterThan(0);
    },
  },
  'vim.reset': {
    params: {},
    validate: (res) => {
      expect(res.mode).toBe('normal');
    },
  },
  'comments.list': {
    params: { pageId: 'page-nocny2' },
    validate: (res) => {
      expect(res.pageId).toBe('page-nocny2');
      expect(Array.isArray(res.threads)).toBe(true);
    },
  },
  'comments.add': {
    params: { pageId: 'page-nocny2', body: 'Parity comment', author: 'Ania' },
    validate: (res) => {
      expect(res.openCount).toBeGreaterThan(0);
      expect(res.threads.some((th) => th.root.body === 'Parity comment')).toBe(true);
    },
  },
  'comments.resolve': {
    params: { pageId: 'page-nocny2', commentId: 'cmt-seed-1', resolved: true },
    validate: (res) => {
      expect(res.threads.some((th) => th.root.id === 'cmt-seed-1' && th.resolved)).toBe(true);
    },
  },
  'comments.delete': {
    params: { pageId: 'page-nocny2', commentId: 'cmt-seed-1' },
    validate: (res) => {
      expect(res.threads.some((th) => th.root.id === 'cmt-seed-1')).toBe(false);
    },
  },
  'themes.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.pages)).toBe(true);
      expect(res.pages.length).toBeGreaterThan(0);
    },
  },
  'themes.apply': {
    params: { themePath: 'Motyw Sepia.md' },
    validate: (res) => {
      expect(res.activeThemePath).toBe('Motyw Sepia.md');
      expect(res.appliedTokens).toBeGreaterThan(0);
      expect(res.cssVariables['--brulion-accent']).toBeTruthy();
    },
  },
  'drawing.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.drawings)).toBe(true);
      expect(res.drawings.length).toBeGreaterThan(0);
    },
  },
  'drawing.read': {
    params: { path: 'assets/szkic-nocny2.svg' },
    validate: (res) => {
      expect(res.path).toBe('assets/szkic-nocny2.svg');
      expect(Array.isArray(res.elements)).toBe(true);
      expect(res.hash).not.toBe('');
    },
  },
  'drawing.save': {
    params: {
      name: 'Parity Sketch',
      width: 800,
      height: 500,
      darkBacking: true,
      elements: [
        {
          id: 'el-1',
          kind: 'rect',
          x: 20,
          y: 20,
          width: 120,
          height: 80,
          points: [],
          strokeColor: '#ff7a66',
          strokeWidth: 2,
        },
      ],
    },
    validate: (res) => {
      expect(res.path.startsWith('assets/')).toBe(true);
      expect(res.elementCount).toBe(1);
      expect(res.hash).not.toBe('');
    },
  },
  'drawing.importExcalidraw': {
    params: { sourcePath: 'Szkic.excalidraw.md', targetName: 'ParityImport' },
    validate: (res) => {
      expect(res.path).toBe('assets/ParityImport.svg');
      expect(res.elementCount).toBeGreaterThan(0);
    },
  },
  'canvas.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.canvases)).toBe(true);
    },
  },
  'bases.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.bases)).toBe(true);
    },
  },
  'bases.evaluate': {
    params: {},
    validate: (res) => {
      expect(typeof res.yaml).toBe('string');
      expect(Array.isArray(res.result.columns)).toBe(true);
    },
  },
  'bases.save': {
    params: { path: 'Parity.base', yaml: 'views:\n  - type: table\n    name: Table\n' },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'bases.saveCells': {
    params: {
      cells: [
        { rowPageId: 'page-nocny2', property: 'note.status', value: 'active', valueType: 'text' },
        { rowPageId: 'page-nocny2', property: 'priority', value: 'high', valueType: 'text' },
      ],
    },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.savedCount).toBe(2);
      expect(res.refusedCount).toBe(0);
      expect(res.modifiedPages).toBe(1);
      expect(res.results).toHaveLength(2);
    },
  },
  'properties.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.properties)).toBe(true);
    },
  },
  'properties.manage': {
    params: { action: 'setType', key: 'status', valueType: 'text' },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'bookmarks.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'bookmarks.save': {
    params: { items: [{ id: 'bm-p', kind: 'file', title: 'Nocny 2', path: 'page-nocny2' }] },
    validate: (res) => {
      expect(res.items).toHaveLength(1);
    },
  },
  'page.merge': {
    params: { sourcePageId: 'page-release', targetPageId: 'page-nocny2', deleteSource: true },
    validate: (res) => {
      expect(res.targetPage.id).toBe('page-nocny2');
      expect(res.deletedSource).toBe(true);
    },
  },
  'page.extract': {
    params: { sourcePageId: 'page-nocny2', title: 'Extracted Note', selection: 'Nocny 2' },
    validate: (res) => {
      expect(res.createdPage.title).toBe('Extracted Note');
    },
  },
  'page.createUnique': {
    params: { titleSuffix: 'Idea' },
    validate: (res) => {
      expect(res.title).toContain('Idea');
    },
  },
  'page.random': {
    params: {},
    validate: (res) => {
      expect(res.pageId).toBeTruthy();
    },
  },
  'page.linkMention': {
    params: { sourcePageId: 'page-nocny2', targetPageId: 'page-tauri' },
    validate: (res) => {
      expect(res.linked).toBe(true);
    },
  },
  'page.saveAttachment': {
    params: { filename: 'clip.webm', base64Data: 'SGVsbG8=' },
    validate: (res) => {
      expect(res.path).toContain('clip.webm');
    },
  },
  'templates.insert': {
    params: { templatePath: 'templates/meeting.md', title: 'Plan' },
    validate: (res) => {
      expect(res.expanded).toContain('Plan');
    },
  },
  'snippets.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.snippets)).toBe(true);
    },
  },
  'snippets.save': {
    params: { name: 'parity-snip', css: '.x { opacity: 1; }', enabled: true },
    validate: (res) => {
      expect(res.snippets.some((s) => s.name === 'parity-snip')).toBe(true);
    },
  },
  'snippets.toggle': {
    params: { name: 'readable-headers', enabled: true },
    validate: (res) => {
      expect(Array.isArray(res.snippets)).toBe(true);
    },
  },
  'snippets.delete': {
    params: { name: 'readable-headers' },
    validate: (res) => {
      expect(Array.isArray(res.snippets)).toBe(true);
    },
  },
  'hotkeys.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.bindings)).toBe(true);
    },
  },
  'hotkeys.set': {
    params: { commandId: 'go-bases', keys: 'Ctrl+Shift+B' },
    validate: (res) => {
      expect(res.bindings.some((b) => b.commandId === 'go-bases')).toBe(true);
    },
  },
  'workspaces.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.workspaces)).toBe(true);
    },
  },
  'workspaces.save': {
    params: { name: 'Focus', stateJson: '{}' },
    validate: (res) => {
      expect(res.workspaces.some((w) => w.name === 'Focus')).toBe(true);
    },
  },
  'graph.saveConfig': {
    params: {
      config: {
        colorGroups: [],
        showTags: true,
        showAttachments: false,
        showOrphans: true,
        showArrows: false,
        centerStrength: 0.5,
        repelStrength: 10,
        linkStrength: 0.8,
        linkDistance: 120,
      },
    },
    validate: (res) => {
      expect(res.showTags).toBe(true);
    },
  },
  'format.convert': {
    params: { normalizeYamlProperties: true, dryRun: true },
    validate: (res) => {
      expect(res.dryRun).toBe(true);
    },
  },
  'tabs.pin': {
    params: { tabId: 'tab-journal', pinned: true },
    validate: (res) => {
      expect(Array.isArray(res.tabs)).toBe(true);
    },
  },
  'backups.restore': {
    params: { backupName: 'Brulion-2026-12-08.zip', dryRun: true },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'tasks.update': {
    params: { taskId: 'task-1', due: 'tomorrow', priority: 'high' },
    validate: (res) => {
      expect(res.task.id).toBe('task-1');
    },
  },
  'tasks.timeSummary': {
    params: { range: 'week', group: 'task' },
    validate: (res) => {
      expect(Array.isArray(res.rows)).toBe(true);
    },
  },
  'tasks.savedQueries': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.queries)).toBe(true);
    },
  },
  'tasks.saveQuery': {
    params: { name: 'Urgent', queryText: 'type:tasks priority:high', priorities: ['high'] },
    validate: (res) => {
      expect(res.queries.some((q) => q.name === 'Urgent')).toBe(true);
    },
  },
  'tasks.deleteQuery': {
    params: { id: 'missing-q' },
    validate: (res) => {
      expect(typeof res.deleted).toBe('boolean');
    },
  },
  'habits.create': {
    params: { name: 'Hydrate', scheduleKind: 'daily', kind: 'numeric', targetValue: 2, unit: 'L' },
    validate: (res) => {
      expect(res.habit.name).toBe('Hydrate');
    },
  },
  'habits.update': {
    params: { habitId: 'hab-gym', targetPerWeek: 5 },
    validate: (res) => {
      expect(res.habit.id).toBe('hab-gym');
    },
  },
  'habits.delete': {
    params: { habitId: 'hab-gym' },
    validate: (res) => {
      expect(res.deleted).toBe(true);
    },
  },
  'habits.log': {
    params: { habitId: 'hab-gym', state: 'done' },
    validate: (res) => {
      expect(res.habit.id).toBe('hab-gym');
    },
  },
  'flashcards.stats': {
    params: {},
    validate: (res) => {
      expect(typeof res.totalCards).toBe('number');
    },
  },
  'flashcards.getSettings': {
    params: {},
    validate: (res) => {
      expect(typeof res.singleLineSeparator).toBe('string');
    },
  },
  'flashcards.saveSettings': {
    params: { typeAnswer: true },
    validate: (res) => {
      expect(res.typeAnswer).toBe(true);
    },
  },
  'flashcards.fitFsrs': {
    params: { fromDefaults: true },
    validate: (res) => {
      expect(typeof res.needed).toBe('number');
    },
  },
  'flashcards.saveOcclusion': {
    params: {
      pageId: 'page-nocny2',
      image: 'serce.png',
      imageLine: 4,
      masks: [{ group: 1, x: 1000, y: 1000, width: 2000, height: 1500, label: 'Przedsionek' }],
    },
    validate: (res) => {
      expect(res.masks).toBe(1);
      expect(res.changed).toBe(true);
    },
  },
  'gym.summary': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.catalog)).toBe(true);
    },
  },
  'gym.logSet': {
    params: { exercise: 'Back Squat', weight: 100, reps: 5 },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'gym.startPlan': {
    params: { planPageId: 'page-plan-a' },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'gym.toggleExercise': {
    params: { pageId: 'journal-2026-12-05', line: 4 },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'gym.logWeight': {
    params: { weight: 81.2, bodyFatPct: 17.5 },
    validate: (res) => {
      expect(res.ok).toBe(true);
    },
  },
  'gym.exercises': {
    params: { query: 'przysiad', locale: 'pl' },
    validate: (res) => {
      expect(res.total).toBeGreaterThan(0);
      expect(res.items[0]!.id).toBe('back-squat');
      expect(res.muscles.length).toBeGreaterThan(0);
    },
  },
  'qr.encode': {
    params: { title: 'Pairing Key', text: 'abcd-efgh-ijkl' },
    validate: (res) => {
      expect(res.parts.length).toBeGreaterThan(0);
    },
  },
  'qr.receive': {
    params: { title: 'Scanned Parity', text: '# Hello QR', target: 'page' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.path).toContain('.md');
    },
  },
  'io.analyzeCsv': {
    params: { files: [{ path: 'demo.csv', contentBase64: 'VGl0bGUsUmF0aW5nCkR1bmUsNQo=' }] },
    validate: (res) => {
      expect(res.files.length).toBe(1);
      expect(res.files[0]?.rowCount).toBe(1);
    },
  },
  'io.importFiles': {
    params: {
      importerId: 'markdown',
      files: [{ path: 'hello.md', contentBase64: 'IyBIZWxsbwo=' }],
      targetFolder: 'Imported',
      dryRun: true,
    },
    validate: (res) => {
      expect(res.dryRun).toBe(true);
      expect(res.importedPages).toBe(1);
    },
  },
  'io.exportPage': {
    params: { pageId: 'page-nocny2', format: 'pdf', paperSize: 'a4' },
    validate: (res) => {
      expect(res.format).toBe('pdf');
      expect(res.sizeBytes).toBeGreaterThan(0);
    },
  },
  'spell.check': {
    params: { text: 'Hello wrold', languages: ['en'] },
    validate: (res) => {
      expect(typeof res.enabled).toBe('boolean');
      expect(Array.isArray(res.marks)).toBe(true);
    },
  },
  'spell.checkBatch': {
    params: { texts: ['Hello wrold', 'Zażółć gęślą jaźń'], languages: ['en', 'pl'] },
    validate: (res) => {
      expect(typeof res.enabled).toBe('boolean');
      expect(Array.isArray(res.results)).toBe(true);
      expect(res.results).toHaveLength(2);
    },
  },
  'spell.suggest': {
    params: { word: 'wrold' },
    validate: (res) => {
      expect(res.word).toBe('wrold');
      expect(Array.isArray(res.suggestions)).toBe(true);
    },
  },
  'spell.addWord': {
    params: { word: 'brulionx' },
    validate: (res) => {
      expect(res.dictionaryWords).toContain('brulionx');
    },
  },
  'spell.ignoreWord': {
    params: { word: 'typoignore' },
    validate: (res) => {
      expect(typeof res.enabled).toBe('boolean');
    },
  },
  'spell.getConfig': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.languages)).toBe(true);
      expect(typeof res.available).toBe('boolean');
      expect(Array.isArray(res.dictionaries)).toBe(true);
    },
  },
  'spell.setConfig': {
    params: { enabled: true, languages: ['en', 'pl'] },
    validate: (res) => {
      expect(res.enabled).toBe(true);
    },
  },
  'writing.presets': {
    params: {},
    validate: (res) => {
      expect(res.presets.length).toBeGreaterThan(0);
    },
  },
  'writing.diff': {
    params: { before: 'Hello world', after: 'Hello Brulion' },
    validate: (res) => {
      expect(Array.isArray(res.changes)).toBe(true);
    },
  },
  'writing.request': {
    params: { action: 'rewrite', preset: 'shorter', text: 'Zażółć gęślą jaźń' },
    validate: (res) => {
      expect(res.problem).toBe('');
      expect(typeof res.message).toBe('string');
    },
  },
  'writing.finish': {
    params: { action: 'rewrite', text: 'Zażółć gęślą jaźń', answer: 'Zażółć jaźń' },
    validate: (res) => {
      expect(typeof res.result).toBe('string');
      expect(Array.isArray(res.diff)).toBe(true);
    },
  },
  'editor.blockRefs': {
    params: { query: '', limit: 10 },
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'editor.headings': {
    params: { query: '' },
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'editor.inputRule': {
    params: { text: 'a ->', cursor: 4, typed: 1, sourceMode: false },
    validate: (res) => {
      expect(res.matched).toBe(true);
      expect(res.replace).toBe('→');
    },
  },
  'editor.pasteHtml': {
    params: {
      html: '<ul><li><a href="https://example.pl">Zażółć</a></li><li><b>gęślą</b> jaźń</li></ul>',
      text: 'Zażółć\ngęślą jaźń',
    },
    validate: (res) => {
      expect(res.outcome).toBe('converted');
      expect(res.markdown).toBe('- [Zażółć](https://example.pl)\n- **gęślą** jaźń');
      expect(res.droppedImages).toBe(0);
    },
  },
  'table.mutate': {
    params: {
      pageId: 'page-nocny2',
      tableIndex: 0,
      op: { type: 'addRow' },
    },
    validate: (res) => {
      expect(res.page.id).toBe('page-nocny2');
      expect(res.richBlocks.pageId).toBe('page-nocny2');
    },
  },
  'table.exportCsv': {
    params: { pageId: 'page-nocny2', tableIndex: 0 },
    validate: (res) => {
      expect(typeof res.csv).toBe('string');
    },
  },
  'journal.capture': {
    params: { text: 'Kupić chleb żytni jutro o 18' },
    validate: (res) => {
      expect(res.kind).toBe('reminder');
      expect(res.text).toBe('Kupić chleb żytni');
      expect(res.when).toBe('2026-12-08 18:00');
      expect(typeof res.path).toBe('string');
    },
  },
  'journal.dayContext': {
    params: { date: '2026-12-07' },
    validate: (res) => {
      expect(res.date).toBe('2026-12-07');
      expect(Array.isArray(res.yearAgo)).toBe(true);
    },
  },
  'pages.listMeta': {
    params: {},
    validate: (res) => {
      expect(res.pages.length).toBeGreaterThan(0);
    },
  },
  'pages.bulkAction': {
    params: { action: 'favorite', pageIds: ['page-nocny2'] },
    validate: (res) => {
      expect(res.affected).toBeGreaterThanOrEqual(1);
      expect(res.deletedPageIds).toEqual([]);
    },
  },
  'tags.rename': {
    params: { oldTag: 'brulion', newTag: 'brulion-core' },
    validate: (res) => {
      expect(Array.isArray(res.tags)).toBe(true);
    },
  },
  'tags.blocks': {
    params: { tag: 'brulion' },
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'search.savedList': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'search.save': {
    params: { name: 'My Tasks', query: 'tag:rust', semantic: false },
    validate: (res) => {
      expect(res.items.some((s) => s.name === 'My Tasks')).toBe(true);
    },
  },
  'search.delete': {
    params: { id: 'ss-open-rust' },
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
    },
  },
  'vault.getConfig': {
    params: {},
    validate: (res) => {
      expect(res.journalsFolder).toBeTruthy();
      expect(res.journalFileFormat).toBeTruthy();
      expect(res.journalPreview).toBeTruthy();
    },
  },
  'vault.setConfig': {
    params: { journalsFolder: 'daily', weekStartsOn: 7 },
    validate: (res) => {
      expect(res.journalsFolder).toBe('daily');
      expect(res.weekStartsOn).toBe(7);
    },
  },
  'layout.get': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.railItems)).toBe(true);
      expect(res.maxBottomTabs).toBe(5);
      expect(res.dslText).toContain('#rail(');
    },
  },
  'layout.set': {
    params: { sidebarHidden: true, tabBar: false },
    validate: (res) => {
      expect(res.sidebarHidden).toBe(true);
      expect(res.tabBar).toBe(false);
    },
  },
  'layout.reset': {
    params: {},
    validate: (res) => {
      expect(res.sidebarHidden).toBe(false);
      expect(res.tabBar).toBe(true);
    },
  },
  'extensions.getSource': {
    params: { id: 'ext-habits' },
    validate: (res) => {
      expect(res.id).toBe('ext-habits');
      expect(res.builtIn).toBe(true);
      expect(res.source).toBe('');
      expect(res.filePath).toBeUndefined();
    },
  },
  'extensions.saveSource': {
    params: { id: 'ext-habits', source: '-- custom\nreturn {}' },
    expectError: /Plugin Kernel Stage 2/,
  },
  'extensions.restoreBuiltIn': {
    params: { id: 'ext-habits' },
    expectError: /Plugin Kernel Stage 2/,
  },
  'hotkeys.resetAll': {
    params: {},
    validate: (res) => {
      expect(res.bindings).toEqual([]);
    },
  },
  'media.modelsStatus': {
    params: {},
    validate: (res) => {
      expect(res.semanticModels.length).toBeGreaterThan(0);
      expect(res.whisperModels.length).toBeGreaterThan(0);
    },
  },
  'media.modelAction': {
    params: { kind: 'semantic', modelId: 'bge-small-en-v1.5-q4', action: 'download' },
    validate: (res) => {
      expect(res.semanticModels.some((m) => m.id === 'bge-small-en-v1.5-q4' && m.installed)).toBe(true);
    },
  },
  'widgets.snapshot': {
    params: { locked: false },
    validate: (res) => {
      expect(res.version).toBe(1);
      expect(res.snapshotJson.length).toBeGreaterThan(2);
    },
  },
  'widgets.applyInbox': {
    params: {
      actionsJson: JSON.stringify([{ id: 'w1', kind: 'task', text: 'Buy milk' }]),
      doneItems: [{ id: 'd1', path: 'Dom.md', line: 3, title: 'Kupić żółty ser ąę' }],
    },
    validate: (res) => {
      expect(res.applied).toBe(1);
      expect(res.doneToggled).toBe(1);
      expect(res.failed).toBe(0);
      expect(res.appliedIds).toEqual(['w1', 'd1']);
    },
  },
  'macros.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.macros)).toBe(true);
      expect(res.macros.length).toBeGreaterThan(0);
    },
  },
  'macros.save': {
    params: { name: 'Meeting Header', body: '## {{arg1}} — {{date}}' },
    validate: (res) => {
      expect(res.macro.trigger).toBe('meeting-header');
      expect(res.macros.some((m) => m.trigger === 'meeting-header')).toBe(true);
    },
  },
  'macros.delete': {
    params: { id: 'nonexistent-macro' },
    validate: (res) => {
      expect(res.deleted).toBe(false);
    },
  },
  'macros.expand': {
    params: { source: '{{today}}' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.state).toBe('ok');
      expect(res.expanded).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    },
  },
  'extensions.approvalReview': {
    params: { id: 'silownia' },
    validate: (res) => {
      expect(res.hash).toBeTruthy();
      expect(Array.isArray(res.diffLines)).toBe(true);
    },
  },
  'extensions.approveVersion': {
    params: { id: 'silownia', expectedHash: '' },
    validate: (res) => {
      expect(res.outcome).toBe('ok');
    },
  },
  'extensions.getSettings': {
    params: { extensionId: 'silownia' },
    validate: (res) => {
      expect(res.extensionId).toBe('silownia');
      expect(res.rows.length).toBeGreaterThan(0);
    },
  },
  'extensions.setSetting': {
    params: { extensionId: 'silownia', key: 'rest', value: 90 },
    validate: (res) => {
      expect(res.rows.find((r) => r.key === 'rest')?.value).toBe(90);
    },
  },
  'extensions.resetSettings': {
    params: { extensionId: 'silownia' },
    validate: (res) => {
      expect(res.extensionId).toBe('silownia');
    },
  },
  'extensions.contributions': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.items)).toBe(true);
      expect(res.items.length).toBeGreaterThan(0);
    },
  },
  'runtime.inspect': {
    params: {},
    validate: (res) => {
      expect(typeof res.runtime).toBe('string');
      expect(res.abiSupported).toEqual([1, 2]);
      expect(Array.isArray(res.plugins)).toBe(true);
      expect(res.plugins.some((p) => p.id === 'nawyki')).toBe(true);
    },
  },
  'plugin.docs.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.plugins)).toBe(true);
      expect(res.plugins.some((p) => p.id === 'nawyki')).toBe(true);
    },
  },
  'plugin.docs.read': {
    params: { id: 'nawyki', outline: true },
    validate: (res) => {
      expect(res.id).toBe('nawyki');
      expect(res.topic).toBe('README');
      expect(Array.isArray(res.outline)).toBe(true);
    },
  },
  'extensions.activateContribution': {
    params: { extension: 'silownia', id: 'quick-log-set', slot: 'sidebar' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.question?.kind).toBe('choose');
    },
  },
  'extensions.answerQuestion': {
    params: { serial: 0 },
    prepare: async (client) => {
      const item = { extension: 'silownia', id: 'quick-log-set', slot: 'sidebar' };
      const { question } = await client.call('extensions.activateContribution', item);
      return { serial: question!.serial, choice: question!.options[0]! };
    },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.nextQuestion?.kind).toBe('form');
    },
  },
  'extensions.sandboxRenderView': {
    params: { extensionId: 'silownia' },
    validate: (res) => {
      expect(res.ok).toBe(true);
      expect(res.runtime).toBe('wasm-sandbox');
    },
  },
  'extensions.sandboxEvalConsole': {
    params: { code: 'return #brulion.pages()' },
    validate: (res) => {
      expect(res.ok).toBe(false);
      expect(res.error).toContain('Luau scripting was removed');
    },
  },
  'reminders.snooze': {
    params: { pageId: 'journals/2026-12-13.md', line: 0, minutes: 15 },
    validate: (res) => {
      expect(typeof res.snoozed).toBe('boolean');
    },
  },
  'reminders.dismissMissed': {
    params: { id: 'missed-1' },
    validate: (res) => {
      expect(typeof res.dismissed).toBe('number');
    },
  },
  'plugins.profile.get': {
    params: {},
    validate: (res) => {
      expect(res.layers).toHaveLength(4);
      expect(Array.isArray(res.effectivePlugins)).toBe(true);
      expect(Array.isArray(res.effectiveToolsets)).toBe(true);
      expect(Array.isArray(res.presets)).toBe(true);
    },
  },
  'plugins.profile.setDeviceOverride': {
    params: { plugins: { nawyki: false } },
    validate: (res) => {
      expect(res.layers).toHaveLength(4);
      const nawyki = res.effectivePlugins.find((p) => p.id === 'nawyki');
      expect(nawyki?.enabled).toBe(false);
    },
  },
  'plugins.toolsets.set': {
    params: { scope: 'global', toolsetKey: 'silownia:workouts', enabled: false },
    validate: (res) => {
      expect(res.profile.layers).toHaveLength(4);
      const workouts = res.profile.effectiveToolsets.find((ts) => ts.key === 'silownia:workouts');
      expect(workouts?.enabled).toBe(false);
    },
  },
  'agents.presets.list': {
    params: {},
    validate: (res) => {
      expect(Array.isArray(res.presets)).toBe(true);
      expect(res.presets.some((p) => p.id === 'notes-writer')).toBe(true);
    },
  },
  'agents.presets.save': {
    params: {
      scope: 'device',
      preset: {
        id: 'custom-parity',
        label: 'Custom parity',
        description: 'Parity test preset.',
        mode: 'notes',
        notesAccess: true,
      },
    },
    validate: (res) => {
      expect(res.presets.some((p) => p.id === 'custom-parity')).toBe(true);
    },
  },
  'agents.presets.delete': {
    params: { id: 'custom-parity', scope: 'device' },
    prepare: async (client) => {
      await client.call('agents.presets.save', {
        scope: 'device',
        preset: { id: 'custom-parity', label: 'Custom parity' },
      });
      return { id: 'custom-parity', scope: 'device' };
    },
    validate: (res) => {
      expect(res.presets.some((p) => p.id === 'custom-parity')).toBe(false);
    },
  },
};

const DESTINATION_TEST_IDS: Record<DestinationKind, string> = {
  journal: 'journal-view',
  calendar: 'calendar-view',
  tasks: 'tasks-view',
  flashcards: 'flashcards-view',
  habits: 'habits-view',
  gym: 'gym-view',
  canvas: 'canvas-view',
  bases: 'bases-view',
  allPages: 'all-pages-view',
  tags: 'tags-view',
  graph: 'graph-view',
  search: 'search-view',
  attachments: 'attachments-view',
  agents: 'agents-view',
  projects: 'projects-view',
  extensions: 'extensions-view',
  extension: 'extension-host-view',
  settings: 'settings-view',
  page: 'page-view',
  pdf: 'pdf-view',
  webViewer: 'web-viewer-view',
};

describe('RPC protocol parity (243/243) & DestinationKind render contract', () => {
  // `RpcMethods` and `RPC_METHOD_NAMES` are generated from Rust's typed method table
  // (protocol.generated.ts), and the matrix's mapped type makes tsc demand an entry per method.
  it('covers every RPC method of the generated table', () => {
    const matrixMethods = Object.keys(RPC_CONTRACT_MATRIX).sort();

    expect(RPC_METHOD_NAMES).toHaveLength(243);
    expect(matrixMethods).toEqual([...RPC_METHOD_NAMES].sort());
  });

  it('handles every single one of the 243 RPC methods in createMockTransport() with well-shaped results', async () => {
    const methods = Object.keys(RPC_CONTRACT_MATRIX) as RpcMethodName[];

    for (const method of methods) {
      // Run each contract call against a clean transport so mutating methods (e.g. page.delete, vault.close)
      // never interfere with each other and every handler executes against seeded state.
      const client = new BrulionClient(createMockTransport());
      const spec = RPC_CONTRACT_MATRIX[method] as RpcContractSpec<typeof method>;
      const params = spec.prepare ? await spec.prepare(client) : spec.params;
      if (spec.expectError) {
        await expect(client.call(method, params)).rejects.toThrow(spec.expectError);
      } else {
        const result = await client.call(method, params);
        expect(result).toBeDefined();
        spec.validate?.(result);
      }
      client.dispose();
    }
  }, 30_000);

  it('rejects unknown RPC method names explicitly instead of silently falling through', async () => {
    const transport = createMockTransport();
    await expect(
      transport.call('unknown.nonexistentMethod' as RpcMethodName, {} as never),
    ).rejects.toThrow(/Unsupported RPC method/);
  });

  it('renders every single DestinationKind (21/21) cleanly inside AppShell with zero console errors', async () => {
    // `DESTINATION_TEST_IDS` is a `Record<DestinationKind, string>`: tsc demands every
    // destination of the generated union.
    expect(Object.keys(DESTINATION_TEST_IDS)).toHaveLength(21);

    Object.defineProperty(window, 'innerWidth', {
      writable: true,
      configurable: true,
      value: 1440,
    });
    window.dispatchEvent(new Event('resize'));

    const consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const client = new BrulionClient(createMockTransport());
      render(createElement(App, { client }));
      await screen.findByTestId('journal-view');

      for (const destination of Object.keys(DESTINATION_TEST_IDS) as DestinationKind[]) {
        await act(async () => {
          await useAppStore.getState().navigate(
            destination === 'page'
              ? { destination: 'page', pageId: 'page-nocny2' }
              : { destination },
          );
        });

        const view = await screen.findByTestId(DESTINATION_TEST_IDS[destination]);
        expect(view).toBeInTheDocument();
        expect(screen.getByRole('main')).toContainElement(view);
      }

      expect(consoleErrorSpy).not.toHaveBeenCalled();
    } finally {
      consoleErrorSpy.mockRestore();
    }
  }, 30_000);
});
