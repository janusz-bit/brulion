import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RichBaseBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { BaseBlockRenderer } from './BasesView';
import { CalendarView } from './CalendarView';
import { computeRelaxedGraphLayout, GraphView } from './GraphView';
import { SearchView } from './SearchView';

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

describe('Wave 4 Mobile Views Polish (Agents, Search, Bases, Calendar, Canvas, Graph, Tasks)', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    delete document.documentElement.dataset.mobileShell;
    delete document.documentElement.dataset.landscapePhone;
    setViewportSize(1280, 800);
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'pl' })));
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    delete document.documentElement.dataset.mobileShell;
    delete document.documentElement.dataset.landscapePhone;
    setViewportSize(1280, 800);
    vi.restoreAllMocks();
  });

  it('AgentsView uses a single-row mobile top bar and puts utility tabs in the drawer', () => {
    setViewportSize(412, 915);
    render(<AgentsView compact />);

    const mobileBar = screen.getByTestId('agents-mobile-bar');
    expect(screen.queryByTestId('agents-tabs-bar')).toBeNull();

    const diffBtn = within(mobileBar).getByTestId('agents-mobile-diff-btn');
    expect(diffBtn).toBeInTheDocument();
    expect(within(mobileBar).getByTestId('agents-mobile-terminal-btn')).toBeInTheDocument();
    expect(within(mobileBar).getByTestId('agents-mobile-threads-btn')).toBeInTheDocument();
    expect(within(mobileBar).getByTestId('agents-mobile-new-thread-btn')).toBeInTheDocument();
    expect(within(mobileBar).queryByTestId('agents-mobile-projects-btn')).toBeNull();

    fireEvent.click(within(mobileBar).getByTestId('agents-mobile-threads-btn'));
    expect(screen.getByTestId('agents-mobile-utility-tabs')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('agents-mobile-threads-close'));

    fireEvent.click(diffBtn);
    expect(screen.getByTestId('agents-diff-panel')).toBeInTheDocument();
  });

  it('SearchView defaults secondary filter/operator chrome collapsed on <600px, toggles open with active count, and stays expanded on >=600px', () => {
    setViewportSize(412, 915);
    const { unmount } = render(<SearchView />);

    expect(screen.getByTestId('search-open-replace-btn')).toBeInTheDocument();
    const toggle = screen.getByTestId('search-mobile-options-toggle');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('search-saved-strip')).toBeNull();
    expect(screen.queryByTestId('search-obsidian-operators')).toBeNull();
    expect(screen.queryByTestId('search-operator-chips')).toBeNull();

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByTestId('search-saved-strip')).toBeInTheDocument();
    expect(screen.getByTestId('search-obsidian-operators')).toBeInTheDocument();
    expect(screen.getByTestId('search-operator-chips')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Aa /i }));
    expect(toggle).toHaveTextContent('(1)');

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('search-obsidian-operators')).toBeNull();
    unmount();

    setViewportSize(1280, 800);
    render(<SearchView />);
    expect(screen.queryByTestId('search-mobile-options-toggle')).toBeNull();
    expect(screen.getByTestId('search-saved-strip')).toBeInTheDocument();
    expect(screen.getByTestId('search-obsidian-operators')).toBeInTheDocument();
    expect(screen.getByTestId('search-operator-chips')).toBeInTheDocument();
  });

  it('BasesView mounts new-row button directly inside base-power-bar', () => {
    const sampleBlock: RichBaseBlock = {
      index: 0,
      startLine: 0,
      title: 'Projekty',
      kind: 'table',
      activeView: 0,
      views: [{ index: 0, name: 'Tabela', kind: 'table' }],
      columns: [
        { id: 'file.name', label: 'Projekt', property: 'file.name', typeName: 'text', editable: false },
        { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
      ],
      rows: [
        {
          path: 'Projekty/Remont.md',
          title: 'Remont',
          cells: [
            { text: 'Remont', pageId: 'Projekty/Remont.md', empty: false, markdown: 'Remont', error: false },
            { text: 'W trakcie', empty: false, markdown: 'W trakcie', error: false },
          ],
        },
      ],
      groups: [],
      total: 1,
      limited: false,
    };

    render(<BaseBlockRenderer block={sampleBlock} />);

    const powerBar = screen.getByTestId('base-power-bar');
    const newRowBtn = within(powerBar).getByTestId('base-new-row-btn');
    expect(newRowBtn.parentElement).toBe(powerBar);
  });

  it('CalendarView places mobile add button inline in calendar-header__nav with zero orphan row', () => {
    document.documentElement.dataset.mobileShell = 'true';
    setViewportSize(412, 915);
    const { unmount } = render(<CalendarView />);

    const calView = screen.getByTestId('calendar-view');
    const navRow = calView.querySelector('.calendar-header__nav') as HTMLElement;
    const toolsRow = calView.querySelector('.calendar-header__tools') as HTMLElement;
    expect(navRow).not.toBeNull();
    expect(toolsRow).not.toBeNull();

    expect(within(navRow).getByTestId('calendar-add-btn')).toBeInTheDocument();
    expect(within(toolsRow).queryByTestId('calendar-add-btn')).toBeNull();
    unmount();

    delete document.documentElement.dataset.mobileShell;
    setViewportSize(1280, 800);
    render(<CalendarView />);
    const desktopCal = screen.getByTestId('calendar-view');
    const desktopTools = desktopCal.querySelector('.calendar-header__tools') as HTMLElement;
    expect(within(desktopTools).getByTestId('calendar-add-btn')).toBeInTheDocument();
  });

  it('GraphView relaxes node repulsion cleanly without label-to-circle collisions', async () => {
    const ringNodes = [
      { id: 'n1', title: 'Żółw', x: 220, y: 60 },
      { id: 'n2', title: 'Hiszpański', x: 320, y: 120 },
      { id: 'n3', title: '2026-12-13', x: 320, y: 220 },
      { id: 'n4', title: 'Remont domu', x: 220, y: 260 },
      { id: 'n5', title: 'Projekt', x: 120, y: 220 },
      { id: 'n6', title: 'Notatki', x: 120, y: 120 },
    ];
    const edges = [
      { source: 'n1', target: 'n4' },
      { source: 'n2', target: 'n4' },
      { source: 'n3', target: 'n4' },
      { source: 'n5', target: 'n4' },
      { source: 'n5', target: 'n6' },
    ];

    const layout = computeRelaxedGraphLayout(ringNodes, edges);
    const hiszpanski = layout.get('n2')!;
    const remont = layout.get('n4')!;

    expect(Math.hypot(remont.x - 220, remont.y - 160)).toBeLessThan(85);
    const labelCenterY = hiszpanski.y + 21;
    const labelToRemontDist = Math.hypot(hiszpanski.x - remont.x, labelCenterY - remont.y);
    expect(labelToRemontDist).toBeGreaterThan(24);

    const ids = ringNodes.map((n) => n.id);
    for (let i = 0; i < ids.length; i += 1) {
      for (let j = i + 1; j < ids.length; j += 1) {
        const a = layout.get(ids[i]!)!;
        const b = layout.get(ids[j]!)!;
        expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThan(50);
      }
    }

    await act(async () => {
      useAppStore.setState({
        graph: {
          nodes: ringNodes.map((n) => ({ ...n, connections: 1, isToday: n.id === 'n3' })),
          edges,
        },
      });
    });

    render(<GraphView />);
    expect(screen.getByTestId('graph-view')).toHaveClass('graph-view');
  });
});
