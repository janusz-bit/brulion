import type { TreeFolder, TreePageRef } from '@/rpc';

export type TreeSortMode = 'name-asc' | 'name-desc' | 'modified-desc';

export interface FolderTreeNode {
  /** Stable identifier used for React keys, expand/collapse state, and folder actions. */
  id: string;
  /** Short leaf label shown on this row (e.g. "Trilium", "Notatki dzienne", "2024"). */
  leafName: string;
  /** Full display path for tooltips / accessible titles (e.g. "Import/Trilium/Notatki dzienne"). */
  fullPath: string;
  /** 0-based nesting depth inside the tree. */
  depth: number;
  /** Protocol folder (real or synthesized intermediate ancestor). */
  folder: TreeFolder;
  /** True when synthesized solely to connect a nested child to the root. */
  isSynthetic: boolean;
  /** Direct child subfolders, sorted according to sortMode. */
  children: FolderTreeNode[];
  /** Direct pages inside this folder, sorted according to sortMode. */
  pages: TreePageRef[];
  /** Total pages in this folder and all descendant folders recursively. */
  totalPageCount: number;
}

export interface BuildFolderTreeOptions {
  localizeFolder: (folder: TreeFolder) => string;
  sortMode?: TreeSortMode;
  sortLocale?: string;
}

export interface FolderExpansionDefaults {
  defaultExpandSystemPages: boolean;
  defaultExpandTopLevelUserFolders: boolean;
  defaultExpandTemplates?: boolean;
}

/** Normalize a relative folder path by unifying separators and stripping empty segments. */
export function normalizeFolderPath(raw: string): string {
  return raw
    .replace(/\\/g, '/')
    .split('/')
    .map((segment) => segment.trim())
    .filter((segment) => segment.length > 0)
    .join('/');
}

interface MutableUserNode {
  pathKey: string;
  id: string;
  leafName: string;
  fullPath: string;
  folder: TreeFolder;
  isSynthetic: boolean;
  childrenBySegment: Map<string, MutableUserNode>;
  pages: TreePageRef[];
}

function compareText(a: string, b: string, locale?: string): number {
  return a.localeCompare(b, locale, { numeric: true, sensitivity: 'base' });
}

function sortPages(
  pages: readonly TreePageRef[],
  sortMode: TreeSortMode,
  locale?: string,
): TreePageRef[] {
  const copy = [...pages];
  if (sortMode === 'name-asc') {
    copy.sort((a, b) => compareText(a.title, b.title, locale));
  } else if (sortMode === 'name-desc') {
    copy.sort((a, b) => compareText(b.title, a.title, locale));
  } else {
    copy.sort(
      (a, b) => b.updatedAt.localeCompare(a.updatedAt) || compareText(a.title, b.title, locale),
    );
  }
  return copy;
}

function sortFolderNodes(
  nodes: FolderTreeNode[],
  sortMode: TreeSortMode,
  locale?: string,
): FolderTreeNode[] {
  const copy = [...nodes];
  if (sortMode === 'name-desc') {
    copy.sort((a, b) => compareText(b.leafName, a.leafName, locale));
  } else {
    copy.sort((a, b) => compareText(a.leafName, b.leafName, locale));
  }
  return copy;
}

function finalizeUserNode(
  node: MutableUserNode,
  depth: number,
  sortMode: TreeSortMode,
  locale?: string,
): FolderTreeNode {
  const unsortedChildren = Array.from(node.childrenBySegment.values()).map((child) =>
    finalizeUserNode(child, depth + 1, sortMode, locale),
  );
  const children = sortFolderNodes(unsortedChildren, sortMode, locale);
  const pages = sortPages(node.pages, sortMode, locale);
  const descendantPages = children.reduce((sum, child) => sum + child.totalPageCount, 0);
  const totalPageCount = pages.length + descendantPages;
  return {
    id: node.id,
    leafName: node.leafName,
    fullPath: node.fullPath,
    depth,
    folder: {
      ...node.folder,
      pages,
      pageCount: pages.length,
    },
    isSynthetic: node.isSynthetic,
    children,
    pages,
    totalPageCount,
  };
}

/**
 * Convert the backend's flat `TreeFolder[]` list into a recursive folder tree.
 *
 * System folders (`journals`, `pages`, `templates`) stay at depth 0 in their relative positions.
 * User folders (`systemKind == null`) are nested by `/`-separated path segments, synthesizing any
 * missing intermediate parent folders and computing recursive `totalPageCount` across subtrees.
 */
