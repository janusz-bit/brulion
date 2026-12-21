import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient } from '@/rpc/client';
import type { SearchResult } from '@/rpc';
import { createMockTransport } from '@/rpc/transports/mock';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { SearchView } from './SearchView';

const NOTE_HIT: SearchResult = {
  id: 'sr-Zażółć.md',
  pageId: 'Zażółć.md',
  pageTitle: 'Zażółć gęślą jaźń',
  folderName: 'Strony',
  kind: 'block',
  snippet: 'Żółw błotny mieszka w stawie',
  matchedTerms: ['żółw'],
  tags: [],
  extraMatches: 0,
  line: 4,
};

const ATTACHMENT_HIT: SearchResult = {
  id: 'sr-attachment-zasoby/wyklad.pdf',
  pageId: 'zasoby/wyklad.pdf',
  pageTitle: 'wyklad.pdf',
  folderName: 'zasoby',
  kind: 'attachment',
  snippet: 'wyklad.pdf',
  matchedTerms: ['żółw'],
  tags: [],
  extraMatches: 0,
  attachment: { path: 'zasoby/wyklad.pdf', format: 'pdf', page: 3, pageCount: 12 },
};

const spies = {
  openPage: vi.fn(async () => {}),
  pushToSidebarStack: vi.fn(async () => {}),
  openInSplitPane: vi.fn(async () => {}),
};

async function bootSearch(results: SearchResult[]) {
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
  act(() => {
    useAppStore.setState({
      searchQuery: 'żółw',
      searchSemantic: false,
      searchResults: results,
      searchAttachmentsPending: 0,
      ...spies,
    });
  });
}

describe('SearchView result context menu', () => {
  beforeEach(() => {
    window.localStorage.clear();
    for (const spy of Object.values(spies)) spy.mockClear();
    resetOverlayStackForTests();
    setViewport(1280, 900);
  });
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
  });

  it('opens on a right-click with the page actions of a page', async () => {
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);

    const event = rightClick(screen.getByTestId('search-result-Zażółć.md'), 200, 220);

    expect(event.defaultPrevented).toBe(true);
    const menu = screen.getByTestId('search-result-context-menu');
    expect(menu.style.left).toBe('200px');
    expect(menu.getAttribute('aria-label')).toBe('Actions for search result “Zażółć gęślą jaźń”');
    expect(
      ['open', 'side-panel', 'split', 'copy-link'].map(
        (id) => screen.getByTestId(`search-ctx-${id}`).textContent,
      ),
    ).toEqual(['Open', 'Open in side panel', 'Open in split view', 'Copy link']);
  });

  it('Open goes to the hit’s line, as a click on the card does', async () => {
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);
    rightClick(screen.getByTestId('search-result-Zażółć.md'));

    fireEvent.click(screen.getByTestId('search-ctx-open'));

    expect(spies.openPage).toHaveBeenCalledWith('Zażółć.md', { line: 4 });
    expect(screen.queryByTestId('search-result-context-menu')).toBeNull();
  });

  it('opens the page in the side panel and in a split pane, like Shift-click and Alt-click', async () => {
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);
    const card = screen.getByTestId('search-result-Zażółć.md');

    rightClick(card);
    fireEvent.click(screen.getByTestId('search-ctx-side-panel'));
    expect(spies.pushToSidebarStack).toHaveBeenCalledWith('Zażółć.md');

    rightClick(card);
    fireEvent.click(screen.getByTestId('search-ctx-split'));
    expect(spies.openInSplitPane).toHaveBeenCalledWith('Zażółć.md');
  });

  it('copies [[title]] with Polish diacritics and says so in a toast', async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);
    rightClick(screen.getByTestId('search-result-Zażółć.md'));

    fireEvent.click(screen.getByTestId('search-ctx-copy-link'));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith('[[Zażółć gęślą jaźń]]'));
    await waitFor(() =>
      expect(useAppStore.getState().toasts.map((toast) => toast.message)).toContain(
        'Copied [[Zażółć gęślą jaźń]]',
      ),
    );
  });

  it('gives an attachment result no menu and leaves its right-click alone', async () => {
    await bootSearch([ATTACHMENT_HIT]);
    render(<SearchView />);

    const event = rightClick(screen.getByTestId('search-result-zasoby/wyklad.pdf'));

    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('search-result-context-menu')).toBeNull();
  });

  it('closes when a live search drops the result the menu was opened on', async () => {
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);
    rightClick(screen.getByTestId('search-result-Zażółć.md'));
    expect(screen.getByTestId('search-result-context-menu')).toBeInTheDocument();

    act(() => useAppStore.setState({ searchResults: [ATTACHMENT_HIT] }));

    await waitFor(() => expect(screen.queryByTestId('search-result-context-menu')).toBeNull());
  });

  it('opens from the keyboard on the focused result and gives the focus back on Escape', async () => {
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);
    const button = screen.getByTestId('search-result-Zażółć.md').querySelector<HTMLElement>('button.search-result')!;
    button.focus();

    fireEvent.keyDown(button, { key: 'F10', shiftKey: true });
    expect(screen.getByTestId('search-result-context-menu')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('search-ctx-open'), { key: 'Escape' });

    expect(screen.queryByTestId('search-result-context-menu')).toBeNull();
    expect(button).toHaveFocus();
  });

  it('opens on a long press as a sheet on the phone without opening the page', async () => {
    setViewport(390, 844);
    await bootSearch([NOTE_HIT]);
    render(<SearchView />);
    const card = screen.getByTestId('search-result-Zażółć.md');
    useLongPressTimers();

    longPress(card);
    fireEvent.click(card.querySelector('button.search-result')!);

    expect(screen.getByTestId('search-result-context-menu')).toHaveAttribute('data-placement', 'sheet');
    expect(spies.openPage).not.toHaveBeenCalled();
  });
});
