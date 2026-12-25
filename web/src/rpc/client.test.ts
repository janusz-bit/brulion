import { describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  createWasmTransport,
  NOCNY2_CSS_VARS,
  normalizeRpcError,
  PAPIER2_CSS_VARS,
  RpcCallError,
  type ShellEvent,
  type WasmBridge,
} from './index';
import { applyThemeCssVars } from '@/styles/theme';

describe('BrulionClient & RPC transports', () => {
  it('bootstraps with Nocny 2 dark palette and applies --brulion-* CSS variables to :root', async () => {
    const client = new BrulionClient(createMockTransport());
    const boot = await client.call('app.bootstrap', {});

    expect(boot.language).toBe('pl');
    expect(boot.dark).toBe(true);
    expect(boot.newLook).toBe(true);
    expect(boot.themeCssVars['--brulion-bg']).toBe('#000000');
    expect(boot.themeCssVars['--brulion-bg-rail']).toBe('#08080a');
    expect(boot.themeCssVars['--brulion-bg-pane']).toBe('#0e0e11');
    expect(boot.themeCssVars['--brulion-accent']).toBe('#ff7a66');
    expect(boot.themeCssVars['--brulion-focus-ring']).toBe('#9fc3e6');

    applyThemeCssVars(boot.themeCssVars, {
      dark: boot.dark,
      outlineStyle: boot.outlineStyle,
      reduceMotion: boot.reduceMotion,
    });

    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(document.documentElement.style.getPropertyValue('--brulion-bg')).toBe('#000000');
    expect(document.documentElement.style.getPropertyValue('--brulion-accent')).toBe('#ff7a66');
    expect(document.documentElement.style.getPropertyValue('--brulion-danger')).toBe('#ff5d7a');
  });

  it('switches appearance to Papier 2 light theme and emits theme.changed', async () => {
    const client = new BrulionClient(createMockTransport());
    const events: ShellEvent[] = [];
    const unsub = client.on('theme.changed', (ev) => events.push(ev));

    const res = await client.call('theme.setAppearance', {
      dark: false,
      outlineStyle: 'lines',
      accent: 'blue',
    });

    expect(res.dark).toBe(false);
    expect(res.outlineStyle).toBe('lines');
    expect(res.cssVars['--brulion-bg']).toBe(PAPIER2_CSS_VARS['--brulion-bg']);
    expect(res.cssVars['--brulion-accent']).toBe('#2a5fc0');
    expect(events).toHaveLength(1);

    applyThemeCssVars(res.cssVars, { dark: res.dark, outlineStyle: res.outlineStyle });
    expect(document.documentElement.dataset.theme).toBe('light');
    expect(document.documentElement.dataset.outlineStyle).toBe('lines');
    expect(document.documentElement.style.getPropertyValue('--brulion-bg')).toBe('#fbfcfd');
    unsub();
  });

  it('handles vault, page, editor, tasks, calendar, search, tags, graph, sync, and tabs RPCs', async () => {
    const client = new BrulionClient(createMockTransport());

    const vault = await client.call('vault.status', {});
    expect(vault.open).toBe(true);
    expect(vault.pageCount).toBeGreaterThan(4);

    const created = await client.call('page.create', { title: 'Testowa notatka' });
    expect(created.title).toBe('Testowa notatka');

    const written = await client.call('page.write', {
      pageId: created.id,
      content: '- ## Nagłówek\n- [ ] Sprawdzić [[Architektura Tauri]] #rust',
    });
    expect(written.blocks).toHaveLength(2);

    const outline = await client.call('page.outline', { pageId: created.id });
    expect(outline.items[0]?.text).toBe('Nagłówek');

    const editor = await client.call('editor.command', {
      pageId: created.id,
      command: { type: 'appendBlock', text: 'Dodatkowy punkt' },
    });
    expect(editor.blocks).toHaveLength(3);

    const search = await client.call('search.query', { query: 'zalozenia' });
    expect(search.results.some((r) => r.pageId === 'page-nocny2')).toBe(true);

    const tags = await client.call('tags.list', {});
    expect(tags.tags.some((t) => t.name === 'rust')).toBe(true);

    const graph = await client.call('graph.data', {});
    expect(graph.nodes.length).toBeGreaterThan(0);
    expect(graph.edges.length).toBeGreaterThan(0);

    const cal = await client.call('calendar.range', { start: '2026-12-01', end: '2026-12-31' });
    expect(cal.items.length).toBeGreaterThan(0);

    const syncEvents: ShellEvent[] = [];
    client.on('sync.status', (ev) => syncEvents.push(ev));
    const sync = await client.call('sync.trigger', {});
    expect(sync.state).toBe('synced');
    expect(syncEvents).toHaveLength(1);

    const tabs = await client.call('tabs.open', {
      target: { destination: 'page', pageId: created.id },
      title: created.title,
    });
    expect(tabs.tabs.some((tab) => tab.target.pageId === created.id)).toBe(true);
  });

  it('forwards calls and events cleanly across the WASM transport adapter seam', async () => {
    const holder: { fn: ((json: string) => void) | null } = { fn: null };
    const bridge: WasmBridge = {
      rpc: vi.fn((method: string, paramsJson: string) => {
        expect(method).toBe('theme.getCssVariables');
        expect(JSON.parse(paramsJson)).toEqual({ dark: true });
        return JSON.stringify({
          cssVars: NOCNY2_CSS_VARS,
          dark: true,
          newLook: true,
          accent: 'coral',
          outlineStyle: 'dots',
          reduceMotion: false,
        });
      }),
      subscribe: vi.fn((cb) => {
        holder.fn = cb;
        return () => {
          holder.fn = null;
        };
      }),
    };

    const client = new BrulionClient(createWasmTransport(bridge));
    expect(client.transportKind).toBe('wasm');

    const res = await client.call('theme.getCssVariables', { dark: true });
    expect(res.cssVars['--brulion-bg']).toBe('#000000');

    const received: ShellEvent[] = [];
    const unsub = client.on('toast', (ev) => received.push(ev));
    holder.fn?.(JSON.stringify({ type: 'toast', id: 't1', message: 'From WASM' }));
    expect(received).toEqual([{ type: 'toast', id: 't1', message: 'From WASM' }]);
    unsub();
  });

  it('executes all extended EditorCommand operations (insert, split, merge, delete, indent, outdent, move, undo, redo)', async () => {
    const client = new BrulionClient(createMockTransport());
    const page = await client.call('page.create', { title: 'Konspekt testowy' });
    const firstId = page.blocks[0]!.id;

    let state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'updateBlock', blockId: firstId, text: 'AlphaBeta' },
    });
    expect(state.blocks[0]?.text).toBe('AlphaBeta');

    // splitBlock at offset 5 -> "Alpha", "Beta"
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'splitBlock', blockId: firstId, offset: 5 },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'Beta']);
    const betaId = state.blocks[1]!.id;

    // insertBlockAfter -> "Alpha", "Beta", "Gamma"
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'insertBlockAfter', afterBlockId: betaId, text: 'Gamma' },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'Beta', 'Gamma']);
    const gammaId = state.blocks[2]!.id;

    // indentBlock on Beta -> Beta becomes child of Alpha
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'indentBlock', blockId: betaId },
    });
    expect(state.blocks[0]?.hasChildren).toBe(true);
    expect(state.blocks[1]?.indent).toBe(1);

    // outdentBlock on Beta -> indent returns to 0
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'outdentBlock', blockId: betaId },
    });
    expect(state.blocks[1]?.indent).toBe(0);

    // moveBlock up on Gamma -> Alpha, Gamma, Beta
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'moveBlock', blockId: gammaId, direction: 'up' },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'Gamma', 'Beta']);

    // moveBlock down on Gamma -> Alpha, Beta, Gamma
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'moveBlock', blockId: gammaId, direction: 'down' },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'Beta', 'Gamma']);

    // mergeWithPrevious on Gamma -> Alpha, BetaGamma
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'mergeWithPrevious', blockId: gammaId },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'BetaGamma']);

    // undo restores Alpha, Beta, Gamma
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'undo' },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'Beta', 'Gamma']);

    // redo reapplies merge -> Alpha, BetaGamma
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'redo' },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha', 'BetaGamma']);

    // deleteBlock removes BetaGamma
    state = await client.call('editor.command', {
      pageId: page.id,
      command: { type: 'deleteBlock', blockId: betaId },
    });
    expect(state.blocks.map((b) => b.text)).toEqual(['Alpha']);
  });

  it('handles page.toggleFavorite, page.setProperty, and page.deleteProperty', async () => {
    const client = new BrulionClient(createMockTransport());

    const toggledOn = await client.call('page.toggleFavorite', { pageId: 'page-release' });
    expect(toggledOn).toEqual({ pageId: 'page-release', favorite: true });
    const toggledOff = await client.call('page.toggleFavorite', { pageId: 'page-release' });
    expect(toggledOff).toEqual({ pageId: 'page-release', favorite: false });

    const added = await client.call('page.setProperty', {
      pageId: 'page-release',
      key: 'właściciel',
      value: 'zespół',
    });
    expect(added.properties).toContainEqual({ key: 'właściciel', value: 'zespół' });

    const updated = await client.call('page.setProperty', {
      pageId: 'page-release',
      key: 'właściciel',
      value: 'kasia',
    });
    expect(updated.properties).toContainEqual({ key: 'właściciel', value: 'kasia' });

    const removed = await client.call('page.deleteProperty', {
      pageId: 'page-release',
      key: 'właściciel',
    });
    expect(removed.properties.some((p) => p.key === 'właściciel')).toBe(false);
  });

  it('handles extensions.list, extensions.toggle, and extensions.runCommand', async () => {
    const client = new BrulionClient(createMockTransport());

    const list = await client.call('extensions.list', {});
    expect(list.extensions.length).toBeGreaterThanOrEqual(4);
    const gym = list.extensions.find((ext) => ext.name === 'Siłownia');
    expect(gym).toBeDefined();
    expect(gym?.enabled).toBe(true);
    expect(gym?.builtIn).toBe(true);
    expect(gym?.trusted).toBe(true);

    const runOk = await client.call('extensions.runCommand', {
      extensionId: gym!.id,
      commandId: gym!.commands[0]!.id,
    });
    expect(runOk.ok).toBe(true);
    expect(runOk.message).toContain('Siłownia');

    const disabled = await client.call('extensions.toggle', { id: gym!.id, enabled: false });
    expect(disabled.extension.enabled).toBe(false);

    const runBlocked = await client.call('extensions.runCommand', {
      extensionId: gym!.id,
      commandId: gym!.commands[0]!.id,
    });
    expect(runBlocked.ok).toBe(false);
  });

  it('handles backups.list and backups.create', async () => {
    const client = new BrulionClient(createMockTransport());

    const before = await client.call('backups.list', {});
    expect(before.enabled).toBe(true);
    expect(before.folder).toContain('.brulion-backups');
    expect(before.keep).toBeGreaterThan(0);
    const prevCount = before.backups.length;

    const created = await client.call('backups.create', {});
    expect(created.created).toBe(true);
    expect(created.backup?.complete).toBe(true);
    expect(created.backup?.sizeBytes).toBeGreaterThan(0);

    const after = await client.call('backups.list', {});
    expect(after.backups.length).toBe(prevCount + 1);
    expect(after.backups[0]?.name).toBe(created.backup?.name);
  });

  it('handles io.formats and io.exportPlan for vault and single-page scopes', async () => {
    const client = new BrulionClient(createMockTransport());

    const formats = await client.call('io.formats', {});
    expect(formats.importFormats.length).toBeGreaterThanOrEqual(3);
    expect(formats.exportFormats.length).toBeGreaterThanOrEqual(3);

    const vaultPlan = await client.call('io.exportPlan', {
      format: 'markdown',
      scope: 'vault',
    });
    expect(vaultPlan.fileCount).toBeGreaterThan(4);
    expect(vaultPlan.previewPath).toContain('brulion-vault');

    const pagePlan = await client.call('io.exportPlan', {
      format: 'pdf',
      scope: 'page',
      pageId: 'page-nocny2',
    });
    expect(pagePlan.fileCount).toBe(1);
    expect(pagePlan.previewPath).toMatch(/\.pdf$/);
    expect(pagePlan.summary).toContain('Nocny 2');
  });

  it('handles projects.list with live open agent thread counts', async () => {
    const client = new BrulionClient(createMockTransport());

    const res = await client.call('projects.list', {});
    expect(res.projects.length).toBeGreaterThanOrEqual(2);
    const brulion = res.projects.find((p) => p.name === 'brulion');
    expect(brulion).toBeDefined();
    expect(brulion?.branch).toBeTruthy();
    expect(brulion?.openThreads).toBe(2);
    expect(brulion?.worktreeCount).toBeGreaterThanOrEqual(1);
  });

  it('handles flashcards.due and flashcards.review across ratings 1–4', async () => {
    const client = new BrulionClient(createMockTransport());

    const initial = await client.call('flashcards.due', {});
    expect(initial.dueCount).toBe(initial.cards.length);
    expect(initial.cards.length).toBeGreaterThanOrEqual(4);
    const initialReviewed = initial.reviewedToday;

    const r1 = await client.call('flashcards.review', {
      cardId: initial.cards[0]!.id,
      rating: 1,
    });
    expect(r1.cardId).toBe(initial.cards[0]!.id);
    expect(r1.nextIntervalDays).toBe(1);
    expect(r1.remaining).toBe(initial.dueCount - 1);

    const r2 = await client.call('flashcards.review', {
      cardId: initial.cards[1]!.id,
      rating: 2,
    });
    expect(r2.nextIntervalDays).toBeGreaterThanOrEqual(2);
    expect(r2.remaining).toBe(initial.dueCount - 2);

    const r3 = await client.call('flashcards.review', {
      cardId: initial.cards[2]!.id,
      rating: 3,
    });
    expect(r3.nextIntervalDays).toBeGreaterThanOrEqual(3);

    const r4 = await client.call('flashcards.review', {
      cardId: initial.cards[3]!.id,
      rating: 4,
    });
    expect(r4.nextIntervalDays).toBeGreaterThanOrEqual(6);
    expect(r4.remaining).toBe(initial.dueCount - 4);

    const after = await client.call('flashcards.due', {});
    expect(after.reviewedToday).toBe(initialReviewed + 4);
    expect(after.dueCount).toBe(initial.dueCount - 4);
  });

  it('handles habits.summary and habits.toggle for today and historical dates', async () => {
    const client = new BrulionClient(createMockTransport());

    const summary = await client.call('habits.summary', {});
    expect(summary.today).toBe('2026-12-07');
    expect(summary.habits.length).toBeGreaterThanOrEqual(4);

    const gym = summary.habits.find((h) => h.id === 'hab-gym')!;
    expect(gym.last14Days).toHaveLength(14);
    expect(gym.completedToday).toBe(false);
    const streakBefore = gym.streak;

    const toggledToday = await client.call('habits.toggle', { habitId: gym.id });
    expect(toggledToday.habit.completedToday).toBe(true);
    expect(toggledToday.habit.streak).toBe(streakBefore + 1);
    expect(toggledToday.habit.last14Days[13]).toBe(true);

    // Toggle a historical day (3 days before today: 2026-12-04 -> index 10)
    const prevVal = toggledToday.habit.last14Days[10];
    const toggledPast = await client.call('habits.toggle', {
      habitId: gym.id,
      date: '2026-12-04',
    });
    expect(toggledPast.habit.last14Days[10]).toBe(!prevVal);
  });

  it('handles canvas.read and canvas.save persisting node and edge edits', async () => {
    const client = new BrulionClient(createMockTransport());

    const doc = await client.call('canvas.read', { canvasId: 'canvas-main' });
    expect(doc.id).toBe('canvas-main');
    expect(doc.nodes.length).toBeGreaterThanOrEqual(3);
    expect(doc.edges.length).toBeGreaterThanOrEqual(2);

    const updated = {
      ...doc,
      nodes: [
        ...doc.nodes,
        {
          id: 'cn-extra',
          x: 120,
          y: 360,
          width: 200,
          height: 90,
          text: 'Nowa karta z testu RPC',
          color: 'accent',
        },
      ],
    };

    const { canvas: saved } = await client.call('canvas.save', { canvas: updated });
    expect(saved.nodes.some((n) => n.id === 'cn-extra')).toBe(true);

    const { vaultPath } = await client.call('app.bootstrap', {});
    await client.call('canvas.save', { canvas: saved, vaultPath });
    await expect(
      client.call('canvas.save', { canvas: { ...saved, nodes: [] }, vaultPath: '/inny' }),
    ).rejects.toMatchObject({ code: 'other_vault' });
    const reread = await client.call('canvas.read', { canvasId: 'canvas-main' });
    expect(reread.nodes.find((n) => n.id === 'cn-extra')?.text).toBe('Nowa karta z testu RPC');
  });

  it('handles conflicts.list and conflicts.resolve for local, remote, and both choices', async () => {
    const client = new BrulionClient(createMockTransport());

    const list = await client.call('conflicts.list', {});
    expect(list.conflicts.length).toBeGreaterThanOrEqual(2);
    const first = list.conflicts[0]!;
    const second = list.conflicts[1]!;

    const resLocal = await client.call('conflicts.resolve', {
      conflictId: first.id,
      choice: 'local',
    });
    expect(resLocal).toEqual({ resolved: true, remaining: list.conflicts.length - 1 });

    const resBoth = await client.call('conflicts.resolve', {
      conflictId: second.id,
      choice: 'both',
    });
    expect(resBoth).toEqual({ resolved: true, remaining: list.conflicts.length - 2 });

    const resMissing = await client.call('conflicts.resolve', {
      conflictId: 'missing-id',
      choice: 'remote',
    });
    expect(resMissing.resolved).toBe(false);
  });

  it('updates sync.status when resolving conflicts in conflict state', async () => {
    const client = new BrulionClient(createMockTransport({ seedConflictStatus: true }));
    const syncEvents: ShellEvent[] = [];
    client.on('sync.status', (ev) => syncEvents.push(ev));

    const initialStatus = await client.call('sync.status', {});
    expect(initialStatus.state).toBe('conflict');
    expect(initialStatus.conflictCount).toBe(2);

    const { conflicts } = await client.call('conflicts.list', {});
    await client.call('conflicts.resolve', { conflictId: conflicts[0]!.id, choice: 'remote' });
    await client.call('conflicts.resolve', { conflictId: conflicts[1]!.id, choice: 'local' });

    const finalStatus = await client.call('sync.status', {});
    expect(finalStatus.state).toBe('synced');
    expect(finalStatus.conflictCount).toBe(0);
    expect(syncEvents.length).toBeGreaterThanOrEqual(2);
  });

  it('handles replace.preview and replace.apply with plain, case-sensitive, regex, and selective pageIds', async () => {
    const client = new BrulionClient(createMockTransport());

    const preview = await client.call('replace.preview', {
      find: 'tauri',
      replace: 'Tauri2',
      caseSensitive: false,
      regex: false,
    });
    expect(preview.totalMatches).toBeGreaterThanOrEqual(3);
    expect(preview.files.length).toBeGreaterThanOrEqual(2);
    expect(preview.files[0]?.samples[0]?.after).toContain('Tauri2');

    // Case-sensitive search for lowercase 'tauri' matches fewer or specific occurrences
    const casePreview = await client.call('replace.preview', {
      find: 'Tauri',
      replace: 'TAURI',
      caseSensitive: true,
      regex: false,
    });
    expect(casePreview.totalMatches).toBeGreaterThan(0);

    // Regex search with capture group
    const regexPreview = await client.call('replace.preview', {
      find: 'Nocny (2)',
      replace: 'Night $1',
      regex: true,
    });
    expect(regexPreview.totalMatches).toBeGreaterThan(0);
    expect(regexPreview.files.some((f) => f.samples.some((s) => s.after.includes('Night 2')))).toBe(
      true,
    );

    // Invalid regex throws cleanly
    await expect(
      client.call('replace.preview', { find: '[unclosed', replace: 'x', regex: true }),
    ).rejects.toThrow();

    // Apply selectively to only the first matched page
    const targetPageId = preview.files[0]!.pageId;
    const applied = await client.call('replace.apply', {
      find: 'tauri',
      replace: 'DesktopShell',
      caseSensitive: false,
      pageIds: [targetPageId],
    });
    expect(applied.modifiedPages).toBe(1);
    expect(applied.replacedCount).toBe(preview.files[0]!.count);

    const updatedPage = await client.call('page.read', { pageId: targetPageId });
    expect(updatedPage.content).toContain('DesktopShell');

    // Other matched pages remain untouched while targetPageId no longer matches 'tauri'
    const remainingPreview = await client.call('replace.preview', {
      find: 'tauri',
      replace: 'DesktopShell',
      caseSensitive: false,
    });
    expect(remainingPreview.files.some((f) => f.pageId === targetPageId)).toBe(false);
    expect(remainingPreview.files.length).toBe(preview.files.length - 1);
  });

  it('handles attachments.list across kind filters and OCR/title search queries', async () => {
    const client = new BrulionClient(createMockTransport());

    const all = await client.call('attachments.list', { kind: 'all' });
    expect(all.items.length).toBeGreaterThanOrEqual(6);
    expect(all.totalBytes).toBeGreaterThan(0);

    const images = await client.call('attachments.list', { kind: 'image' });
    expect(images.items.length).toBeGreaterThanOrEqual(2);
    expect(images.items.every((a) => a.kind === 'image' && Boolean(a.previewUrl))).toBe(true);

    const pdfs = await client.call('attachments.list', { kind: 'pdf' });
    expect(pdfs.items.length).toBeGreaterThanOrEqual(2);
    expect(pdfs.items.every((a) => a.kind === 'pdf' && (a.pageCount ?? 0) > 0 && Boolean(a.ocrSnippet))).toBe(true);

    const audio = await client.call('attachments.list', { kind: 'audio' });
    expect(audio.items.length).toBeGreaterThanOrEqual(1);
    expect(audio.items.every((a) => a.kind === 'audio')).toBe(true);

    const other = await client.call('attachments.list', { kind: 'other' });
    expect(other.items.length).toBeGreaterThanOrEqual(1);
    expect(other.items.every((a) => a.kind === 'other')).toBe(true);

    // Search by OCR snippet content
    const ocrMatch = await client.call('attachments.list', { query: '680 px' });
    expect(ocrMatch.items).toHaveLength(1);
    expect(ocrMatch.items[0]?.id).toBe('att-typography-pdf');
  });

  it('handles lock.status, lock.lock, lock.unlock, lock.configure, lock.activity and backoff', async () => {
    const client = new BrulionClient(createMockTransport());

    const initial = await client.call('lock.status', {});
    expect(initial).toMatchObject({
      enabled: true,
      locked: false,
      encryptedVault: true,
      autoLockMinutes: 15,
      configured: true,
      pinConfigured: true,
      idleTimeoutMinutes: 15,
      lockOnBackground: false,
      retryAfterMs: 0,
      failedAttempts: 0,
      keyringCount: 0,
    });

    const configured = await client.call('lock.configure', {
      idleTimeoutMinutes: 5,
      lockOnBackground: true,
    });
    expect(configured.idleTimeoutMinutes).toBe(5);
    expect(configured.lockOnBackground).toBe(true);

    const lockedRes = await client.call('lock.lock', {});
    expect(lockedRes).toEqual({ locked: true });
    expect((await client.call('lock.status', {})).locked).toBe(true);

    const wrong = await client.call('lock.unlock', { passphrase: 'wrong-password' });
    expect(wrong.unlocked).toBe(false);
    expect(wrong.error).toBeTruthy();
    expect(wrong.failedAttempts).toBe(1);
    expect((await client.call('lock.status', {})).locked).toBe(true);

    const ok = await client.call('lock.unlock', { passphrase: 'brulion' });
    expect(ok).toMatchObject({ unlocked: true, retryAfterMs: 0, failedAttempts: 0 });
    expect((await client.call('lock.status', {})).locked).toBe(false);

    await client.call('lock.activity', { event: 'background' });
    const bgLocked = await client.call('lock.activity', { event: 'foreground' });
    expect(bgLocked.locked).toBe(true);
  });

  it('handles encrypted .mdenc notes and inline Meld Encrypt fragments end to end', async () => {
    const client = new BrulionClient(createMockTransport());

    const lockedRead = await client.call('page.read', { pageId: 'page-secret.mdenc' });
    expect(lockedRead.encrypted).toBe(true);
    expect(lockedRead.unlocked).toBe(false);
    expect(lockedRead.content).toBe('');

    const unlocked = await client.call('encryption.unlockNote', {
      pageId: 'page-secret.mdenc',
      password: 'brulion',
    });
    expect(unlocked.ok).toBe(true);
    expect(unlocked.page?.unlocked).toBe(true);
    expect(unlocked.page?.content).toContain('BRULION-VAULT-2026');

    const inlineStatus = await client.call('encryption.status', { pageId: 'page-inline-secret' });
    expect(inlineStatus.inlineSpans).toHaveLength(1);
    expect(inlineStatus.inlineSpans[0]?.decryptedText).toBeUndefined();

    const revealed = await client.call('encryption.decryptInline', {
      pageId: 'page-inline-secret',
      spanIndex: 0,
      password: 'brulion',
      permanent: false,
    });
    expect(revealed.ok).toBe(true);
    expect(revealed.plaintext).toContain('4829');
  });

  it('handles notifications.list and notifications.markAllRead', async () => {
    const client = new BrulionClient(createMockTransport());

    const before = await client.call('notifications.list', {});
    expect(before.items.length).toBeGreaterThanOrEqual(5);
    expect(before.unreadCount).toBeGreaterThan(0);
    expect(before.items.some((n) => n.kind === 'reminder')).toBe(true);
    expect(before.items.some((n) => n.kind === 'agent')).toBe(true);
    expect(before.items.some((n) => n.kind === 'sync')).toBe(true);
    expect(before.items.some((n) => n.kind === 'backup')).toBe(true);

    const marked = await client.call('notifications.markAllRead', {});
    expect(marked).toEqual({ unreadCount: 0 });

    const after = await client.call('notifications.list', {});
    expect(after.unreadCount).toBe(0);
    expect(after.items.every((n) => n.read)).toBe(true);
  });

  it('handles vault.open and vault.create updating recentVaults list cleanly', async () => {
    const client = new BrulionClient(createMockTransport());

    const created = await client.call('vault.create', {
      name: 'Badania 2027',
      path: '~/Brulion/badania-2027',
    });
    expect(created.name).toBe('Badania 2027');
    expect(created.path).toBe('~/Brulion/badania-2027');
    expect(created.recentVaults[0]?.name).toBe('Badania 2027');

    const switched = await client.call('vault.open', { path: '~/Dokumenty/Prywatne' });
    expect(switched.name).toBe('Notatki prywatne');
    expect(switched.recentVaults[0]?.path).toBe('~/Dokumenty/Prywatne');
  });

  it('preserves blockId in mock comments RPCs and seeds a block-level comment', async () => {
    const client = new BrulionClient(createMockTransport());

    const page = await client.call('page.read', { pageId: 'page-nocny2' });
    const seededBlock = page.blocks.find((b) => b.id === 'p-n2-2');
    expect(seededBlock?.blockId).toBe('nocny-surfaces');

    const initial = await client.call('comments.list', { pageId: 'page-nocny2' });
    const pageThread = initial.threads.find((th) => th.root.id === 'cmt-seed-1');
    expect(pageThread).toBeDefined();
    expect(pageThread?.root.blockId).toBeUndefined();
    expect('blockId' in (pageThread?.root ?? {})).toBe(false);

    const seededBlockThread = initial.threads.find((th) => th.root.blockId === 'nocny-surfaces');
    expect(seededBlockThread).toBeDefined();
    expect(seededBlockThread?.root.id).toBe('cmt-seed-3');
    expect(seededBlockThread?.resolved).toBe(false);

    // Leading `^` is stripped and Polish diacritics are preserved across add / list / resolve / delete.
    const afterAdd = await client.call('comments.add', {
      pageId: 'page-nocny2',
      blockId: '^b3-diacritics',
      author: 'Zofia',
      quote: 'Trzy głosy typografii',
      body: 'Sprawdzić zażółć gęślą jaźń w Literacie.',
    });
    const addedThread = afterAdd.threads.find(
      (th) => th.root.body === 'Sprawdzić zażółć gęślą jaźń w Literacie.',
    );
    expect(addedThread).toBeDefined();
    expect(addedThread?.root.blockId).toBe('b3-diacritics');
    expect(addedThread?.root.quote).toBe('Trzy głosy typografii');

    const rootId = addedThread!.root.id;
    const afterReply = await client.call('comments.add', {
      pageId: 'page-nocny2',
      parentId: rootId,
      blockId: 'b3-diacritics',
      author: 'Piotr',
      body: 'Potwierdzone — polskie znaki ąćęłńóśźż wyglądają czysto.',
    });
    const threadWithReply = afterReply.threads.find((th) => th.root.id === rootId);
    expect(threadWithReply?.replies).toHaveLength(1);
    expect(threadWithReply?.replies[0]?.blockId).toBe('b3-diacritics');
    expect(threadWithReply?.replies[0]?.parentId).toBe(rootId);

    const listed = await client.call('comments.list', { pageId: 'page-nocny2' });
    expect(listed.threads.find((th) => th.root.id === rootId)?.root.blockId).toBe('b3-diacritics');

    const resolved = await client.call('comments.resolve', {
      pageId: 'page-nocny2',
      commentId: rootId,
      resolved: true,
    });
    const resolvedThread = resolved.threads.find((th) => th.root.id === rootId);
    expect(resolvedThread?.resolved).toBe(true);
    expect(resolvedThread?.root.blockId).toBe('b3-diacritics');
    expect(resolved.openCount).toBe(afterAdd.openCount - 1);

    // Blank blockId creates a page-level comment (blockId omitted).
    const afterBlank = await client.call('comments.add', {
      pageId: 'page-nocny2',
      blockId: '   ',
      body: 'Komentarz ogólny do strony',
    });
    const blankThread = afterBlank.threads.find((th) => th.root.body === 'Komentarz ogólny do strony');
    expect(blankThread?.root.blockId).toBeUndefined();
    expect('blockId' in (blankThread?.root ?? {})).toBe(false);

    // Invalid blockId is rejected like the Rust app shell (`[A-Za-z0-9-]+`).
    await expect(
      client.call('comments.add', {
        pageId: 'page-nocny2',
        blockId: 'bad_id',
        body: 'Niepoprawne id bloku',
      }),
    ).rejects.toMatchObject({ code: 'invalid_params' });
    await expect(
      client.call('comments.add', {
        pageId: 'page-nocny2',
        blockId: '^',
        body: 'Sam daszek',
      }),
    ).rejects.toMatchObject({ code: 'invalid_params' });

    const afterDelete = await client.call('comments.delete', {
      pageId: 'page-nocny2',
      commentId: rootId,
    });
    expect(afterDelete.threads.some((th) => th.root.id === rootId)).toBe(false);
    expect(afterDelete.threads.find((th) => th.root.id === 'cmt-seed-3')?.root.blockId).toBe(
      'nocny-surfaces',
    );
  });

  it('normalizes Tauri error objects, Error instances, JSON strings, and unknown objects without [object Object]', () => {
    const existing = new RpcCallError('Already normalized', 'custom_code');
    expect(normalizeRpcError(existing)).toBe(existing);

    const fromTauriObj = normalizeRpcError({
      code: 'vault_not_open',
      message: 'No vault is currently open',
    });
    expect(fromTauriObj).toBeInstanceOf(Error);
    expect(fromTauriObj).toBeInstanceOf(RpcCallError);
    expect(fromTauriObj.code).toBe('vault_not_open');
    expect(fromTauriObj.message).toBe('No vault is currently open');

    const fromError = normalizeRpcError(new Error('Disk full'));
    expect(fromError).toBeInstanceOf(RpcCallError);
    expect(fromError.message).toBe('Disk full');
    expect(fromError.code).toBeUndefined();

    const fromJsonString = normalizeRpcError(
      JSON.stringify({ code: 'vault_not_found', message: 'Vault folder not found: /missing' }),
    );
    expect(fromJsonString).toBeInstanceOf(RpcCallError);
    expect(fromJsonString.code).toBe('vault_not_found');
    expect(fromJsonString.message).toBe('Vault folder not found: /missing');

    const fromPlainString = normalizeRpcError('Permission denied');
    expect(fromPlainString.message).toBe('Permission denied');

    const fromUnknownObj = normalizeRpcError({ status: 500, detail: 'unexpected' });
    expect(fromUnknownObj.message).toBe('{"status":500,"detail":"unexpected"}');
    expect(fromUnknownObj.message).not.toContain('[object Object]');

    const circular: Record<string, unknown> = { reason: 'loop' };
    circular.self = circular;
    const fromCircular = normalizeRpcError(circular);
    expect(fromCircular.message).not.toContain('[object Object]');
    expect(fromCircular.message.length).toBeGreaterThan(0);

    const fromEmptyObj = normalizeRpcError({});
    expect(fromEmptyObj.message).not.toContain('[object Object]');
    expect(fromEmptyObj.message.length).toBeGreaterThan(0);
  });
});
