import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('ConflictResolverModal & ShortcutsModal (?)', () => {
  it('opens ConflictResolverModal from StatusBar indicator and shows side-by-side local vs remote diff', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('statusbar-conflicts-btn'));
    const modal = await screen.findByTestId('conflict-resolver-modal');

    expect(within(modal).getByTestId('conflict-active-path')).toHaveTextContent(
      'Dziennik/2026-12-07.md',
    );
    const diff = within(modal).getByTestId('conflict-diff-view');
    expect(within(diff).getByText('Wersja lokalna')).toBeInTheDocument();
    expect(within(diff).getByText('Wersja zdalna')).toBeInTheDocument();
    expect(within(diff).getByText(/przetestowano na Androidzie/)).toBeInTheDocument();
  });

  it('resolves conflicts with Keep Local and Keep Remote until empty resolved state', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('statusbar-conflicts-btn'));
    const modal = await screen.findByTestId('conflict-resolver-modal');

    // First conflict -> Keep Local
    fireEvent.click(within(modal).getByRole('button', { name: 'Zachowaj lokalną' }));
    await waitFor(() => {
      expect(within(modal).getByTestId('conflict-active-path')).toHaveTextContent(
        'Projekty/Architektura Tauri.md',
      );
    });

    // Second conflict -> Keep Remote
    fireEvent.click(within(modal).getByRole('button', { name: 'Zachowaj zdalną' }));
    const empty = await within(modal).findByTestId('conflicts-empty');
    expect(
      within(empty).getByText('Wszystkie konflikty synchronizacji zostały rozwiązane'),
    ).toBeInTheDocument();
    expect(screen.queryByTestId('statusbar-conflicts-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('rail-conflicts-btn')).not.toBeInTheDocument();
  });

  it('opens ConflictResolverModal from SettingsView Sync section and resolves with Keep Both', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizacja' }));
    const syncSection = await within(settings).findByTestId('settings-sync-section');

    fireEvent.click(within(syncSection).getByRole('button', { name: /Rozwiąż konflikty/ }));
    const modal = await screen.findByTestId('conflict-resolver-modal');

    fireEvent.click(within(modal).getByRole('button', { name: 'Zachowaj obie' }));
    await waitFor(() => {
      expect(within(modal).getByText('1 do rozwiązania')).toBeInTheDocument();
    });
  });

  it('opens ConflictResolverModal via Command Palette', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input, { target: { value: 'konflikty' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('conflict-resolver-modal');
  });

  it('opens ConflictResolverModal from StatusBar main sync indicator when sync status is in conflict state', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ seedConflictStatus: true }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const statusBar = screen.getByTestId('status-bar');
    const conflictTrigger = within(statusBar).getByTestId('statusbar-conflicts-btn');
    expect(conflictTrigger).toHaveTextContent('2 konflikt');
    fireEvent.click(conflictTrigger);

    await screen.findByTestId('conflict-resolver-modal');
  });

  it('toggles ShortcutsModal open and closed with global ? key and closes on Escape', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: '?' });
    const modal = await screen.findByTestId('shortcuts-modal');
    expect(within(modal).getByText('Nawigacja i powłoka')).toBeInTheDocument();
    expect(within(modal).getByText('Konspekt i edytor bloków')).toBeInTheDocument();
    expect(within(modal).getByText('Fiszki (FSRS)')).toBeInTheDocument();

    // Pressing ? again toggles it closed
    fireEvent.keyDown(window, { key: '?' });
    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();

    // Reopen and close with Escape
    fireEvent.keyDown(window, { key: '?' });
    await screen.findByTestId('shortcuts-modal');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();
  });

  it('ignores ? shortcut when focus is inside an input element', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const field = document.createElement('input');
    field.setAttribute('aria-label', 'Notatka ąćęłńóśźż');
    document.body.appendChild(field);
    field.focus();
    fireEvent.keyDown(field, { key: '?' });

    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();
    field.remove();
  });

  it('filters shortcuts inside ShortcutsModal and displays empty state when unmatched', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: '?' });
    const modal = await screen.findByTestId('shortcuts-modal');
    const filter = within(modal).getByLabelText('Filtruj skróty…');

    fireEvent.change(filter, { target: { value: 'fiszke' } });
    expect(within(modal).getByText('Fiszki (FSRS)')).toBeInTheDocument();
    expect(within(modal).queryByText('Nawigacja i powłoka')).not.toBeInTheDocument();

    fireEvent.change(filter, { target: { value: 'zzzzz-no-match' } });
    expect(within(modal).getByText('Brak pasujących skrótów')).toBeInTheDocument();
  });

  it('opens ShortcutsModal from StatusBar ? button and Command Palette', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('statusbar-shortcuts-btn'));
    await screen.findByTestId('shortcuts-modal');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input, { target: { value: 'skroty' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('shortcuts-modal');
  });

  it('renders complete English and German translations for new views and ShortcutsModal', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    expect(within(rail).getByRole('button', { name: 'Flashcards' })).toBeInTheDocument();
    expect(within(rail).getByRole('button', { name: 'Habits' })).toBeInTheDocument();
    expect(within(rail).getByRole('button', { name: 'Canvas' })).toBeInTheDocument();

    fireEvent.keyDown(window, { key: '?' });
    const enModal = await screen.findByTestId('shortcuts-modal');
    expect(within(enModal).getByText('Keyboard shortcuts')).toBeInTheDocument();
    expect(within(enModal).getByText('Block outliner')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });

    // Switch to German via Settings
    fireEvent.click(within(rail).getByRole('button', { name: 'Settings' }));
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Language' }));
    fireEvent.click(within(settings).getByRole('button', { name: /Deutsch/ }));

    await waitFor(() => {
      expect(within(rail).getByRole('button', { name: 'Lernkarten' })).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Gewohnheiten' })).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Canvas' })).toBeInTheDocument();
    });

    fireEvent.keyDown(window, { key: '?' });
    const deModal = await screen.findByTestId('shortcuts-modal');
    expect(within(deModal).getByText('Tastenkürzel')).toBeInTheDocument();
    expect(within(deModal).getByText('Block-Gliederung')).toBeInTheDocument();
  });
});
