import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { InlineMarkdown } from './InlineMarkdown';
import { resetOverlayStackForTests } from './overlayStack';

const PAGE = {
  id: 'Zażółć gęślą jaźń.md',
  title: 'Zażółć gęślą jaźń',
  folderId: 'Strony',
  folderName: 'Strony',
  openTasks: 0,
  overdueTasks: 0,
  updatedAt: '2026-12-09',
};

const TREE: TreeListResult = {
  favorites: [],
  recent: [],
  openTasks: 0,
  overdueTasks: 0,
  totalPages: 1,
  folders: [{ id: 'Strony', name: 'Strony', pageCount: 1, pages: [PAGE] }],
};

const spies = {
  openPage: vi.fn(async () => {}),
  pushToSidebarStack: vi.fn(async () => {}),
  openInSplitPane: vi.fn(async () => {}),
};
const rowSpies = { rowClick: vi.fn(), blockMenu: vi.fn() };

/** A row that opens its editor on a click and has a block menu of its own, as a block has. */
function Row({ text, onOpenLink = () => {} }: { text: string; onOpenLink?: (title: string) => void }) {
  return (
    <div
      role="presentation"
      data-testid="block-row"
      onClick={rowSpies.rowClick}
      onContextMenu={rowSpies.blockMenu}
    >
      <InlineMarkdown text={text} onOpenLink={onOpenLink} />
    </div>
  );
}

