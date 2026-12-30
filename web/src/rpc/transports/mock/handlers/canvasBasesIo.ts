import type {
  CanvasDocument,
  DrawingSceneDto,
  DrawingSummaryDto,
  PageQrResult,
  PageStatsDto,
  RpcParams,
  VaultStatsDto,
} from '../../../protocol';
import { normalizeForMatch, recomputeBlockMeta, markdownToBlocks, mockContentHash, countMockMarkdownStats, buildMockQrPart } from '../blocks';
import { cloneDrawingScene, cloneCanvas } from '../seedFeatures';
import { RpcCallError } from '../../../client';
import type { MockContext, MockHandlerMap } from '../types';

export type CanvasBasesIoMethod =
  | 'canvas.list'
  | 'canvas.read'
  | 'canvas.save'
  | 'drawing.list'
  | 'drawing.read'
  | 'drawing.save'
  | 'drawing.importExcalidraw'
  | 'bases.list'
  | 'bases.evaluate'
  | 'bases.save'
  | 'bases.saveCells'
  | 'io.formats'
  | 'io.exportPlan'
  | 'io.analyzeCsv'
  | 'io.importFiles'
  | 'io.exportPage'
  | 'attachments.list'
  | 'qr.encode'
  | 'qr.receive'
  | 'page.qr'
  | 'stats.summary'
  | 'spell.check'
  | 'spell.checkBatch'
  | 'spell.suggest'
  | 'spell.addWord'
  | 'spell.ignoreWord'
  | 'spell.getConfig'
  | 'spell.setConfig';

