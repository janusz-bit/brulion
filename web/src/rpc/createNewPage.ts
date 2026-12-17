import type { BrulionClient } from './client';
import type { PageDetail } from './protocol';

/** Characters of the name kept before a number: the backend cuts a name at 200 bytes, which
 * would cut the number of a long one off again. */
const NUMBERED_NAME_CHARS = 45;

/**
 * A `page.create` whose answer is always a note it has just made, for callers that go on to write
 * into it. `page.create` answers with the note already there (`existing`) when the name differs
 * from it only in letter case; that note is left alone and the new one is numbered ("zakupy 2"),
 * as the backend numbers a name taken as written.
 */
export async function createNewPage(
  client: BrulionClient,
  title?: string,
  folderId?: string,
): Promise<PageDetail> {
  const normalizedFolderId = folderId?.trim() || undefined;
  const folderParam = normalizedFolderId ? { folderId: normalizedFolderId } : {};
  let page = await client.call('page.create', {
    ...(title !== undefined ? { title } : {}),
    ...folderParam,
  });
  if (!page.existing) return page;

  const baseTitle = title?.trim() || page.title;
  const path = baseTitle.replace(/\/+$/, '').replace(/\.md$/i, '');
  const leaf = path.lastIndexOf('/') + 1;
  const stem =
    path.slice(0, leaf) +
    Array.from(path.slice(leaf)).slice(0, NUMBERED_NAME_CHARS).join('').trimEnd();
  for (let n = 2; n <= 100; n += 1) {
    page = await client.call('page.create', { title: `${stem} ${n}`, ...folderParam });
    if (!page.existing) return page;
  }
  throw new Error(`A note already exists: ${page.id}. Nothing was written.`);
}