describe('InlineMarkdown link context menus', () => {
  beforeEach(() => {
    window.localStorage.clear();
    for (const spy of [...Object.values(spies), ...Object.values(rowSpies)]) spy.mockClear();
    resetOverlayStackForTests();
    setViewport(1280, 900);
    useAppStore.setState({ language: 'en', tree: TREE, toasts: [], ...spies });
  });
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    resetOverlayStackForTests();
    delete window.__TAURI_INTERNALS__;
    vi.restoreAllMocks();
  });

  describe('wiki link', () => {
    it('opens the page actions on a right-click and not the block’s own menu', () => {
      render(<Row text="Zobacz [[Zażółć gęślą jaźń]] dziś" />);
      const link = screen.getByRole('button', { name: 'Zażółć gęślą jaźń' });

      const event = rightClick(link, 90, 70);

      expect(event.defaultPrevented).toBe(true);
      expect(rowSpies.blockMenu).not.toHaveBeenCalled();
      const menu = screen.getByTestId('link-context-menu');
      expect(menu.style.left).toBe('90px');
      expect(menu.getAttribute('aria-label')).toBe('Actions for link “Zażółć gęślą jaźń”');
      expect(
        ['open', 'side-panel', 'split', 'copy-link'].map(
          (id) => screen.getByTestId(`link-ctx-${id}`).textContent,
        ),
      ).toEqual(['Open', 'Open in side panel', 'Open in split view', 'Copy link']);
    });

    it('runs the same actions as the link’s Shift-click and Alt-click, and a click on an item does not reach the block', () => {
      render(<Row text="[[Zażółć gęślą jaźń]]" />);
      const link = screen.getByRole('button', { name: 'Zażółć gęślą jaźń' });

      rightClick(link);
      fireEvent.click(screen.getByTestId('link-ctx-side-panel'));
      expect(spies.pushToSidebarStack).toHaveBeenCalledWith(PAGE.id);

      rightClick(link);
      fireEvent.click(screen.getByTestId('link-ctx-split'));
      expect(spies.openInSplitPane).toHaveBeenCalledWith(PAGE.id);

      rightClick(link);
      fireEvent.click(screen.getByTestId('link-ctx-open'));
      expect(spies.openPage).toHaveBeenCalledWith(PAGE.id, undefined);

      // The block's own click handler (it would open the editor) never saw those clicks.
      expect(rowSpies.rowClick).not.toHaveBeenCalled();
    });

    it('resolves an alias and a heading part to the page, and copies [[title]] of the page', async () => {
      const writeText = vi.fn(async () => {});
      Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
      render(<Row text="[[zazolc gesla jazn#Wstęp|inaczej]]" />);

      rightClick(screen.getByRole('button', { name: 'inaczej' }));
      fireEvent.click(screen.getByTestId('link-ctx-copy-link'));

      await waitFor(() => expect(writeText).toHaveBeenCalledWith('[[Zażółć gęślą jaźń]]'));
    });

    it('leaves a link to a page that does not exist to the block’s menu', () => {
      render(<Row text="[[Nie ma takiej strony]]" />);

      rightClick(screen.getByRole('button', { name: 'Nie ma takiej strony' }));

      expect(screen.queryByTestId('link-context-menu')).toBeNull();
      expect(rowSpies.blockMenu).toHaveBeenCalledTimes(1);
    });

    it('keeps the system menu over a selected piece of text', () => {
      vi.spyOn(window, 'getSelection').mockReturnValue({
        isCollapsed: false,
        toString: () => 'Zażółć',
      } as unknown as Selection);
      render(<Row text="[[Zażółć gęślą jaźń]]" />);

      const event = rightClick(screen.getByRole('button', { name: 'Zażółć gęślą jaźń' }));

      expect(event.defaultPrevented).toBe(false);
      expect(screen.queryByTestId('link-context-menu')).toBeNull();
    });

    it('opens from the keyboard (ContextMenu key) and returns the focus to the link on Escape', () => {
      render(<Row text="[[Zażółć gęślą jaźń]]" />);
      const link = screen.getByRole('button', { name: 'Zażółć gęślą jaźń' });
      link.focus();

      fireEvent.keyDown(link, { key: 'ContextMenu' });
      expect(screen.getByTestId('link-context-menu')).toBeInTheDocument();
      fireEvent.keyDown(screen.getByTestId('link-ctx-open'), { key: 'Escape' });

      expect(screen.queryByTestId('link-context-menu')).toBeNull();
      expect(link).toHaveFocus();
    });

    it('opens on a long press as a sheet on the phone, and the release click does not open the page', () => {
      setViewport(390, 844);
      const onOpenLink = vi.fn();
      render(<Row text="[[Zażółć gęślą jaźń]]" onOpenLink={onOpenLink} />);
      const link = screen.getByRole('button', { name: 'Zażółć gęślą jaźń' });
      useLongPressTimers();

      longPress(link);
      fireEvent.click(link);

      expect(screen.getByTestId('link-context-menu')).toHaveAttribute('data-placement', 'sheet');
      expect(onOpenLink).not.toHaveBeenCalled();
    });

    it('still opens with Shift-click in the side panel (the long-press wrapper keeps the link’s click handler)', () => {
      render(<Row text="[[Zażółć gęślą jaźń]]" />);

      fireEvent.click(screen.getByRole('button', { name: 'Zażółć gęślą jaźń' }), { shiftKey: true });

      expect(spies.pushToSidebarStack).toHaveBeenCalledWith('Zażółć gęślą jaźń');
    });
  });

  describe('external link', () => {
    it('offers Open and Copy link address on every kind of address, for the address itself', () => {
      render(
        <Row text="[ąę](https://example.org/zażółć) https://example.com/a www.example.net a@example.org" />,
      );
      const links = Array.from(document.querySelectorAll<HTMLAnchorElement>('a.inline-link--external'));
      expect(links.map((a) => a.getAttribute('href'))).toEqual([
        'https://example.org/zażółć',
        'https://example.com/a',
        'https://www.example.net',
        'mailto:a@example.org',
      ]);

      for (const link of links) {
        const event = rightClick(link);
        expect(event.defaultPrevented).toBe(true);
        const menu = screen.getByTestId('external-link-context-menu');
        expect(menu.getAttribute('aria-label')).toBe('Actions for web link');
        expect(screen.getByTestId('ext-link-ctx-open')).toHaveTextContent('Open');
        expect(screen.getByTestId('ext-link-ctx-copy-address')).toHaveTextContent('Copy link address');
        fireEvent.keyDown(screen.getByTestId('ext-link-ctx-open'), { key: 'Escape' });
      }
      expect(rowSpies.blockMenu).not.toHaveBeenCalled();
    });

    it('copies the address and says so, and Open opens it in a new window', async () => {
      const writeText = vi.fn(async () => {});
      Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
      const open = vi.spyOn(window, 'open').mockReturnValue(null);
      render(<Row text="[Brulion](https://example.org/żółw)" />);
      const link = screen.getByRole('link', { name: 'Brulion' });

      rightClick(link);
      fireEvent.click(screen.getByTestId('ext-link-ctx-copy-address'));
      await waitFor(() => expect(writeText).toHaveBeenCalledWith('https://example.org/żółw'));
      await waitFor(() =>
        expect(useAppStore.getState().toasts.map((toast) => toast.message)).toContain('Link address copied'),
      );

      rightClick(link);
      fireEvent.click(screen.getByTestId('ext-link-ctx-open'));
      expect(open).toHaveBeenCalledWith('https://example.org/żółw', '_blank', 'noopener,noreferrer');
      expect(rowSpies.rowClick).not.toHaveBeenCalled();
    });

    it('opens through the native opener in the desktop app', async () => {
      const invoke = vi.fn(async () => undefined);
      window.__TAURI_INTERNALS__ = {
        invoke,
        convertFileSrc: vi.fn((p: string) => p),
        transformCallback: vi.fn(() => 1),
        unregisterCallback: vi.fn(),
      };
      render(<Row text="https://example.com/a" />);

      rightClick(screen.getByRole('link', { name: 'https://example.com/a' }));
      await act(async () => {
        fireEvent.click(screen.getByTestId('ext-link-ctx-open'));
      });

      await waitFor(() =>
        expect(invoke.mock.calls.map((call) => call.slice(0, 2))).toContainEqual([
          'plugin:opener|open_url',
          { url: 'https://example.com/a' },
        ]),
      );
    });

    it('an ordinary click still follows the link and does not reach the block', () => {
      render(<Row text="https://example.com/a" />);
      fireEvent.click(screen.getByRole('link', { name: 'https://example.com/a' }));
      expect(rowSpies.rowClick).not.toHaveBeenCalled();
    });

    it('treats uppercase MAILTO: links as mailto without target=_blank or window.open', () => {
      const open = vi.spyOn(window, 'open').mockReturnValue(null);
      render(<Row text="[Mail](MAILTO:a@example.org)" />);
      const link = screen.getByRole('link', { name: 'Mail' });
      expect(link.getAttribute('target')).toBeNull();
      expect(link.getAttribute('rel')).toBeNull();

      rightClick(link);
      fireEvent.click(screen.getByTestId('ext-link-ctx-open'));
      expect(open).not.toHaveBeenCalled();
    });

    it('refuses unsafe URL schemes in openExternalHref', async () => {
      const { openExternalHref } = await import('./InlineMarkdown');
      const open = vi.spyOn(window, 'open').mockReturnValue(null);
      openExternalHref('javascript:alert(1)');
      openExternalHref('data:text/html,<script>alert(1)</script>');
      openExternalHref('file:///etc/passwd');
      expect(open).not.toHaveBeenCalled();
    });
  });
});
