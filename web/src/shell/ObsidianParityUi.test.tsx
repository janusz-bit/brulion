import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { applySelectionFormat } from '@/shell/SelectionToolbar';
import { useAppStore } from '@/store/appStore';
import { AppShell } from './AppShell';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    configurable: true,
    writable: true,
    value: 1440,
  });
  Object.defineProperty(window, 'innerHeight', {
    configurable: true,
    writable: true,
    value: 900,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Obsidian full feature parity UI', () => {
  beforeEach(() => {
    window.localStorage.clear();
    setDesktopViewport();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('supports 6-color Highlightr formatting and ==highlight== in SelectionToolbar', () => {
    expect(applySelectionFormat('Notatka Żółć tutaj', 8, 12, 'highlight').nextText).toBe(
      'Notatka ==Żółć== tutaj',
    );
    expect(applySelectionFormat('Notatka Żółć tutaj', 8, 12, 'hltr-yellow').nextText).toBe(
      'Notatka <mark class="hltr-yellow">Żółć</mark> tutaj',
    );
    expect(applySelectionFormat('Notatka Żółć tutaj', 8, 12, 'hltr-purple').nextText).toBe(
      'Notatka <mark class="hltr-purple">Żółć</mark> tutaj',
    );
  });

  it('navigates Bases, Web Viewer, PDF tab, Stacked Tabs, and Bookmarks cleanly', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);

    render(<AppShell />);
    await screen.findByTestId('app-shell');

    // Toggle stacked tabs on TabStrip
    const stackedBtn = screen.getByTestId('tabstrip-stacked-btn');
    fireEvent.click(stackedBtn);
    expect(screen.getByTestId('tab-strip')).toHaveClass('shell-tabs--stacked');

    // Bookmarks section present in PageTree on the Bookmarks tab
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));
    expect(screen.getByTestId('pagetree-bookmarks')).toBeInTheDocument();

    // Navigate to Bases view
    await useAppStore.getState().navigate({ destination: 'bases' });
    expect(await screen.findByTestId('bases-view')).toBeInTheDocument();

    // Navigate to Web Viewer
    await useAppStore.getState().navigate({ destination: 'webViewer' });
    expect(await screen.findByTestId('web-viewer-view')).toBeInTheDocument();

    // Navigate to PDF tab
    await useAppStore.getState().navigate({ destination: 'pdf' });
    expect(await screen.findByTestId('pdf-view')).toBeInTheDocument();

    // Navigate to Search and verify Obsidian operator controls
    await useAppStore.getState().navigate({ destination: 'search' });
    const searchView = await screen.findByTestId('search-view');
    expect(within(searchView).getByTestId('search-obsidian-operators')).toBeInTheDocument();

    // Open Page and verify StatusBar live word/char counter
    const firstPage = useAppStore.getState().tree?.folders[0]?.pages[0];
    expect(firstPage).toBeTruthy();
    await useAppStore.getState().openPage(firstPage!.id);
    await waitFor(() => {
      expect(screen.getByTestId('statusbar-word-count')).toBeInTheDocument();
    });
  });

  it('renders CSS Snippets, Custom Hotkeys, Workspaces, and Typography panels in Settings', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);

    render(<AppShell />);
    await screen.findByTestId('app-shell');

    await useAppStore.getState().navigate({ destination: 'settings' });
    const settingsView = await screen.findByTestId('settings-view');
    expect(within(settingsView).getByTestId('settings-snippets-panel')).toBeInTheDocument();
    expect(within(settingsView).getByTestId('settings-hotkeys-panel')).toBeInTheDocument();
    expect(within(settingsView).getByTestId('settings-workspaces-panel')).toBeInTheDocument();
    expect(
      within(settingsView).getByTestId('settings-readable-line-length-toggle'),
    ).toBeInTheDocument();
  });
});
