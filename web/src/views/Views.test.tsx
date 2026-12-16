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

describe('Core Views: Journal, Page, Tasks, Agents, Settings', () => {
  it('captures a new note directly into today’s journal', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    const journal = await screen.findByTestId('journal-view');

    // The journal stream has no capture field (as in v0.38): the palette's "Quick note" opens
    // the quick capture, which writes into today's journal.
    expect(journal.querySelector('form.quick-capture')).toBeNull();
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const palette = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(palette, { target: { value: 'Szybka notatka' } });
    fireEvent.keyDown(palette, { key: 'Enter' });

    const textarea = (await screen.findByTestId('capture-textarea')) as HTMLTextAreaElement;
    fireEvent.change(textarea, { target: { value: 'Nowy wpis z testu żółć #design' } });
    fireEvent.click(screen.getByTestId('capture-save-btn'));

    await within(journal).findByText(/Nowy wpis z testu żółć/);
  });

  it('edits page title and Markdown source and saves via RPC', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    const pageTree = screen.getByTestId('page-tree');
    fireEvent.click(within(pageTree).getAllByRole('button', { name: 'Architektura Tauri' })[0]!);

    const pageView = await screen.findByTestId('page-view');
    const titleInput = within(pageView).getByLabelText('Tytuł strony');
    fireEvent.change(titleInput, { target: { value: 'Architektura Tauri v2' } });
    fireEvent.blur(titleInput);

    // Switch to Source mode, edit, and save
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Źródło' }));
    const sourceArea = within(pageView).getByLabelText('Treść strony w Markdown');
    fireEvent.change(sourceArea, { target: { value: '- ## Nowa sekcja\n- Zaktualizowany akapit' } });
    fireEvent.click(within(pageView).getByRole('button', { name: 'Zapisz' }));

    await within(pageView).findByText('Zapisano');

    // Return to Outline mode and verify rendered block
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Konspekt' }));
    await within(pageView).findByText('Zaktualizowany akapit');
  });

  it('adds, filters, and toggles tasks across sections', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    fireEvent.click(screen.getByRole('button', { name: 'Zadania' }));

    const tasksView = await screen.findByTestId('tasks-view');
    expect(within(tasksView).getAllByRole('button', { name: /Zaległe/ }).length).toBeGreaterThan(0);

    // Quick add a new task
    const addInput = within(tasksView).getByLabelText('Dodaj zadanie…');
    fireEvent.change(addInput, { target: { value: 'Przetestować eksport PDF' } });
    fireEvent.submit(addInput.closest('form')!);
    await within(tasksView).findByText('Przetestować eksport PDF');

    // Filter to Overdue only
    fireEvent.click(within(tasksView).getAllByRole('button', { name: /Zaległe/ })[0]!);
    await waitFor(() => {
      expect(within(tasksView).queryByText('Przetestować eksport PDF')).not.toBeInTheDocument();
    });
    expect(
      within(tasksView).getByText('Domknąć kontrast etykiet marginesu w obu trybach'),
    ).toBeInTheDocument();

    // Toggle an overdue task complete
    const checkbox = within(tasksView).getByRole('checkbox', {
      name: 'Domknąć kontrast etykiet marginesu w obu trybach',
    });
    fireEvent.click(checkbox);
    await waitFor(() => {
      expect(
        within(tasksView).queryByText('Domknąć kontrast etykiet marginesu w obu trybach'),
      ).not.toBeInTheDocument();
    });

    // Switch filter to Done and verify it appears there
    fireEvent.click(within(tasksView).getByRole('button', { name: /Ukończone/ }));
    await within(tasksView).findByText('Domknąć kontrast etykiet marginesu w obu trybach');
  });

  it('approves a waiting agent action and sends a message in Agents view', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    fireEvent.click(screen.getByRole('button', { name: 'Agenci' }));

    await screen.findByTestId('agents-view');
    expect(screen.getByTestId('agent-approval-card')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Zezwól raz/ }));
    await screen.findByText('Zatwierdzono');

    const composer = screen.getByLabelText('Napisz, co agent ma zrobić…');
    fireEvent.change(composer, { target: { value: 'Podsumuj zmiany w CSS' } });
    fireEvent.click(screen.getByRole('button', { name: 'Wyślij' }));
    await screen.findByText('Podsumuj zmiany w CSS');
  });

  it('switches theme (dark/light), outline style (Dots/Lines), and language (Polish <-> English <-> German)', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    await screen.findByTestId('settings-view');

    // Switch to Light theme (Papier 2)
    fireEvent.click(screen.getByRole('radio', { name: 'Jasny' }));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('light');
      expect(document.documentElement.style.getPropertyValue('--brulion-bg')).toBe('#fbfcfd');
    });

    // Switch Outline Style to Lines ("Linie")
    fireEvent.click(screen.getByRole('tab', { name: 'Linie' }));
    await waitFor(() => {
      expect(document.documentElement.dataset.outlineStyle).toBe('lines');
    });

    // Switch language from Polish to English and verify labels update immediately
    fireEvent.click(screen.getByRole('button', { name: 'Język' }));
    fireEvent.click(screen.getByRole('button', { name: /English/ }));

    const rail = screen.getByTestId('desktop-rail');
    await waitFor(() => {
      expect(document.documentElement.lang).toBe('en');
      expect(within(rail).getByRole('button', { name: 'Journal' })).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Tasks' })).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Settings' })).toBeInTheDocument();
    });

    // Switch to German and verify labels update
    fireEvent.click(screen.getByRole('button', { name: /Deutsch/ }));
    await waitFor(() => {
      expect(document.documentElement.lang).toBe('de');
      expect(within(rail).getByRole('button', { name: 'Tagebuch' })).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Aufgaben' })).toBeInTheDocument();
    });
  });

  it('supports Calendar month/agenda switching, Search querying, AllPages filtering, Tags, and Graph', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    // Calendar month -> agenda
    fireEvent.click(screen.getByRole('button', { name: 'Kalendarz' }));
    await screen.findByTestId('calendar-view');
    fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
    expect(screen.getByText('Przegląd projektu Nocny 2')).toBeInTheDocument();

    // Search view
    fireEvent.click(screen.getByRole('button', { name: 'Szukaj' }));
    const searchView = await screen.findByTestId('search-view');
    const searchInput = within(searchView).getByLabelText('Szukaj w notatkach, zadaniach i tagach…');
    fireEvent.change(searchInput, { target: { value: 'Tauri' } });
    await within(searchView).findByText('Architektura Tauri');

    // All pages view with filter
    fireEvent.click(screen.getByRole('button', { name: 'Wszystkie strony' }));
    const allPagesView = await screen.findByTestId('all-pages-view');
    fireEvent.click(within(allPagesView).getByRole('button', { name: 'Ulubione' }));
    expect(within(allPagesView).getByText('Nocny 2 — założenia')).toBeInTheDocument();

    // Tags view
    fireEvent.click(screen.getByRole('button', { name: 'Tagi' }));
    const tagsView = await screen.findByTestId('tags-view');
    expect(within(tagsView).getByText('design')).toBeInTheDocument();

    // Graph view
    fireEvent.click(screen.getByRole('button', { name: 'Graf' }));
    const graphView = await screen.findByTestId('graph-view');
    expect(within(graphView).getByRole('group', { name: 'Graf' })).toBeInTheDocument();
  });
});
