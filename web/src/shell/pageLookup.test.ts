import { describe, expect, it } from 'vitest';
import type { TreeListResult } from '@/rpc';
import { getPageLookup } from './pageLookup';

describe('pageLookup O(1) resolver', () => {
  it('resolves NFC, NFD, case-folded Polish diacritics, paths, stems, and aliases consistently', () => {
    const pageA = {
      id: 'Notatki/Żółw i gęś.md',
      title: 'Żółw i gęś',
      folderId: 'Notatki',
      folderName: 'Notatki',
      openTasks: 0,
      overdueTasks: 0,
      updatedAt: '2026-12-29',
    };
    const pageB = {
      id: 'Dziennik/2026-12-29.md',
      title: '2026-12-29',
      folderId: 'Dziennik',
      folderName: 'Dziennik',
      openTasks: 0,
      overdueTasks: 0,
      updatedAt: '2026-12-29',
    };
    const tree: TreeListResult = {
      favorites: [],
      recent: [],
      openTasks: 0,
      overdueTasks: 0,
      totalPages: 2,
      folders: [
        { id: 'Notatki', name: 'Notatki', pageCount: 1, pages: [pageA] },
        { id: 'Dziennik', name: 'Dziennik', pageCount: 1, pages: [pageB] },
      ],
    };

    const lookup = getPageLookup(tree);
    // Same WeakMap entry returned on repeated calls for the same tree reference.
    expect(getPageLookup(tree)).toBe(lookup);

    // Exact title, case-folded ASCII, NFD decomposed Polish, alias + heading + block ref.
    expect(lookup.resolveLinkedPage('Żółw i gęś')).toBe(pageA);
    expect(lookup.resolveLinkedPage('ŻÓŁW I GĘŚ')).toBe(pageA);
    expect(lookup.resolveLinkedPage('Z\u0307o\u0301łw i ge\u0328s\u0301')).toBe(pageA);
    expect(lookup.resolveLinkedPage('zolw i ges#Rozdział^blk1|alias')).toBe(pageA);
    expect(lookup.resolveLinkedPage('Notatki/Żółw i gęś')).toBe(pageA);
    expect(lookup.resolveLinkedPage('Notatki\\zolw i ges.md')).toBe(pageA);
    expect(lookup.resolveLinkedPage('2026-12-29')).toBe(pageB);

    // Unresolved checks: existing pages, same-page heading links, and non-note attachments are not unresolved.
    expect(lookup.isUnresolvedWikiTarget('zolw i ges|alias')).toBe(false);
    expect(lookup.isUnresolvedWikiTarget('#Nagłówek')).toBe(false);
    expect(lookup.isUnresolvedWikiTarget('skan.pdf')).toBe(false);
    expect(lookup.isUnresolvedWikiTarget('Nieistniejąca strona ąę')).toBe(true);
  });

  it('handles null tree safely without flagging targets as unresolved', () => {
    const lookup = getPageLookup(null);
    expect(lookup.pages).toEqual([]);
    expect(lookup.resolveLinkedPage('Cokolwiek')).toBeUndefined();
    expect(lookup.isUnresolvedWikiTarget('Cokolwiek')).toBe(false);
  });
});
