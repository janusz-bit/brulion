import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { InteractiveTableBlock } from '@/shell/InteractiveTableBlock';
import { executeIpcUiRequest } from '@/shell/ipcDomBridge';
import { resetQaCoverage } from '@/shell/qaCoverage';
import type { RichTableBlock } from '@/rpc';

interface PopupHealthEntry {
  objectName: string;
  role: string;
  placement: string | null;
  rect: { left: number; top: number; right: number; bottom: number; width: number; height: number };
  clippedEdges: string[];
  obscuredItems: string[];
}

interface LayoutHealthResult {
  scrollWidth: number;
  clientWidth: number;
  overflow: boolean;
  renderError: string | null;
  bodyLength: number;
  popups: PopupHealthEntry[];
  clippedPopups: PopupHealthEntry[];
}

function mockViewport(width: number, height: number) {
  Object.defineProperty(window, 'innerWidth', { value: width, configurable: true });
  Object.defineProperty(window, 'innerHeight', { value: height, configurable: true });
  Object.defineProperty(document.documentElement, 'clientWidth', { value: width, configurable: true });
  Object.defineProperty(document.documentElement, 'clientHeight', { value: height, configurable: true });
  Object.defineProperty(document.documentElement, 'scrollWidth', { value: width, configurable: true });
  setRect(document.documentElement, 0, 0, width, height);
  setRect(document.body, 0, 0, width, height);
}

function setRect(el: Element, left: number, top: number, width: number, height: number) {
  vi.spyOn(el, 'getBoundingClientRect').mockReturnValue({
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
    x: left,
    y: top,
    toJSON: () => ({}),
  } as DOMRect);
}

