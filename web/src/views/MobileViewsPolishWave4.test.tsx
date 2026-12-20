import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RichBaseBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { BaseBlockRenderer } from './BasesView';
import { CalendarView } from './CalendarView';
import { computeRelaxedGraphLayout, GraphView } from './GraphView';
import { SearchView } from './SearchView';
import { readStylesheet } from '@/test/stylesheets';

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

function readStyle(name: string): string {
  return readStylesheet(name);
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

  it('AgentsView uses a single-row mobile top bar (no stacked tabs bar), puts utility tabs in the drawer, and defines ACP bottom clearance', () => {
    setViewportSize(412, 915);
    render(<AgentsView compact />);

    const mobileBar = screen.getByTestId('agents-mobile-bar');
    expect(screen.queryByTestId('agents-tabs-bar')).toBeNull();

    // Changes, Terminal, and new thread buttons live cleanly inside the single-row agents-mobile-bar beside Threads
    const diffBtn = within(mobileBar).getByTestId('agents-mobile-diff-btn');
    expect(diffBtn).toBeInTheDocument();
    expect(within(mobileBar).getByTestId('agents-mobile-terminal-btn')).toBeInTheDocument();
    expect(within(mobileBar).getByTestId('agents-mobile-threads-btn')).toBeInTheDocument();
    expect(within(mobileBar).getByTestId('agents-mobile-new-thread-btn')).toBeInTheDocument();
    expect(within(mobileBar).queryByTestId('agents-mobile-projects-btn')).toBeNull();

    // Opening the threads drawer exposes the utility tabs cleanly without crowding the chat canvas
    fireEvent.click(within(mobileBar).getByTestId('agents-mobile-threads-btn'));
    expect(screen.getByTestId('agents-mobile-utility-tabs')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('agents-mobile-threads-close'));

    // Tapping Changes button opens the unified right dock inline (no separate code detour screen)
    fireEvent.click(diffBtn);
    expect(screen.getByTestId('agents-diff-panel')).toBeInTheDocument();

    // CSS defines mobile layout under @media (max-width: 640px), drawer utility tabs, and safe-area clearance (no dead 104px pill gap)
    const agentsCss = readStyle('agents-unified.css');
    expect(agentsCss).toMatch(/@media \(max-width: 640px\)/);
    expect(agentsCss).toMatch(/\.t3-mobile-utility-tabs[\s\S]*?display:\s*grid/);
    expect(agentsCss).toMatch(/grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)/);
    expect(agentsCss).toMatch(/\.agents-acp-panel[\s\S]*?max\(18px,\s*env\(safe-area-inset-bottom,\s*0px\)/);
  });

  it('SearchView defaults secondary filter/operator chrome collapsed on <600px, toggles open with active count, and stays expanded on >=600px', () => {
    // 1. Mobile (<600px): collapsed by default
    setViewportSize(412, 915);
    const { unmount } = render(<SearchView />);

    expect(screen.getByTestId('search-open-replace-btn')).toBeInTheDocument();
    const toggle = screen.getByTestId('search-mobile-options-toggle');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('search-saved-strip')).toBeNull();
    expect(screen.queryByTestId('search-obsidian-operators')).toBeNull();
    expect(screen.queryByTestId('search-operator-chips')).toBeNull();

    // Expand secondary search controls on click
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByTestId('search-saved-strip')).toBeInTheDocument();
    expect(screen.getByTestId('search-obsidian-operators')).toBeInTheDocument();
    expect(screen.getByTestId('search-operator-chips')).toBeInTheDocument();

    // Enabling an option shows active count on the toggle chip
    fireEvent.click(screen.getByRole('button', { name: /Aa /i }));
    expect(toggle).toHaveTextContent('(1)');

    // Collapse back cleanly
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('search-obsidian-operators')).toBeNull();
    unmount();

    // 2. Desktop (>=600px): ALL secondary controls remain expanded by default
    setViewportSize(1280, 800);
    render(<SearchView />);
    expect(screen.queryByTestId('search-mobile-options-toggle')).toBeNull();
    expect(screen.getByTestId('search-saved-strip')).toBeInTheDocument();
    expect(screen.getByTestId('search-obsidian-operators')).toBeInTheDocument();
    expect(screen.getByTestId('search-operator-chips')).toBeInTheDocument();

    // Verify mobile inline replace & tasks bottom clearance CSS in nocny2-clean.css
    const nocnyCss = readStyle('nocny2-clean.css');
    expect(nocnyCss).toMatch(/@media \(max-width: 600px\)/);
    expect(nocnyCss).toMatch(/\.search-bar__controls[\s\S]*?flex-direction:\s*row/);
    expect(nocnyCss).toMatch(/\.search-bar__replace-btn[\s\S]*?width:\s*auto/);
    expect(nocnyCss).toMatch(/calc\(108px \+ env\(safe-area-inset-bottom, 0px\)\)/);
    expect(nocnyCss).toMatch(/mask-image:\s*linear-gradient\(to right,\s*var\(--brulion-fg\)/);
  });

  it('BasesView structures power bar for symmetrical 2-row mobile grid and hides mobile subtitle', () => {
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
    // Direct child of bv-power-bar so Row 1 holds Search + "+ Nowy" and Row 2 holds 50/50 Sort + Group
    expect(newRowBtn.parentElement).toBe(powerBar);

    const richCss = readStyle('rich-blocks-views.css');
    expect(richCss).toMatch(/\.bases-view \.view-subtitle\s*\{\s*display:\s*none;/);
    expect(richCss).toMatch(
      /\.base-card \.bv-power-bar\s*\{[^}]*display:\s*grid;[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)\s*auto;/s,
    );
    expect(richCss).toMatch(
      /\.base-card \.bv-power-bar__controls\s*\{[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\);/s,
    );
  });

  it('CalendarView places mobile add button inline in calendar-header__nav with zero orphan row', () => {
    // Mobile shell
    document.documentElement.dataset.mobileShell = 'true';
    setViewportSize(412, 915);
    const { unmount } = render(<CalendarView />);

    const calView = screen.getByTestId('calendar-view');
    const navRow = calView.querySelector('.calendar-header__nav') as HTMLElement;
    const toolsRow = calView.querySelector('.calendar-header__tools') as HTMLElement;
    expect(navRow).not.toBeNull();
    expect(toolsRow).not.toBeNull();

    // '+' button lives inline inside .calendar-header__nav on mobile, not alone inside .calendar-header__tools
    expect(within(navRow).getByTestId('calendar-add-btn')).toBeInTheDocument();
    expect(within(toolsRow).queryByTestId('calendar-add-btn')).toBeNull();
    unmount();

    // Desktop shell keeps add button inside .calendar-header__tools
    delete document.documentElement.dataset.mobileShell;
    setViewportSize(1280, 800);
    render(<CalendarView />);
    const desktopCal = screen.getByTestId('calendar-view');
    const desktopTools = desktopCal.querySelector('.calendar-header__tools') as HTMLElement;
    expect(within(desktopTools).getByTestId('calendar-add-btn')).toBeInTheDocument();
  });

  it('GraphView relaxes node repulsion cleanly without label-to-circle collisions and styles mobile Canvas/Graph viewport heights', async () => {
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

    // Hub stays relaxed near center
    expect(Math.hypot(remont.x - 220, remont.y - 160)).toBeLessThan(85);
    // Hiszpański label sits ~21px below its node center: verify clear distance from Remont domu circle
    const labelCenterY = hiszpanski.y + 21;
    const labelToRemontDist = Math.hypot(hiszpanski.x - remont.x, labelCenterY - remont.y);
    expect(labelToRemontDist).toBeGreaterThan(24);

    // Every pair of nodes maintains clean separation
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

    const richCss = readStyle('rich-blocks-views.css');
    expect(richCss).toMatch(/\.canvas-view \.view-subtitle\s*\{\s*display:\s*none;/);
    expect(richCss).toMatch(/\.canvas-view[\s\S]*?calc\(96px \+ env\(safe-area-inset-bottom, 0px\)\)/);
    expect(richCss).toMatch(/\.graph-view \.view-subtitle[\s\S]*?display:\s*none;/);
    // The phone's canvas fills what is left above the floating pill (GraphView.config.test.tsx).
    expect(richCss).toMatch(/\.graph-view \.graph-canvas-wrap \{[^}]*min-height:\s*300px;/);
  });

  it('SettingsView mobile CSS grids .ai-provider-seg .b-segmented (not the outer .ai-provider-seg wrapper) at <= 560px', () => {
    const settingsCss = readStyle('views/SettingsView.css');
    const mobileBlockMatch = settingsCss.match(/@media\s*\(max-width:\s*560px\)\s*\{([\s\S]*?)\n\}/);
    expect(mobileBlockMatch).not.toBeNull();
    const mobileBlock = mobileBlockMatch![1]!;

    // Must NOT put grid directly on .ai-provider-seg (which crushes the sole .b-segmented child to 50% width)
    expect(mobileBlock).not.toMatch(/\.ai-provider-seg\s*\{/);
    expect(mobileBlock).toMatch(
      /\.ai-provider-seg\s+\.b-segmented\s*\{[^}]*display:\s*grid;[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\);/s,
    );
    expect(mobileBlock).toMatch(/\.ai-provider-seg\s+\.b-segmented\s*\{[^}]*width:\s*100%;/s);
    expect(mobileBlock).toMatch(/\.ai-provider-seg\s+\.b-segmented__item\s*\{[^}]*min-width:\s*0;/s);
  });
});
