import type {
  BacklinkItem,
  BookmarkItemDto,
  CommentItemDto,
  DatesParseResult,
  EditorBlock,
  PageDetail,
  PeriodicNoteSummary,
  RpcParams,
  TemplateEntryDto,
} from '../../../protocol';
import { normalizeForMatch, recomputeBlockMeta, markdownToBlocks, extractHeadings } from '../blocks';
import { computeMockRichBlocks } from '../richBlocks';
import { RpcCallError } from '../../../client';
import { appendText, removeAppended, sameNoteText } from '../../pageAppendText';
import type { MockContext, MockHandlerMap } from '../types';

export type PagesMethod =
  | 'page.read'
  | 'page.write'
  | 'page.append'
  | 'page.unappend'
  | 'page.create'
  | 'page.followLink'
  | 'page.rename'
  | 'page.move'
  | 'page.delete'
  | 'page.backlinks'
  | 'page.outline'
  | 'page.richBlocks'
  | 'page.toggleFavorite'
  | 'page.setProperty'
  | 'page.deleteProperty'
  | 'page.merge'
  | 'page.extract'
  | 'page.createUnique'
  | 'page.random'
  | 'page.linkMention'
  | 'page.saveAttachment'
  | 'pages.listMeta'
  | 'pages.bulkAction'
  | 'journal.list'
  | 'journal.dayPage'
  | 'journal.capture'
  | 'journal.dayContext'
  | 'periodic.list'
  | 'periodic.open'
  | 'templates.list'
  | 'templates.createPage'
  | 'templates.saveFromPage'
  | 'templates.insert'
  | 'bookmarks.list'
  | 'bookmarks.save'
  | 'properties.list'
  | 'properties.manage'
  | 'comments.list'
  | 'comments.add'
  | 'comments.resolve'
  | 'comments.delete'
  | 'dates.parse'
  | 'format.convert';

