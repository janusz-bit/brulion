import { Columns2, ExternalLink, FileText, Link2, PanelRight } from 'lucide-react';
import { useMemo } from 'react';
import type { MenuItemEntry } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { readCurrentViewport } from './useViewport';

type Translate = (key: TranslationKey, params?: Record<string, string | number>) => string;

/** What the page actions of a context menu need from the app: the store's own actions and `t`. */
export interface PageActionDeps {
  t: Translate;
  openPage: (pageId: string, options?: { line?: number }) => Promise<void>;
  pushToSidebarStack: (pageId: string) => Promise<void>;
  openInSplitPane: (pageId: string) => Promise<void>;
  pushToast: (toast: { id: string; message: string; tone: 'success' | 'danger' | 'neutral' }) => void;
}

/** A page a menu acts on: its id (the vault path) and the title a `[[link]]` to it is written with. */
export interface PageActionTarget {
  id: string;
  title: string;
}

/** Writes `text` to the clipboard and answers with a toast, so a failed copy is never silent. */
export async function copyToClipboardWithToast(
  text: string,
  toastId: string,
  successMessage: string,
  pushToast: PageActionDeps['pushToast'],
): Promise<void> {
  try {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      throw new Error('Clipboard is not available');
    }
    await navigator.clipboard.writeText(text);
    pushToast({ id: `${toastId}-${Date.now()}`, message: successMessage, tone: 'success' });
  } catch (err) {
    pushToast({ id: `${toastId}-err-${Date.now()}`, message: String(err), tone: 'danger' });
  }
}

/** Copies `[[title]]` for the page, as the page tree's "Copy link" does (one implementation). */
export function copyPageLink(
  page: PageActionTarget,
  deps: Pick<PageActionDeps, 't' | 'pushToast'>,
): Promise<void> {
  const link = `[[${page.title}]]`;
  return copyToClipboardWithToast(
    link,
    'tree-link',
    deps.t('treeCtxLinkCopied', { link }),
    deps.pushToast,
  );
}

/**
 * Whether the window has a split view and a side panel beside the view: `AppShell` draws both only
 * in a wide window outside focus mode, so nothing offers them elsewhere.
 */
export function hasSidePanes(): boolean {
  return readCurrentViewport().mode === 'desktop' && !useAppStore.getState().focusMode;
}

/**
 * The actions a page already has wherever it is listed: open it (at a line of a search hit),
 * Shift-click's side panel, Alt-click's split pane and the page tree's "Copy link". Used by
 * the context menus of a search result and of a `[[wiki link]]`.
 */
export function pageOpenEntries(
  page: PageActionTarget,
  options: { line?: number },
  deps: PageActionDeps,
): MenuItemEntry[] {
  const { t } = deps;
  const beside: MenuItemEntry[] = [
    {
      id: 'side-panel',
      label: t('layoutSetMoreSidePanel'),
      icon: <PanelRight size={15} />,
      run: () => void deps.pushToSidebarStack(page.id),
    },
    {
      id: 'split',
      label: t('ctxOpenSplit'),
      icon: <Columns2 size={15} />,
      run: () => void deps.openInSplitPane(page.id),
    },
  ];
  return [
    {
      id: 'open',
      label: t('ctxOpen'),
      icon: <FileText size={15} />,
      run: () =>
        void deps.openPage(page.id, options.line !== undefined ? { line: options.line } : undefined),
    },
    ...(hasSidePanes() ? beside : []),
    {
      id: 'copy-link',
      label: t('treeCtxCopyLink'),
      icon: <Link2 size={15} />,
      run: () => void copyPageLink(page, deps),
    },
  ];
}

/** An external link's menu: open it as a click does, or copy its address. */
export function externalLinkEntries(
  href: string,
  deps: Pick<PageActionDeps, 't' | 'pushToast'>,
  open: (href: string) => void,
): MenuItemEntry[] {
  const { t } = deps;
  return [
    {
      id: 'open',
      label: t('ctxOpen'),
      icon: <ExternalLink size={15} />,
      run: () => open(href),
    },
    {
      id: 'copy-address',
      label: t('ctxCopyLinkAddress'),
      icon: <Link2 size={15} />,
      run: () =>
        void copyToClipboardWithToast(
          href,
          'link-address',
          t('ctxLinkAddressCopied'),
          deps.pushToast,
        ),
    },
  ];
}

/** The page actions' dependencies from the store, stable between renders. */
export function usePageActionDeps(): PageActionDeps {
  const { t } = useI18n();
  const openPage = useAppStore((s) => s.openPage);
  const pushToSidebarStack = useAppStore((s) => s.pushToSidebarStack);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);
  const pushToast = useAppStore((s) => s.pushToast);
  return useMemo(
    () => ({ t, openPage, pushToSidebarStack, openInSplitPane, pushToast }),
    [t, openPage, pushToSidebarStack, openInSplitPane, pushToast],
  );
}
