import { cleanup, render, screen, within } from '@testing-library/react';
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { Inspector } from './Inspector';

const STALE_PAGE_STATE = {
  activePageBacklinks: {
    linked: [
      { pageId: 'src-1', pageTitle: 'Źródło łączy', blockId: 'b1', snippet: 'zobacz [[2026-12]]', updatedAt: '' },
    ],
    unlinked: [
      { pageId: 'src-2', pageTitle: 'Wzmianka żółwia', blockId: 'b2', snippet: 'plan na 2026-12', updatedAt: '' },
    ],
    outgoing: [
      { pageId: 'out-1', pageTitle: 'Cel wychodzący', blockId: 'b3', snippet: '', updatedAt: '' },
    ],
  },
  activePageOutline: [{ id: 'h1', level: 1, text: 'Nagłówek strony' }],
};

describe('Inspector page-scoped tabs', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    await useAppStore.getState().openPage(pageId);
    useAppStore.setState({ ...STALE_PAGE_STATE, inspectorTab: 'links' } as never);
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
  });

  it('shows the page links while a page is open', () => {
    render(<Inspector />);
    const inspector = screen.getByTestId('inspector');
    expect(within(inspector).getByText('Źródło łączy')).toBeInTheDocument();
    expect(
      within(within(inspector).getByTestId('inspector-unlinked-mentions')).getByText('Wzmianka żółwia'),
    ).toBeInTheDocument();
    expect(within(inspector).queryByTestId('inspector-no-page')).not.toBeInTheDocument();
  });

  it.each(['tasks', 'calendar', 'journal'] as const)(
    'hides the previous page links, outline and comments on %s',
    async (destination) => {
      render(<Inspector />);
      await act(async () => {
        await useAppStore.getState().navigate({ destination });
        // The store keeps the last page's data; the Inspector must not show it.
        useAppStore.setState({ ...STALE_PAGE_STATE, inspectorTab: 'links' } as never);
      });
      expect(useAppStore.getState().activePage).not.toBeNull();

      const inspector = screen.getByTestId('inspector');
      expect(within(inspector).getByTestId('inspector-no-page')).toBeInTheDocument();
      expect(within(inspector).queryByText('Źródło łączy')).not.toBeInTheDocument();
      expect(within(inspector).queryByText('Wzmianka żółwia')).not.toBeInTheDocument();
      expect(within(inspector).queryByText('Cel wychodzący')).not.toBeInTheDocument();
      expect(within(inspector).queryByTestId('inspector-unlinked-mentions')).not.toBeInTheDocument();
      expect(within(inspector).queryByTestId(/^inspector-link-mention-/)).not.toBeInTheDocument();

      act(() => useAppStore.getState().setInspectorTab('outline'));
      expect(within(inspector).getByTestId('inspector-no-page')).toBeInTheDocument();
      expect(within(inspector).queryByText('Nagłówek strony')).not.toBeInTheDocument();

      act(() => useAppStore.getState().setInspectorTab('comments'));
      const comments = within(inspector).getByTestId('comments-panel');
      expect(comments.querySelector('textarea, input')).toBeNull();
    },
  );

  it('shows the links again after returning to the page', async () => {
    render(<Inspector />);
    const pageId = useAppStore.getState().activePage!.id;
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
      await useAppStore.getState().openPage(pageId);
      useAppStore.setState({ ...STALE_PAGE_STATE, inspectorTab: 'links' } as never);
    });
    expect(within(screen.getByTestId('inspector')).getByText('Źródło łączy')).toBeInTheDocument();
  });
});
