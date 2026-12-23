// Phone and narrow-window defects: a drawer left open behind a widened window, "Open in split view"
// and "Open in side panel" offered where the window draws neither, a long agenda title over its
// badge and the introduction's footer over its own content.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { rightClick, setViewport } from '@/test/contextMenuUtils';
import { readStylesheet } from '@/test/stylesheets';
import { InlineMarkdown } from './InlineMarkdown';
import { resetOverlayStackForTests } from './overlayStack';

const PAGE = {
  id: 'Zażółć gęślą jaźń.md',
  title: 'Zażółć gęślą jaźń',
  folderId: 'Strony',
  folderName: 'Strony',
  openTasks: 0,
  overdueTasks: 0,
  updatedAt: '2026-12-22',
};

const TREE: TreeListResult = {
  favorites: [],
  recent: [],
  openTasks: 0,
  overdueTasks: 0,
  totalPages: 1,
  folders: [{ id: 'Strony', name: 'Strony', pageCount: 1, pages: [PAGE] }],
};

/** A phone, a tablet and a phone in landscape: no split view and no side panel there. */
const NARROW: Array<[number, number]> = [
  [390, 844],
  [820, 1180],
  [844, 390],
];

beforeEach(() => {
  window.localStorage.clear();
  resetOverlayStackForTests();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  resetOverlayStackForTests();
  setViewport(1024, 768);
  vi.restoreAllMocks();
});

async function bootApp() {
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
}

function resize(width: number, height: number) {
  act(() => {
    setViewport(width, height);
    window.dispatchEvent(new Event('resize'));
  });
}

describe('a window that leaves the phone shell', () => {
  it.each([
    ['drawer', 'mobile-drawer', () => useAppStore.getState().setMobileDrawerOpen(true)],
    ['inspector', 'mobile-inspector', () => useAppStore.getState().setMobileInspectorOpen(true)],
  ])('does not reopen the %s once it is narrow again', async (_name, testId, open) => {
    setViewport(390, 844);
    await bootApp();
    act(open);
    expect(await screen.findByTestId(testId)).toBeInTheDocument();

    resize(1280, 800);
    await waitFor(() => expect(screen.queryByTestId('mobile-appbar')).not.toBeInTheDocument());
    resize(390, 844);
    await screen.findByTestId('mobile-appbar');

    expect(screen.queryByTestId(testId)).not.toBeInTheDocument();
  });
});

describe('split view and side panel entries', () => {
  const spies = {
    openPage: vi.fn(async () => {}),
    pushToSidebarStack: vi.fn(async () => {}),
    openInSplitPane: vi.fn(async () => {}),
  };

  function renderLink(onOpenLink = vi.fn()) {
    useAppStore.setState({ language: 'en', tree: TREE, toasts: [], ...spies });
    render(<InlineMarkdown text="Zobacz [[Zażółć gęślą jaźń]]" onOpenLink={onOpenLink} />);
    return { link: screen.getByRole('button', { name: PAGE.title }), onOpenLink };
  }

  beforeEach(() => {
    for (const spy of Object.values(spies)) spy.mockClear();
  });

  const real = useAppStore.getState();
  afterEach(() => {
    useAppStore.setState({
      openPage: real.openPage,
      pushToSidebarStack: real.pushToSidebarStack,
      openInSplitPane: real.openInSplitPane,
      focusMode: false,
    });
  });

  const menuLabels = () =>
    Array.from(screen.getByTestId('link-context-menu').querySelectorAll('[role="menuitem"]')).map(
      (item) => item.textContent,
    );

  it('are in a wide window’s link menu', () => {
    setViewport(1280, 800);
    rightClick(renderLink().link);
    expect(menuLabels()).toEqual(
      expect.arrayContaining(['Open in side panel', 'Open in split view']),
    );
  });

  it.each(NARROW)('are not in the link menu at %d×%d', (width, height) => {
    setViewport(width, height);
    rightClick(renderLink().link);
    expect(menuLabels()).toEqual(['Open', 'Copy link']);
  });

  it('are not in the link menu in focus mode, which shows neither', () => {
    setViewport(1280, 800);
    const { link } = renderLink();
    act(() => useAppStore.setState({ focusMode: true }));
    rightClick(link);
    expect(menuLabels()).toEqual(['Open', 'Copy link']);
  });

  it.each([
    ['Shift', { shiftKey: true }],
    ['Alt', { altKey: true }],
  ])('leave %s+click following the link in a narrow window', (_key, modifiers) => {
    setViewport(390, 844);
    const { link, onOpenLink } = renderLink();

    fireEvent.click(link, modifiers);

    expect(onOpenLink).toHaveBeenCalledWith(PAGE.title);
    expect(spies.pushToSidebarStack).not.toHaveBeenCalled();
    expect(spies.openInSplitPane).not.toHaveBeenCalled();
  });

  it.each([
    [1280, 800, true],
    [820, 1180, false],
  ])('%d×%d: the page’s split button and the palette’s command', async (width, height, offered) => {
    setViewport(width, height);
    await bootApp();
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    await screen.findByTestId('page-view');
    expect(screen.queryByTestId('page-split-btn') !== null).toBe(offered);

    act(() => useAppStore.getState().setPaletteOpen(true));
    const palette = await screen.findByRole('dialog', { name: 'Command palette' });
    fireEvent.change(palette.querySelector('.palette-input')!, { target: { value: 'split view' } });
    await waitFor(() =>
      expect(screen.queryByRole('option', { name: /Split view/ }) !== null).toBe(offered),
    );
  });
});

describe('phone style rules', () => {
  const rule = (css: string, selector: string) => {
    const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return css.match(new RegExp(`(?:^|\\n)${escaped}\\s*\\{([^}]*)\\}`))?.[1] ?? '';
  };

  it('keeps a long agenda title in a box of its own', () => {
    const css = readStylesheet('views-polish.css');
    expect(rule(css, '.calendar-agenda__lead')).toMatch(/flex-wrap:\s*wrap/);
    const title = rule(css, '.calendar-agenda__title');
    expect(title).toMatch(/min-width:\s*0/);
    expect(title).toMatch(/overflow-wrap:\s*anywhere/);
  });

  it('makes the introduction’s column as tall as its step, so the footer stays off it', () => {
    const css = readStylesheet('desktop-platform.css');
    expect(rule(css, '.intro__column')).toMatch(/align-self:\s*flex-start/);
  });
});