export function createCanvasBasesIoHandlers(ctx: MockContext): Pick<MockHandlerMap, CanvasBasesIoMethod> {
  return {
    'canvas.list': () => {
    return {
      canvases: Array.from(ctx.canvases.values()).map((c) => ({
        id: c.id,
        path: c.id.endsWith('.canvas') ? c.id : `${c.id}.canvas`,
        title: c.title,
        nodeCount: c.nodes.length,
        edgeCount: c.edges.length,
        updatedAt: 'teraz',
      })),
    };
    },

    'canvas.read': (params) => {
    const p = params as RpcParams<'canvas.read'>;
    const existing = ctx.canvases.get(p.canvasId);
    if (existing) {
      return cloneCanvas(existing);
    }
    const fresh: CanvasDocument = {
      id: p.canvasId,
      title: p.canvasId,
      nodes: [],
      edges: [],
    };
    ctx.canvases.set(fresh.id, fresh);
    return cloneCanvas(fresh);
    },

    'canvas.save': (params) => {
    const p = params as RpcParams<'canvas.save'>;
    if (p.vaultPath !== undefined && p.vaultPath !== ctx.vaultPath) {
      throw new RpcCallError(
        'The notebook this board is in is not open: nothing was written',
        'other_vault',
      );
    }
    const saved = cloneCanvas(p.canvas);
    const change = ctx.canvases.has(saved.id) ? 'changed' : 'created';
    ctx.canvases.set(saved.id, saved);
    return { canvas: cloneCanvas(saved), change };
    },

    'drawing.list': () => {
    const drawings: DrawingSummaryDto[] = Array.from(ctx.mockDrawings.values()).map((scene) => {
      const isExcalidraw =
        scene.path.toLowerCase().endsWith('.excalidraw') ||
        scene.path.toLowerCase().endsWith('.excalidraw.md');
      const base = scene.path.split('/').pop() ?? scene.path;
      const name = base.replace(/\.(excalidraw\.md|excalidraw|svg)$/i, '');
      return {
        path: scene.path,
        name,
        isExcalidraw,
        elementCount: scene.elements.length,
        sizeBytes: Math.max(256, scene.elements.length * 412),
      };
    });
    return { drawings };
    },

    'drawing.read': (params) => {
    const p = params as RpcParams<'drawing.read'>;
    if (p.path.includes('..') || p.path.startsWith('/')) {
      throw new RpcCallError(`Invalid path: ${p.path}`, 'invalid_params');
    }
    const scene = ctx.mockDrawings.get(p.path);
    if (!scene) {
      throw new RpcCallError(`Drawing not found: ${p.path}`, 'not_found');
    }
    return cloneDrawingScene(scene);
    },

    'drawing.save': (params) => {
    const p = params as RpcParams<'drawing.save'>;
    if (p.vaultPath !== undefined && p.vaultPath !== ctx.vaultPath) {
      throw new RpcCallError(
        'The notebook this drawing is in is not open: nothing was written',
        'other_vault',
      );
    }
    // Whole percent (`Option<i32>`), as the shell takes it.
    const odd = p.elements.find((el) => el.opacity !== undefined && !Number.isInteger(el.opacity));
    if (odd) {
      throw new RpcCallError(`Invalid RPC params: ${odd.opacity}, expected i32`, 'invalid_params');
    }
    const rawPath = p.path?.trim();
    let targetPath: string;
    if (rawPath) {
      const allowed = /\.excalidraw(\.md)?$/i.test(rawPath)
        ? !/(^|\/)\./.test(rawPath)
        : /^assets\/.*\.svg$/i.test(rawPath);
      if (rawPath.includes('..') || rawPath.startsWith('/') || !allowed) {
        throw new RpcCallError(`Invalid drawing path: ${rawPath}`, 'drawing_misplaced');
      }
      targetPath = rawPath;
    } else {
      const suffix = /\.(svg|excalidraw\.md|excalidraw)$/i.exec(p.name?.trim() ?? '')?.[0];
      const slug = (p.name?.trim() || 'drawing')
        .replace(/\.(svg|excalidraw\.md|excalidraw)$/i, '')
        .replace(/[^a-zA-Z0-9_-]+/g, '-')
        .replace(/^-+|-+$/g, '') || 'drawing';
      targetPath = `assets/${slug}${suffix?.toLowerCase() ?? '.svg'}`;
    }
    const there = ctx.mockDrawings.get(targetPath);
    if (there && p.onlyNew) {
      throw new RpcCallError(`There is a file named ${targetPath} already`, 'exists');
    }
    if (there && p.expectedHash !== undefined && p.expectedHash !== there.hash) {
      throw new RpcCallError(`${targetPath} changed since it was read`, 'conflict');
    }
    ctx.mockDrawingVersion += 1;
    const savedScene: DrawingSceneDto = {
      path: targetPath,
      width: p.width,
      height: p.height,
      darkBacking: p.darkBacking ?? false,
      elements: p.elements.map((el) => ({
        ...el,
        points: (el.points ?? []).map((pt) => ({ ...pt })),
      })),
      hash: `drawing-${ctx.mockDrawingVersion}`,
    };
    ctx.mockDrawings.set(targetPath, savedScene);
    if (p.insertIntoPageId && ctx.pages.has(p.insertIntoPageId)) {
      const page = ctx.pages.get(p.insertIntoPageId)!;
      const embed = `![[${targetPath}]]`;
      if (!page.content.includes(embed)) {
        const updatedContent = `${page.content.trimEnd()}\n- ${embed}\n`;
        page.content = updatedContent;
        page.blocks = recomputeBlockMeta(markdownToBlocks(page.id, updatedContent));
      }
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      path: targetPath,
      sizeBytes: Math.max(512, p.elements.length * 420),
      elementCount: p.elements.length,
      hash: savedScene.hash,
    };
    },

    'drawing.importExcalidraw': (params) => {
    const p = params as RpcParams<'drawing.importExcalidraw'>;
    if (p.sourcePath.includes('..') || p.sourcePath.startsWith('/')) {
      throw new RpcCallError(`Invalid path: ${p.sourcePath}`, 'invalid_params');
    }
    const src = ctx.mockDrawings.get(p.sourcePath);
    if (!src) {
      throw new RpcCallError(`Excalidraw file not found: ${p.sourcePath}`, 'not_found');
    }
    const baseName =
      p.targetName?.trim() ||
      (p.sourcePath.split('/').pop() ?? 'imported').replace(
        /\.(excalidraw\.md|excalidraw)$/i,
        '',
      );
    const slug = baseName.replace(/[^a-zA-Z0-9_-]+/g, '-').replace(/^-+|-+$/g, '') || 'imported';
    let targetPath = `assets/${slug}.svg`;
    for (let n = 2; ctx.mockDrawings.has(targetPath); n += 1) {
      targetPath = `assets/${slug} ${n}.svg`;
    }
    ctx.mockDrawings.set(targetPath, {
      ...cloneDrawingScene(src),
      path: targetPath,
    });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      path: targetPath,
      elementCount: src.elements.length,
    };
    },

    'bases.list': () => {
    return {
      bases: Array.from(ctx.mockBases.entries()).map(([path, yaml]) => ({
        path,
        name: path.replace(/\.base$/i, ''),
        viewCount: (yaml.match(/^\s*-\s*type:/gm) ?? []).length || 1,
        updatedAt: 'teraz',
      })),
    };
    },

    'bases.evaluate': (params) => {
    const p = (params ?? {}) as RpcParams<'bases.evaluate'>;
    const path = p.path?.trim() || (p.yaml ? undefined : 'Projekty.base');
    const yaml = p.yaml ?? (path ? ctx.mockBases.get(path) : undefined) ?? 'views:\n  - type: table\n    name: Tabela\n';
    const viewIdx = p.viewIndex ?? (p.viewName?.toLowerCase().includes('tablica') ? 1 : 0);
    const diskHash = p.yaml === undefined && path && ctx.mockBases.has(path) ? mockContentHash(yaml) : undefined;
    return {
      ...(path ? { path } : {}),
      yaml,
      ...(diskHash ? { hash: diskHash } : {}),
      result: ctx.buildMockBaseBlock(path, yaml, viewIdx),
    };
    },

    'bases.save': (params) => {
    const p = params as RpcParams<'bases.save'>;
    if (p.rowPageId && p.property) {
      const page = ctx.getPageOrThrow(p.rowPageId);
      const cleanKey = p.property.replace(/^note\./, '');
      const current =
        page.properties.find((pr) => pr.key.toLowerCase() === cleanKey.toLowerCase())?.value ?? '';
      const wanted = p.value ?? '';
      if (p.expectedValue !== undefined && current !== p.expectedValue && current !== wanted) {
        throw new RpcCallError(
          `The property '${cleanKey}' changed since you opened this cell; nothing was written`,
          'conflict',
        );
      }
      const nextProps = page.properties.filter((pr) => pr.key.toLowerCase() !== cleanKey.toLowerCase());
      if (p.value !== undefined && p.value.trim() !== '') {
        nextProps.push({ key: cleanKey, value: p.value });
      }
      page.properties = nextProps;
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
      return { ok: true, path: page.id, message: 'Property updated' };
    }
    const rawTarget = (p.path?.trim() || 'Nowa.base').normalize('NFC');
    const fullTarget = /\.base$/i.test(rawTarget) ? rawTarget : `${rawTarget}.base`;
    const targetKey = fullTarget.toLowerCase();
    const existingKey = Array.from(ctx.mockBases.keys()).find(
      (k) => k.normalize('NFC').toLowerCase() === targetKey,
    );
    if (p.onlyNew && existingKey) {
      throw new RpcCallError(
        `Nothing was written: there is a base named ${existingKey} already`,
        'exists',
      );
    }
    if (p.expectedHash !== undefined) {
      if (!existingKey) {
        throw new RpcCallError(
          `Nothing was written: ${fullTarget} was deleted since it was opened`,
          'not_found',
        );
      }
      if (mockContentHash(ctx.mockBases.get(existingKey) ?? '') !== p.expectedHash) {
        throw new RpcCallError(
          `Nothing was written: ${existingKey} changed since it was opened`,
          'conflict',
        );
      }
    }
    const target = existingKey ?? fullTarget;
    const savedYaml = p.yaml ?? 'views:\n  - type: table\n    name: Table\n';
    ctx.mockBases.set(target, savedYaml);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      ok: true,
      path: target,
      message: 'Base saved',
      hash: mockContentHash(savedYaml),
    };
    },

    'bases.saveCells': (params) => {
    const p = params as RpcParams<'bases.saveCells'>;
    const modifiedPageIds = new Set<string>();
    const results = p.cells.map((cell, index) => {
      const rowPageId = cell.rowPageId.trim();
      const cleanKey = cell.property.trim().replace(/^note\./, '').trim();
      if (!rowPageId) {
        return {
          index,
          rowPageId: cell.rowPageId,
          property: cell.property,
          ok: false,
          error: 'Row page ID is required',
        };
      }
      if (!cleanKey) {
        return {
          index,
          rowPageId: cell.rowPageId,
          property: cell.property,
          ok: false,
          error: 'Property name is required',
        };
      }
      const page = ctx.pages.get(rowPageId);
      if (!page) {
        return {
          index,
          rowPageId: cell.rowPageId,
          property: cell.property,
          ok: false,
          code: 'not_found',
          error: `Page not found: ${rowPageId}`,
        };
      }
      const prevProps = page.properties;
      const current =
        prevProps.find((pr) => pr.key.toLowerCase() === cleanKey.toLowerCase())?.value ?? '';
      const nextValue = cell.value !== undefined && cell.value.trim() !== '' ? cell.value : undefined;
      const wanted = nextValue ?? '';
      if (cell.expectedValue !== undefined && current !== cell.expectedValue && current !== wanted) {
        return {
          index,
          rowPageId: cell.rowPageId,
          property: cell.property,
          ok: false,
          code: 'conflict',
          error: `The property '${cleanKey}' changed since you opened this cell; nothing was written`,
        };
      }
      const nextProps = prevProps.filter((pr) => pr.key.toLowerCase() !== cleanKey.toLowerCase());
      if (nextValue !== undefined) {
        nextProps.push({ key: cleanKey, value: nextValue });
      }
      const changed =
        prevProps.length !== nextProps.length ||
        prevProps.some((pr, i) => pr.key !== nextProps[i]?.key || pr.value !== nextProps[i]?.value);
      if (changed) {
        page.properties = nextProps;
        modifiedPageIds.add(page.id);
      }
      return {
        index,
        rowPageId: cell.rowPageId,
        property: cell.property,
        ok: true,
      };
    });
    const savedCount = results.filter((r) => r.ok).length;
    const refusedCount = results.length - savedCount;
    const modifiedPages = modifiedPageIds.size;
    if (modifiedPages > 0) {
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    }
    return {
      ok: refusedCount === 0,
      results,
      savedCount,
      refusedCount,
      modifiedPages,
    };
    },

    'io.formats': () => {
    return {
      importFormats: ctx.importFormats.map((f) => ({ ...f, extensions: [...f.extensions] })),
      exportFormats: ctx.exportFormats.map((f) => ({ ...f, extensions: [...f.extensions] })),
    };
    },

    'io.exportPlan': (params) => {
    const p = params as RpcParams<'io.exportPlan'>;
    const fmt = ctx.exportFormats.find((f) => f.id === p.format) ?? ctx.exportFormats[0]!;
    const ext = fmt.extensions[0] ?? '.md';
    if (p.scope === 'page') {
      const page = (p.pageId ? ctx.pages.get(p.pageId) : undefined) ?? Array.from(ctx.pages.values())[0];
      const slug = normalizeForMatch(page?.title ?? 'notatka')
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '') || 'notatka';
      const previewPath = `~/Eksport/${slug}${ext}`;
      const summary =
        ctx.settings.language === 'en'
          ? `Single page “${page?.title ?? 'Untitled'}” -> ${fmt.name}`
          : ctx.settings.language === 'de'
            ? `Einzelne Seite „${page?.title ?? 'Unbenannt'}” -> ${fmt.name}`
            : `Pojedyncza strona „${page?.title ?? 'Bez tytułu'}” -> ${fmt.name}`;
      return { fileCount: 1, previewPath, summary };
    }
    const fileCount = ctx.pages.size;
    const previewPath =
      fmt.id === 'markdown'
        ? '~/Eksport/brulion-vault/'
        : `~/Eksport/brulion-vault${ext}`;
    const summary =
      ctx.settings.language === 'en'
        ? `Full notebook (${fileCount} pages) -> ${fmt.name}`
        : ctx.settings.language === 'de'
          ? `Ganzes Notizbuch (${fileCount} Seiten) -> ${fmt.name}`
          : `Cały brulion (${fileCount} stron) -> ${fmt.name}`;
    return { fileCount, previewPath, summary };
    },

    'io.analyzeCsv': (params) => {
    const p = params as RpcParams<'io.analyzeCsv'>;
    const files = p.files.map((f) => {
      let decoded = '';
      try {
        decoded = atob(f.contentBase64.replace(/\s+/g, ''));
      } catch {
        decoded = '';
      }
      const sep = p.options?.separator || (decoded.includes(';') && !decoded.includes(',') ? ';' : ',');
      const lines = decoded.split(/\r?\n/).filter((l) => l.trim().length > 0);
      const parsedRows = lines.map((l) => l.split(sep).map((c) => c.trim().replace(/^"|"$/g, '')));
      const hasHeader = p.options?.header !== false;
      const headers = hasHeader
        ? (parsedRows[0] ?? [])
        : (parsedRows[0] ?? []).map((_, idx) => `Column ${idx + 1}`);
      const dataRows = hasHeader ? parsedRows.slice(1) : parsedRows;
      const columns = headers.map((name, colIdx) => {
        const sample = dataRows[0]?.[colIdx] ?? '';
        const inferred = /^\d+(\.\d+)?$/.test(sample)
          ? 'number'
          : /^\d{4}-\d{2}-\d{2}$/.test(sample)
            ? 'date'
            : /^(true|false|yes|no)$/i.test(sample)
              ? 'checkbox'
              : 'text';
        const prop = name.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '') || `col_${colIdx + 1}`;
        return {
          name,
          property: p.options?.columns?.[name]?.property ?? prop,
          inferred,
          kind: p.options?.columns?.[name]?.kind ?? inferred,
          listSeparator: ',',
          attachments: false,
          filled: dataRows.filter((r) => Boolean(r[colIdx]?.trim())).length,
          sample,
        };
      });
      return {
        path: f.path,
        name: f.path.split('/').pop() ?? f.path,
        encoding: p.options?.encoding || 'UTF-8',
        encodingDetected: !p.options?.encoding,
        separator: sep,
        header: hasHeader,
        columns,
        rows: dataRows.slice(0, 8),
        rowCount: dataRows.length,
        titleColumn: p.options?.titleColumn ?? headers[0] ?? '',
        bodyColumn: p.options?.bodyColumn ?? '',
        titles: dataRows.slice(0, 5).map((r) => r[0] ?? 'Row'),
        samplePage: '',
        truncated: dataRows.length > 8,
      };
    });
    return { files, warnings: [] };
    },

    'io.importFiles': (params) => {
    const p = params as RpcParams<'io.importFiles'>;
    const targetFolder = (p.targetFolder?.trim() || 'Imported').replace(/^\/+|\/+$/g, '');
    const samplePaths: string[] = [];
    let importedPages = 0;
    let importedAssets = 0;
    for (const f of p.files) {
      const base = f.path.split('/').pop() ?? 'Imported.md';
      const outPath = targetFolder ? `${targetFolder}/${base.replace(/\.(csv|txt|html)$/i, '.md')}` : base;
      samplePaths.push(outPath);
      if (outPath.toLowerCase().endsWith('.md')) {
        importedPages += 1;
        if (!p.dryRun) {
          const title = base.replace(/\.[^.]+$/, '');
          const pid = `page-imp-${title.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`;
          let body = '';
          try {
            body = atob(f.contentBase64.replace(/\s+/g, ''));
          } catch {
            body = '';
          }
          ctx.pages.set(pid, {
            id: pid,
            title,
            folderId: targetFolder,
            folderName: targetFolder,
            mode: 'outline',
            favorite: false,
            content: body,
            properties: [],
            tags: [],
            blocks: [],
            updatedAt: new Date().toISOString(),
          });
        }
      } else {
        importedAssets += 1;
      }
    }
    if (!p.dryRun && (importedPages > 0 || importedAssets > 0)) {
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    }
    return {
      importerId: p.importerId,
      dryRun: Boolean(p.dryRun),
      importedPages,
      importedAssets,
      skipped: 0,
      samplePaths,
      warnings: [],
      targetFolder,
    };
    },

    'io.exportPage': (params) => {
    const p = params as RpcParams<'io.exportPage'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const fmt = p.format.toLowerCase();
    const isProtected = fmt === 'html-single' && Boolean(p.password);
    const ext =
      fmt === 'pdf'
        ? '.pdf'
        : fmt === 'html-single'
          ? '.html'
          : fmt === 'docx'
            ? '.docx'
            : fmt === 'json'
              ? '.json'
              : fmt === 'pandoc'
                ? '.zip'
                : '.md';
    const mime =
      fmt === 'pdf'
        ? 'application/pdf'
        : fmt === 'html-single'
          ? 'text/html; charset=utf-8'
          : fmt === 'json'
            ? 'application/json'
            : 'text/markdown; charset=utf-8';
    const rawPayload =
      fmt === 'pdf'
        ? `%PDF-1.4\n% Mock PDF for ${page.title}\n%%EOF\n`
        : isProtected
          ? `<!doctype html><!-- brulion-sealed BRL1 ${p.passwordHint ?? ''} --><html><body>Locked</body></html>`
          : page.content;
    const b64 = btoa(unescape(encodeURIComponent(rawPayload)));
    return {
      format: fmt,
      fileName: `${page.title}${ext}`,
      mimeType: mime,
      sizeBytes: rawPayload.length,
      contentBase64: b64,
      protected: isProtected,
      warnings: [],
    };
    },

    'attachments.list': (params) => {
    const p = params as RpcParams<'attachments.list'>;
    const kind = p.kind ?? 'all';
    const q = normalizeForMatch((p.query ?? '').trim());
    const filtered = ctx.attachments.filter((item) => {
      if (kind !== 'all' && item.kind !== kind) {
        return false;
      }
      if (q.length > 0) {
        const hay = normalizeForMatch(
          `${item.name} ${item.path} ${item.ocrSnippet ?? ''} ${item.referencedBy.map((r) => r.pageTitle).join(' ')}`,
        );
        if (!hay.includes(q)) return false;
      }
      return true;
    });
    const totalBytes = filtered.reduce((acc, item) => acc + item.sizeBytes, 0);
    return {
      items: filtered.map((item) => ({
        ...item,
        referencedBy: item.referencedBy.map((ref) => ({ ...ref })),
      })),
      totalBytes,
    };
    },

    'qr.encode': (params) => {
    const p = params as RpcParams<'qr.encode'>;
    const text = p.text.trim() || 'empty';
    const limit = Math.max(64, Math.min(1800, p.maxPartBytes ?? 1800));
    const chunks: string[] = [];
    for (let i = 0; i < text.length; i += limit) {
      chunks.push(text.slice(i, i + limit));
    }
    const bounded = chunks.slice(0, 20);
    return {
      pageId: '__qr_custom__',
      title: (p.title ?? '').trim() || 'QR',
      truncated: chunks.length > 20,
      parts: bounded.map((chunk, idx) => buildMockQrPart(chunk, idx + 1, bounded.length)),
    };
    },

    'qr.receive': (params) => {
    const p = params as RpcParams<'qr.receive'>;
    const body = p.text.trim();
    if (!body) {
      throw new Error('Scanned QR text is empty');
    }
    if (p.target === 'journal') {
      const jId = 'journal-2026-12-07';
      const existing = ctx.pages.get(jId);
      if (existing) {
        existing.content = `${existing.content.trimEnd()}\n\n${body}`;
        existing.updatedAt = new Date().toISOString();
      }
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
      return {
        ok: true,
        pageId: jId,
        path: 'journals/2026-12-07.md',
        title: '2026-12-07',
      };
    }
    const title = (p.title?.trim() || body.split('\n')[0]?.replace(/^#+\s*/, '').trim() || 'QR Note').slice(0, 48);
    const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'qr-note';
    const pageId = `page-qr-${slug}`;
    const path = `${title}.md`;
    ctx.pages.set(pageId, {
      id: pageId,
      title,
      folderId: '',
      folderName: '',
      mode: 'outline',
      favorite: false,
      content: body,
      properties: [],
      tags: [],
      blocks: [],
      updatedAt: new Date().toISOString(),
    });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { ok: true, pageId, path, title };
    },

    'page.qr': (params) => {
    const p = params as RpcParams<'page.qr'>;
    const page = ctx.getPageOrThrow(p.pageId);
    let baseContent = page.content;
    if (typeof p.blockIndex === 'number') {
      const lines = page.content.split('\n').filter((l) => l.trim().length > 0);
      baseContent = lines[p.blockIndex] ?? page.title;
    }
    const fullText =
      p.format === 'plain'
        ? baseContent.replace(/[#*_`[\]]/g, '').trim()
        : `# ${page.title}\n\n${baseContent}`.trim();
    const chunkLimit = 1800;
    const chunks: string[] = [];
    for (let i = 0; i < fullText.length; i += chunkLimit) {
      chunks.push(fullText.slice(i, i + chunkLimit));
    }
    if (chunks.length === 0) {
      chunks.push(page.title);
    }
    const truncated = chunks.length > 20;
    const bounded = chunks.slice(0, 20);
    const qrResult: PageQrResult = {
      pageId: page.id,
      title: page.title,
      truncated,
      parts: bounded.map((chunk, idx) => buildMockQrPart(chunk, idx + 1, bounded.length)),
    };
    return qrResult;
    },

    'stats.summary': (params) => {
    const p = (params ?? {}) as RpcParams<'stats.summary'>;
    let pageStats: PageStatsDto | undefined;
    if (p.pageId) {
      const target = ctx.getPageOrUnwrittenDay(p.pageId);
      const counted = countMockMarkdownStats(target.content);
      let backlinks = 0;
      for (const other of ctx.pages.values()) {
        if (other.id === target.id) continue;
        if (other.blocks.some((b) => b.text.includes(`[[${target.title}]]`))) {
          backlinks += 1;
        }
      }
      const outgoingLinks = target.blocks.reduce(
        (sum, b) => sum + (b.links?.length ?? 0),
        0,
      );
      const openTasks = target.blocks.filter((b) => b.isTask && !b.done).length;
      const doneTasks = target.blocks.filter((b) => b.isTask && b.done).length;
      pageStats = {
        pageId: target.id,
        title: target.title,
        words: counted.words,
        characters: counted.characters,
        charactersNoSpaces: counted.charactersNoSpaces,
        readingMinutes: counted.readingMinutes,
        lines: target.content.length === 0 ? 0 : target.content.split('\n').length,
        openTasks,
        doneTasks,
        outgoingLinks,
        backlinks,
      };
    }

    let totalWords = 0;
    let totalChars = 0;
    let totalCharsNoSpaces = 0;
    let totalJournalDays = 0;
    const tagSet = new Set<string>();
    for (const candidate of ctx.pages.values()) {
      const counted = countMockMarkdownStats(candidate.content);
      totalWords += counted.words;
      totalChars += counted.characters;
      totalCharsNoSpaces += counted.charactersNoSpaces;
      if (candidate.id.startsWith('journal-')) {
        totalJournalDays += 1;
      }
      for (const tag of candidate.tags) {
        tagSet.add(tag);
      }
    }
    const totalTasksOpen = ctx.tasks.filter((t) => !t.done).length;
    const totalTasksDone = ctx.tasks.filter((t) => t.done).length;
    const vaultStats: VaultStatsDto = {
      totalPages: ctx.pages.size,
      totalJournalDays,
      totalWords,
      totalChars,
      totalCharsNoSpaces,
      totalReadingMinutes: totalWords === 0 ? 0 : Math.max(1, Math.round(totalWords / 200)),
      totalTasksOpen,
      totalTasksDone,
      totalTags: tagSet.size,
      totalAttachments: ctx.attachments.length,
      currentJournalStreakDays: 2,
      longestJournalStreakDays: 4,
    };
    return {
      ...(pageStats ? { page: pageStats } : {}),
      vault: vaultStats,
    };
    },

    'spell.check': (params) => {
    const p = params as RpcParams<'spell.check'>;
    return {
      enabled: ctx.mockSpellEnabled,
      languages: p.languages ?? ctx.mockSpellLangs,
      marks: ctx.mockCheckSpellText(p.text),
      dictionaryWords: Array.from(ctx.mockSpellDict),
    };
    },

    'spell.checkBatch': (params) => {
    const p = params as RpcParams<'spell.checkBatch'>;
    if (!Array.isArray(p.texts)) {
      throw new RpcCallError('Invalid RPC params: missing field `texts`', 'invalid_params');
    }
    if (p.texts.length > 256) {
      throw new RpcCallError(
        'Spellcheck batch exceeds maximum of 256 texts',
        'invalid_params',
      );
    }
    const encoder = new TextEncoder();
    let totalBytes = 0;
    for (const text of p.texts) {
      totalBytes += encoder.encode(text).length;
      if (totalBytes > 512 * 1024) {
        throw new RpcCallError(
          'Spellcheck batch exceeds maximum size of 524288 bytes',
          'invalid_params',
        );
      }
    }
    return {
      enabled: ctx.mockSpellEnabled,
      languages: p.languages ?? ctx.mockSpellLangs,
      results: p.texts.map((text) => ctx.mockCheckSpellText(text)),
      dictionaryWords: Array.from(ctx.mockSpellDict),
    };
    },

    'spell.suggest': (params) => {
    const p = params as RpcParams<'spell.suggest'>;
    const word = p.word.trim();
    if (!word) throw new RpcCallError('Word must not be empty', 'invalid_params');
    const lower = word.toLowerCase();
    const suggestions = !ctx.mockSpellEnabled
      ? []
      : lower === 'wrold'
        ? ['world']
        : lower === 'teh'
          ? ['the']
          : ['note', 'work'];
    return { word, suggestions };
    },

    'spell.addWord': (params) => {
    const p = params as RpcParams<'spell.addWord'>;
    const w = p.word.trim().toLowerCase();
    if (w) ctx.mockSpellDict.add(w);
    return {
      enabled: ctx.mockSpellEnabled,
      languages: ctx.mockSpellLangs,
      dictionaryWords: Array.from(ctx.mockSpellDict),
      available: true,
      dictionaries: [
        { language: 'en', available: true, dictionaryName: 'en_US' },
        { language: 'pl', available: true, dictionaryName: 'pl_PL' },
        { language: 'de', available: true, dictionaryName: 'de_DE' },
      ],
    };
    },

    'spell.ignoreWord': (params) => {
    const p = params as RpcParams<'spell.ignoreWord'>;
    const w = p.word.trim().toLowerCase();
    if (w) ctx.mockSpellIgnored.add(w);
    return {
      enabled: ctx.mockSpellEnabled,
      languages: ctx.mockSpellLangs,
      dictionaryWords: Array.from(ctx.mockSpellDict),
      available: true,
      dictionaries: [
        { language: 'en', available: true, dictionaryName: 'en_US' },
        { language: 'pl', available: true, dictionaryName: 'pl_PL' },
        { language: 'de', available: true, dictionaryName: 'de_DE' },
      ],
    };
    },

    'spell.getConfig': () => {
    return {
      enabled: ctx.mockSpellEnabled,
      languages: ctx.mockSpellLangs,
      dictionaryWords: Array.from(ctx.mockSpellDict),
      available: true,
      dictionaries: [
        { language: 'en', available: true, dictionaryName: 'en_US' },
        { language: 'pl', available: true, dictionaryName: 'pl_PL' },
        { language: 'de', available: true, dictionaryName: 'de_DE' },
      ],
    };
    },

    'spell.setConfig': (params) => {
    const p = params as RpcParams<'spell.setConfig'>;
    if (typeof p.enabled === 'boolean') ctx.mockSpellEnabled = p.enabled;
    if (Array.isArray(p.languages) && p.languages.length > 0) ctx.mockSpellLangs = p.languages;
    if (Array.isArray(p.dictionaryWords)) {
      ctx.mockSpellDict.clear();
      for (const raw of p.dictionaryWords) {
        const w = raw.trim().toLowerCase();
        if (w) ctx.mockSpellDict.add(w);
      }
    }
    return {
      enabled: ctx.mockSpellEnabled,
      languages: ctx.mockSpellLangs,
      dictionaryWords: Array.from(ctx.mockSpellDict),
      available: true,
      dictionaries: [
        { language: 'en', available: true, dictionaryName: 'en_US' },
        { language: 'pl', available: true, dictionaryName: 'pl_PL' },
        { language: 'de', available: true, dictionaryName: 'de_DE' },
      ],
    };
    },
  };
}
