import { createEvent, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function openNocnyPage() {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  await screen.findByTestId('journal-view');

  const tabStrip = screen.getByTestId('tab-strip');
  fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
  const pageView = await screen.findByTestId('page-view');
  return { pageView, client };
}

describe('Wave 9 Editor Extras & Interactive SVG Drawing UI', () => {
  it('opens a second note side-by-side in Split View and closes it cleanly', async () => {
    const { pageView } = await openNocnyPage();

    fireEvent.click(within(pageView).getByTestId('page-split-btn'));
    const picker = await screen.findByTestId('split-view-picker');
    fireEvent.click(within(picker).getByTestId('split-pick-page-page-tauri'));

    const splitPane = await screen.findByTestId('split-view-pane');
    expect(within(splitPane).getByDisplayValue('Architektura Tauri')).toBeInTheDocument();
    expect(within(pageView).getByDisplayValue('Nocny 2 — założenia')).toBeInTheDocument();

    fireEvent.click(within(splitPane).getByTestId('split-pane-close-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('split-view-pane')).toBeNull();
    });
  });

  it('opens SlashMenu natural-language date picker, parses "jutro o 9", and inserts reminder token', async () => {
    const { pageView } = await openNocnyPage();

    const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const input = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;

    const value = 'Spotkanie /';
    fireEvent.change(input, { target: { value, selectionStart: value.length } });

    const slashMenu = await screen.findByTestId('editor-autocomplete');
    expect(slashMenu).toHaveAttribute('data-kind', 'slash');

    fireEvent.mouseDown(within(slashMenu).getByTestId('slash-menu-open-date-picker'));
    const datePicker = await screen.findByTestId('slash-date-picker');
    const dateInput = within(datePicker).getByTestId('slash-date-input');
    fireEvent.change(dateInput, { target: { value: 'jutro o 9' } });

    const preview = await within(datePicker).findByTestId('slash-date-preview');
    expect(preview).toHaveTextContent('2026-12-08');
    expect(preview).toHaveTextContent('09:00');

    fireEvent.click(within(datePicker).getByTestId('slash-date-insert-reminder'));

    await waitFor(() => {
      expect(input.value).toContain('⏰');
      expect(input.value).toContain('2026-12-08');
    });
  });

  it('toggles Vim Mode from StatusBar and routes keys through vim.feed without blurring on Escape', async () => {
    const { pageView } = await openNocnyPage();

    const vimBtn = screen.getByTestId('statusbar-vim-btn');
    fireEvent.click(vimBtn);

    await waitFor(() => {
      expect(vimBtn).toHaveAttribute('aria-pressed', 'true');
      expect(vimBtn).toHaveTextContent(/VIM NORMAL/);
    });
    expect(screen.getByTestId('page-vim-pill')).toHaveTextContent(/VIM · NORMAL/);

    const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const input = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;

    // Normal -> Insert via 'i'
    fireEvent.keyDown(input, { key: 'i' });
    await waitFor(() => {
      expect(useAppStore.getState().vimMode).toBe('insert');
      expect(vimBtn).toHaveTextContent(/INSERT/);
    });

    // Insert -> Normal via Escape (keeps textarea focused)
    fireEvent.keyDown(input, { key: 'Escape' });
    await waitFor(() => {
      expect(useAppStore.getState().vimMode).toBe('normal');
    });
    expect(row.querySelector('textarea[data-block-input="p-n2-3"]')).toBeInTheDocument();

    // Normal-mode 'dd' deletes the block through vim.feed (it is taken out, not emptied)
    fireEvent.keyDown(input, { key: 'd' });
    fireEvent.keyDown(input, { key: 'd' });
    await waitFor(() => {
      expect(pageView.querySelector('[data-block-id="p-n2-3"]')).toBeNull();
    });
    expect(useAppStore.getState().activePage?.blocks.some((b) => b.id === 'p-n2-3')).toBe(false);
    expect(useAppStore.getState().vimMode).toBe('normal');
  });

  it('sets and clears page icon:: and cover:: properties from the Icon & Cover picker', async () => {
    const { pageView } = await openNocnyPage();

    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(within(pageView).getByTestId('page-icon-cover-btn'));
    const popover = await screen.findByTestId('page-icon-cover-popover');

    fireEvent.click(within(popover).getByTestId('page-icon-preset-1'));
    const iconBadge = await within(pageView).findByTestId('page-icon-badge');
    expect(iconBadge).toHaveTextContent('🚀');

    fireEvent.click(within(popover).getByTestId('page-cover-preset-ocean'));
    const coverBanner = await within(pageView).findByTestId('page-cover-banner');
    expect(coverBanner).toHaveAttribute('data-cover-value', 'preset:ocean');

    // Clear both
    fireEvent.click(within(popover).getByTestId('page-icon-clear-btn'));
    fireEvent.click(within(popover).getByTestId('page-cover-clear-btn'));
    await waitFor(() => {
      expect(within(pageView).queryByTestId('page-icon-badge')).toBeNull();
      expect(within(pageView).queryByTestId('page-cover-banner')).toBeNull();
    });
  });

  it('lists, adds, replies to, resolves, and deletes threaded note comments', async () => {
    const { pageView } = await openNocnyPage();

    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(within(pageView).getByTestId('page-comments-btn'));
    const panel = await screen.findByTestId('comments-panel');

    // Seeded comment thread is visible
    const seedThread = within(panel).getByTestId('comment-thread-cmt-seed-1');
    expect(seedThread).toHaveTextContent('Czy zostawiamy prawdziwą czerń #000000');

    // Add a new root comment with a quote
    fireEvent.change(within(panel).getByTestId('comment-author-input'), {
      target: { value: 'Marta' },
    });
    fireEvent.change(within(panel).getByTestId('comment-quote-input'), {
      target: { value: 'Kolory w Nocny 2' },
    });
    fireEvent.change(within(panel).getByTestId('comment-body-input'), {
      target: { value: 'Wygląda świetnie na OLED.' },
    });
    fireEvent.click(within(panel).getByTestId('comment-submit-btn'));

    await waitFor(() => {
      expect(panel).toHaveTextContent('Wygląda świetnie na OLED.');
      expect(panel).toHaveTextContent('Kolory w Nocny 2');
    });

    // Reply to the seeded thread
    fireEvent.click(within(seedThread).getByTestId('comment-reply-toggle-cmt-seed-1'));
    const replyInput = within(seedThread).getByTestId('comment-reply-input-cmt-seed-1');
    fireEvent.change(replyInput, { target: { value: 'Potwierdzam, kontrast super.' } });
    fireEvent.click(within(seedThread).getByTestId('comment-reply-submit-cmt-seed-1'));

    await waitFor(() => {
      expect(seedThread).toHaveTextContent('Potwierdzam, kontrast super.');
    });

    // Resolve and delete the seeded thread
    fireEvent.click(within(seedThread).getByTestId('comment-resolve-cmt-seed-1'));
    await waitFor(() => {
      expect(seedThread).toHaveTextContent('Rozwiązany');
    });

    fireEvent.click(within(seedThread).getByTestId('comment-delete-cmt-seed-1'));
    await waitFor(() => {
      expect(within(panel).queryByTestId('comment-thread-cmt-seed-1')).toBeNull();
    });
  });

  it('lists Custom Theme Pages, applies Motyw Sepia live CSS tokens, and resets to default', async () => {
    await openNocnyPage();

    fireEvent.click(screen.getByTestId('statusbar-themes-btn'));
    const modal = await screen.findByTestId('theme-pages-modal');

    expect(modal).toHaveTextContent('Sepia');
    expect(modal).toHaveTextContent('Nord Slate');

    fireEvent.click(within(modal).getByTestId('theme-apply-btn-0'));
    await waitFor(() => {
      expect(useAppStore.getState().activeThemePath).toBe('Motyw Sepia.md');
      expect(document.documentElement.style.getPropertyValue('--brulion-accent')).toBe('#1f8a80');
    });

    fireEvent.click(within(modal).getByTestId('theme-reset-btn'));
    await waitFor(() => {
      expect(useAppStore.getState().activeThemePath).toBeNull();
      expect(document.documentElement.style.getPropertyValue('--brulion-accent')).not.toBe(
        '#1f8a80',
      );
    });
  });

  it('draws SVG shapes, toggles dark backing, supports undo/redo, saves to assets/, and imports Excalidraw', async () => {
    const { pageView } = await openNocnyPage();

    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(within(pageView).getByTestId('page-drawing-btn'));
    const modal = await screen.findByTestId('drawing-board-modal');
    const canvas = within(modal).getByTestId('drawing-svg-canvas');

    // Draw a rectangle via pointer down/move/up
    fireEvent.click(within(modal).getByTestId('drawing-tool-rect'));
    fireEvent.pointerDown(canvas, { clientX: 80, clientY: 60 });
    fireEvent.pointerMove(canvas, { clientX: 220, clientY: 160 });
    fireEvent.pointerUp(canvas);

    await waitFor(() => {
      // Background rect + drawn rect = 2 <rect> elements
      expect(canvas.querySelectorAll('rect').length).toBe(2);
    });

    // Place a text label
    fireEvent.click(within(modal).getByTestId('drawing-tool-text'));
    fireEvent.change(within(modal).getByTestId('drawing-text-input'), {
      target: { value: 'Architektura' },
    });
    fireEvent.pointerDown(canvas, { clientX: 120, clientY: 110 });
    await waitFor(() => {
      expect(canvas.querySelectorAll('text').length).toBe(1);
      expect(canvas).toHaveTextContent('Architektura');
    });

    // Undo and Redo
    fireEvent.click(within(modal).getByTestId('drawing-undo-btn'));
    await waitFor(() => {
      expect(canvas.querySelectorAll('text').length).toBe(0);
    });
    fireEvent.click(within(modal).getByTestId('drawing-redo-btn'));
    await waitFor(() => {
      expect(canvas.querySelectorAll('text').length).toBe(1);
    });

    // Toggle dark backing
    const beforeBacking = canvas.getAttribute('data-dark-backing');
    fireEvent.click(within(modal).getByTestId('drawing-dark-backing-toggle'));
    expect(canvas.getAttribute('data-dark-backing')).not.toBe(beforeBacking);

    // Save drawing to assets/ and embed into current note
    fireEvent.change(within(modal).getByTestId('drawing-filename-input'), {
      target: { value: 'assets/wave9-sketch.svg' },
    });
    fireEvent.click(within(modal).getByTestId('drawing-save-btn'));

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.content).toContain('![[assets/wave9-sketch.svg]]');
    });

    // Import seeded Obsidian Excalidraw file and verify pure React SVG element renders
    fireEvent.click(within(modal).getByTestId('drawing-import-excalidraw-0'));
    await waitFor(() => {
      expect(canvas.querySelectorAll('ellipse').length).toBeGreaterThanOrEqual(1);
    });
  });

  it('prevents premature blur when pressing block-actions so mobile tap opens BlockMenu instead of hiding the button', async () => {
    const { pageView } = await openNocnyPage();

    const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    expect(row).toHaveAttribute('data-focused', 'true');

    const actionsBtn = within(row).getByTestId('block-actions-p-n2-3');
    const down = createEvent.mouseDown(actionsBtn, { button: 0 });
    fireEvent(actionsBtn, down);
    expect(down.defaultPrevented).toBe(true);
    expect(row).toHaveAttribute('data-focused', 'true');

    fireEvent.click(actionsBtn);
    expect(await screen.findByTestId('block-menu')).toBeInTheDocument();
  });

  it('dismisses SlashMenu on Escape even during Android IME composition or when Escape fires on window', async () => {
    const { pageView } = await openNocnyPage();

    const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const input = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;

    const value = 'Test /';
    fireEvent.change(input, { target: { value, selectionStart: value.length } });
    expect(await screen.findByTestId('editor-autocomplete')).toBeInTheDocument();

    // Case 1: IME composition active (Android Gboard) on textarea keydown
    const composingEsc = new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
      isComposing: true,
    });
    input.dispatchEvent(composingEsc);
    await waitFor(() => {
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
    });

    // Re-open slash menu with a fresh trigger
    const value2 = 'Test /h';
    fireEvent.change(input, { target: { value: value2, selectionStart: value2.length } });
    expect(await screen.findByTestId('editor-autocomplete')).toBeInTheDocument();

    // Case 2: Escape dispatched on window (e.g. hardware key / CDP after toolbar tap)
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
    });
  });
});
