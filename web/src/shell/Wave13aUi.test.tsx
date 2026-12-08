import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BRULION_ICONS, BrulionIcon, type BrulionIconName } from '@/components';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown } from './InlineMarkdown';
import { clearLinkPreviewCache } from './LinkHoverPreview';
import { applySelectionFormat, wrapSelectedText } from './SelectionToolbar';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

beforeEach(() => {
  window.localStorage.clear();
  clearLinkPreviewCache();
  document.documentElement.dataset.borderlessSheet = 'true';
  useAppStore.getState().dispose();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  useAppStore.getState().dispose();
});

describe('Wave 13A: Original Brulion SVG Icons, Borderless Nocny 2 & Editor/Journal UX', () => {
  it('renders authentic pre-rewrite SVG primitives in BrulionIcon without dangerouslySetInnerHTML', () => {
    const sampleIcons: BrulionIconName[] = [
      'book-open',
      'list-todo',
      'sparkles',
      'dumbbell',
      'files',
      'chevron-right-bold',
      'key-round',
      'palette',
    ];

    const { container } = render(
      <div>
        {sampleIcons.map((name) => (
          <BrulionIcon key={name} name={name} />
        ))}
      </div>,
    );

    expect(Object.keys(BRULION_ICONS).length).toBeGreaterThanOrEqual(200);

    for (const name of sampleIcons) {
      const svg = container.querySelector<SVGSVGElement>(`svg[data-brulion-icon="${name}"]`);
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute('viewBox')).toBe('0 0 24 24');
      expect(svg?.getAttribute('stroke')).toBe('currentColor');
      expect(svg?.getAttribute('fill')).toBe('none');
      expect(svg?.getAttribute('aria-hidden')).toBe('true');
      const primitiveCount = svg?.querySelectorAll(
        'path, circle, rect, line, polyline, polygon, ellipse',
      ).length;
      expect(primitiveCount).toBe(BRULION_ICONS[name].primitives.length);
      expect(primitiveCount).toBeGreaterThan(0);
    }

    // chevron-right-bold preserves its bold strokeWidth=3 default when strokeWidth prop is omitted
    const boldChevron = container.querySelector<SVGSVGElement>(
      'svg[data-brulion-icon="chevron-right-bold"]',
    );
    expect(boldChevron?.getAttribute('stroke-width')).toBe('3');
  });

  it('wires authentic BrulionIcon mappings across Rail, TabStrip, PageTree, StatusBar, and MobileChrome', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    for (const iconName of [
      'book-open',
      'calendar',
      'list-todo',
      'flame',
      'layers',
      'layout-grid',
      'files',
      'hash',
      'network',
      'paperclip',
      'search',
      'sparkles',
      'puzzle',
      'refresh-cw',
      'sun',
      'settings',
    ]) {
      expect(rail.querySelector(`svg[data-brulion-icon="${iconName}"]`)).not.toBeNull();
    }

    const tabStrip = screen.getByTestId('tab-strip');
    for (const iconName of ['arrow-left', 'arrow-right', 'panel-left', 'panel-right', 'maximize']) {
      expect(tabStrip.querySelector(`svg[data-brulion-icon="${iconName}"]`)).not.toBeNull();
    }

    const pageTree = screen.getByTestId('page-tree');
    expect(pageTree.querySelector('svg[data-brulion-icon="file-text"]')).not.toBeNull();
    expect(pageTree.querySelector('svg[data-brulion-icon="chevron-right-bold"]')).not.toBeNull();
    expect(pageTree.querySelector('svg[data-brulion-icon="chevron-down"]')).not.toBeNull();
    expect(pageTree.querySelector('svg[data-brulion-icon="folder"]')).not.toBeNull();
    expect(pageTree.querySelector('svg[data-brulion-icon="folder-open"]')).not.toBeNull();

    const statusBar = screen.getByTestId('status-bar');
    expect(statusBar.querySelector('svg[data-brulion-icon="alarm-clock"]')).not.toBeNull();
    expect(statusBar.querySelector('svg[data-brulion-icon="terminal"]')).not.toBeNull();
    expect(statusBar.querySelector('svg[data-brulion-icon="palette"]')).not.toBeNull();
    expect(statusBar.querySelector('svg[data-brulion-icon="bell"]')).not.toBeNull();
    act(() => {
      useAppStore.setState({ runningAgentsCount: 0, waitingAgentsCount: 1 });
    });
    expect(statusBar.querySelector('svg[data-brulion-icon="sparkles"]')).not.toBeNull();

    // Verify MobileChrome pill & appbar also render authentic BrulionIcon primitives
    act(() => {
      setViewportWidth(390);
    });
    const mobilePill = await screen.findByTestId('mobile-pill');
    for (const iconName of ['book-open', 'list-todo', 'search', 'sparkles']) {
      expect(mobilePill.querySelector(`svg[data-brulion-icon="${iconName}"]`)).not.toBeNull();
    }
    const mobileAppbar = screen.getByTestId('mobile-appbar');
    expect(within(mobileAppbar).getByTestId('mobile-avatar-btn')).toBeInTheDocument();
    for (const iconName of ['bell', 'ellipsis-vertical']) {
      expect(mobileAppbar.querySelector(`svg[data-brulion-icon="${iconName}"]`)).not.toBeNull();
    }
  });

  it('defaults borderlessSheet to true, syncs data-borderless-sheet, toggles cleanly, and persists', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    expect(useAppStore.getState().borderlessSheet).toBe(true);
    expect(document.documentElement.dataset.borderlessSheet).toBe('true');

    // Toggle off via Settings UI
    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    await screen.findByTestId('settings-view');

    const toggleBtn = screen.getByTestId('settings-borderless-sheet-toggle');
    expect(toggleBtn).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(toggleBtn);

    expect(useAppStore.getState().borderlessSheet).toBe(false);
    expect(document.documentElement.dataset.borderlessSheet).toBe('false');
    expect(window.localStorage.getItem('brulion.borderlessSheet')).toBe('false');

    // Re-bootstrapping preserves persisted value
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    });
    expect(useAppStore.getState().borderlessSheet).toBe(false);
    expect(document.documentElement.dataset.borderlessSheet).toBe('false');

    // Toggle back on via store action
    act(() => {
      useAppStore.getState().setBorderlessSheet(true);
    });
    expect(useAppStore.getState().borderlessSheet).toBe(true);
    expect(document.documentElement.dataset.borderlessSheet).toBe('true');
    expect(window.localStorage.getItem('brulion.borderlessSheet')).toBe('true');
  });

  it('renders InlineMarkdown flashcards cleanly without raw :: and dims trailing ^block1 IDs', () => {
    const { container, rerender } = render(<InlineMarkdown text="el perro::dog ^block1" />);

    const card = screen.getByTestId('inline-flashcard');
    expect(card).toHaveAttribute('data-flashcard-kind', 'basic');
    expect(card.querySelector('svg[data-brulion-icon="layers"]')).not.toBeNull();
    expect(card.textContent).toContain('el perro');
    expect(card.textContent).toContain('dog');
    expect(card.textContent).toContain('→');
    expect(card.textContent).not.toContain('::');

    const blockIdBadge = screen.getByTestId('inline-block-id');
    expect(blockIdBadge).toHaveTextContent('#');
    expect(blockIdBadge).toHaveAttribute('title', '^block1');
    expect(container.textContent).not.toContain('^block1');

    // Bidirectional ::: renders double arrow without raw :::
    rerender(<InlineMarkdown text="hola:::hello" />);
    const bidiCard = screen.getByTestId('inline-flashcard');
    expect(bidiCard).toHaveAttribute('data-flashcard-kind', 'bidirectional');
    expect(bidiCard.textContent).toContain('↔');
    expect(bidiCard.textContent).not.toContain('::');

    // Inline code containing :: is preserved verbatim and never misparsed as a flashcard
    rerender(<InlineMarkdown text="Map tokens from `brulion-app-ui::palette` directly." />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();
    expect(container.querySelector('code.inline-code')?.textContent).toBe(
      'brulion-app-ui::palette',
    );
  });

  it('shows JournalView Daily Brief strip with overdue, reminder, agent pills and 1-click habit chips', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const strip = screen.getByTestId('today-summary-strip');
    expect(within(strip).getByTestId('daily-brief-overdue')).toBeInTheDocument();
    expect(within(strip).getByTestId('daily-brief-reminder')).toBeInTheDocument();
    expect(within(strip).getByTestId('daily-brief-agent')).toBeInTheDocument();

    // Habit chip toggles completion in 1 click
    const gymChip = within(strip).getByTestId('daily-brief-habit-hab-gym');
    expect(gymChip).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(gymChip);
    await waitFor(() => {
      expect(within(strip).getByTestId('daily-brief-habit-hab-gym')).toHaveAttribute(
        'aria-pressed',
        'true',
      );
    });

    // Collapsible toggle hides & restores brief items
    const collapseBtn = within(strip).getByTestId('daily-brief-toggle');
    expect(collapseBtn).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(collapseBtn);
    expect(collapseBtn).toHaveAttribute('aria-expanded', 'false');
    expect(within(strip).queryByTestId('daily-brief-items')).toBeNull();

    fireEvent.click(collapseBtn);
    expect(within(strip).getByTestId('daily-brief-items')).toBeInTheDocument();
  });

  it('tracks arrivedFromPage on [[link]] click, shows ghost return chip and clickable backlinks counter', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Click [[Nocny 2 — założenia]] wikilink inside today's journal
    const journal = screen.getByTestId('journal-view');
    fireEvent.click(within(journal).getByRole('button', { name: 'Nocny 2 — założenia' }));

    const pageView = await screen.findByTestId('page-view');
    const originChip = within(pageView).getByTestId('page-arrived-from-chip');
    expect(originChip).toHaveTextContent(/From:/);
    expect(useAppStore.getState().arrivedFromPage).not.toBeNull();

    // Clickable backlinks chip opens Inspector directly on the Links tab
    const backlinksChip = within(pageView).getByTestId('page-backlinks-chip');
    expect(backlinksChip).toHaveTextContent(/\d+ backlinks/);

    // Switch Inspector to outline first, then verify backlinks chip flips it back to links
    act(() => {
      useAppStore.getState().setInspectorTab('outline');
    });
    expect(useAppStore.getState().inspectorTab).toBe('outline');

    fireEvent.click(backlinksChip);
    expect(useAppStore.getState().inspectorTab).toBe('links');
    expect(useAppStore.getState().inspectorOpen).toBe(true);

    // Clicking the arrived-from ghost chip returns to Journal
    fireEvent.click(originChip);
    await screen.findByTestId('journal-view');
    expect(useAppStore.getState().arrivedFromPage).toBeNull();
  });

  it('shows Wiki-Link Hover Preview after 250ms hover delay and closes on Escape', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const journal = screen.getByTestId('journal-view');
    const linkBtn = within(journal).getByRole('button', { name: 'Nocny 2 — założenia' });
    const anchor = linkBtn.closest('.inline-link-anchor')!;

    fireEvent.mouseEnter(anchor);
    // Not shown immediately before 250ms delay
    expect(screen.queryByTestId('link-hover-preview')).toBeNull();

    const preview = await screen.findByTestId('link-hover-preview', undefined, { timeout: 1500 });
    await waitFor(() => {
      expect(preview).toHaveTextContent('Nocny 2 — założenia');
      expect(preview).toHaveTextContent(/backlinks/);
    });

    // Closes cleanly on Escape
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('link-hover-preview')).toBeNull();
    });

    // Re-hover uses cache and closes cleanly on mouseleave
    fireEvent.mouseEnter(anchor);
    const cachedPreview = await screen.findByTestId('link-hover-preview', undefined, {
      timeout: 1500,
    });
    expect(cachedPreview).toHaveTextContent('Nocny 2 — założenia');
    fireEvent.mouseLeave(anchor);
    await waitFor(() => {
      expect(screen.queryByTestId('link-hover-preview')).toBeNull();
    });
  });

  it('wraps selected text cleanly in SelectionToolbar and wires Encrypt, Comment, and Ask AI', async () => {
    // Pure helper unit assertions
    expect(wrapSelectedText('Hello world today', 6, 11, '**', '**')).toEqual({
      nextText: 'Hello **world** today',
      nextStart: 8,
      nextEnd: 13,
    });
    expect(applySelectionFormat('Read Nocny 2 notes', 5, 12, 'link')).toEqual({
      nextText: 'Read [[Nocny 2]] notes',
      nextStart: 7,
      nextEnd: 14,
    });
    expect(applySelectionFormat('Call foo now', 5, 8, 'code').nextText).toBe('Call `foo` now');
    expect(applySelectionFormat('Keep calm', 5, 9, 'italic').nextText).toBe('Keep *calm*');

    // Interactive PageView + BlockItem SelectionToolbar flow
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const tabStrip = screen.getByTestId('tab-strip');
    fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
    const pageView = await screen.findByTestId('page-view');

    // Focus block p-n2-3 and select a substring inside its textarea
    const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const textarea = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;

    fireEvent.change(textarea, { target: { value: 'Alpha Beta Gamma' } });
    textarea.setSelectionRange(6, 10); // "Beta"
    fireEvent.select(textarea);

    const toolbar = await within(row).findByTestId('selection-toolbar');

    // Click Bold -> wraps "Beta" as "**Beta**"
    fireEvent.click(within(toolbar).getByTestId('selection-toolbar-bold'));
    await waitFor(() => {
      expect(textarea.value).toBe('Alpha **Beta** Gamma');
    });

    // Select "Gamma" and wrap as [[Gamma]]
    const gammaStart = textarea.value.indexOf('Gamma');
    textarea.setSelectionRange(gammaStart, gammaStart + 5);
    fireEvent.select(textarea);
    fireEvent.click(within(row).getByTestId('selection-toolbar-link'));
    await waitFor(() => {
      expect(textarea.value).toBe('Alpha **Beta** [[Gamma]]');
    });

    // Click Encrypt inline -> opens NoteEncryptionModal pre-filled with selected text
    const alphaStart = 0;
    textarea.setSelectionRange(alphaStart, 5); // "Alpha"
    fireEvent.select(textarea);
    fireEvent.click(within(row).getByTestId('selection-toolbar-encrypt'));

    const encModal = await screen.findByTestId('note-encryption-modal');
    expect(within(encModal).getByTestId('enc-inline-text-input')).toHaveValue('Alpha');
    fireEvent.click(within(encModal).getAllByRole('button', { name: 'Close' })[0]!);

    // Re-focus block, select "Alpha", click Comment -> opens CommentsPanel with quote pre-filled
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const textarea2 = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;
    textarea2.setSelectionRange(0, 5);
    fireEvent.select(textarea2);
    fireEvent.click(within(row).getByTestId('selection-toolbar-comment'));

    const commentsPanel = await screen.findByTestId('comments-panel');
    await waitFor(() => {
      expect(within(commentsPanel).getByTestId('comment-quote-input')).toHaveValue('Alpha');
    });

    // Select "Alpha" and click Ask AI -> navigates to AgentsView with prompt pre-filled
    fireEvent.click(within(row).getByTestId('selection-toolbar-ask-ai'));
    await screen.findByTestId('agents-view');
    const agentComposer = screen.getByLabelText('What should the agent do?');
    await waitFor(() => {
      expect(agentComposer).toHaveValue('Alpha');
    });
  });
});
