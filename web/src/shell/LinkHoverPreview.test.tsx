import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { Modal } from '@/components';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown } from './InlineMarkdown';
import { clearLinkPreviewCache } from './LinkHoverPreview';
import { resetOverlayStackForTests } from './overlayStack';

const PAGE = 'Nocny 2 — założenia';

function rect(left: number, top: number, width: number, height: number): DOMRect {
  return { left, top, width, height, right: left + width, bottom: top + height, x: left, y: top, toJSON: () => ({}) };
}

describe('LinkHoverPreview: inside the window and never with a menu', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    resetOverlayStackForTests();
    clearLinkPreviewCache();
    window.innerWidth = 1200;
    window.innerHeight = 800;
    fireEvent(window, new Event('resize'));
  });
  afterEach(() => {
    vi.restoreAllMocks();
    cleanup();
    useAppStore.setState(initialState, true);
    resetOverlayStackForTests();
  });

  async function link() {
    render(<App client={new BrulionClient(createMockTransport({ language: 'en' }))} />);
    const journal = await screen.findByTestId('journal-view');
    return within(journal).getByRole('button', { name: PAGE }).closest<HTMLElement>('.inline-link-anchor')!;
  }
  const shown = () => screen.findByTestId('link-hover-preview', undefined, { timeout: 1500 });

  it('is drawn out of the text column and pushed back from the right edge of the window', async () => {
    const anchor = await link();
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this === anchor) return rect(1080, 780, 100, 20);
      if (this.dataset.testid === 'link-hover-preview') return rect(0, 0, 300, 120);
      return rect(0, 0, 0, 0);
    });
    fireEvent.mouseEnter(anchor);
    const preview = await shown();
    expect(preview.parentElement).toBe(document.body);
    // 1200 − 300 − the 8 px margin; above the link, for there is no room under it.
    await waitFor(() => expect(preview).toHaveStyle({ left: '892px', top: '656px' }));
  });

  it('goes away when the menu of its link opens, and none opens while a menu is open', async () => {
    const anchor = await link();
    fireEvent.mouseEnter(anchor);
    await shown();
    fireEvent.contextMenu(within(anchor).getByRole('button', { name: PAGE }));
    expect(await screen.findByTestId('link-context-menu')).toBeInTheDocument();
    expect(screen.queryByTestId('link-hover-preview')).toBeNull();

    fireEvent.mouseLeave(anchor);
    fireEvent.mouseEnter(anchor);
    await outwait();
    expect(screen.queryByTestId('link-hover-preview')).toBeNull();
  });

  /** Longer than the hover's delay. */
  const outwait = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 400));
    });

  it('does not open over what opened during the delay of the hover', async () => {
    const anchor = await link();
    fireEvent.mouseEnter(anchor);
    act(() => useAppStore.getState().setPaletteOpen(true));
    await outwait();
    expect(screen.queryByTestId('link-hover-preview')).toBeNull();
  });

  it('opens for a link in a dialog, but not beside the menu of that link', async () => {
    // The app loads the notebook's tree into the store, which the link is looked up in.
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    const { unmount } = render(<App client={client} />);
    await screen.findByTestId('journal-view');
    unmount();
    render(
      <Modal open onClose={vi.fn()} ariaLabel="Podgląd notatki">
        <InlineMarkdown text={`Zobacz [[${PAGE}]]`} />
      </Modal>,
    );
    const anchor = screen.getByRole('button', { name: PAGE }).closest<HTMLElement>('.inline-link-anchor')!;
    fireEvent.mouseEnter(anchor);
    expect((await shown()).closest('[role="dialog"]')).not.toBeNull();

    fireEvent.contextMenu(within(anchor).getByRole('button', { name: PAGE }));
    expect(await screen.findByTestId('link-context-menu')).toBeInTheDocument();
    fireEvent.mouseLeave(anchor);
    fireEvent.mouseEnter(anchor);
    await outwait();
    expect(screen.queryByTestId('link-hover-preview')).toBeNull();
  });

  it('goes away when something else opens over the page (the command palette)', async () => {
    const anchor = await link();
    fireEvent.mouseEnter(anchor);
    await shown();
    act(() => useAppStore.getState().setPaletteOpen(true));
    await waitFor(() => expect(screen.queryByTestId('link-hover-preview')).toBeNull());
  });
});