export function buildFolderTree(
  folders: readonly TreeFolder[],
  options: BuildFolderTreeOptions,
): FolderTreeNode[] {
  const sortMode = options.sortMode ?? 'name-asc';
  const locale = options.sortLocale;

  type TopSlot =
    | { kind: 'system'; node: FolderTreeNode }
    | { kind: 'user-group' };

  const slots: TopSlot[] = [];
  let userGroupInserted = false;
  const rootUserNodes = new Map<string, MutableUserNode>();

  const ensureUserNode = (segments: string[]): MutableUserNode => {
    let siblings = rootUserNodes;
    let current: MutableUserNode | undefined;
    let accPath = '';

    for (const segment of segments) {
      accPath = accPath ? `${accPath}/${segment}` : segment;
      let next = siblings.get(segment);
      if (!next) {
        next = {
          pathKey: accPath,
          id: accPath,
          leafName: segment,
          fullPath: accPath,
          folder: {
            id: accPath,
            name: accPath,
            pageCount: 0,
            pages: [],
          },
          isSynthetic: true,
          childrenBySegment: new Map(),
          pages: [],
        };
        siblings.set(segment, next);
      }
      current = next;
      siblings = next.childrenBySegment;
    }

    // `segments` is guaranteed non-empty by callers.
    return current!;
  };

  for (const folder of folders) {
    if (folder.systemKind) {
      const displayName = options.localizeFolder(folder);
      const pages = sortPages(folder.pages, sortMode, locale);
      slots.push({
        kind: 'system',
        node: {
          id: folder.id,
          leafName: displayName,
          fullPath: displayName,
          depth: 0,
          folder: {
            ...folder,
            pages,
            pageCount: pages.length,
          },
          isSynthetic: false,
          children: [],
          pages,
          totalPageCount: pages.length,
        },
      });
      continue;
    }

    if (!userGroupInserted) {
      slots.push({ kind: 'user-group' });
      userGroupInserted = true;
    }

    const localized = options.localizeFolder(folder);
    const normalizedName = normalizeFolderPath(localized);
    const normalizedId = normalizeFolderPath(folder.id);
    const pathSource = normalizedName || normalizedId || folder.id;
    const segments = pathSource.split('/').filter(Boolean);
    if (segments.length === 0) continue;

    const target = ensureUserNode(segments);
    if (target.isSynthetic) {
      target.id = folder.id;
      target.folder = folder;
      target.isSynthetic = false;
      target.fullPath = normalizedName || target.fullPath;
      target.leafName = segments[segments.length - 1] ?? target.leafName;
    }
    if (folder.pages.length > 0) {
      const seenPageIds = new Set(target.pages.map((p) => p.id));
      for (const page of folder.pages) {
        if (!seenPageIds.has(page.id)) {
          seenPageIds.add(page.id);
          target.pages.push(page);
        }
      }
    }
  }

  const finalizedUserRoots = sortFolderNodes(
    Array.from(rootUserNodes.values()).map((node) => finalizeUserNode(node, 0, sortMode, locale)),
    sortMode,
    locale,
  );

  const result: FolderTreeNode[] = [];
  for (const slot of slots) {
    if (slot.kind === 'system') {
      result.push(slot.node);
    } else {
      result.push(...finalizedUserRoots);
    }
  }
  return result;
}

/** Collect every folder node ID in pre-order (including synthesized intermediate parents). */
export function collectFolderIds(nodes: readonly FolderTreeNode[]): string[] {
  const ids: string[] = [];
  const visit = (list: readonly FolderTreeNode[]) => {
    for (const node of list) {
      ids.push(node.id);
      if (node.children.length > 0) {
        visit(node.children);
      }
    }
  };
  visit(nodes);
  return ids;
}

/** Find the IDs of every ancestor folder (from root down to parent) containing `pageId`. */
export function findAncestorFolderIds(
  nodes: readonly FolderTreeNode[],
  pageId: string | null | undefined,
): Set<string> {
  const ancestors = new Set<string>();
  if (!pageId) return ancestors;

  const visit = (node: FolderTreeNode, trail: string[]): boolean => {
    const nextTrail = [...trail, node.id];
    if (node.pages.some((page) => page.id === pageId)) {
      for (const id of nextTrail) ancestors.add(id);
      return true;
    }
    let found = false;
    for (const child of node.children) {
      if (visit(child, nextTrail)) {
        found = true;
      }
    }
    return found;
  };

  for (const root of nodes) {
    visit(root, []);
  }
  return ancestors;
}