export function createPagesHandlers(ctx: MockContext): Pick<MockHandlerMap, PagesMethod> {
  return {
    'page.read': (params) => {
    const p = params as RpcParams<'page.read'>;
    const page = ctx.getPageOrUnwrittenDay(p.pageId);
    const enc = ctx.encryptedNotes.get(page.id);
    if (enc) {
      if (!ctx.unlockedNotes.has(page.id)) {
        return {
          ...page,
          vaultPath: ctx.vaultPath,
          content: '',
          blocks: [],
          properties: [],
          tags: [],
          encrypted: true,
          unlocked: false,
          ...(enc.hint ? { encryptionHint: enc.hint } : {}),
        };
      }
      const blocks = recomputeBlockMeta(markdownToBlocks(page.id, enc.plaintext));
      return {
        ...page,
        vaultPath: ctx.vaultPath,
        content: enc.plaintext,
        blocks,
        encrypted: true,
        unlocked: true,
        ...(enc.hint ? { encryptionHint: enc.hint } : {}),
      };
    }
    return { ...page, vaultPath: ctx.vaultPath };
    },

    'page.write': (params) => {
    const p = params as RpcParams<'page.write'>;
    if (p.vaultPath !== undefined && p.vaultPath !== ctx.vaultPath) {
      throw new RpcCallError(
        'The notebook this note is in is not open: nothing was written',
        'other_vault',
      );
    }
    // A day without a note is written by this, its first change.
    const { unwritten: wasUnwritten, ...page } = ctx.getPageOrUnwrittenDay(p.pageId);
    const enc = ctx.encryptedNotes.get(page.id);
    if (enc && !ctx.unlockedNotes.has(page.id)) {
      throw new RpcCallError('Encrypted note must be unlocked before editing', 'note_locked');
    }
    if (p.baseContent !== undefined) {
      const current = enc ? enc.plaintext : page.content;
      if (!sameNoteText(p.baseContent, current)) {
        throw new RpcCallError(
          'The note changed since it was read; nothing was written',
          'conflict',
          { pageId: page.id, currentContent: current },
        );
      }
    }
    if (enc) {
      enc.plaintext = p.content;
      const updatedBlocks = recomputeBlockMeta(markdownToBlocks(page.id, p.content));
      const updated: PageDetail = {
        ...page,
        title: p.title?.trim() || page.title,
        content: p.content,
        blocks: updatedBlocks,
        updatedAt: 'teraz',
        encrypted: true,
        unlocked: true,
        ...(enc.hint ? { encryptionHint: enc.hint } : {}),
      };
      ctx.pages.set(page.id, updated);
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
      return { ...updated, vaultPath: ctx.vaultPath };
    }
    if (page.content !== p.content) {
      ctx.recordPageHistory(page.id, page.content, 'edit');
    }
    const updatedBlocks = recomputeBlockMeta(markdownToBlocks(page.id, p.content));
    const updated: PageDetail = {
      ...page,
      title: p.title?.trim() || page.title,
      content: p.content,
      blocks: updatedBlocks,
      updatedAt: 'teraz',
    };
    ctx.pages.set(page.id, updated);
    if (wasUnwritten) ctx.notePeriodicWritten(page.id);
    ctx.emit({
      type: 'vault.changed',
      vaultPath: ctx.vaultPath,
      reason: page.folderId === 'folder-journals' ? 'journal' : 'pages',
    });
    return { ...updated, vaultPath: ctx.vaultPath };
    },

    'page.append': async (params) => {
    const p = params as RpcParams<'page.append'>;
    if (!p.text.trim()) {
      throw new RpcCallError('page.append requires non-empty text', 'invalid_params');
    }
    const before = await ctx.call('page.read', { pageId: p.pageId });
    const created = before.unwritten === true;
    const next = appendText(before.content, p.text, (p.separator ?? 'blankLine') === 'blankLine');
    const page = await ctx.call('page.write', {
      pageId: p.pageId,
      content: next.content,
      baseContent: before.content,
    });
    return {
      page,
      created,
      undo: {
        pageId: page.id,
        appended: next.appended,
        replaced: next.replaced,
        ...(created ? { deleteIfRestoredTo: before.content } : {}),
      },
    };
    },

    'page.unappend': async (params) => {
    const p = params as RpcParams<'page.unappend'>;
    const current = await ctx.call('page.read', { pageId: p.pageId });
    const restored = current.unwritten
      ? null
      : removeAppended(current.content, p.appended, p.replaced ?? '');
    if (restored === null) {
      throw new RpcCallError(
        'The appended text was changed or removed since; nothing was undone',
        'conflict',
        { pageId: p.pageId, currentContent: current.content },
      );
    }
    if (p.deleteIfRestoredTo !== undefined && sameNoteText(p.deleteIfRestoredTo, restored)) {
      const deleted = await ctx.call('page.delete', { pageId: p.pageId });
      return { pageId: deleted.pageId, deleted: true };
    }
    const page = await ctx.call('page.write', {
      pageId: p.pageId,
      content: restored,
      baseContent: current.content,
    });
    return { pageId: page.id, deleted: false, page };
    },

    'page.create': (params) => {
    const p = params as RpcParams<'page.create'>;
    const id = ctx.nextId('page');
    const resolvedFolder = p.folderId ? ctx.resolveMockFolder(p.folderId) : { id: 'folder-notes', name: 'Notatki', path: '' };
    const folderId = resolvedFolder.id;
    const title =
      p.title?.trim() ||
      (ctx.settings.language === 'en' ? 'Untitled' : ctx.settings.language === 'de' ? 'Unbenannt' : 'Bez tytułu');
    const blocks: EditorBlock[] = [{ id: `${id}-b1`, indent: 0, text: '' }];
    const created: PageDetail = {
      id,
      title,
      folderId,
      folderName: resolvedFolder.name,
      mode: p.mode ?? ctx.settings.defaultNoteMode,
      favorite: false,
      updatedAt: 'teraz',
      properties: [],
      tags: [],
      blocks,
      content: '',
    };
    ctx.pages.set(id, created);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { ...created, vaultPath: ctx.vaultPath };
    },

    'page.followLink': (params) => {
    const p = params as RpcParams<'page.followLink'>;
    const name = ((p.target.split('|')[0] ?? '').split('#')[0] ?? '')
      .replace(/\\$/, '')
      .replace(/\.md$/i, '')
      .trim();
    if (!name) throw new Error('Link target cannot be empty');
    const fold = (text: string) =>
      text.normalize('NFD').replace(/\p{M}/gu, '').toLocaleLowerCase('pl');
    const existing = [...ctx.pages.values()].find(
      (page) => fold(page.title) === fold(name) || fold(page.id) === fold(name),
    );
    if (existing) {
      return { pageId: existing.id, title: existing.title, created: false };
    }
    if (/\.(?!md$)[a-z][a-z0-9]{1,4}$/i.test(name)) {
      throw new Error(`Attachment not found: ${name}`);
    }
    const id = ctx.nextId('page');
    const created: PageDetail = {
      id,
      title: name,
      folderId: 'folder-notes',
      folderName: 'Notatki',
      mode: ctx.settings.defaultNoteMode,
      favorite: false,
      updatedAt: 'teraz',
      properties: [],
      tags: [],
      blocks: [{ id: `${id}-b1`, indent: 0, text: '' }],
      content: '',
    };
    ctx.pages.set(id, created);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { pageId: id, title: name, created: true };
    },

    'page.rename': (params) => {
    const p = params as RpcParams<'page.rename'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const trimmed = p.title.trim() || page.title;
    const updated: PageDetail = { ...page, title: trimmed, updatedAt: 'teraz' };
    ctx.pages.set(page.id, updated);
    ctx.tabs = ctx.tabs.map((tab) =>
      tab.target.destination === 'page' && tab.target.pageId === page.id
        ? { ...tab, title: trimmed }
        : tab,
    );
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { ...updated, vaultPath: ctx.vaultPath };
    },

    'page.move': (params) => {
    const p = params as RpcParams<'page.move'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const target = ctx.resolveMockFolder(p.folderId);
    if (
      target.path &&
      target.id !== 'folder-projects' &&
      target.id !== 'folder-notes' &&
      target.id !== 'folder-journals' &&
      target.id !== 'folder-templates' &&
      !ctx.customFolders.some((f) => f.id === target.id)
    ) {
      ctx.customFolders.push({ id: target.id, name: target.name, path: target.path });
    }
    const updated: PageDetail = {
      ...page,
      folderId: target.id,
      folderName: target.name,
      updatedAt: 'teraz',
    };
    ctx.pages.set(page.id, updated);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { ...updated, vaultPath: ctx.vaultPath };
    },

    'page.delete': (params) => {
    const p = params as RpcParams<'page.delete'>;
    const existing = ctx.pages.get(p.pageId);
    const deleted = ctx.pages.delete(p.pageId);
    if (deleted && existing) {
      const trashPath = `.trash/${existing.title} (20261207-140000).md`;
      ctx.trashRecords.unshift({
        item: {
          trashPath,
          originalPath: `${existing.title}.md`,
          title: existing.title,
          deletedAt: '2026-12-07 14:00',
          sizeBytes: Math.max(32, existing.content.length),
        },
        page: existing,
      });
    }
    // Rust `page_delete`: when the active tab showed the deleted page, its left neighbour
    // (or the first tab) becomes active.
    const activeRemovedPos = ctx.tabs.findIndex(
      (tab) =>
        tab.id === ctx.activeTabId &&
        tab.target.destination === 'page' &&
        tab.target.pageId === p.pageId,
    );
    ctx.tabs = ctx.tabs.filter((tab) => !(tab.target.destination === 'page' && tab.target.pageId === p.pageId));
    if (activeRemovedPos >= 0 && ctx.tabs.length > 0) {
      ctx.activeTabId = ctx.tabs[Math.min(Math.max(0, activeRemovedPos - 1), ctx.tabs.length - 1)]!.id;
    }
    if (ctx.tabs.length === 0) {
      ctx.tabs = [{ id: 'tab-journal', title: 'Dziennik', target: { destination: 'journal' } }];
      ctx.activeTabId = 'tab-journal';
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { deleted, pageId: p.pageId };
    },

    'page.backlinks': (params) => {
    const p = params as RpcParams<'page.backlinks'>;
    const target = ctx.getPageOrUnwrittenDay(p.pageId);
    const linked: BacklinkItem[] = [];
    const unlinked: BacklinkItem[] = [];
    const normTitle = normalizeForMatch(target.title);
    for (const candidate of ctx.pages.values()) {
      if (candidate.id === target.id) continue;
      for (const block of candidate.blocks) {
        if (block.text.includes(`[[${target.title}]]`)) {
          linked.push({
            pageId: candidate.id,
            pageTitle: candidate.title,
            blockId: block.id,
            snippet: block.text,
            updatedAt: candidate.updatedAt,
          });
        } else if (normTitle.length > 3 && normalizeForMatch(block.text).includes(normTitle)) {
          unlinked.push({
            pageId: candidate.id,
            pageTitle: candidate.title,
            blockId: block.id,
            snippet: block.text,
            updatedAt: candidate.updatedAt,
          });
        }
      }
    }
    return { linked, unlinked };
    },

    'page.outline': (params) => {
    const p = params as RpcParams<'page.outline'>;
    const page = ctx.getPageOrUnwrittenDay(p.pageId);
    // As the shell: a locked note has no headings to show.
    const locked = ctx.encryptedNotes.has(page.id) && !ctx.unlockedNotes.has(page.id);
    return { items: locked ? [] : extractHeadings(page) };
    },

    'page.richBlocks': (params) => {
    const p = params as RpcParams<'page.richBlocks'>;
    const page = ctx.getPageOrUnwrittenDay(p.pageId);
    return computeMockRichBlocks(page, ctx.pages, ctx.settings.dark);
    },

    'page.toggleFavorite': (params) => {
    const p = params as RpcParams<'page.toggleFavorite'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const favorite = !page.favorite;
    ctx.pages.set(page.id, { ...page, favorite, updatedAt: 'teraz' });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { pageId: page.id, favorite };
    },

    'page.setProperty': (params) => {
    const p = params as RpcParams<'page.setProperty'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const key = p.key.trim();
    if (!key) {
      return { properties: [...page.properties] };
    }
    const value = p.value.trim();
    const existingIdx = page.properties.findIndex(
      (prop) => normalizeForMatch(prop.key) === normalizeForMatch(key),
    );
    if (p.onlyNew && existingIdx >= 0) {
      throw new RpcCallError(`The note already has a property '${key}'`, 'exists');
    }
    const nextProperties = [...page.properties];
    if (existingIdx >= 0) {
      nextProperties[existingIdx] = { key: nextProperties[existingIdx]!.key, value };
    } else {
      nextProperties.push({ key, value });
    }
    ctx.pages.set(page.id, { ...page, properties: nextProperties, updatedAt: 'teraz' });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { properties: nextProperties };
    },

    'page.deleteProperty': (params) => {
    const p = params as RpcParams<'page.deleteProperty'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const nextProperties = page.properties.filter(
      (prop) => normalizeForMatch(prop.key) !== normalizeForMatch(p.key),
    );
    ctx.pages.set(page.id, { ...page, properties: nextProperties, updatedAt: 'teraz' });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { properties: nextProperties };
    },

    'page.merge': (params) => {
    const p = params as RpcParams<'page.merge'>;
    const src = ctx.getPageOrThrow(p.sourcePageId);
    const dst = ctx.getPageOrThrow(p.targetPageId);
    const mergedContent = `${dst.content.trimEnd()}\n\n## ${src.title}\n\n${src.content}`;
    dst.content = mergedContent;
    dst.blocks = recomputeBlockMeta(markdownToBlocks(dst.id, mergedContent));
    dst.updatedAt = 'teraz';
    const deletedSource = p.deleteSource !== false;
    if (deletedSource) {
      ctx.pages.delete(src.id);
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      targetPage: { ...dst },
      updatedLinks: 1,
      deletedSource,
    };
    },

    'page.extract': (params) => {
    const p = params as RpcParams<'page.extract'>;
    const src = ctx.getPageOrThrow(p.sourcePageId);
    const newId = `page-extract-${Date.now()}`;
    const created: PageDetail = {
      id: newId,
      title: p.title,
      folderId: p.folderId ?? src.folderId,
      folderName: src.folderName,
      mode: 'document',
      favorite: false,
      updatedAt: 'teraz',
      properties: [],
      tags: [],
      content: p.selection,
      blocks: recomputeBlockMeta(markdownToBlocks(newId, p.selection)),
    };
    ctx.pages.set(newId, created);
    const replacement = p.embed ? `![[${p.title}]]` : `[[${p.title}]]`;
    src.content = src.content.includes(p.selection)
      ? src.content.replace(p.selection, replacement)
      : `${src.content.trimEnd()}\n${replacement}\n`;
    src.blocks = recomputeBlockMeta(markdownToBlocks(src.id, src.content));
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      sourcePage: { ...src },
      createdPage: { ...created },
    };
    },

    'page.createUnique': (params) => {
    const p = (params ?? {}) as RpcParams<'page.createUnique'>;
    const stamp = '202612090015';
    const title = p.titleSuffix?.trim() ? `${stamp} ${p.titleSuffix.trim()}` : stamp;
    const newId = `page-zk-${stamp}`;
    const created: PageDetail = {
      id: newId,
      title,
      folderId: p.folder ?? 'folder-pages',
      folderName: p.folder ?? 'Strony',
      mode: 'document',
      favorite: false,
      updatedAt: 'teraz',
      properties: [],
      tags: [],
      content: `# ${title}\n`,
      blocks: recomputeBlockMeta(markdownToBlocks(newId, `# ${title}\n`)),
    };
    ctx.pages.set(newId, created);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { ...created };
    },

    'page.random': (params) => {
    const p = (params ?? {}) as RpcParams<'page.random'>;
    const candidates = Array.from(ctx.pages.values()).filter((pg) => pg.id !== p.excludePageId);
    const picked = candidates[0];
    return (picked ? { pageId: picked.id, title: picked.title } : {});
    },

    'page.linkMention': (params) => {
    const p = params as RpcParams<'page.linkMention'>;
    return { linked: true, sourcePageId: p.sourcePageId };
    },

    'page.saveAttachment': (params) => {
    const p = params as RpcParams<'page.saveAttachment'>;
    // (As the shell: the link goes into that page.)
    if (p.pageId && !ctx.pages.has(p.pageId)) {
      throw new RpcCallError(`Page not found: ${p.pageId}`, 'not_found');
    }
    // (As the shell: that page has to take the link its caller adds.)
    if (p.forPageId) {
      const page = ctx.pages.get(p.forPageId) ?? ctx.unwrittenDay(p.forPageId);
      if (!page) throw new RpcCallError(`Page not found: ${p.forPageId}`, 'not_found');
      if (page.encrypted && page.unlocked === false) {
        throw new RpcCallError(`Page is locked: ${p.forPageId}`, 'note_locked');
      }
    }
    const path = `assets/${p.filename}`;
    return {
      path,
      embedMarkdown: `![[${path}]]`,
      sizeBytes: Math.max(1, Math.floor((p.base64Data.length * 3) / 4)),
    };
    },

    'pages.listMeta': (params) => {
    const p = (params ?? {}) as RpcParams<'pages.listMeta'>;
    const q = (p.query ?? '').trim().toLowerCase();
    const all = Array.from(ctx.pages.values());
    const list = all
      .filter(
        (pg) =>
          !q ||
          pg.title.toLowerCase().includes(q) ||
          pg.tags.some((tg) => tg.toLowerCase().includes(q)),
      )
      .map((pg, idx) => {
        const backlinks = all.filter(
          (other) => other.id !== pg.id && other.content.includes(`[[${pg.title}`),
        ).length;
        const outgoing = (pg.content.match(/\[\[[^\]]+\]\]/g) ?? []).length;
        return {
          id: pg.id,
          title: pg.title,
          folderId: pg.folderId,
          folderName: pg.folderName,
          updatedAt: pg.updatedAt,
          updatedMs: Date.now() - idx * 3600_000,
          wordCount: pg.content.trim() ? pg.content.trim().split(/\s+/).length : 0,
          backlinkCount: backlinks,
          outgoingLinkCount: outgoing,
          isOrphan: backlinks === 0 && outgoing === 0,
          encrypted: Boolean(pg.encrypted),
          favorite: pg.favorite,
          tags: pg.tags,
          openTasks: pg.blocks.filter((b) => b.isTask && !b.done).length,
        };
      });
    return { pages: list };
    },

    'pages.bulkAction': (params) => {
    const p = params as RpcParams<'pages.bulkAction'>;
    let affected = 0;
    const deletedPageIds: string[] = [];
    for (const pid of p.pageIds) {
      const pg = ctx.pages.get(pid);
      if (!pg) continue;
      if (p.action === 'favorite' || p.action === 'unfavorite') {
        ctx.pages.set(pid, { ...pg, favorite: p.action === 'favorite' });
        affected += 1;
      } else if (p.action === 'addTag' && p.tag) {
        const clean = p.tag.trim().replace(/^#/, '');
        if (clean && !pg.tags.includes(clean)) {
          ctx.pages.set(pid, {
            ...pg,
            tags: [...pg.tags, clean],
            content: `${pg.content.trimEnd()}\n- #${clean}\n`,
          });
          affected += 1;
        }
      } else if (p.action === 'delete') {
        ctx.pages.delete(pid);
        deletedPageIds.push(pid);
        affected += 1;
      }
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      affected,
      deletedPageIds,
      message: `Updated ${affected} pages`,
    };
    },

    'journal.list': () => {
    return ctx.buildJournal();
    },

    'journal.dayPage': (params) => {
    const p = params as RpcParams<'journal.dayPage'>;
    const date = p.date.trim();
    if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) {
      throw new Error(`Not a date (YYYY-MM-DD): ${date}`);
    }
    const pageId = `journal-${date}`;
    return { date, pageId, exists: ctx.pages.has(pageId) };
    },

    'journal.capture': async (params) => {
    // Quick capture as the shell reads it, in small: "jutro" / "tomorrow" / "morgen" (with
    // "o 18", "at 9", "um 18 Uhr") makes the line a task with a due date or a reminder; any
    // other line is a note of today's journal (the mock's today: 2026-12-07).
    const p = params as RpcParams<'journal.capture'>;
    const raw = p.text.trim();
    if (!raw) throw new Error('capture requires non-empty text');
    const phrase =
      /(?:^|\s)(?:jutro|tomorrow|morgen)(?:\s+(?:o|at|um)\s+(\d{1,2})(?::(\d{2}))?(?:\s+Uhr)?)?(?=\s|$)/iu.exec(
        raw,
      );
    const time =
      phrase?.[1] !== undefined
        ? `${phrase[1].padStart(2, '0')}:${phrase[2] ?? '00'}`
        : '';
    const kind = phrase ? (time ? 'reminder' : 'due') : 'note';
    const text = phrase
      ? `${raw.slice(0, phrase.index)} ${raw.slice(phrase.index + phrase[0].length)}`
          .replace(/\s+/g, ' ')
          .trim()
      : raw;
    const when = phrase ? (time ? `2026-12-08 ${time}` : '2026-12-08') : '';
    const journal = ctx.getPageOrUnwrittenDay('journal-2026-12-07');
    const line = journal.blocks.length;
    await ctx.call('editor.command', {
      pageId: journal.id,
      command: {
        type: 'appendBlock',
        text: kind === 'reminder' ? `${text} ⏰ ${when}` : kind === 'due' ? `${text} 📅 ${when}` : text,
        isTask: kind !== 'note',
      },
    });
    return {
      kind,
      text,
      date: phrase ? '2026-12-08' : '2026-12-07',
      time,
      when,
      line,
      path: journal.id,
    };
    },

    'journal.dayContext': (params) => {
    const p = (params ?? {}) as RpcParams<'journal.dayContext'>;
    const date = p.date || '2026-12-07';
    const yearAgo = [
      {
        pageId: 'page-nocny2',
        title: '2025-12-07',
        date: `2025-${date.slice(5)}`,
        yearsAgo: 1,
        excerpt: 'Zeszłoroczne notatki architektoniczne Nocny 2 i testy wydajności.',
        blockCount: 4,
      },
    ];
    const dayPlan = [
      {
        id: 'plan-1',
        time: '09:30',
        title: 'Przegląd sprintu Tauri v2',
        kind: 'reminder',
        pageId: 'page-nocny2',
        pageTitle: 'Nocny 2 — założenia',
        done: false,
        alarm: true,
      },
      {
        id: 'plan-2',
        time: '14:00',
        title: 'Synchronizacja notatnika i kopie zapasowe',
        kind: 'task',
        pageId: 'page-arch',
        pageTitle: 'Architektura Tauri',
        done: false,
        alarm: false,
      },
    ];
    const dayTasks = Array.from(ctx.pages.values())
      .flatMap((pg) =>
        pg.blocks
          .filter((b) => b.isTask)
          .map((b) => ({
            id: `${pg.id}:${b.id}`,
            text: b.text,
            done: Boolean(b.done),
            overdue: Boolean(b.overdue),
            priority: b.priority,
            due: b.due,
            reminder: b.reminder,
            pageId: pg.id,
            pageTitle: pg.title,
          })),
      )
      .slice(0, 8);
    const missedReminders = [
      {
        id: 'missed-1',
        text: 'Wyślij raport kwartalny',
        when: 'wczoraj 17:00',
        alarm: true,
        pageId: 'page-nocny2',
        pageTitle: 'Nocny 2 — założenia',
        line: 2,
        taskId: 'task-1',
      },
    ].filter((m) => !ctx.dismissedMissedIds.has(m.id));
    return { date, yearAgo, dayPlan, dayTasks, missedReminders };
    },

    'periodic.list': (params) => {
    const p = (params ?? {}) as RpcParams<'periodic.list'>;
    const weeklyLabel =
      ctx.settings.language === 'en'
        ? 'Week 50 (Dec 7–13, 2026)'
        : ctx.settings.language === 'de'
          ? 'Woche 50 (7.–13. Dez. 2026)'
          : 'Tydzień 50 (7–13 grudnia 2026)';
    const monthlyLabel =
      ctx.settings.language === 'en'
        ? 'December 2026'
        : ctx.settings.language === 'de'
          ? 'Dezember 2026'
          : 'Grudzień 2026';

    const currentWeeklyPath = 'journals/2026-W50.md';
    const currentMonthlyPath = 'journals/2026-12.md';
    const currentWeeklyExists = ctx.pages.has(currentWeeklyPath);
    const currentMonthlyExists = ctx.pages.has(currentMonthlyPath);

    const currentWeekly: PeriodicNoteSummary = {
      period: 'weekly',
      date: '2026-12-07',
      label: weeklyLabel,
      path: currentWeeklyPath,
      exists: currentWeeklyExists,
      ...(currentWeeklyExists ? { pageId: currentWeeklyPath } : {}),
    };
    const currentMonthly: PeriodicNoteSummary = {
      period: 'monthly',
      date: '2026-12-01',
      label: monthlyLabel,
      path: currentMonthlyPath,
      exists: currentMonthlyExists,
      ...(currentMonthlyExists ? { pageId: currentMonthlyPath } : {}),
    };

    const weeklyList = p.period === 'monthly' ? [] : ctx.periodicEntries.filter((e) => e.period === 'weekly');
    const monthlyList = p.period === 'weekly' ? [] : ctx.periodicEntries.filter((e) => e.period === 'monthly');

    return {
      currentWeekly,
      currentMonthly,
      weekly: weeklyList.map((e) => ({ ...e })),
      monthly: monthlyList.map((e) => ({ ...e })),
    };
    },

    'periodic.open': (params) => {
    const p = params as RpcParams<'periodic.open'>;
    const isWeekly = p.period === 'weekly';
    const dateKey = p.date?.trim() || (isWeekly ? '2026-12-07' : '2026-12-01');
    const path = isWeekly
      ? dateKey === '2026-12-07'
        ? 'journals/2026-W50.md'
        : `journals/${dateKey.slice(0, 4)}-W${dateKey.slice(5, 7)}.md`
      : `journals/${dateKey.slice(0, 7)}.md`;
    const label = isWeekly
      ? ctx.settings.language === 'en'
        ? `Week 50 (${dateKey})`
        : ctx.settings.language === 'de'
          ? `Woche 50 (${dateKey})`
          : `Tydzień 50 (${dateKey})`
      : ctx.settings.language === 'en'
        ? `December 2026`
        : ctx.settings.language === 'de'
          ? `Dezember 2026`
          : `Grudzień 2026`;
    // Opening makes nothing: a period without a note is read as an unwritten page, and its
    // first change writes it (as the shell does).
    return {
      pageId: path,
      path,
      label,
      period: p.period,
      created: false,
    };
    },

    'templates.list': () => {
    const templates: TemplateEntryDto[] = Array.from(ctx.templateStore.values()).map((tpl) => ({
      path: tpl.path,
      name: tpl.name,
      preview: tpl.content
        .replace(/^---\n[\s\S]*?\n---\n?/, '')
        .replace(/\s+/g, ' ')
        .trim()
        .slice(0, 140),
    }));
    return { templates };
    },

    'templates.createPage': (params) => {
    const p = params as RpcParams<'templates.createPage'>;
    const tpl = ctx.templateStore.get(p.templatePath);
    if (!tpl) {
      throw new Error(`Template not found: ${p.templatePath}`);
    }
    const title = p.title.trim();
    if (!title) {
      throw new Error('Page title cannot be empty');
    }
    const monthName =
      ctx.settings.language === 'en'
        ? 'December'
        : ctx.settings.language === 'de'
          ? 'Dezember'
          : 'grudzień';
    const expanded = tpl.content
      .replace(/\{\{\s*title\s*\}\}/gi, title)
      .replace(/\{\{\s*date\s*\}\}/gi, '2026-12-07')
      .replace(/\{\{\s*time\s*\}\}/gi, '14:00')
      .replace(/\{\{\s*week\s*\}\}/gi, '50')
      .replace(/\{\{\s*month\s*\}\}/gi, monthName);
    const pageId = ctx.nextId('page-tpl');
    const folderId = p.folder ?? 'folder-notes';
    const blocks = recomputeBlockMeta(markdownToBlocks(pageId, expanded));
    ctx.pages.set(pageId, {
      id: pageId,
      title,
      folderId,
      folderName: folderId === 'folder-projects' ? 'Projekty' : 'Notatki',
      mode: ctx.settings.defaultNoteMode,
      favorite: false,
      updatedAt: 'teraz',
      properties: [],
      tags: [],
      blocks,
      content: expanded,
    });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { pageId, path: `${title}.md` };
    },

    'templates.saveFromPage': (params) => {
    const p = params as RpcParams<'templates.saveFromPage'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const cleanName = p.templateName
      .trim()
      .replace(/\.md$/i, '')
      .replace(/[\\/:*?"<>|]+/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
    if (!cleanName) {
      throw new Error('Template name cannot be empty');
    }
    const templatePath = `templates/${cleanName}.md`;
    ctx.templateStore.set(templatePath, {
      path: templatePath,
      name: cleanName,
      content: page.content,
    });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { templatePath, name: cleanName };
    },

    'templates.insert': (params) => {
    const p = params as RpcParams<'templates.insert'>;
    const expanded = `# ${p.title ?? 'Untitled'} (2026-12-09)\n\n`;
    return { expanded, cursorOffset: expanded.length };
    },

    'bookmarks.list': () => {
    return { items: ctx.mockBookmarks };
    },

    'bookmarks.save': (params) => {
    const p = params as RpcParams<'bookmarks.save'>;
    if (p.baseItems) {
      const baseIds = new Set<string>();
      const collectIds = (items: BookmarkItemDto[]) => {
        for (const item of items) {
          baseIds.add(item.id);
          if (item.items?.length) collectIds(item.items);
        }
      };
      collectIds(p.baseItems);
      const nextById = new Map(p.items.map((item) => [item.id, item]));
      const emitted = new Set<string>();
      const merged: BookmarkItemDto[] = [];
      for (const d of ctx.mockBookmarks) {
        const n = nextById.get(d.id);
        if (n) {
          merged.push({ ...n });
          emitted.add(d.id);
        } else if (!baseIds.has(d.id)) {
          merged.push({ ...d });
          emitted.add(d.id);
        }
      }
      for (const n of p.items) {
        if (!emitted.has(n.id) && !baseIds.has(n.id)) {
          merged.push({ ...n });
          emitted.add(n.id);
        }
      }
      ctx.mockBookmarks = merged;
    } else {
      ctx.mockBookmarks = p.items.map((item) => ({ ...item }));
    }
    return { items: ctx.mockBookmarks };
    },

    'properties.list': () => {
    return { properties: ctx.buildMockPropertySummaries() };
    },

    'properties.manage': (params) => {
    const p = params as RpcParams<'properties.manage'>;
    let modifiedPages = 0;
    const act = p.action.toLowerCase();
    if (act === 'settype' || act === 'set_type' || act === 'type') {
      if (p.valueType) ctx.mockPropertyTypes.set(p.key.toLowerCase(), p.valueType);
    } else if (act === 'rename' && p.newKey) {
      for (const page of ctx.pages.values()) {
        let changed = false;
        page.properties = page.properties.map((pr) => {
          if (pr.key.toLowerCase() === p.key.toLowerCase()) {
            changed = true;
            return { ...pr, key: p.newKey! };
          }
          return pr;
        });
        if (changed) modifiedPages += 1;
      }
    } else if (act === 'delete') {
      for (const page of ctx.pages.values()) {
        const before = page.properties.length;
        page.properties = page.properties.filter((pr) => pr.key.toLowerCase() !== p.key.toLowerCase());
        if (page.properties.length !== before) modifiedPages += 1;
      }
      ctx.mockPropertyTypes.delete(p.key.toLowerCase());
    }
    return {
      ok: true,
      modifiedPages,
      properties: ctx.buildMockPropertySummaries(),
    };
    },

    'comments.list': (params) => {
    const p = params as RpcParams<'comments.list'>;
    return ctx.buildMockCommentList(p.pageId);
    },

    'comments.add': (params) => {
    const p = params as RpcParams<'comments.add'>;
    const body = p.body.trim();
    if (!body) {
      throw new RpcCallError('Comment body cannot be empty', 'invalid_params');
    }
    const rawBlockId = p.blockId?.trim() ?? '';
    let blockId: string | undefined;
    if (rawBlockId) {
      const stripped = rawBlockId.startsWith('^') ? rawBlockId.slice(1) : rawBlockId;
      if (!/^[A-Za-z0-9-]+$/.test(stripped)) {
        throw new RpcCallError(`Invalid blockId: ${rawBlockId}`, 'invalid_params');
      }
      blockId = stripped;
    }
    const parentId = p.parentId?.trim() || undefined;
    const quote = p.quote?.replace(/[\r\n]/g, ' ').trim() || undefined;
    const existing = ctx.mockComments.get(p.pageId) ?? [];
    const entry: CommentItemDto = {
      id: ctx.nextId('cmt'),
      pageId: p.pageId,
      ...(blockId ? { blockId } : {}),
      author: p.author?.trim() || 'Brulion',
      body,
      createdAt: '2026-12-07T14:05:00',
      ...(parentId ? { parentId } : {}),
      ...(quote ? { quote } : {}),
      resolved: false,
    };
    existing.push(entry);
    ctx.mockComments.set(p.pageId, existing);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return ctx.buildMockCommentList(p.pageId);
    },

    'comments.resolve': (params) => {
    const p = params as RpcParams<'comments.resolve'>;
    const existing = ctx.mockComments.get(p.pageId) ?? [];
    const target = existing.find((item) => item.id === p.commentId);
    if (!target) {
      throw new RpcCallError(`Comment not found: ${p.commentId}`, 'not_found');
    }
    target.resolved = p.resolved;
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return ctx.buildMockCommentList(p.pageId);
    },

    'comments.delete': (params) => {
    const p = params as RpcParams<'comments.delete'>;
    const existing = ctx.mockComments.get(p.pageId) ?? [];
    const toDelete = new Set<string>([p.commentId]);
    let grew = true;
    while (grew) {
      grew = false;
      for (const item of existing) {
        if (item.parentId && toDelete.has(item.parentId) && !toDelete.has(item.id)) {
          toDelete.add(item.id);
          grew = true;
        }
      }
    }
    const filtered = existing.filter((item) => !toDelete.has(item.id));
    ctx.mockComments.set(p.pageId, filtered);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return ctx.buildMockCommentList(p.pageId);
    },

    'dates.parse': (params) => {
    const p = params as RpcParams<'dates.parse'>;
    const phrase = p.phrase.trim();
    const lower = phrase.toLowerCase();
    const pad = (n: number) => String(n).padStart(2, '0');
    const addDaysIso = (offset: number) => {
      const base = new Date(Date.UTC(2026, 11, 7 + offset));
      return `${base.getUTCFullYear()}-${pad(base.getUTCMonth() + 1)}-${pad(base.getUTCDate())}`;
    };

    let isoDate: string | undefined;
    let labelDay = '';
    const isoMatch = /\b(\d{4}-\d{2}-\d{2})\b/.exec(lower);
    const inDaysMatch = /(?:za|in)\s+(\d+)\s+(?:dni|dzień|dzien|day|days|tage|tagen)\b/.exec(
      lower,
    );
    if (isoMatch) {
      isoDate = isoMatch[1];
      labelDay = isoDate!;
    } else if (/\b(?:pojutrze|übermorgen|ubermorgen)\b/.test(lower)) {
      isoDate = addDaysIso(2);
      labelDay = isoDate;
    } else if (/\b(?:jutro|tomorrow|morgen)\b/.test(lower)) {
      isoDate = addDaysIso(1);
      labelDay = p.locale === 'en' ? 'tomorrow' : p.locale === 'de' ? 'morgen' : 'jutro';
    } else if (/\b(?:dziś|dzis|dzisiaj|today|heute)\b/.test(lower)) {
      isoDate = addDaysIso(0);
      labelDay = p.locale === 'en' ? 'today' : p.locale === 'de' ? 'heute' : 'dziś';
    } else if (inDaysMatch) {
      const days = Number(inDaysMatch[1] ?? '0');
      isoDate = addDaysIso(days);
      labelDay = isoDate;
    } else if (/(?:next\s+friday|przyszły\s+piątek|przyszly\s+piatek|nächsten\s+freitag)/.test(lower)) {
      isoDate = '2026-12-11';
      labelDay = p.locale === 'en' ? 'Fri, Dec 11' : p.locale === 'de' ? 'Fr., 11. Dez.' : 'pt 11 gru';
    }

    let time: string | undefined;
    const hhmm = /\b(\d{1,2}):(\d{2})\b/.exec(lower);
    const ampm = /\b(\d{1,2})\s*(am|pm)\b/.exec(lower);
    const bareHour = /\b(?:o|at|um)\s+(\d{1,2})\b/.exec(lower);
    if (hhmm) {
      const h = Math.min(23, Number(hhmm[1]));
      const m = Math.min(59, Number(hhmm[2]));
      time = `${pad(h)}:${pad(m)}`;
    } else if (ampm) {
      let h = Number(ampm[1]);
      if (ampm[2] === 'pm' && h < 12) h += 12;
      if (ampm[2] === 'am' && h === 12) h = 0;
      time = `${pad(h)}:00`;
    } else if (bareHour) {
      const h = Math.min(23, Number(bareHour[1]));
      time = `${pad(h)}:00`;
    }

    if (!isoDate && time) {
      isoDate = addDaysIso(0);
      labelDay = p.locale === 'en' ? 'today' : p.locale === 'de' ? 'heute' : 'dziś';
    }

    if (!isoDate) {
      const empty: DatesParseResult = {
        matched: false,
        label: '',
        markdownToken: '',
        reminderToken: '',
        alarmToken: '',
      };
      return empty;
    }

    const res: DatesParseResult = {
      matched: true,
      isoDate,
      ...(time ? { time } : {}),
      label: time ? `${labelDay} ${time}` : labelDay,
      markdownToken: `[[${isoDate}]]`,
      reminderToken: time ? `⏰ ${isoDate} ${time}` : `⏰ ${isoDate}`,
      alarmToken: time ? `⏰! ${isoDate} ${time}` : `⏰! ${isoDate} 09:00`,
    };
    return res;
    },

    'format.convert': (params) => {
    const p = (params ?? {}) as RpcParams<'format.convert'>;
    return {
      modifiedPages: 1,
      changes: 2,
      dryRun: Boolean(p.dryRun),
      samplePaths: ['page-nocny2'],
    };
    },
  };
}
