import { createContext, useContext } from 'react';
import type { TreeListResult, TreePageRef } from '@/rpc';
import { foldText, NON_NOTE_FILE_RE, wikiLinkPagePart } from './fuzzy';

const EMPTY_PAGES: readonly TreePageRef[] = Object.freeze([]);

/**
 * Normalizes a page title/path/wikilink target with NFC + Polish diacritic/case folding so
 * composed and decomposed Polish characters (`ąćęłńóśźż` / `ĄĆĘŁŃÓŚŹŻ`) resolve identically.
 */
export function foldLookupKey(input: string): string {
  return foldText(input.normalize('NFC'));
}

export interface PageLookupIndex {
  readonly tree: TreeListResult | null;
  readonly pages: readonly TreePageRef[];
  resolveWikilink(rawTarget: string): TreePageRef | undefined;
  resolveLinkedPage(rawTarget: string): TreePageRef | undefined;
  isUnresolvedWikiTarget(rawTarget: string): boolean;
}

const EMPTY_PAGE_LOOKUP: PageLookupIndex = {
  tree: null,
  pages: EMPTY_PAGES,
  resolveWikilink: () => undefined,
  resolveLinkedPage: () => undefined,
  isUnresolvedWikiTarget: () => false,
};

const lookupCache = new WeakMap<TreeListResult, PageLookupIndex>();

function buildPageLookup(tree: TreeListResult): PageLookupIndex {
  const pages: TreePageRef[] = [];
  const byExactId = new Map<string, TreePageRef>();
  const byFoldedTitle = new Map<string, TreePageRef>();
  const byFoldedPathOrStem = new Map<string, TreePageRef>();

  for (const folder of tree.folders) {
    for (const page of folder.pages) {
      pages.push(page);
      if (!byExactId.has(page.id)) {
        byExactId.set(page.id, page);
      }
      const foldedTitle = foldLookupKey(page.title);
      if (foldedTitle && !byFoldedTitle.has(foldedTitle)) {
        byFoldedTitle.set(foldedTitle, page);
      }
      const normalizedId = page.id.replace(/\.md$/i, '').replaceAll('\\', '/');
      const foldedId = foldLookupKey(normalizedId);
      if (foldedId && !byFoldedPathOrStem.has(foldedId)) {
        byFoldedPathOrStem.set(foldedId, page);
      }
      const slash = normalizedId.lastIndexOf('/');
      const stem = slash >= 0 ? normalizedId.slice(slash + 1) : normalizedId;
      const foldedStem = foldLookupKey(stem);
      if (foldedStem && !byFoldedPathOrStem.has(foldedStem)) {
        byFoldedPathOrStem.set(foldedStem, page);
      }
    }
  }

  const resolveWikilink = (rawTarget: string): TreePageRef | undefined => {
    const withoutAnchor = (rawTarget.split('#')[0] ?? rawTarget).split('^')[0]?.trim() ?? '';
    if (!withoutAnchor) return undefined;
    const clean = withoutAnchor.replace(/\.md$/i, '').replaceAll('\\', '/');
    const folded = foldLookupKey(clean);
    if (!folded) return undefined;
    return byFoldedTitle.get(folded) ?? byFoldedPathOrStem.get(folded);
  };

  const resolveLinkedPage = (rawTarget: string): TreePageRef | undefined => {
    const cleaned = wikiLinkPagePart(rawTarget) || rawTarget.trim();
    if (!cleaned) return undefined;
    return byExactId.get(rawTarget) ?? byExactId.get(cleaned) ?? resolveWikilink(cleaned);
  };

  const isUnresolvedWikiTarget = (rawTarget: string): boolean => {
    const pagePart = wikiLinkPagePart(rawTarget);
    if (!pagePart || NON_NOTE_FILE_RE.test(pagePart)) return false;
    return resolveWikilink(pagePart) === undefined;
  };

  return {
    tree,
    pages,
    resolveWikilink,
    resolveLinkedPage,
    isUnresolvedWikiTarget,
  };
}

/**
 * Returns the cached O(1) `PageLookupIndex` for `tree`, flattening `tree.folders` at most once
 * per `TreeListResult` reference via `WeakMap`.
 */
export function getPageLookup(tree: TreeListResult | null): PageLookupIndex {
  if (!tree) return EMPTY_PAGE_LOOKUP;
  const cached = lookupCache.get(tree);
  if (cached) return cached;
  const built = buildPageLookup(tree);
  lookupCache.set(tree, built);
  return built;
}

/**
 * Shared context populated once by list surfaces (`BlockOutliner`, `TasksView`, or standalone
 * `InlineMarkdown`) so individual wikilinks never subscribe to `s.tree` or flatten `tree.folders`.
 */
export const PageLookupContext = createContext<PageLookupIndex | undefined>(undefined);

export function usePageLookupContext(): PageLookupIndex | undefined {
  return useContext(PageLookupContext);
}
