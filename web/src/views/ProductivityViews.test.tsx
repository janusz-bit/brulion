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

describe('Phase 9 M3 Productivity Views: Flashcards, Habits, Canvas & DrawingBoard', () => {
  it('flips flashcards with Space and submits ratings 1–4 via keyboard shortcuts', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    fireEvent.click(within(rail).getByRole('button', { name: 'Fiszki' }));

    const view = await screen.findByTestId('flashcards-view');
    const stage = within(view).getByTestId('flashcard-stage');
    expect(stage).toHaveAttribute('data-flipped', 'false');
    expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent('4 do powtórki · 3 dziś');

    const firstCardId = stage.getAttribute('data-card-id');

    // Space flips the card to reveal back + ratings 1–4
    fireEvent.keyDown(window, { key: ' ' });
    expect(within(view).getByTestId('flashcard-stage')).toHaveAttribute('data-flipped', 'true');
    expect(within(view).getByTestId('flashcard-back')).toBeInTheDocument();

    // Key '3' (Good) submits flashcards.review and advances to next card
    fireEvent.keyDown(window, { key: '3' });
    await waitFor(() => {
      expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent(
        '3 do powtórki · 4 dziś',
      );
      expect(within(view).getByTestId('flashcard-stage').getAttribute('data-card-id')).not.toBe(
        firstCardId,
      );
    });

    // Flip second card with Space and rate with '1' (Again)
    fireEvent.keyDown(window, { key: ' ' });
    await within(view).findByTestId('flashcard-back');
    fireEvent.keyDown(window, { key: '1' });

    await waitFor(() => {
      expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent(
        '2 do powtórki · 5 dziś',
      );
    });

    // Flip third card and rate with '2' (Hard), then fourth with '4' (Easy)
    fireEvent.keyDown(window, { key: ' ' });
    await within(view).findByTestId('flashcard-back');
    fireEvent.keyDown(window, { key: '2' });

    await waitFor(() => {
      expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent(
        '1 do powtórki · 6 dziś',
      );
    });

    fireEvent.keyDown(window, { key: ' ' });
    await within(view).findByTestId('flashcard-back');
    fireEvent.keyDown(window, { key: '4' });

    const empty = await within(view).findByTestId('flashcards-empty');
    expect(within(empty).getByText('Wszystko powtórzone')).toBeInTheDocument();
  });

  it('flips flashcard with Enter, filters by deck, and allows resetting deck filter', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Fiszki' }));
    const view = await screen.findByTestId('flashcards-view');

    // Filter to "Typografia" (1 card)
    fireEvent.click(within(view).getByRole('button', { name: /Typografia/ }));
    expect(within(view).getByTestId('flashcard-front')).toHaveTextContent('680 px');

    // Flip via Enter and click Good button
    fireEvent.keyDown(window, { key: 'Enter' });
    await within(view).findByTestId('flashcard-back');
    fireEvent.click(within(view).getByRole('button', { name: /Dobra/ }));

    // Filtered deck is now empty, offers button to show all decks
    const empty = await within(view).findByTestId('flashcards-empty');
    fireEvent.click(within(empty).getByRole('button', { name: 'Pokaż wszystkie talie' }));
    await within(view).findByTestId('flashcard-stage');
  });

  it('undoes the last flashcard review and restores card and counters', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Fiszki' }));
    const view = await screen.findByTestId('flashcards-view');
    expect(within(view).queryByTestId('flashcards-undo-btn')).not.toBeInTheDocument();

    const firstCardId = within(view).getByTestId('flashcard-stage').getAttribute('data-card-id');
    expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent('4 do powtórki · 3 dziś');

    fireEvent.keyDown(window, { key: ' ' });
    await within(view).findByTestId('flashcard-back');
    fireEvent.keyDown(window, { key: '4' });

    await waitFor(() => {
      expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent(
        '3 do powtórki · 4 dziś',
      );
      expect(within(view).getByTestId('flashcards-undo-btn')).toBeInTheDocument();
    });

    fireEvent.click(within(view).getByTestId('flashcards-undo-btn'));

    await waitFor(() => {
      expect(within(view).getByTestId('flashcards-summary')).toHaveTextContent(
        '4 do powtórki · 3 dziś',
      );
      expect(within(view).getByTestId('flashcard-stage').getAttribute('data-card-id')).toBe(
        firstCardId,
      );
      expect(within(view).queryByTestId('flashcards-undo-btn')).not.toBeInTheDocument();
    });
  });

  it('opens source note page when clicking the flashcard source page link', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Fiszki' }));
    const view = await screen.findByTestId('flashcards-view');

    fireEvent.click(within(view).getByRole('button', { name: 'Nocny 2 — założenia' }));
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Tytuł strony')).toHaveValue('Nocny 2 — założenia');
  });

  it('shows due flashcards badge in mobile drawer while keeping 4-button pill', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    expect(screen.getByTestId('mobile-pill').querySelectorAll('button')).toHaveLength(4);
    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    const drawer = await screen.findByTestId('mobile-drawer');

    const flashcardsBtn = within(drawer).getByRole('button', { name: /Fiszki/ });
    expect(flashcardsBtn).toHaveTextContent('4');
    fireEvent.click(flashcardsBtn);
    await screen.findByTestId('flashcards-view');
  });

  it('toggles daily habit completion and updates streak counter and summary', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Nawyki' }));
    const view = await screen.findByTestId('habits-view');

    expect(within(view).getByTestId('habits-today-summary')).toHaveTextContent('2 / 4 dziś');
    expect(within(view).getByTestId('habit-streak-hab-gym')).toHaveTextContent('2 tygodnie');

    const gymCheckbox = within(view).getByRole('checkbox', {
      name: 'Trening siłowy (Push / Pull / Legs)',
    });
    expect(gymCheckbox).toHaveAttribute('aria-checked', 'false');

    fireEvent.click(gymCheckbox);
    await waitFor(() => {
      expect(gymCheckbox).toHaveAttribute('aria-checked', 'true');
      expect(within(view).getByTestId('habit-streak-hab-gym')).toHaveTextContent('3 tygodnie');
      expect(within(view).getByTestId('habits-today-summary')).toHaveTextContent('3 / 4 dziś');
    });

    // Toggle back off decrements streak again
    fireEvent.click(gymCheckbox);
    await waitFor(() => {
      expect(gymCheckbox).toHaveAttribute('aria-checked', 'false');
      expect(within(view).getByTestId('habit-streak-hab-gym')).toHaveTextContent('2 tygodnie');
    });
  });

  it('toggles historical day dots in the 14-day heatmap', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Nawyki' }));
    const view = await screen.findByTestId('habits-view');

    const heatmap = within(view).getByTestId('habit-heatmap-hab-gym');
    const dots = within(heatmap).getAllByRole('button');
    expect(dots).toHaveLength(14);

    const firstDot = dots[0]!;
    const beforePressed = firstDot.getAttribute('aria-pressed');
    fireEvent.click(firstDot);

    await waitFor(() => {
      expect(firstDot.getAttribute('aria-pressed')).toBe(
        beforePressed === 'true' ? 'false' : 'true',
      );
    });
  });

  it('opens Habits view via Command Palette search', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input, { target: { value: 'nawyki' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('habits-view');
  });

  it('renders JSON Canvas nodes and edges, adds a card, selects, and saves via canvas.save', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }));
    const view = await screen.findByTestId('canvas-view');

    expect(within(view).getByTestId('canvas-node-cn-1')).toBeInTheDocument();
    expect(within(view).getByTestId('canvas-node-cn-2')).toBeInTheDocument();
    expect(view.querySelectorAll('[data-edge-id]').length).toBe(3);

    // Add a new card
    fireEvent.click(within(view).getByRole('button', { name: 'Dodaj kartę' }));
    expect(within(view).getByText('Nowa karta')).toBeInTheDocument();
    expect(within(view).getByText('Niezapisane zmiany')).toBeInTheDocument();

    // Save canvas and verify Saved indicator
    fireEvent.click(within(view).getByRole('button', { name: 'Zapisz tablicę' }));
    await within(view).findByTestId('canvas-saved-indicator');

    // Verify persisted in backend via canvas.read
    const reread = await client.call('canvas.read', { canvasId: 'canvas-main' });
    expect(reread.nodes).toHaveLength(5);
  });

  it('edits canvas card text on double-click, changes color, and deletes selected card', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }));
    const view = await screen.findByTestId('canvas-view');

    const node1 = within(view).getByTestId('canvas-node-cn-1');
    fireEvent.doubleClick(node1);
    const textarea = within(node1).getByLabelText('Edytuj blok');
    fireEvent.change(textarea, { target: { value: 'Zaktualizowana karta Nocny 2' } });
    fireEvent.blur(textarea);
    expect(within(node1).getByText('Zaktualizowana karta Nocny 2')).toBeInTheDocument();

    // Change card accent color to violet ("agent")
    fireEvent.click(within(view).getByRole('button', { name: 'agent' }));
    expect(node1.className).toContain('canvas-node--agent');

    // Delete selected card
    fireEvent.click(within(view).getByRole('button', { name: 'Usuń kartę' }));
    expect(within(view).queryByTestId('canvas-node-cn-1')).not.toBeInTheDocument();
  });

  it('supports zoom controls and opens linked note page from a canvas card badge', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }));
    const view = await screen.findByTestId('canvas-view');

    expect(within(view).getByTestId('canvas-zoom-value')).toHaveTextContent('100%');
    fireEvent.click(within(view).getByRole('button', { name: 'Powiększ' }));
    expect(within(view).getByTestId('canvas-zoom-value')).toHaveTextContent('115%');
    fireEvent.click(within(view).getByRole('button', { name: 'Dopasuj' }));
    expect(within(view).getByTestId('canvas-zoom-value')).toHaveTextContent('100%');

    // Open linked page from node cn-2
    const node2 = within(view).getByTestId('canvas-node-cn-2');
    fireEvent.click(within(node2).getByRole('button', { name: /Architektura Tauri/ }));
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Tytuł strony')).toHaveValue('Architektura Tauri');
  });

  it('switches to Sketch / Drawing tab, draws pen stroke and rectangle, and supports undo and clear', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }));
    const view = await screen.findByTestId('canvas-view');

    fireEvent.click(within(view).getByRole('tab', { name: 'Szkic / Rysunek' }));
    const drawing = await within(view).findByTestId('drawing-board');
    const svg = within(drawing).getByTestId('drawing-svg');

    // Draw freehand pen stroke
    fireEvent.pointerDown(svg, { clientX: 40, clientY: 50 });
    fireEvent.pointerMove(svg, { clientX: 90, clientY: 110 });
    fireEvent.pointerUp(svg, { clientX: 120, clientY: 120 });

    expect(within(drawing).getByTestId('drawing-stroke-count')).toHaveTextContent('1 element');
    expect(svg.querySelectorAll('path[data-stroke-id]')).toHaveLength(1);

    // Switch to Rectangle tool and draw a rectangle
    fireEvent.click(within(drawing).getByRole('button', { name: 'Prostokąt' }));
    fireEvent.pointerDown(svg, { clientX: 150, clientY: 60 });
    fireEvent.pointerMove(svg, { clientX: 250, clientY: 140 });
    fireEvent.pointerUp(svg, { clientX: 250, clientY: 140 });

    expect(within(drawing).getByTestId('drawing-stroke-count')).toHaveTextContent('2 elementy');
    expect(svg.querySelectorAll('rect[data-stroke-id]')).toHaveLength(1);

    // Undo removes the rectangle, leaving the pen stroke
    fireEvent.click(within(drawing).getByRole('button', { name: 'Cofnij' }));
    expect(within(drawing).getByTestId('drawing-stroke-count')).toHaveTextContent('1 element');
    expect(svg.querySelectorAll('rect[data-stroke-id]')).toHaveLength(0);

    // Clear removes all remaining strokes
    fireEvent.click(within(drawing).getByRole('button', { name: 'Wyczyść' }));
    expect(within(drawing).getByTestId('drawing-stroke-count')).toHaveTextContent('0 elementów');
  });

  it('supports Ctrl+Z undo inside DrawingBoard', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }));
    const view = await screen.findByTestId('canvas-view');
    fireEvent.click(within(view).getByRole('tab', { name: 'Szkic / Rysunek' }));

    const drawing = await within(view).findByTestId('drawing-board');
    const svg = within(drawing).getByTestId('drawing-svg');

    fireEvent.pointerDown(svg, { clientX: 20, clientY: 20 });
    fireEvent.pointerMove(svg, { clientX: 80, clientY: 80 });
    fireEvent.pointerUp(svg, { clientX: 80, clientY: 80 });
    expect(within(drawing).getByTestId('drawing-stroke-count')).toHaveTextContent('1 element');

    fireEvent.keyDown(drawing, { key: 'z', ctrlKey: true });
    expect(within(drawing).getByTestId('drawing-stroke-count')).toHaveTextContent('0 elementów');
  });

  it('registers Flashcards, Habits, and Canvas labels in TabStrip on navigation', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    const tabStrip = screen.getByTestId('tab-strip');

    fireEvent.click(within(rail).getByRole('button', { name: 'Nawyki' }));
    await screen.findByTestId('habits-view');
    expect(within(tabStrip).getByRole('button', { name: 'Nawyki' })).toBeInTheDocument();

    fireEvent.click(within(rail).getByRole('button', { name: 'Fiszki' }));
    await screen.findByTestId('flashcards-view');
    expect(within(tabStrip).getByRole('button', { name: 'Fiszki' })).toBeInTheDocument();

    fireEvent.click(within(rail).getByRole('button', { name: 'Tablica' }));
    await screen.findByTestId('canvas-view');
    expect(within(tabStrip).getByRole('button', { name: 'Tablica' })).toBeInTheDocument();
  });
});
