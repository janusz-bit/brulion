import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Domain Views: Extensions, Projects, and Settings (Backups / Sync / IO)', () => {
  it('lists extensions, toggles enabled state, filters, and runs extension commands with toast feedback', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    fireEvent.click(within(rail).getByRole('button', { name: 'Rozszerzenia' }));

    const view = await screen.findByTestId('extensions-view');
    expect(within(view).getByText('Siłownia')).toBeInTheDocument();
    expect(within(view).getByText('Nawyki')).toBeInTheDocument();
    expect(within(view).getByText('Fiszki')).toBeInTheDocument();
    expect(within(view).getByText('Asystent')).toBeInTheDocument();
    expect(within(view).getByText('Skrypty brulionu (Luau)')).toBeInTheDocument();

    // Run a command on Siłownia and verify toast appears
    fireEvent.click(within(view).getByRole('button', { name: 'Siłownia: zacznij trening' }));
    await screen.findByText(/Siłownia: wykonano „Siłownia: zacznij trening”/);

    // Disable Siłownia via switch and verify its command button becomes disabled
    const toggle = within(view).getByRole('switch', { name: 'Przełącz rozszerzenie Siłownia' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);

    await waitFor(() => {
      expect(toggle).toHaveAttribute('aria-checked', 'false');
      expect(
        within(view).getByRole('button', { name: 'Siłownia: zacznij trening' }),
      ).toBeDisabled();
    });

    // Filter to enabled only -> Siłownia is filtered out
    fireEvent.click(within(view).getByRole('button', { name: 'Włączone' }));
    expect(within(view).queryByText('Siłownia')).toBeNull();
    expect(within(view).getByText('Fiszki')).toBeInTheDocument();
  });

  it('shows Git projects with branch/dirty/worktree/thread stats and jumps to filtered Agents view', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    // Wave 13B / Variant A: Projects opens inside the unified Agents right dock.
    fireEvent.click(within(rail).getByRole('button', { name: 'Agenci' }));
    const unifiedAgents = await screen.findByTestId('agents-view', {}, { timeout: 5000 });
    fireEvent.click(within(unifiedAgents).getByTestId('agents-open-code-btn'));

    const view = await screen.findByTestId('projects-view');
    expect(within(view).getByText('brulion')).toBeInTheDocument();
    expect(within(view).getByText('t3/rust-phase9-web-m2')).toBeInTheDocument();
    expect(within(view).getByText('3 zmiany')).toBeInTheDocument();
    expect(within(view).getByText('2 worktree')).toBeInTheDocument();
    expect(within(view).getByText('2 wątki')).toBeInTheDocument();

    // Click "Otwórz w Agenci" on the brulion project row
    const brulionRow = view.querySelector<HTMLElement>('[data-project-id="proj-brulion"]')!;
    fireEvent.click(within(brulionRow).getByRole('button', { name: 'Otwórz w Agenci' }));

    const agentsView = await screen.findByTestId('agents-view');
    const filterBanner = within(agentsView).getByTestId('agents-project-filter');
    expect(within(filterBanner).getByText('Projekt: brulion')).toBeInTheDocument();

    // Only brulion threads are shown in the sidebar; Notatki thread is hidden until filter cleared
    const agentsSidebar = within(agentsView).getByLabelText('Agenci');
    expect(
      within(agentsSidebar).getByText('Mapowanie tokenów Nocny 2 do zmiennych CSS'),
    ).toBeInTheDocument();
    expect(within(agentsSidebar).queryByText('Podsumowanie notatek z tygodnia')).toBeNull();

    // Clear filter restores all threads
    fireEvent.click(within(filterBanner).getByRole('button', { name: 'Pokaż wszystkie' }));
    await within(agentsSidebar).findByText('Podsumowanie notatek z tygodnia');
  });

  it('displays Backups table in Settings and creates a new backup via backups.create', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    const settings = await screen.findByTestId('settings-view');

    fireEvent.click(within(settings).getByRole('button', { name: 'Kopie zapasowe' }));
    const backupsSection = await within(settings).findByTestId('settings-backups-section');

    expect(within(backupsSection).getByText('~/Brulion/.brulion-backups')).toBeInTheDocument();
    expect(
      within(backupsSection).getByText('brulion-2026-12-07-0800.tar.zst'),
    ).toBeInTheDocument();
    const rowsBefore = backupsSection.querySelectorAll('tbody tr').length;

    fireEvent.click(within(backupsSection).getByRole('button', { name: 'Utwórz kopię teraz' }));

    await waitFor(() => {
      expect(backupsSection.querySelectorAll('tbody tr').length).toBe(rowsBefore + 1);
    });
    await screen.findByText(/Utworzono kopię zapasową/);
  });

  it('shows Sync status details and triggers sync in Settings', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    const settings = await screen.findByTestId('settings-view');

    fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizacja' }));
    const syncSection = await within(settings).findByTestId('settings-sync-section');
    expect(within(syncSection).getByText('2 konflikty')).toBeInTheDocument();

    fireEvent.click(within(syncSection).getByRole('button', { name: 'Synchronizuj teraz' }));
    await screen.findByText('Synchronizacja zakończona');
  });

  it('displays Import formats and interactive Export plan preview in Settings IO tab', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    const settings = await screen.findByTestId('settings-view');

    fireEvent.click(within(settings).getByRole('button', { name: 'Import i eksport' }));
    const ioSection = await within(settings).findByTestId('settings-io-section');

    // Import formats listed
    expect(within(ioSection).getByText('Obsidian Vault')).toBeInTheDocument();
    expect(within(ioSection).getByText('Logseq Graph')).toBeInTheDocument();
    expect(within(ioSection).getByText('Evernote (.enex)')).toBeInTheDocument();

    // Vault export plan preview loads automatically
    const preview = await within(ioSection).findByTestId('io-export-plan-preview');
    expect(within(preview).getByText(/Cały brulion/)).toBeInTheDocument();

    // Switch format to PDF and scope to Single page
    fireEvent.click(within(ioSection).getByRole('button', { name: 'PDF do druku' }));
    fireEvent.click(within(ioSection).getByRole('tab', { name: 'Jedna strona' }));

    await waitFor(() => {
      const updated = within(ioSection).getByTestId('io-export-plan-preview');
      expect(within(updated).getByText('1 plik')).toBeInTheDocument();
      expect(within(updated).getByText(/\.pdf$/)).toBeInTheDocument();
    });
  });

  it('navigates to Projects and Extensions via Command Palette (Ctrl+K)', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input, { target: { value: 'rozszerzenia' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('extensions-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input2 = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input2, { target: { value: 'projekty' } });
    fireEvent.keyDown(input2, { key: 'Enter' });

    await screen.findByTestId('projects-view');
  });

  it('exposes Projects and Extensions in mobile drawer while keeping 4-button bottom pill', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const pill = screen.getByTestId('mobile-pill');
    expect(pill.querySelectorAll('button')).toHaveLength(4);

    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Rozszerzenia' }));

    await screen.findByTestId('extensions-view');
  });
});
