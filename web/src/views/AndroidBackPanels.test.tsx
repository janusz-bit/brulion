import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAndroidBackSync } from '@/shell/androidBack';
import { useAppStore } from '@/store/appStore';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';

function setViewportSize(width: number, height: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  Object.defineProperty(window, 'innerHeight', {
    writable: true,
    configurable: true,
    value: height,
  });
  fireEvent(window, new Event('resize'));
}

function dispatchAndroidBack(): boolean {
  expect(typeof window.__BRULION_HANDLE_ANDROID_BACK__).toBe('function');
  let consumed = false;
  act(() => {
    consumed = window.__BRULION_HANDLE_ANDROID_BACK__!();
  });
  return consumed;
}

beforeEach(() => {
  window.localStorage.clear();
  delete window.__BRULION_ANDROID_INSETS__;
  document.documentElement.classList.remove('mobile-keyboard-open');
  document.documentElement.style.removeProperty('--brulion-ime-bottom');
  document.documentElement.style.removeProperty('--brulion-font-scale');
  delete document.documentElement.dataset.androidIme;
  delete document.documentElement.dataset.androidNative;
  delete document.documentElement.dataset.mobileShell;
  delete document.documentElement.dataset.landscapePhone;
  setViewportSize(390, 844);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__BRULION_ANDROID_INSETS__;
  document.documentElement.classList.remove('mobile-keyboard-open');
  document.documentElement.style.removeProperty('--brulion-ime-bottom');
  document.documentElement.style.removeProperty('--brulion-font-scale');
  delete document.documentElement.dataset.androidIme;
  delete document.documentElement.dataset.androidNative;
  delete document.documentElement.dataset.mobileShell;
  delete document.documentElement.dataset.landscapePhone;
  vi.restoreAllMocks();
});