/**
 * Resolve whether a folder node is currently expanded.
 *
 * Any explicit user toggle in `overrides` always takes precedence over defaults and active-page
 * auto-expansion so a single tap/click always collapses or expands reliably.
 */
export function isFolderNodeExpanded(
  node: FolderTreeNode,
  overrides: Readonly<Record<string, boolean>>,
  ancestorIdsOfActivePage: ReadonlySet<string>,
  defaults: FolderExpansionDefaults,
): boolean {
  const explicit = overrides[node.id];
  if (explicit !== undefined) return explicit;
  if (ancestorIdsOfActivePage.has(node.id)) return true;
  if (node.folder.systemKind === 'journals') return false;
  if (node.folder.systemKind === 'pages') return defaults.defaultExpandSystemPages;
  if (node.folder.systemKind === 'templates') return defaults.defaultExpandTemplates ?? false;
  return node.depth === 0 && defaults.defaultExpandTopLevelUserFolders;
}

/**
 * Toggle a folder against its *effective* current expanded state so a single tap/click always
 * flips it — even on the very first interaction when `prev[folderId]` is still `undefined`.
 */
export function toggleFolderExpanded(
  prev: Readonly<Record<string, boolean>>,
  folderId: string,
  currentlyExpanded: boolean,
): Record<string, boolean> {
  return {
    ...prev,
    [folderId]: !currentlyExpanded,
  };
}

/**
 * Normalize text for case- and diacritic-insensitive tree filtering, including Polish `ł`/`Ł`
 * (which Unicode NFD does not decompose).
 */
export function foldForTreeFilter(input: string): string {
  return input
    .toLowerCase()
    .replace(/ł/g, 'l')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .trim();
}

export interface FilteredFolderTreeResult {
  nodes: FolderTreeNode[];
  expandedIds: Set<string>;
  matchCount: number;
}

/**
 * Filter a recursive folder tree against a raw query using diacritic-insensitive substring
 * matching on page titles, page IDs, and folder names. Matching folders keep their subtree;
 * matching ancestor folders are returned in `expandedIds` so matches become visible immediately.
 */
export function filterFolderTree(
  nodes: readonly FolderTreeNode[],
  rawQuery: string,
): FilteredFolderTreeResult {
  const query = foldForTreeFilter(rawQuery);
  const expandedIds = new Set<string>();
  if (!query) {
    let total = 0;
    const countAll = (list: readonly FolderTreeNode[]) => {
      for (const n of list) {
        total += n.pages.length;
        countAll(n.children);
      }
    };
    countAll(nodes);
    return { nodes: [...nodes], expandedIds, matchCount: total };
  }

  let matchCount = 0;

  const visit = (node: FolderTreeNode): FolderTreeNode | null => {
    const folderMatches =
      foldForTreeFilter(node.leafName).includes(query) ||
      foldForTreeFilter(node.fullPath).includes(query);

    if (folderMatches) {
      matchCount += node.totalPageCount;
      if (node.children.length > 0 || node.pages.length > 0) {
        expandedIds.add(node.id);
      }
      return node;
    }

    const keptChildren: FolderTreeNode[] = [];
    for (const child of node.children) {
      const filteredChild = visit(child);
      if (filteredChild) {
        keptChildren.push(filteredChild);
      }
    }

    const keptPages = node.pages.filter(
      (page) =>
        foldForTreeFilter(page.title).includes(query) ||
        foldForTreeFilter(page.id).includes(query),
    );
    matchCount += keptPages.length;

    if (keptChildren.length === 0 && keptPages.length === 0) {
      return null;
    }

    expandedIds.add(node.id);
    const descendantTotal = keptChildren.reduce((sum, child) => sum + child.totalPageCount, 0);
    return {
      ...node,
      children: keptChildren,
      pages: keptPages,
      totalPageCount: keptPages.length + descendantTotal,
    };
  };

  const filtered: FolderTreeNode[] = [];
  for (const root of nodes) {
    const next = visit(root);
    if (next) filtered.push(next);
  }

  return { nodes: filtered, expandedIds, matchCount };
}
