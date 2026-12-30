import type {
  AppSettingsSnapshot,
  HotkeyBindingDto,
  PageDetail,
  RpcParams,
  RpcResult,
  VaultStatus,
} from '../../../protocol';
import { computeMockCssVars, buildMockLayoutDsl, createDefaultMockLayout } from '../theme';
import { recomputeBlockMeta, markdownToBlocks } from '../blocks';
import type { MockContext, MockHandlerMap } from '../types';

type AppThemeVaultMethod =
  | 'app.bootstrap'
  | 'theme.getCssVariables'
  | 'theme.setAppearance'
  | 'theme.resetLook'
  | 'vault.status'
  | 'vault.open'
  | 'vault.create'
  | 'vault.close'
  | 'vault.delete'
  | 'vault.openDocs'
  | 'vault.getConfig'
  | 'vault.setConfig'
  | 'tree.list'
  | 'folder.create'
  | 'folder.rename'
  | 'folder.move'
  | 'folder.delete'
  | 'layout.get'
  | 'layout.set'
  | 'layout.reset'
  | 'settings.get'
  | 'settings.set'
  | 'hotkeys.list'
  | 'hotkeys.set'
  | 'hotkeys.resetAll'
  | 'workspaces.list'
  | 'workspaces.save'
  | 'snippets.list'
  | 'snippets.save'
  | 'snippets.toggle'
  | 'snippets.delete'
  | 'themes.list'
  | 'themes.apply';