describe('ipcDomBridge layoutHealth popup & hover-toolbar diagnostics', () => {
  beforeEach(() => {
    resetQaCoverage();
    mockViewport(1200, 800);
  });

  afterEach(() => {
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it('reports clean open menus inside viewport with zero clippedPopups and records qaCoverage.menus', async () => {
    document.body.innerHTML = `
      <div role="menu" data-testid="block-menu" data-placement="above" aria-label="Akcje bloku ąćęłńóśźż">
        <button type="button" role="menuitem" data-testid="block-menu-copy">Kopiuj żółć</button>
        <button type="button" role="menuitem" data-testid="block-menu-delete">Usuń</button>
      </div>
    `;
    const menu = document.querySelector('[data-testid="block-menu"]')!;
    const copyBtn = document.querySelector('[data-testid="block-menu-copy"]')!;
    const delBtn = document.querySelector('[data-testid="block-menu-delete"]')!;
    setRect(menu, 120, 200, 220, 140);
    setRect(copyBtn, 128, 210, 204, 32);
    setRect(delBtn, 128, 250, 204, 32);
    document.elementFromPoint = vi.fn((_x: number, y: number) =>
      y < 245 ? copyBtn : delBtn,
    );

    const reply = await executeIpcUiRequest({ reqId: 1, method: 'uiState', params: {} });
    expect(reply.ok).toBe(true);
    const result = reply.result as {
      layoutHealth: LayoutHealthResult;
      qaCoverage: { menus: string[] };
    };
    expect(result.layoutHealth.popups).toHaveLength(1);
    expect(result.layoutHealth.popups[0]).toMatchObject({
      objectName: 'block-menu',
      role: 'menu',
      placement: 'above',
      clippedEdges: [],
      obscuredItems: [],
    });
    expect(result.layoutHealth.clippedPopups).toEqual([]);
    expect(result.qaCoverage.menus).toContain('block-context-menu');
  });

  it('detects viewport right/bottom clipping and obscured menu items in layoutHealth.clippedPopups', async () => {
    document.body.innerHTML = `
      <div data-testid="covering-veil"></div>
      <div role="menu" data-testid="page-desktop-more-menu" aria-label="Więcej akcji">
        <button type="button" role="menuitem" data-testid="page-insert-image-btn">Wstaw obraz</button>
      </div>
    `;
    const veil = document.querySelector('[data-testid="covering-veil"]')!;
    const menu = document.querySelector('[data-testid="page-desktop-more-menu"]')!;
    const item = document.querySelector('[data-testid="page-insert-image-btn"]')!;
    setRect(menu, 1060, 680, 220, 180);
    setRect(item, 1070, 700, 100, 32);
    // Covering veil intercepts clicks over the menuitem -> obscured!
    document.elementFromPoint = vi.fn(() => veil);

    const reply = await executeIpcUiRequest({ reqId: 2, method: 'uiState', params: {} });
    expect(reply.ok).toBe(true);
    const result = reply.result as { layoutHealth: LayoutHealthResult };
    expect(result.layoutHealth.clippedPopups).toHaveLength(1);
    expect(result.layoutHealth.clippedPopups[0]?.objectName).toBe('page-desktop-more-menu');
    expect(result.layoutHealth.clippedPopups[0]?.clippedEdges).toEqual(['right', 'bottom']);
    expect(result.layoutHealth.clippedPopups[0]?.obscuredItems).toEqual(['page-insert-image-btn']);
  });

  it('leaves a static data-placement="inline" gallery preview out of clippedPopups, but still flags a real clipped menu', async () => {
    document.body.innerHTML = `
      <div role="menu" data-testid="gallery-menu-preview" data-placement="inline" aria-label="Podgląd menu żółć">
        <button type="button" role="menuitem" data-testid="gallery-menu-item">Pozycja</button>
      </div>
      <span role="tooltip" class="b-tooltip b-tooltip--inline" data-testid="gallery-tooltip-preview">Podpowiedź żółć</span>
      <div role="menu" data-testid="real-menu" data-placement="below" aria-label="Prawdziwe menu">
        <button type="button" role="menuitem" data-testid="real-menu-item">Pozycja</button>
      </div>
    `;
    const preview = document.querySelector('[data-testid="gallery-menu-preview"]')!;
    const previewItem = document.querySelector('[data-testid="gallery-menu-item"]')!;
    const real = document.querySelector('[data-testid="real-menu"]')!;
    const realItem = document.querySelector('[data-testid="real-menu-item"]')!;
    setRect(preview, 300, 700, 400, 400); // hangs off the window like a preview in a scrolled gallery
    setRect(previewItem, 308, 710, 384, 32);
    setRect(document.querySelector('[data-testid="gallery-tooltip-preview"]')!, 1100, 790, 200, 24);
    setRect(real, 300, 700, 400, 400);
    setRect(realItem, 308, 710, 384, 32);
    document.elementFromPoint = vi.fn(() => previewItem);

    const reply = await executeIpcUiRequest({ reqId: 7, method: 'uiState', params: {} });
    const result = reply.result as { layoutHealth: LayoutHealthResult };
    expect(result.layoutHealth.popups.map((p) => p.objectName)).toEqual(['real-menu']);
    expect(result.layoutHealth.clippedPopups.map((p) => p.objectName)).toEqual(['real-menu']);
  });

  it('tracks open image-embed toolbar (.met-img[data-bar-open="true"] .met-img__bar) in layoutHealth.popups', async () => {
    document.body.innerHTML = `
      <figure class="met-img" data-testid="image-embed-0" data-bar-open="true">
        <div class="met-img__bar" role="toolbar" data-testid="image-toolbar-0" aria-label="Akcje obrazu">
          <button type="button" data-testid="image-frame-toggle-0">Ramka</button>
        </div>
      </figure>
    `;
    const bar = document.querySelector('[data-testid="image-toolbar-0"]')!;
    const btn = document.querySelector('[data-testid="image-frame-toggle-0"]')!;
    setRect(bar, 400, 180, 140, 32);
    setRect(btn, 404, 184, 24, 24);
    document.elementFromPoint = vi.fn(() => btn);

    const reply = await executeIpcUiRequest({ reqId: 3, method: 'uiState', params: {} });
    expect(reply.ok).toBe(true);
    const result = reply.result as {
      layoutHealth: LayoutHealthResult;
      qaCoverage: { menus: string[] };
    };
    expect(result.layoutHealth.popups.some((p) => p.objectName === 'image-toolbar-0')).toBe(true);
    expect(result.layoutHealth.clippedPopups).toEqual([]);
    expect(result.qaCoverage.menus).toContain('image-embed-toolbar');
  });
});

describe('InteractiveTableBlock: column sort/filter popover Escape dismissal', () => {
  it('closes itable-sort-filter-popover on Escape and records table-column-popover coverage', async () => {
    const { getQaCoverageSnapshot } = await import('@/shell/qaCoverage');
    resetQaCoverage();

    const table: RichTableBlock = {
      index: 0,
      startLine: 1,
      hasFormulas: false,
      headers: ['Kolumna', 'Wartość'],
      alignments: ['left', 'left'],
      rows: [['Zażółć', '123']],
      evaluatedCells: [
        [
          { value: 'Zażółć', isFormula: false },
          { value: '123', isFormula: false },
        ],
      ],
    };

    render(<InteractiveTableBlock table={table} pageId="Projekty/QA.md" />);
    fireEvent.click(screen.getByTestId('itable-col-menu-0'));
    expect(screen.getByTestId('itable-sort-filter-popover')).toBeInTheDocument();
    expect(getQaCoverageSnapshot().menus).toContain('table-column-popover');

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('itable-sort-filter-popover')).not.toBeInTheDocument();
  });
});
