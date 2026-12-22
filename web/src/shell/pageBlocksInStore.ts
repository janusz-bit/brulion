import type { EditorBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * Every block of the page the store holds: what the last `editor.command` answered, with the
 * heading `PageView` hides from the outliner. The outliner's own `blocks` prop is that list
 * without the title, so it cannot say which block a command's answer added. Falls back to
 * `shown` for a page the store does not hold.
 */
export function pageBlocksInStore(pageId: string, shown: readonly EditorBlock[]): EditorBlock[] {
  const s = useAppStore.getState();
  if (s.activePage?.id === pageId) return s.activePage.blocks;
  if (s.splitPage?.id === pageId) return s.splitPage.blocks;
  const day = s.journalDays.find((d) => d.pageId === pageId);
  return day ? day.blocks : [...shown];
}