export function createAppThemeVaultHandlers(ctx: MockContext): Pick<MockHandlerMap, AppThemeVaultMethod> {
  return {
    'app.bootstrap': () => {
    const result: RpcResult<'app.bootstrap'> = {
      platform: ctx.options.platform ?? 'web',
      language: ctx.settings.language,
      themeCssVars: computeMockCssVars(ctx.settings.dark, ctx.settings.accent),
      ...ctx.lookFields(),
      vaultPath: ctx.vaultPath,
      vaultName: ctx.vaultName,
      recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
      ...(ctx.isDocsVault ? { isDocsVault: true } : {}),
      ...(ctx.isDocsVault && ctx.previousUserVaultPath ? { previousVaultPath: ctx.previousUserVaultPath } : {}),
    };
    return result;
    },

    'theme.getCssVariables': (params) => {
    const p = params as RpcParams<'theme.getCssVariables'>;
    const dark = p.dark ?? ctx.settings.dark;
    const accent = p.accent ?? ctx.settings.accent;
    const lightSurface = p.lightSurface ?? ctx.settings.lightSurface ?? 'papier2';
    const darkSurface = p.darkSurface ?? ctx.settings.darkSurface ?? 'nocny2';
    const customAccent = p.customAccent ?? ctx.settings.customAccent ?? '';
    const surface = dark ? darkSurface : lightSurface;
    const result: RpcResult<'theme.getCssVariables'> = {
      cssVars: computeMockCssVars(dark, accent, customAccent, surface),
      dark,
      newLook: p.newLook ?? ctx.settings.newLook,
      accent,
      outlineStyle: ctx.settings.outlineStyle,
      reduceMotion: ctx.settings.reduceMotion,
      themeMode: ctx.settings.themeMode,
      customAccent,
      lightSurface,
      darkSurface,
      interfaceScale: ctx.settings.interfaceScale,
      density: ctx.settings.density,
      uiFont: ctx.settings.uiFont,
      readingFont: ctx.settings.readingFont,
      monoFont: ctx.settings.monoFont,
      accentContrast: 5.2,
    };
    return result;
    },

    'theme.setAppearance': (params) => {
    const p = params as RpcParams<'theme.setAppearance'>;
    const nextMode =
      p.themeMode ??
      (p.dark !== undefined
        ? p.dark
          ? 'dark'
          : 'light'
        : ctx.settings.themeMode);
    const nextDark =
      p.themeMode === 'light'
        ? false
        : p.themeMode === 'dark'
          ? true
          : (p.dark ?? ctx.settings.dark);
    const nextLightSurface = p.lightSurface ?? ctx.settings.lightSurface ?? 'papier2';
    const nextDarkSurface = p.darkSurface ?? ctx.settings.darkSurface ?? 'nocny2';
    const nextNewLook =
      p.newLook ??
      (nextDark ? nextDarkSurface === 'nocny2' : nextLightSurface === 'papier2');
    ctx.settings = {
      ...ctx.settings,
      dark: nextDark,
      themeMode: nextMode,
      newLook: nextNewLook,
      accent: p.accent ?? ctx.settings.accent,
      customAccent: p.customAccent ?? ctx.settings.customAccent,
      lightSurface: nextLightSurface,
      darkSurface: nextDarkSurface,
      outlineStyle: p.outlineStyle ?? ctx.settings.outlineStyle,
      reduceMotion: p.reduceMotion ?? ctx.settings.reduceMotion,
      interfaceScale:
        p.interfaceScale !== undefined
          ? Math.min(125, Math.max(85, Math.round(p.interfaceScale)))
          : ctx.settings.interfaceScale,
      density: p.density ?? ctx.settings.density,
      uiFont: p.uiFont ?? ctx.settings.uiFont,
      readingFont: p.readingFont ?? ctx.settings.readingFont,
      monoFont: p.monoFont ?? ctx.settings.monoFont,
    };
    const activeSurface = ctx.settings.dark ? ctx.settings.darkSurface : ctx.settings.lightSurface;
    const cssVars = computeMockCssVars(
      ctx.settings.dark,
      ctx.settings.accent,
      ctx.settings.customAccent,
      activeSurface,
    );
    const result: RpcResult<'theme.setAppearance'> = {
      cssVars,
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
      accentContrast: 5.2,
    };
    ctx.emit({
      type: 'theme.changed',
      cssVars,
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
    return result;
    },

    'theme.resetLook': () => {
    ctx.settings = {
      ...ctx.settings,
      dark: true,
      themeMode: 'system',
      newLook: true,
      accent: 'coral',
      customAccent: '',
      lightSurface: 'papier2',
      darkSurface: 'nocny2',
      outlineStyle: 'dots',
      reduceMotion: false,
      interfaceScale: 100,
      density: 'comfortable',
      uiFont: '',
      readingFont: '',
      monoFont: '',
    };
    const cssVars = computeMockCssVars(true, 'coral', '', 'nocny2');
    ctx.emit({
      type: 'theme.changed',
      cssVars,
      dark: true,
      newLook: true,
      accent: 'coral',
      outlineStyle: 'dots',
      reduceMotion: false,
      themeMode: 'system',
      customAccent: '',
      lightSurface: 'papier2',
      darkSurface: 'nocny2',
      interfaceScale: 100,
      density: 'comfortable',
      uiFont: '',
      readingFont: '',
      monoFont: '',
    });
    return {
      cssVars,
      dark: true,
      newLook: true,
      accent: 'coral',
      outlineStyle: 'dots',
      reduceMotion: false,
      themeMode: 'system',
      customAccent: '',
      lightSurface: 'papier2',
      darkSurface: 'nocny2',
      interfaceScale: 100,
      density: 'comfortable',
      uiFont: '',
      readingFont: '',
      monoFont: '',
      accentContrast: 6.4,
    };
    },

    'vault.status': () => {
    const result: RpcResult<'vault.status'> = {
      open: ctx.vaultOpen,
      path: ctx.vaultPath,
      name: ctx.vaultName,
      pageCount: ctx.pages.size,
      recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
      ...(ctx.isDocsVault ? { isDocsVault: true } : {}),
      ...(ctx.isDocsVault && ctx.previousUserVaultPath ? { previousVaultPath: ctx.previousUserVaultPath } : {}),
    };
    return result;
    },

    'vault.open': (params) => {
    ctx.replaceUndo = null;
    const p = params as RpcParams<'vault.open'>;
    if (ctx.isDocsVault && ctx.savedUserPages) {
      ctx.pages.clear();
      for (const [k, v] of ctx.savedUserPages) ctx.pages.set(k, v);
      ctx.savedUserPages = null;
    }
    ctx.isDocsVault = false;
    ctx.vaultOpen = true;
    ctx.vaultPath = p.path;
    ctx.previousUserVaultPath = p.path;
    const existingIdx = ctx.recentVaults.findIndex((v) => v.path === p.path);
    const nowLabel =
      ctx.settings.language === 'en' ? 'now' : ctx.settings.language === 'de' ? 'jetzt' : 'teraz';
    if (existingIdx >= 0) {
      const [existing] = ctx.recentVaults.splice(existingIdx, 1);
      if (existing) {
        ctx.vaultName = existing.name;
        ctx.recentVaults.unshift({ ...existing, lastOpened: nowLabel });
      }
    } else {
      ctx.vaultName = p.path.split('/').filter(Boolean).pop() ?? 'Brulion';
      ctx.recentVaults.unshift({
        name: ctx.vaultName,
        path: p.path,
        lastOpened: nowLabel,
        syncLabel:
          ctx.settings.language === 'en' ? 'Local' : ctx.settings.language === 'de' ? 'Lokal' : 'Lokalny',
      });
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'opened' });
    const result: RpcResult<'vault.open'> = {
      open: ctx.vaultOpen,
      path: ctx.vaultPath,
      name: ctx.vaultName,
      pageCount: ctx.pages.size,
      recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
    };
    return result;
    },

    'vault.create': (params) => {
    ctx.replaceUndo = null;
    const p = params as RpcParams<'vault.create'>;
    if (ctx.isDocsVault && ctx.savedUserPages) {
      ctx.pages.clear();
      for (const [k, v] of ctx.savedUserPages) ctx.pages.set(k, v);
      ctx.savedUserPages = null;
    }
    ctx.isDocsVault = false;
    const cleanName = p.name.trim() || 'Brulion';
    const cleanPath = p.path.trim() || `~/${cleanName}`;
    ctx.vaultOpen = true;
    ctx.vaultPath = cleanPath;
    ctx.vaultName = cleanName;
    ctx.previousUserVaultPath = cleanPath;
    const nowLabel =
      ctx.settings.language === 'en' ? 'now' : ctx.settings.language === 'de' ? 'jetzt' : 'teraz';
    const existingIdx = ctx.recentVaults.findIndex((v) => v.path === cleanPath);
    if (existingIdx >= 0) {
      ctx.recentVaults.splice(existingIdx, 1);
    }
    ctx.recentVaults.unshift({
      name: cleanName,
      path: cleanPath,
      lastOpened: nowLabel,
      syncLabel:
        ctx.settings.language === 'en' ? 'Local' : ctx.settings.language === 'de' ? 'Lokal' : 'Lokalny',
    });
    // (The folder of a known notebook is not made anew.)
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: existingIdx >= 0 ? 'opened' : 'created' });
    const result: RpcResult<'vault.create'> = {
      open: ctx.vaultOpen,
      path: ctx.vaultPath,
      name: ctx.vaultName,
      pageCount: ctx.pages.size,
      recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
    };
    return result;
    },

    'vault.close': () => {
    ctx.replaceUndo = null;
    ctx.vaultOpen = false;
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'closed' });
    return { closed: true };
    },

    'vault.delete': (params) => {
    const p = params as RpcParams<'vault.delete'>;
    const targetPath = p.path.trim();
    if (!targetPath) {
      throw new Error('Vault path cannot be empty');
    }
    const idx = ctx.recentVaults.findIndex((v) => v.path === targetPath);
    if (idx >= 0) {
      ctx.recentVaults.splice(idx, 1);
    }
    if (ctx.previousUserVaultPath === targetPath) {
      ctx.previousUserVaultPath = ctx.recentVaults[0]?.path ?? null;
    }
    const wasActive = !ctx.isDocsVault && ctx.vaultPath === targetPath;
    ctx.emit({
      type: 'vault.changed',
      vaultPath: targetPath,
      reason: p.deleteFiles ? 'deleted' : 'removed',
    });
    if (wasActive) {
      const next = ctx.recentVaults[0];
      if (next) {
        ctx.vaultOpen = true;
        ctx.vaultPath = next.path;
        ctx.vaultName = next.name;
        ctx.previousUserVaultPath = next.path;
        ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'opened' });
      } else {
        ctx.vaultOpen = false;
        ctx.vaultPath = '';
        ctx.vaultName = '';
      }
    }
    const status: VaultStatus = {
      open: ctx.vaultOpen,
      path: ctx.vaultPath,
      name: ctx.vaultName,
      pageCount: ctx.vaultOpen ? ctx.pages.size : 0,
      recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
      ...(ctx.isDocsVault ? { isDocsVault: true } : {}),
      ...(ctx.isDocsVault && ctx.previousUserVaultPath ? { previousVaultPath: ctx.previousUserVaultPath } : {}),
    };
    const result: RpcResult<'vault.delete'> = {
      deletedPath: targetPath,
      filesDeleted: Boolean(p.deleteFiles),
      status,
    };
    return result;
    },

    'vault.openDocs': (params) => {
    ctx.replaceUndo = null;
    const p = (params ?? {}) as RpcParams<'vault.openDocs'>;
    if (p.toggle && ctx.isDocsVault) {
      if (ctx.savedUserPages) {
        ctx.pages.clear();
        for (const [k, v] of ctx.savedUserPages) ctx.pages.set(k, v);
        ctx.savedUserPages = null;
      }
      ctx.isDocsVault = false;
      const backPath = ctx.previousUserVaultPath ?? ctx.recentVaults[0]?.path ?? '';
      const backEntry = ctx.recentVaults.find((v) => v.path === backPath) ?? ctx.recentVaults[0];
      if (backEntry) {
        ctx.vaultOpen = true;
        ctx.vaultPath = backEntry.path;
        ctx.vaultName = backEntry.name;
        ctx.previousUserVaultPath = backEntry.path;
        ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'opened' });
      } else {
        ctx.vaultOpen = false;
        ctx.vaultPath = '';
        ctx.vaultName = '';
        ctx.emit({ type: 'vault.changed', vaultPath: '', reason: 'closed' });
      }
      const status: VaultStatus = {
        open: ctx.vaultOpen,
        path: ctx.vaultPath,
        name: ctx.vaultName,
        pageCount: ctx.vaultOpen ? ctx.pages.size : 0,
        recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
      };
      const result: RpcResult<'vault.openDocs'> = {
        isDocsVault: false,
        status,
      };
      return result;
    }

    if (!ctx.isDocsVault) {
      ctx.savedUserPages = new Map(ctx.pages);
      if (ctx.vaultOpen && ctx.vaultPath) {
        ctx.previousUserVaultPath = ctx.vaultPath;
      }
    }
    const targetLang = p.language ?? ctx.settings.language;
    const docsFolder =
      targetLang === 'pl'
        ? 'Dokumentacja Brulionu'
        : targetLang === 'de'
          ? 'Brulion-Dokumentation'
          : 'Brulion Documentation';
    const welcomeId =
      targetLang === 'pl'
        ? 'Spis treści.md'
        : targetLang === 'de'
          ? 'Inhalt.md'
          : 'Contents.md';
    const gettingStartedId =
      targetLang === 'pl'
        ? 'Pierwsze kroki.md'
        : targetLang === 'de'
          ? 'Erste Schritte.md'
          : 'Getting started.md';
    const tocBody =
      targetLang === 'pl'
        ? `# Dokumentacja Brulionu\n\nTa dokumentacja jest wbudowanym poradnikiem offline dostępnym w każdej aplikacji Brulion.\n\n## Od czego zacząć\n- [[Pierwsze kroki|Pierwsze kroki]] — notatniki, pierwszy wpis, wyszukiwanie.\n`
        : targetLang === 'de'
          ? `# Brulion-Dokumentation\n\nDiese Dokumentation ist die eingebaute Offline-Anleitung in jeder Brulion-App.\n\n## Wo anfangen\n- [[Erste Schritte|Erste Schritte]] — Notizbücher, erster Eintrag, Suche.\n`
          : `# Brulion Documentation\n\nThis documentation is the built-in offline guide available in every Brulion app.\n\n## Where to start\n- [[Getting started|Getting started]] — notebooks, first entry, search.\n`;
    const gsBody =
      targetLang === 'pl'
        ? `# Pierwsze kroki\n\nDodawaj i usuwaj notatniki w przełączniku notatników. Wróć do [[Spis treści|Spisu treści]].\n`
        : targetLang === 'de'
          ? `# Erste Schritte\n\nNotizbücher im Wechsler hinzufügen und löschen. Zurück zu [[Inhalt|Inhalt]].\n`
          : `# Getting started\n\nAdd and delete notebooks in the notebook switcher. Back to [[Contents|Contents]].\n`;

    ctx.pages.clear();
    const tocPage: PageDetail = {
      id: welcomeId,
      title: docsFolder,
      folderId: 'pages',
      folderName: targetLang === 'pl' ? 'Strony' : targetLang === 'de' ? 'Seiten' : 'Pages',
      mode: 'document',
      favorite: false,
      updatedAt: 'teraz',
      properties: [{ key: 'brulion', value: 'document' }],
      tags: [targetLang === 'pl' ? 'dokumentacja' : targetLang === 'de' ? 'dokumentation' : 'documentation'],
      blocks: recomputeBlockMeta(markdownToBlocks(welcomeId, tocBody)),
      content: tocBody,
    };
    const gsPage: PageDetail = {
      id: gettingStartedId,
      title: gettingStartedId.replace(/\.md$/, ''),
      folderId: 'pages',
      folderName: targetLang === 'pl' ? 'Strony' : targetLang === 'de' ? 'Seiten' : 'Pages',
      mode: 'document',
      favorite: false,
      updatedAt: 'teraz',
      properties: [{ key: 'brulion', value: 'document' }],
      tags: [targetLang === 'pl' ? 'dokumentacja' : targetLang === 'de' ? 'dokumentation' : 'documentation'],
      blocks: recomputeBlockMeta(markdownToBlocks(gettingStartedId, gsBody)),
      content: gsBody,
    };
    ctx.pages.set(tocPage.id, tocPage);
    ctx.pages.set(gsPage.id, gsPage);

    ctx.isDocsVault = true;
    ctx.vaultOpen = true;
    ctx.vaultPath = `/brulion-docs/${docsFolder}`;
    ctx.vaultName = docsFolder;
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'opened' });
    const status: VaultStatus = {
      open: true,
      path: ctx.vaultPath,
      name: ctx.vaultName,
      pageCount: ctx.pages.size,
      recentVaults: ctx.recentVaults.map((v) => ({ ...v })),
      isDocsVault: true,
      ...(ctx.previousUserVaultPath ? { previousVaultPath: ctx.previousUserVaultPath } : {}),
    };
    const result: RpcResult<'vault.openDocs'> = {
      isDocsVault: true,
      welcomePageId: welcomeId,
      ...(ctx.previousUserVaultPath ? { previousVaultPath: ctx.previousUserVaultPath } : {}),
      status,
    };
    return result;
    },

    'vault.getConfig': () => {
    return { ...ctx.mockVaultConfig, warnings: [...ctx.mockVaultConfig.warnings] };
    },

    'vault.setConfig': (params) => {
    const p = params as RpcParams<'vault.setConfig'>;
    const warnings: string[] = [];
    const next = { ...ctx.mockVaultConfig };
    if (p.journalsFolder !== undefined) next.journalsFolder = p.journalsFolder.trim();
    if (p.journalFileFormat !== undefined) {
      const fmt = p.journalFileFormat.trim();
      if (fmt && fmt.includes('d') && fmt.includes('M') && fmt.includes('y')) {
        next.journalFileFormat = fmt;
      } else {
        warnings.push(`Invalid journal format: "${fmt}"`);
      }
    }
    if (p.journalTemplate !== undefined) next.journalTemplate = p.journalTemplate.trim();
    if (p.weeklyFolder !== undefined) next.weeklyFolder = p.weeklyFolder.trim();
    if (p.weeklyFileFormat !== undefined) next.weeklyFileFormat = p.weeklyFileFormat.trim();
    if (p.weeklyTemplate !== undefined) next.weeklyTemplate = p.weeklyTemplate.trim();
    if (p.monthlyFolder !== undefined) next.monthlyFolder = p.monthlyFolder.trim();
    if (p.monthlyFileFormat !== undefined) next.monthlyFileFormat = p.monthlyFileFormat.trim();
    if (p.monthlyTemplate !== undefined) next.monthlyTemplate = p.monthlyTemplate.trim();
    if (p.templatesFolder !== undefined) next.templatesFolder = p.templatesFolder.trim();
    if (p.attachmentsFolder !== undefined) next.attachmentsFolder = p.attachmentsFolder.trim();
    if (p.newPagesFolder !== undefined) next.newPagesFolder = p.newPagesFolder.trim();
    if (p.defaultReminderTime !== undefined) next.defaultReminderTime = p.defaultReminderTime.trim();
    if (p.weekStartsOn !== undefined) next.weekStartsOn = p.weekStartsOn === 0 ? 7 : p.weekStartsOn;
    if (p.journalMode !== undefined) next.journalMode = p.journalMode;
    if (p.pageMode !== undefined) next.pageMode = p.pageMode;
    if (p.saveObsidianSettings !== undefined) next.saveObsidianSettings = p.saveObsidianSettings;
    if (p.followsOutsideLinks !== undefined) next.followsOutsideLinks = p.followsOutsideLinks;
    const jFolder = next.journalsFolder.replace(/^\/+|\/+$/g, '');
    next.journalPreview = jFolder ? `${jFolder}/2026-12-09.md` : '2026-12-09.md';
    const wFolder = next.weeklyFolder.replace(/^\/+|\/+$/g, '');
    next.weeklyPreview = wFolder ? `${wFolder}/2026-W50.md` : '2026-W50.md';
    const mFolder = next.monthlyFolder.replace(/^\/+|\/+$/g, '');
    next.monthlyPreview = mFolder ? `${mFolder}/2026-12.md` : '2026-12.md';
    next.warnings = warnings;
    ctx.mockVaultConfig = next;
    return { ...ctx.mockVaultConfig, warnings: [...ctx.mockVaultConfig.warnings] };
    },

    'tree.list': () => {
    return ctx.buildTree();
    },

    'folder.create': (params) => {
    const p = params as RpcParams<'folder.create'>;
    const cleanName = ctx.validateRelativeFolderPath(p.name);
    if (!cleanName) {
      throw new Error('Folder name cannot be empty');
    }
    let parentPath = '';
    if (p.parentFolderId && p.parentFolderId.trim().length > 0) {
      parentPath = ctx.resolveMockFolder(p.parentFolderId).path;
    }
    const fullPath = parentPath ? `${parentPath}/${cleanName}` : cleanName;
    const folderId = fullPath;
    const folderName = fullPath;
    if (!ctx.customFolders.some((f) => f.id === folderId)) {
      ctx.customFolders.push({ id: folderId, name: folderName, path: fullPath });
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { folderId, folderName, path: fullPath };
    },

    'folder.rename': (params) => {
    const p = params as RpcParams<'folder.rename'>;
    const rawName = p.name.trim();
    if (!rawName) throw new Error('Folder name cannot be empty');
    if (rawName.includes('/') || rawName.includes('\\')) {
      throw new Error('Folder name cannot contain path separators');
    }
    if (rawName === '.' || rawName === '..' || rawName.startsWith('.')) {
      throw new Error('Folder name cannot start with a dot');
    }
    const source = ctx.resolveMockFolder(p.folderId);
    const oldPath = source.path.trim();
    if (!oldPath || /^\.(brulion|git|trash)(\/|$)/i.test(oldPath)) {
      throw new Error(`Cannot modify protected directory '${oldPath}'`);
    }
    const parent = oldPath.includes('/') ? oldPath.slice(0, oldPath.lastIndexOf('/')) : '';
    const nextPath = parent ? `${parent}/${rawName}` : rawName;
    const idx = ctx.customFolders.findIndex((f) => f.id === source.id || f.path === oldPath);
    if (idx >= 0) {
      ctx.customFolders[idx] = { id: nextPath, name: nextPath, path: nextPath };
    } else {
      ctx.customFolders.push({ id: nextPath, name: nextPath, path: nextPath });
    }
    for (const page of ctx.pages.values()) {
      if (page.folderId === source.id || page.folderId === oldPath) {
        page.folderId = nextPath;
        page.folderName = nextPath;
      } else if (page.folderId.startsWith(`${oldPath}/`)) {
        const updated = `${nextPath}${page.folderId.slice(oldPath.length)}`;
        page.folderId = updated;
        page.folderName = updated;
      }
    }
    for (const cf of ctx.customFolders) {
      if (cf.path.startsWith(`${oldPath}/`)) {
        const updated = `${nextPath}${cf.path.slice(oldPath.length)}`;
        cf.id = updated;
        cf.name = updated;
        cf.path = updated;
      }
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      oldPath,
      path: nextPath,
      folderId: nextPath,
      folderName: nextPath,
      rewritten: [],
    };
    },

    'folder.move': (params) => {
    const p = params as RpcParams<'folder.move'>;
    const source = ctx.resolveMockFolder(p.folderId);
    const oldPath = source.path.trim();
    if (!oldPath || /^\.(brulion|git|trash)(\/|$)/i.test(oldPath)) {
      throw new Error(`Cannot modify protected directory '${oldPath}'`);
    }
    const rawTarget = p.targetFolderId.trim();
    const isRootTarget =
      !rawTarget || rawTarget === 'root' || rawTarget === 'pages' || rawTarget === 'folder-pages';
    const targetPath = isRootTarget ? '' : ctx.resolveMockFolder(rawTarget).path.trim();
    if (targetPath && /^\.(brulion|git|trash)(\/|$)/i.test(targetPath)) {
      throw new Error(`Cannot move folder into protected directory '${targetPath}'`);
    }
    const oldLower = oldPath.toLowerCase();
    const targetLower = targetPath.toLowerCase();
    if (targetLower === oldLower || targetLower.startsWith(`${oldLower}/`)) {
      throw new Error('Cannot move a folder into itself or one of its subfolders');
    }
    const leaf = oldPath.includes('/') ? oldPath.slice(oldPath.lastIndexOf('/') + 1) : oldPath;
    const nextPath = targetPath ? `${targetPath}/${leaf}` : leaf;
    const idx = ctx.customFolders.findIndex((f) => f.id === source.id || f.path === oldPath);
    if (idx >= 0) {
      ctx.customFolders[idx] = { id: nextPath, name: nextPath, path: nextPath };
    } else {
      ctx.customFolders.push({ id: nextPath, name: nextPath, path: nextPath });
    }
    for (const page of ctx.pages.values()) {
      if (page.folderId === source.id || page.folderId === oldPath) {
        page.folderId = nextPath;
        page.folderName = nextPath;
      } else if (page.folderId.startsWith(`${oldPath}/`)) {
        const updated = `${nextPath}${page.folderId.slice(oldPath.length)}`;
        page.folderId = updated;
        page.folderName = updated;
      }
    }
    for (const cf of ctx.customFolders) {
      if (cf.path.startsWith(`${oldPath}/`)) {
        const updated = `${nextPath}${cf.path.slice(oldPath.length)}`;
        cf.id = updated;
        cf.name = updated;
        cf.path = updated;
      }
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      oldPath,
      path: nextPath,
      folderId: nextPath,
      folderName: nextPath,
      rewritten: [],
    };
    },

    'folder.delete': (params) => {
    const p = params as RpcParams<'folder.delete'>;
    const source = ctx.resolveMockFolder(p.folderId);
    const oldPath = source.path.trim();
    if (!oldPath || /^\.(brulion|git|trash)(\/|$)/i.test(oldPath)) {
      throw new Error(`Cannot modify protected directory '${oldPath}'`);
    }
    ctx.customFolders = ctx.customFolders.filter(
      (cf) => cf.id !== source.id && cf.path !== oldPath && !cf.path.startsWith(`${oldPath}/`),
    );
    for (const [id, page] of Array.from(ctx.pages.entries())) {
      if (
        page.folderId === source.id ||
        page.folderId === oldPath ||
        page.folderId.startsWith(`${oldPath}/`)
      ) {
        ctx.pages.delete(id);
      }
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      deleted: true,
      path: oldPath,
      trashPath: `.trash/${oldPath}`,
    };
    },

    'layout.get': () => {
    const isExtOn = (id: string) => {
      const found = ctx.extensions.find(
        (e) =>
          e.id === id ||
          (id === 'nawyki' && e.id === 'ext-habits') ||
          (id === 'fiszki' && e.id === 'ext-flashcards') ||
          (id === 'silownia' && e.id === 'ext-gym'),
      );
      return found ? found.enabled : true;
    };
    const allowedId = (id: string) => {
      if (id === 'habits') return isExtOn('nawyki');
      if (id === 'flashcards') return isExtOn('fiszki');
      if (id === 'gym') return isExtOn('silownia');
      return true;
    };
    return {
      ...ctx.mockLayout,
      sidebarSections: ctx.mockLayout.sidebarSections.map((s) => ({ ...s })),
      railItems: ctx.mockLayout.railItems.filter((r) => allowedId(r.id)).map((r) => ({ ...r })),
      bottomNavTabs: ctx.mockLayout.bottomNavTabs.filter(allowedId),
      moreHidden: [...ctx.mockLayout.moreHidden],
      warnings: [...ctx.mockLayout.warnings],
      availableMoreIds: [...ctx.mockLayout.availableMoreIds],
    };
    },

    'layout.set': (params) => {
    const p = params as RpcParams<'layout.set'>;
    const next = {
      ...ctx.mockLayout,
      ...(p.sidebarHidden !== undefined ? { sidebarHidden: p.sidebarHidden } : {}),
      ...(p.sidebarSections !== undefined
        ? {
            sidebarSections: p.sidebarSections.map((s) => ({
              id: s.id,
              visible: s.visible,
              separatorAfter: Boolean(s.separatorAfter),
            })),
          }
        : {}),
      ...(p.railItems !== undefined
        ? {
            railItems: p.railItems.map((r) => ({
              id: r.id,
              visible: r.visible,
              separatorAfter: Boolean(r.separatorAfter),
            })),
          }
        : {}),
      ...(p.railExpands !== undefined ? { railExpands: p.railExpands } : {}),
      ...(p.bottomNavTabs !== undefined
        ? { bottomNavTabs: p.bottomNavTabs.slice(0, 5) }
        : {}),
      ...(p.moreHidden !== undefined ? { moreHidden: [...p.moreHidden] } : {}),
      ...(p.tabBar !== undefined ? { tabBar: p.tabBar } : {}),
      ...(p.layoutFollowsNotebook !== undefined
        ? { layoutFollowsNotebook: p.layoutFollowsNotebook }
        : {}),
    };
    next.dslText = p.dslText !== undefined ? p.dslText : buildMockLayoutDsl(next);
    ctx.mockLayout = next;
    return {
      ...ctx.mockLayout,
      sidebarSections: ctx.mockLayout.sidebarSections.map((s) => ({ ...s })),
      railItems: ctx.mockLayout.railItems.map((r) => ({ ...r })),
      bottomNavTabs: [...ctx.mockLayout.bottomNavTabs],
      moreHidden: [...ctx.mockLayout.moreHidden],
      warnings: [...ctx.mockLayout.warnings],
      availableMoreIds: [...ctx.mockLayout.availableMoreIds],
    };
    },

    'layout.reset': () => {
    ctx.mockLayout = createDefaultMockLayout();
    return {
      ...ctx.mockLayout,
      sidebarSections: ctx.mockLayout.sidebarSections.map((s) => ({ ...s })),
      railItems: ctx.mockLayout.railItems.map((r) => ({ ...r })),
      bottomNavTabs: [...ctx.mockLayout.bottomNavTabs],
      moreHidden: [...ctx.mockLayout.moreHidden],
      warnings: [...ctx.mockLayout.warnings],
      availableMoreIds: [...ctx.mockLayout.availableMoreIds],
    };
    },

    'settings.get': () => {
    return { ...ctx.settings };
    },

    'settings.set': (params) => {
    const p = params as RpcParams<'settings.set'>;
    const prevDark = ctx.settings.dark;
    const prevAccent = ctx.settings.accent;
    const prevOutline = ctx.settings.outlineStyle;
    const prevNewLook = ctx.settings.newLook;
    const prevReduceMotion = ctx.settings.reduceMotion;

    // Sound configs are read with Rust's defaults (`mode: 'default'`, empty uri and title).
    const { reminderSound, alarmSound, ...patch } = p.patch;
    const next: AppSettingsSnapshot = { ...ctx.settings, ...patch };
    if (typeof p.patch.sidebarWidth === 'number') {
      next.sidebarWidth = Number.isFinite(p.patch.sidebarWidth)
        ? Math.min(420, Math.max(200, Math.round(p.patch.sidebarWidth)))
        : ctx.settings.sidebarWidth;
    }
    if (typeof p.patch.snoozeMinutes === 'number') {
      next.snoozeMinutes = Math.min(120, Math.max(1, Math.round(p.patch.snoozeMinutes)));
    }
    if (typeof p.patch.alarmRingMinutes === 'number') {
      next.alarmRingMinutes = Math.min(60, Math.max(1, Math.round(p.patch.alarmRingMinutes)));
    }
    if (typeof p.patch.backgroundCheckMinutes === 'number') {
      const v = Math.round(p.patch.backgroundCheckMinutes);
      if (v <= 0) {
        next.backgroundCheckMinutes = 0;
      } else {
        let best = 15;
        for (const c of [15, 30, 60]) {
          if (Math.abs(c - v) <= Math.abs(best - v)) best = c;
        }
        next.backgroundCheckMinutes = best;
      }
    }
    if (reminderSound) {
      const uri = (reminderSound.uri ?? '').trim();
      const title = (reminderSound.title ?? '').trim().replace(/\s+/g, ' ');
      const requested = reminderSound.mode ?? 'default';
      const mode = requested === 'custom' && !uri ? 'default' : requested;
      next.reminderSound = { mode, uri, title };
    }
    if (alarmSound) {
      const uri = (alarmSound.uri ?? '').trim();
      const title = (alarmSound.title ?? '').trim().replace(/\s+/g, ' ');
      const requested = alarmSound.mode ?? 'default';
      const mode = requested === 'custom' && !uri ? 'default' : requested;
      next.alarmSound = { mode, uri, title };
    }
    ctx.settings = next;

    if (
      ctx.settings.dark !== prevDark ||
      ctx.settings.accent !== prevAccent ||
      ctx.settings.outlineStyle !== prevOutline ||
      ctx.settings.newLook !== prevNewLook ||
      ctx.settings.reduceMotion !== prevReduceMotion
    ) {
      ctx.emit({
        type: 'theme.changed',
        cssVars: computeMockCssVars(ctx.settings.dark, ctx.settings.accent),
        ...ctx.lookFields(),
      });
    }
    ctx.emit({
      type: 'settings.changed',
      settings: { ...ctx.settings },
    });
    return { ...ctx.settings };
    },

    'hotkeys.list': () => {
    const bindings: HotkeyBindingDto[] = Array.from(ctx.mockHotkeys.entries()).map(
      ([commandId, keys]) => ({ commandId, keys }),
    );
    return { bindings };
    },

    'hotkeys.set': (params) => {
    const p = params as RpcParams<'hotkeys.set'>;
    if (p.keys?.trim()) {
      ctx.mockHotkeys.set(p.commandId, p.keys.trim());
    } else {
      ctx.mockHotkeys.delete(p.commandId);
    }
    const bindings: HotkeyBindingDto[] = Array.from(ctx.mockHotkeys.entries()).map(
      ([commandId, keys]) => ({ commandId, keys }),
    );
    return { bindings };
    },

    'hotkeys.resetAll': () => {
    ctx.mockHotkeys.clear();
    return { bindings: [] };
    },

    'workspaces.list': () => {
    return { workspaces: Array.from(ctx.mockWorkspaces.values()) };
    },

    'workspaces.save': (params) => {
    const p = params as RpcParams<'workspaces.save'>;
    if (p.delete) {
      ctx.mockWorkspaces.delete(p.name);
    } else {
      ctx.mockWorkspaces.set(p.name, {
        name: p.name,
        stateJson: p.stateJson ?? '{}',
        updatedAt: 'teraz',
      });
    }
    return { workspaces: Array.from(ctx.mockWorkspaces.values()) };
    },

    'snippets.list': () => {
    return { snippets: Array.from(ctx.mockSnippets.values()) };
    },

    'snippets.save': (params) => {
    const p = params as RpcParams<'snippets.save'>;
    const stem = p.name.replace(/\.css$/i, '').trim();
    const prev = ctx.mockSnippets.get(stem);
    ctx.mockSnippets.set(stem, {
      name: stem,
      enabled: p.enabled ?? prev?.enabled ?? true,
      css: p.css,
      source: 'brulion',
    });
    return { snippets: Array.from(ctx.mockSnippets.values()) };
    },

    'snippets.toggle': (params) => {
    const p = params as RpcParams<'snippets.toggle'>;
    const stem = p.name.replace(/\.css$/i, '').trim();
    const prev = ctx.mockSnippets.get(stem);
    if (prev) {
      ctx.mockSnippets.set(stem, { ...prev, enabled: p.enabled });
    }
    return { snippets: Array.from(ctx.mockSnippets.values()) };
    },

    'snippets.delete': (params) => {
    const p = params as RpcParams<'snippets.delete'>;
    const stem = p.name.replace(/\.css$/i, '').trim();
    ctx.mockSnippets.delete(stem);
    return { snippets: Array.from(ctx.mockSnippets.values()) };
    },

    'themes.list': () => {
    return {
      ...(ctx.activeThemePath ? { activeThemePath: ctx.activeThemePath } : {}),
      pages: ctx.mockThemePages.map((tp) => ({
        ...tp,
        issues: [...tp.issues],
        cssVariables: { ...tp.cssVariables },
      })),
    };
    },

    'themes.apply': (params) => {
    const p = (params ?? {}) as RpcParams<'themes.apply'>;
    const requested = p.themePath?.trim();
    const base = computeMockCssVars(ctx.settings.dark, ctx.settings.accent);
    if (!requested) {
      ctx.activeThemePath = undefined;
      ctx.emit({
        type: 'theme.changed',
        cssVars: base,
        ...ctx.lookFields(),
      });
      return {
        appliedTokens: 0,
        cssVariables: base,
      };
    }
    const found = ctx.mockThemePages.find((tp) => tp.path === requested);
    if (!found) {
      throw new Error(`Theme page not found: ${requested}`);
    }
    ctx.activeThemePath = found.path;
    const merged = { ...base, ...found.cssVariables };
    ctx.emit({
      type: 'theme.changed',
      cssVars: merged,
      ...ctx.lookFields(),
    });
    return {
      activeThemePath: found.path,
      appliedTokens: found.tokenCount,
      cssVariables: merged,
    };
    },
  };
}
