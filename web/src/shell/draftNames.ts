import type { AppState } from '@/store/appStore';

/** The last part of a path. */
export function fileNameOf(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/** What a board is called by the path or the id it was opened with. */
export function boardNameOf(id: string): string {
  return fileNameOf(id).replace(/\.canvas$/i, '');
}

/** The title of a note of the open notebook that a draft is for, or its path without the `.md`. */
export function draftPageTitle(
  { activePage, pagesMeta, tree }: Pick<AppState, 'activePage' | 'pagesMeta' | 'tree'>,
  pageId: string,
): string {
  if (activePage?.id === pageId && activePage.title) return activePage.title;
  const title =
    pagesMeta.find((p) => p.id === pageId)?.title ??
    tree?.folders.flatMap((f) => f.pages).find((p) => p.id === pageId)?.title;
  return title || pageId.replace(/\.md$/i, '');
}