describe('Android system Back closes in-view panels/popovers in LIFO order before leaving the view', () => {
  it('BasesView: closes column popover, inline cell/row/base forms, query strip, and YAML pane before navigating back to Journal', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'bases' }, { recordHistory: false });
    });
    const basesView = await screen.findByTestId('bases-view');
    await within(basesView).findByTestId('base-block-0');

    // Layer outer panels in order: YAML pane -> New base bar -> Query filter strip -> New row form -> Columns popover
    fireEvent.click(within(basesView).getByRole('button', { name: 'YAML' }));
    expect(basesView.querySelector('.bases-yaml-pane')).not.toBeNull();

    fireEvent.click(within(basesView).getByRole('button', { name: /Nowa baza/i }));
    const newBaseInput = within(basesView).getByPlaceholderText(/np\. Projekty\.base/i);
    fireEvent.change(newBaseInput, { target: { value: 'Książki i źródła — ąćęłńóśźż' } });
    expect(basesView.querySelector('.bases-create-bar')).not.toBeNull();

    fireEvent.click(within(basesView).getByTestId('base-query-toggle'));
    expect(document.getElementById('base-query-strip-0')).toHaveAttribute('data-open', 'true');

    fireEvent.click(within(basesView).getByTestId('base-new-row-btn'));
    const newRowInput = within(basesView).getByTestId('base-new-row-input');
    fireEvent.change(newRowInput, { target: { value: 'Notatka ze źródłem ąćęłńóśźż' } });
    expect(within(basesView).getByTestId('base-new-row-form')).toBeInTheDocument();

    fireEvent.click(within(basesView).getByTestId('base-columns-btn'));
    expect(within(basesView).getByTestId('base-columns-popover')).toBeInTheDocument();

    // 1st Back: closes innermost Columns popover (POPOVER priority) without leaving BasesView
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(within(basesView).queryByTestId('base-columns-popover')).not.toBeInTheDocument();
    expect(within(basesView).getByTestId('base-new-row-form')).toBeInTheDocument();
    expect(document.getElementById('base-query-strip-0')).toHaveAttribute('data-open', 'true');
    expect(basesView.querySelector('.bases-create-bar')).not.toBeNull();
    expect(basesView.querySelector('.bases-yaml-pane')).not.toBeNull();

    // 2nd Back: closes New Row inline form (LIFO MODAL)
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(within(basesView).queryByTestId('base-new-row-form')).not.toBeInTheDocument();
    expect(document.getElementById('base-query-strip-0')).toHaveAttribute('data-open', 'true');

    // 3rd Back: closes Query filter strip
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(document.getElementById('base-query-strip-0')).toHaveAttribute('data-open', 'false');
    expect(basesView.querySelector('.bases-create-bar')).not.toBeNull();

    // 4th Back: closes New Base inline bar
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(basesView.querySelector('.bases-create-bar')).toBeNull();
    expect(basesView.querySelector('.bases-yaml-pane')).not.toBeNull();

    // 5th Back: closes Base YAML editor pane
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(basesView.querySelector('.bases-yaml-pane')).toBeNull();

    // Inline cell editor in Table view: Back cancels cell edit without leaving BasesView
    const editableCellBtn = basesView.querySelector<HTMLButtonElement>('.base-table__cell-btn');
    expect(editableCellBtn).not.toBeNull();
    fireEvent.click(editableCellBtn!);
    expect(within(basesView).getByTestId('base-cell-input')).toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(within(basesView).queryByTestId('base-cell-input')).not.toBeInTheDocument();

    // Switch to Board tab and open inline Add Card form -> Back closes it without leaving BasesView
    fireEvent.click(within(basesView).getByTestId('base-view-tab-board'));
    await within(basesView).findByTestId('base-board-view');
    const addCardBtn = basesView.querySelector<HTMLButtonElement>('[data-testid^="base-board-add-"]')!;
    expect(addCardBtn).not.toBeNull();
    fireEvent.click(addCardBtn);
    expect(within(basesView).getByTestId('base-board-add-input')).toBeInTheDocument();

    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(within(basesView).queryByTestId('base-board-add-input')).not.toBeInTheDocument();

    // Next Back with all panels closed navigates away from BasesView back to Journal
    expect(dispatchAndroidBack()).toBe(true);
    await screen.findByTestId('journal-view');
    expect(dispatchAndroidBack()).toBe(false);
  });

  it('SearchView: closes filter builder popover, save-search popover, and mobile options/saved-search panel before leaving Search', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Szukaj' }));
    const searchView = await screen.findByTestId('search-view');

    const queryInput = within(searchView).getByLabelText('Szukaj w notatkach, zadaniach i tagach…');
    fireEvent.change(queryInput, { target: { value: 'Zażółć gęślą jaźń ąćęłńóśźż' } });

    // Mobile options/saved-search panel starts collapsed on phone; expand it
    expect(within(searchView).queryByTestId('search-saved-strip')).not.toBeInTheDocument();
    fireEvent.click(within(searchView).getByTestId('search-mobile-options-toggle'));
    expect(within(searchView).getByTestId('search-saved-strip')).toBeInTheDocument();

    // Open Save Search popover, then open Add Filter popover on top
    fireEvent.click(within(searchView).getByTestId('search-saved-save-btn'));
    expect(within(searchView).getByTestId('search-saved-name-input')).toBeInTheDocument();

    fireEvent.click(within(searchView).getByTestId('search-add-filter-btn'));
    const filterPopover = within(searchView).getByTestId('search-add-filter-popover');
    fireEvent.click(within(filterPopover).getByTestId('search-filter-kind-tag'));
    expect(within(filterPopover).getByTestId('search-filter-value-input')).toBeInTheDocument();

    // 1st Back: closes Add Filter popover (most recent POPOVER)
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('search-view')).toBeInTheDocument();
    expect(within(searchView).queryByTestId('search-add-filter-popover')).not.toBeInTheDocument();
    expect(within(searchView).getByTestId('search-saved-name-input')).toBeInTheDocument();
    expect(within(searchView).getByTestId('search-saved-strip')).toBeInTheDocument();

    // 2nd Back: closes Save Search popover
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('search-view')).toBeInTheDocument();
    expect(within(searchView).queryByTestId('search-saved-name-input')).not.toBeInTheDocument();
    expect(within(searchView).getByTestId('search-saved-strip')).toBeInTheDocument();

    // 3rd Back: closes mobile options / saved-searches panel without clearing SearchView
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('search-view')).toBeInTheDocument();
    expect(within(searchView).queryByTestId('search-saved-strip')).not.toBeInTheDocument();

    // 4th Back (no panel open): navigates back from SearchView to Journal, then root yields false
    expect(dispatchAndroidBack()).toBe(true);
    await screen.findByTestId('journal-view');
    expect(dispatchAndroidBack()).toBe(false);
  });

  it('TasksView: closes quick reminder presets, detail date picker popover, task detail panel, and filter/sort/group panel before leaving Tasks', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Zadania' }));
    const tasksView = await screen.findByTestId('tasks-view');

    // Add a Polish diacritic task so we test against Polish titles end-to-end
    const addInput = within(tasksView).getByLabelText('Dodaj zadanie…');
    fireEvent.change(addInput, { target: { value: 'Kupić żółtą książkę ąćęłńóśźż' } });
    fireEvent.submit(addInput.closest('form')!);
    await within(tasksView).findByText('Kupić żółtą książkę ąćęłńóśźż');

    // Open Filter/Sort/Group panel -> open Task Detail + Date Picker popover -> open Quick Reminder presets
    fireEvent.click(within(tasksView).getByTestId('tasks-filter-toggle'));
    expect(within(tasksView).getByTestId('tasks-filter-panel')).toBeInTheDocument();

    const firstScheduleBtn = tasksView.querySelector<HTMLButtonElement>(
      '[data-testid^="task-row-schedule-"]',
    )!;
    expect(firstScheduleBtn).not.toBeNull();
    fireEvent.click(firstScheduleBtn);
    expect(within(tasksView).getByTestId('task-detail-card')).toBeInTheDocument();
    expect(within(tasksView).getByTestId('task-date-popover')).toBeInTheDocument();

    fireEvent.click(within(tasksView).getByTestId('tasks-quick-reminder-btn'));
    expect(within(tasksView).getByTestId('tasks-reminder-presets')).toBeInTheDocument();

    // 1st Back: closes Quick Reminder composer presets (most recent POPOVER)
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('tasks-view')).toBeInTheDocument();
    expect(within(tasksView).queryByTestId('tasks-reminder-presets')).not.toBeInTheDocument();
    expect(within(tasksView).getByTestId('task-date-popover')).toBeInTheDocument();
    expect(within(tasksView).getByTestId('task-detail-card')).toBeInTheDocument();
    expect(within(tasksView).getByTestId('tasks-filter-panel')).toBeInTheDocument();

    // 2nd Back: closes Date Picker popover inside task detail card
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('tasks-view')).toBeInTheDocument();
    expect(within(tasksView).queryByTestId('task-date-popover')).not.toBeInTheDocument();
    expect(within(tasksView).getByTestId('task-detail-card')).toBeInTheDocument();
    expect(within(tasksView).getByTestId('tasks-filter-panel')).toBeInTheDocument();

    // 3rd Back: closes Task Detail panel
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('tasks-view')).toBeInTheDocument();
    expect(within(tasksView).queryByTestId('task-detail-card')).not.toBeInTheDocument();
    expect(within(tasksView).getByTestId('tasks-filter-panel')).toBeInTheDocument();

    // Context-menu status picker on a task row also closes on Back without closing filter panel
    const firstCheckBtn = tasksView.querySelector<HTMLButtonElement>('.task-check-btn');
    expect(firstCheckBtn).not.toBeNull();
    fireEvent.contextMenu(firstCheckBtn!, { clientX: 80, clientY: 160 });
    expect(screen.getByTestId('task-status-menu')).toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.queryByTestId('task-status-menu')).not.toBeInTheDocument();
    expect(within(tasksView).getByTestId('tasks-filter-panel')).toBeInTheDocument();

    // 4th Back: closes Filter/Sort/Group panel
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('tasks-view')).toBeInTheDocument();
    expect(within(tasksView).queryByTestId('tasks-filter-panel')).not.toBeInTheDocument();

    // 5th Back (no panel open): returns to Journal, then root yields false
    expect(dispatchAndroidBack()).toBe(true);
    await screen.findByTestId('journal-view');
    expect(dispatchAndroidBack()).toBe(false);
  });

  it('AgentsView: closes Projects/Code mode, Share/Devices sub-panel, inline thread rename, mobile threads drawer, and model picker before leaving Agents', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Agenci' }));
    const agentsView = await screen.findByTestId('agents-view', {}, { timeout: 5000 });

    // Open Changes/Files/History dock -> 1st Back closes the dock without leaving AgentsView
    fireEvent.click(within(agentsView).getByTestId('agents-mobile-diff-btn'));
    expect(within(agentsView).getByTestId('agents-diff-panel')).toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('agents-view')).toBeInTheDocument();
    expect(within(agentsView).queryByTestId('agents-diff-panel')).not.toBeInTheDocument();
    expect(within(agentsView).getByTestId('agents-mobile-bar')).toBeInTheDocument();

    // Open mobile Threads drawer, trigger inline rename with Polish diacritics, and cancel via Back
    fireEvent.click(within(agentsView).getByTestId('agents-mobile-threads-btn'));
    const sheet = await within(agentsView).findByTestId('agents-mobile-threads-sheet');
    const firstRenameBtn = within(sheet).getAllByTestId('thread-rename')[0]!;
    fireEvent.click(firstRenameBtn);
    const renameInput = within(sheet).getByTestId('thread-rename-input');
    fireEvent.change(renameInput, { target: { value: 'Przegląd źródeł ąćęłńóśźż' } });

    // Back cancels inline thread rename (POPOVER) while keeping Threads drawer open
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(agentsView).queryByTestId('thread-rename-input')).not.toBeInTheDocument();
    expect(within(agentsView).getByTestId('agents-mobile-threads-sheet')).toBeInTheDocument();

    // Inline delete confirmation inside Threads drawer also cancels on Back before closing drawer
    const firstDeleteBtn = within(sheet).getAllByTestId('thread-delete')[0]!;
    fireEvent.click(firstDeleteBtn);
    expect(within(sheet).getByTestId('thread-delete-confirm')).toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(agentsView).queryByTestId('thread-delete-confirm')).not.toBeInTheDocument();
    expect(within(agentsView).getByTestId('agents-mobile-threads-sheet')).toBeInTheDocument();

    // Next Back closes mobile Threads drawer (MODAL) without leaving AgentsView
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(agentsView).queryByTestId('agents-mobile-threads-sheet')).not.toBeInTheDocument();
    expect(screen.getByTestId('agents-view')).toBeInTheDocument();

    // Reopen Threads drawer and jump to Secret Drop / Share & Devices panel ('security' tab)
    fireEvent.click(within(agentsView).getByTestId('agents-mobile-threads-btn'));
    const sheet2 = await within(agentsView).findByTestId('agents-mobile-threads-sheet');
    fireEvent.click(within(sheet2).getByTestId('agents-mobile-tab-security'));
    expect(within(agentsView).getByTestId('acp-secret-devices-panel')).toBeInTheDocument();

    // Back returns from Share/Devices panel back to Chat canvas without leaving AgentsView
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('agents-view')).toBeInTheDocument();
    expect(within(agentsView).queryByTestId('acp-secret-devices-panel')).not.toBeInTheDocument();

    // Open Model Picker popover -> Back closes it without leaving AgentsView
    fireEvent.click(within(agentsView).getByTestId('agents-model-picker-btn'));
    expect(within(agentsView).getByTestId('agents-model-picker')).toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(agentsView).queryByTestId('agents-model-picker')).not.toBeInTheDocument();
    expect(screen.getByTestId('agents-view')).toBeInTheDocument();

    // Next Back with no panels/sub-modes open returns to Journal, then root yields false
    expect(dispatchAndroidBack()).toBe(true);
    await screen.findByTestId('journal-view');
    expect(dispatchAndroidBack()).toBe(false);
  });

  it('AgentsView docks: closes Terminal dock and Changes diff panel in LIFO order before leaving Agents', async () => {
    setViewportSize(1280, 800);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }));
    const agentsView = await screen.findByTestId('agents-view');

    // Open Changes diff panel first, then Terminal dock second
    fireEvent.click(within(agentsView).getByTestId('agents-toggle-diff'));
    expect(within(agentsView).getByTestId('agents-diff-panel')).toBeInTheDocument();

    fireEvent.click(within(agentsView).getByTestId('agents-toggle-terminal'));
    expect(within(agentsView).getByTestId('agents-terminal-dock')).toBeInTheDocument();

    // 1st Back: closes most recently opened Terminal dock (LIFO)
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(agentsView).queryByTestId('agents-terminal-dock')).not.toBeInTheDocument();
    expect(within(agentsView).getByTestId('agents-diff-panel')).toBeInTheDocument();

    // 2nd Back: closes Changes diff panel
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(agentsView).queryByTestId('agents-diff-panel')).not.toBeInTheDocument();
    expect(screen.getByTestId('agents-view')).toBeInTheDocument();

    // 3rd Back: navigates back to Journal
    expect(dispatchAndroidBack()).toBe(true);
    await screen.findByTestId('journal-view');
    expect(dispatchAndroidBack()).toBe(false);
  });

  it('PdfViewer: closes zoom menu, annotation note popover, search bar, and outline/TOC sidebar in LIFO order before yielding Back', async () => {
    function StandalonePdfHarness() {
      useAndroidBackSync();
      const [page, setPage] = useState(1);
      const [zoom, setZoom] = useState<number | 'fit-width'>(100);
      return (
        <PdfViewer
          filePath="Notatki/Wykład — źródła i łąki (ąćęłńóśźż).pdf"
          fileName="Wykład — źródła i łąki (ąćęłńóśźż).pdf"
          pageCount={4}
          page={page}
          onPageChange={setPage}
          zoom={zoom}
          onZoomChange={setZoom}
          outline={[
            { title: 'Rozdział 1: Żółw i gęśl ąćęłńóśźż', level: 0, page: 1, top: 0 },
            { title: 'Rozdział 2: Źródła', level: 0, page: 3, top: 0 },
          ]}
          toolbar="full"
        />
      );
    }

    render(<StandalonePdfHarness />);
    const viewer = await screen.findByTestId('pdf-viewer');

    // On phone viewport, overlay rail starts closed so the page is unobstructed and Back yields false
    expect(within(viewer).queryByTestId('pdf-rail')).not.toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(false);

    // Open Outline/TOC sidebar -> Search bar -> Sticky-note annotation card -> Zoom menu
    fireEvent.click(within(viewer).getByTestId('pdf-sidebar-toggle'));
    const rail = within(viewer).getByTestId('pdf-rail');
    fireEvent.click(within(rail).getByTestId('pdf-rail-tab-outline'));
    expect(within(rail).getByText('Rozdział 1: Żółw i gęśl ąćęłńóśźż')).toBeInTheDocument();

    fireEvent.click(within(viewer).getByTestId('pdf-search-btn'));
    expect(within(viewer).getByTestId('pdf-search-bar')).toBeInTheDocument();

    fireEvent.click(within(viewer).getByTestId('pdf-tool-note'));
    fireEvent.mouseUp(within(viewer).getByTestId('pdf-page-1'), { clientX: 120, clientY: 140 });
    const noteText = within(viewer).getByTestId('pdf-note-text');
    fireEvent.change(noteText, { target: { value: 'Sprawdzić przypis źródeł ąćęłńóśźż' } });
    expect(within(viewer).getByTestId('pdf-note-card')).toBeInTheDocument();

    fireEvent.click(within(viewer).getByTestId('pdf-zoom-menu-btn'));
    // The menu is portalled out of the toolbar (its overflow clipped it), so it is not inside the viewer.
    expect(screen.getByTestId('pdf-zoom-menu')).toBeInTheDocument();
    expect(viewer.querySelector('.pdfv-toolbar')!.contains(screen.getByTestId('pdf-zoom-menu'))).toBe(false);

    // 1st Back: closes Zoom menu (most recent POPOVER)
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.queryByTestId('pdf-zoom-menu')).not.toBeInTheDocument();
    expect(within(viewer).getByTestId('pdf-note-card')).toBeInTheDocument();
    expect(within(viewer).getByTestId('pdf-search-bar')).toBeInTheDocument();
    expect(within(viewer).getByTestId('pdf-rail')).toBeInTheDocument();

    // 2nd Back: closes Sticky-note annotation popover
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(viewer).queryByTestId('pdf-note-card')).not.toBeInTheDocument();
    expect(within(viewer).getByTestId('pdf-search-bar')).toBeInTheDocument();
    expect(within(viewer).getByTestId('pdf-rail')).toBeInTheDocument();

    // 3rd Back: closes Search bar
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(viewer).queryByTestId('pdf-search-bar')).not.toBeInTheDocument();
    expect(within(viewer).getByTestId('pdf-rail')).toBeInTheDocument();

    // 4th Back: closes Outline/TOC sidebar drawer
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(viewer).queryByTestId('pdf-rail')).not.toBeInTheDocument();
    expect(screen.getByTestId('pdf-viewer')).toBeInTheDocument();

    // Text selection popover in 'select' tool mode also closes on Back
    fireEvent.click(within(viewer).getByTestId('pdf-tool-select'));
    vi.spyOn(window, 'getSelection').mockReturnValue({
      toString: () => 'Źródła i łąki ąćęłńóśźż',
      getRangeAt: () => ({
        getClientRects: () => [{ left: 20, top: 40, width: 120, height: 18 }],
      }),
    } as unknown as Selection);
    fireEvent.mouseUp(within(viewer).getByTestId('pdf-page-1'), { clientX: 80, clientY: 50 });
    expect(within(viewer).getByTestId('pdf-selection-popover')).toBeInTheDocument();
    expect(dispatchAndroidBack()).toBe(true);
    expect(within(viewer).queryByTestId('pdf-selection-popover')).not.toBeInTheDocument();

    // Next Back (no panel open): returns false so shell/OS navigation takes over
    expect(dispatchAndroidBack()).toBe(false);
  });

  it('PdfViewer inside full App shell: closes open PDF search bar on first Back, then navigates back to Journal on second Back', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'pdf' }, { recordHistory: false });
    });
    const pdfView = await screen.findByTestId('pdf-view');
    const viewer = await within(pdfView).findByTestId('pdf-viewer');

    fireEvent.click(within(viewer).getByTestId('pdf-search-btn'));
    expect(within(viewer).getByTestId('pdf-search-bar')).toBeInTheDocument();

    // 1st Back closes the open PDF search bar without leaving PdfTabView
    expect(dispatchAndroidBack()).toBe(true);
    expect(screen.getByTestId('pdf-view')).toBeInTheDocument();
    expect(within(viewer).queryByTestId('pdf-search-bar')).not.toBeInTheDocument();

    // 2nd Back (with no PDF panels open) leaves PdfTabView back to Journal
    expect(dispatchAndroidBack()).toBe(true);
    await screen.findByTestId('journal-view');
    expect(dispatchAndroidBack()).toBe(false);
  });
});
