import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BackupsView } from '@/views/BackupsView';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1440,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Wave 7A: Vault Lifecycle, Periodic Notes, Templates, Stats & QR', () => {
  beforeEach(() => {
    setDesktopViewport();
    useAppStore.getState().dispose();
  });

  it('renders BackupsView with Backups, Trash, Cleanup, and Statistics tabs end to end', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<BackupsView initialTab="backups" />);

    expect(await screen.findByTestId('maintenance-tab-backups')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('backups-create-btn'));
    await waitFor(() => {
      expect(useAppStore.getState().backupsInfo?.backups.length ?? 0).toBeGreaterThan(0);
    });

    // Switch to Trash tab -> restore seeded trashed item
    fireEvent.click(screen.getByRole('tab', { name: 'Trash' }));
    expect(await screen.findByTestId('trash-items-list')).toBeInTheDocument();
    const restoreBtn = await screen.findByTestId('trash-restore-Stary szkic.md');
    fireEvent.click(restoreBtn);
    await waitFor(() => {
      expect(useAppStore.getState().trashItems).toHaveLength(0);
    });

    // Switch to Cleanup tab -> select unreferenced attachment and move to Trash
    fireEvent.click(screen.getByRole('tab', { name: 'Cleanup' }));
    expect(await screen.findByTestId('cleanup-items-list')).toBeInTheDocument();
    const checkboxes = screen.getAllByRole('checkbox');
    expect(checkboxes.length).toBeGreaterThan(0);
    fireEvent.click(checkboxes[0]!);
    fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    await waitFor(() => {
      expect(useAppStore.getState().trashItems.length).toBeGreaterThan(0);
    });

    // Switch back to Trash -> Empty Trash
    fireEvent.click(screen.getByRole('tab', { name: 'Trash' }));
    fireEvent.click(await screen.findByTestId('trash-empty-btn'));
    await waitFor(() => {
      expect(useAppStore.getState().trashItems).toHaveLength(0);
    });

    // Switch to Statistics tab -> vault stats dashboard renders
    fireEvent.click(screen.getByRole('tab', { name: 'Statistics' }));
    expect(await screen.findByTestId('vault-stats-dashboard')).toBeInTheDocument();
    expect(useAppStore.getState().vaultStats?.totalPages ?? 0).toBeGreaterThan(0);
  });

  it('shows PageView stats pill, Version History diff/restore, pure-React SVG QR modal, and Save as Template', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    await screen.findByTestId('page-view');

    // Page stats pill
    const statsPill = await screen.findByTestId('page-stats-pill');
    expect(statsPill.textContent).toMatch(/words/);

    // Version History modal -> view diff and restore oldest snapshot
    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-history-btn'));
    expect(await screen.findByTestId('page-history-modal')).toBeInTheDocument();
    expect(await screen.findByTestId('history-diff-lines')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('history-entry-snap-nocny2-1'));
    await waitFor(() => {
      expect(useAppStore.getState().activeHistoryRead?.snapshotId).toBe('snap-nocny2-1');
    });
    fireEvent.click(screen.getByTestId('history-restore-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('page-history-modal')).not.toBeInTheDocument();
    });
    expect(useAppStore.getState().activePage?.content).toContain('Wstępny szkic palety Nocny 2');

    // Write long text so QR code produces multiple scannable parts, then open QR modal
    await act(async () => {
      await useAppStore
        .getState()
        .savePageContent('page-nocny2', 'Long offline note payload for QR pagination.\n'.repeat(80));
    });
    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-qr-btn'));
    expect(await screen.findByTestId('page-qr-modal')).toBeInTheDocument();
    const svg = await screen.findByTestId('qr-code-svg');
    expect(svg.tagName.toLowerCase()).toBe('svg');
    expect(svg.querySelectorAll('rect').length).toBeGreaterThan(20);
    expect(await screen.findByTestId('qr-part-counter')).toHaveTextContent('Part 1 / 3');

    fireEvent.click(screen.getByTestId('qr-next-btn'));
    expect(screen.getByTestId('qr-part-counter')).toHaveTextContent('Part 2 / 3');
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('page-qr-modal')).not.toBeInTheDocument();
    });

    // Save current page as template
    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-save-template-btn'));
    const tplInput = await screen.findByTestId('save-template-input');
    fireEvent.change(tplInput, { target: { value: 'Release Checklist' } });
    fireEvent.click(screen.getByTestId('save-template-confirm-btn'));
    await waitFor(() => {
      expect(useAppStore.getState().templates.some((tpl) => tpl.name === 'Release Checklist')).toBe(
        true,
      );
    });
  });

  it('opens this week’s note from the command palette and creates pages from TemplatePickerModal', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // The journal stream shows only the days (as in v0.38); periodic notes open from the palette.
    expect(screen.queryByTestId('periodic-notes-strip')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Type a command or page name…');
    fireEvent.change(input, { target: { value: 'This Week' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await screen.findByTestId('page-view');
    expect(useAppStore.getState().activePageId).toBe('journals/2026-W50.md');

    // Open New from Template picker from PageTree
    fireEvent.click(screen.getByTestId('pagetree-new-from-template-btn'));
    expect(await screen.findByTestId('template-picker-modal')).toBeInTheDocument();
    fireEvent.click(await screen.findByTestId('template-option-Spotkanie'));
    fireEvent.change(screen.getByTestId('template-title-input'), {
      target: { value: 'Architecture Sync' },
    });
    fireEvent.click(screen.getByTestId('template-create-submit-btn'));

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.title).toBe('Architecture Sync');
    });
    expect(useAppStore.getState().activePage?.content).toContain('# Architecture Sync');
    expect(useAppStore.getState().activePage?.content).toContain('2026-12-07');
  });
});
