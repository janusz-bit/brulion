import { describe, expect, it } from 'vitest';
import type { TreeFolder, TreePageRef } from '@/rpc';
import {
  buildFolderTree,
  collectFolderIds,
  findAncestorFolderIds,
  isFolderNodeExpanded,
  normalizeFolderPath,
  toggleFolderExpanded,
  type FolderExpansionDefaults,
} from './folderTree';

function makePage(id: string, title: string, folderId: string, updatedAt = '2026-12-20'): TreePageRef {
  return {
    id,
    title,
    folderId,
    folderName: folderId,
    openTasks: 0,
    overdueTasks: 0,
    updatedAt,
  };
}

function makeFolder(
  id: string,
  pages: TreePageRef[] = [],
  extra: Partial<TreeFolder> = {},
): TreeFolder {
  return {
    id,
    name: extra.name ?? id,
    systemKind: extra.systemKind,
    pageCount: pages.length,
    pages,
  };
}

const identityLocalize = (folder: TreeFolder): string => {
  if (folder.systemKind === 'journals') return 'Dziennik';
  if (folder.systemKind === 'templates') return 'Szablony';
  return folder.name;
};

describe('folderTree utilities', () => {
  it('normalizes mixed slashes, duplicate slashes, and surrounding whitespace', () => {
    expect(normalizeFolderPath('  /Import\\Trilium//Notatki dzienne/ ')).toBe(
      'Import/Trilium/Notatki dzienne',
    );
    expect(normalizeFolderPath('///')).toBe('');
  });

  it('builds a recursive folder hierarchy with short leaf names and recursive page totals', () => {
    const folders: TreeFolder[] = [
      makeFolder('journals', [makePage('j1', '2026-12-20', 'journals')], {
        name: 'journals',
        systemKind: 'journals',
      }),
      makeFolder('pages', [makePage('p-root', 'Start', 'pages')], {
        name: 'Strony',
        systemKind: 'pages',
      }),
      makeFolder('AI', [makePage('p-ai', 'Prompt', 'AI')]),
      makeFolder('Import', []),
      makeFolder('Import/Trilium', [makePage('p-toc', 'Spis treści', 'Import/Trilium')]),
      makeFolder('Import/Trilium/Notatki dzienne', []),
      makeFolder('Import/Trilium/Notatki dzienne/2024', [
        makePage('p-drink', 'Drink Mileny', 'Import/Trilium/Notatki dzienne/2024'),
      ]),
      makeFolder('Import/Trilium/OSM Piątnica', [
        makePage('p-tel', 'Numery telefonów', 'Import/Trilium/OSM Piątnica'),
        makePage('p-jobs', 'Oferty pracy', 'Import/Trilium/OSM Piątnica'),
      ]),
      makeFolder('Import/Trilium/OSM Piątnica/Archiwum', [
        makePage('p-old', 'Stary cennik', 'Import/Trilium/OSM Piątnica/Archiwum'),
      ]),
      makeFolder('templates', [makePage('t1', 'Szablon dnia', 'templates')], {
        name: 'templates',
        systemKind: 'templates',
      }),
    ];

    const tree = buildFolderTree(folders, {
      localizeFolder: identityLocalize,
      sortMode: 'name-asc',
      sortLocale: 'pl',
    });

    expect(tree.map((n) => n.leafName)).toEqual(['Dziennik', 'Strony', 'AI', 'Import', 'Szablony']);

    const importNode = tree.find((n) => n.id === 'Import')!;
    expect(importNode.depth).toBe(0);
    expect(importNode.totalPageCount).toBe(5);
    expect(importNode.pages).toHaveLength(0);
    expect(importNode.children.map((c) => c.leafName)).toEqual(['Trilium']);

    const trilium = importNode.children[0]!;
    expect(trilium.depth).toBe(1);
    expect(trilium.fullPath).toBe('Import/Trilium');
    expect(trilium.totalPageCount).toBe(5);
    expect(trilium.pages.map((p) => p.title)).toEqual(['Spis treści']);
    expect(trilium.children.map((c) => c.leafName)).toEqual(['Notatki dzienne', 'OSM Piątnica']);

    const daily = trilium.children[0]!;
    expect(daily.depth).toBe(2);
    expect(daily.totalPageCount).toBe(1);
    expect(daily.children[0]!.leafName).toBe('2024');
    expect(daily.children[0]!.depth).toBe(3);
    expect(daily.children[0]!.totalPageCount).toBe(1);

    const osm = trilium.children[1]!;
    expect(osm.totalPageCount).toBe(3);
    expect(osm.children[0]!.leafName).toBe('Archiwum');
    expect(osm.children[0]!.totalPageCount).toBe(1);
  });

  it('synthesizes missing intermediate parents regardless of input order', () => {
    const folders: TreeFolder[] = [
      makeFolder('Import/Trilium/2024', [makePage('p1', 'Drink Mileny', 'Import/Trilium/2024')]),
      // Real parent arrives AFTER child
      makeFolder('Import', [makePage('p0', 'Intro', 'Import')]),
    ];

    const tree = buildFolderTree(folders, { localizeFolder: identityLocalize });
    expect(tree).toHaveLength(1);
    const importNode = tree[0]!;
    expect(importNode.isSynthetic).toBe(false);
    expect(importNode.totalPageCount).toBe(2);
    expect(importNode.children[0]!.leafName).toBe('Trilium');
    expect(importNode.children[0]!.isSynthetic).toBe(true);
    expect(importNode.children[0]!.totalPageCount).toBe(1);
    expect(importNode.children[0]!.children[0]!.leafName).toBe('2024');
    expect(importNode.children[0]!.children[0]!.isSynthetic).toBe(false);
    expect(collectFolderIds(tree)).toEqual(['Import', 'Import/Trilium', 'Import/Trilium/2024']);
  });

  it('sorts sibling folders and pages for name-asc, name-desc, and modified-desc', () => {
    const folders: TreeFolder[] = [
      makeFolder('Beta', [
        makePage('b1', 'A-note', 'Beta', '2026-12-01'),
        makePage('b2', 'Z-note', 'Beta', '2026-12-19'),
      ]),
      makeFolder('Alpha', []),
      makeFolder('Alpha/Sub2', []),
      makeFolder('Alpha/Sub1', []),
    ];

    const asc = buildFolderTree(folders, { localizeFolder: identityLocalize, sortMode: 'name-asc' });
    expect(asc.map((n) => n.leafName)).toEqual(['Alpha', 'Beta']);
    expect(asc[0]!.children.map((c) => c.leafName)).toEqual(['Sub1', 'Sub2']);
    expect(asc[1]!.pages.map((p) => p.title)).toEqual(['A-note', 'Z-note']);

    const desc = buildFolderTree(folders, { localizeFolder: identityLocalize, sortMode: 'name-desc' });
    expect(desc.map((n) => n.leafName)).toEqual(['Beta', 'Alpha']);
    expect(desc[1]!.children.map((c) => c.leafName)).toEqual(['Sub2', 'Sub1']);
    expect(desc[0]!.pages.map((p) => p.title)).toEqual(['Z-note', 'A-note']);

    const mod = buildFolderTree(folders, {
      localizeFolder: identityLocalize,
      sortMode: 'modified-desc',
    });
    expect(mod[1]!.pages.map((p) => p.title)).toEqual(['Z-note', 'A-note']);
  });

  it('finds every ancestor folder ID for a deeply nested page', () => {
    const folders: TreeFolder[] = [
      makeFolder('Import/Trilium/Notatki dzienne/2024', [
        makePage('p-drink', 'Drink Mileny', 'Import/Trilium/Notatki dzienne/2024'),
      ]),
      makeFolder('Other', [makePage('p-other', 'Other', 'Other')]),
    ];
    const tree = buildFolderTree(folders, { localizeFolder: identityLocalize });
    expect(Array.from(findAncestorFolderIds(tree, 'p-drink'))).toEqual([
      'Import',
      'Import/Trilium',
      'Import/Trilium/Notatki dzienne',
      'Import/Trilium/Notatki dzienne/2024',
    ]);
    expect(findAncestorFolderIds(tree, 'missing').size).toBe(0);
    expect(findAncestorFolderIds(tree, null).size).toBe(0);
  });

  it('toggles folders on the very first click whether initially expanded or collapsed', () => {
    const mobileDefaults: FolderExpansionDefaults = {
      defaultExpandSystemPages: true,
      defaultExpandTopLevelUserFolders: false,
      defaultExpandTemplates: false,
    };
    const folders: TreeFolder[] = [
      makeFolder('pages', [makePage('p1', 'Start', 'pages')], {
        name: 'Strony',
        systemKind: 'pages',
      }),
      makeFolder('Import/Trilium', [makePage('p2', 'Spis', 'Import/Trilium')]),
    ];
    const tree = buildFolderTree(folders, { localizeFolder: identityLocalize });
    const pagesNode = tree[0]!;
    const importNode = tree[1]!;

    // Initially expanded folder (system pages): 1st toggle MUST collapse immediately.
    let overrides: Record<string, boolean> = {};
    const noActive = new Set<string>();
    const initialPagesExpanded = isFolderNodeExpanded(
      pagesNode,
      overrides,
      noActive,
      mobileDefaults,
    );
    expect(initialPagesExpanded).toBe(true);

    overrides = toggleFolderExpanded(overrides, pagesNode.id, initialPagesExpanded);
    expect(isFolderNodeExpanded(pagesNode, overrides, noActive, mobileDefaults)).toBe(false);

    // 2nd toggle expands immediately.
    overrides = toggleFolderExpanded(overrides, pagesNode.id, false);
    expect(isFolderNodeExpanded(pagesNode, overrides, noActive, mobileDefaults)).toBe(true);

    // Initially collapsed user folder: 1st toggle expands immediately.
    expect(isFolderNodeExpanded(importNode, overrides, noActive, mobileDefaults)).toBe(false);
    overrides = toggleFolderExpanded(overrides, importNode.id, false);
    expect(isFolderNodeExpanded(importNode, overrides, noActive, mobileDefaults)).toBe(true);

    // Auto-expanded ancestor of active page: 1st toggle still collapses immediately.
    const activeAncestors = findAncestorFolderIds(tree, 'p2');
    let activeOverrides: Record<string, boolean> = {};
    expect(isFolderNodeExpanded(importNode, activeOverrides, activeAncestors, mobileDefaults)).toBe(
      true,
    );
    activeOverrides = toggleFolderExpanded(activeOverrides, importNode.id, true);
    expect(isFolderNodeExpanded(importNode, activeOverrides, activeAncestors, mobileDefaults)).toBe(
      false,
    );
  });
});
