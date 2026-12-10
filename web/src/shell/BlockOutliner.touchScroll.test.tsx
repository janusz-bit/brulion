import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setViewport(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function makePointerEvent(
  type: string,
  options: {
    pointerType?: 'mouse' | 'touch' | 'pen';
    pointerId?: number;
    button?: number;
    buttons?: number;
    clientX?: number;
    clientY?: number;
    bubbles?: boolean;
  } = {},
): MouseEvent {
  const {
    pointerType = 'mouse',
    pointerId = 1,
    button = 0,
    buttons = 1,
    clientX = 0,
    clientY = 0,
    bubbles = true,
  } = options;
  const ev = new MouseEvent(type, {
    bubbles,
    cancelable: true,
    button,
    buttons,
    clientX,
    clientY,
  });
  Object.defineProperty(ev, 'pointerType', { value: pointerType });
  Object.defineProperty(ev, 'pointerId', { value: pointerId });
  return ev;
}

async function openPhoneJournal() {
  setViewport(390);
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  const journalView = await screen.findByTestId('journal-view');
  return { client, journalView };
}

async function openDesktopNocny2Page() {
  setViewport(1280);
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
  );
  const pageView = await screen.findByTestId('page-view');
  return { client, pageView };
}

describe('BlockOutliner touch scrolling vs block selection', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('never selects blocks when scrolling with touch or pen across rows, including after pointercancel', async () => {
    const { journalView } = await openPhoneJournal();
    const row1 = journalView.querySelector<HTMLElement>('[data-block-id="j-today-1"]')!;
    const row2 = journalView.querySelector<HTMLElement>('[data-block-id="j-today-1a"]')!;
    const row4 = journalView.querySelector<HTMLElement>('[data-block-id="j-today-3"]')!;
    expect(row1).not.toBeNull();
    expect(row2).not.toBeNull();
    expect(row4).not.toBeNull();

    // First finger scroll: starts on row 1, crosses into row 2, browser cancels pointer for scroll.
    fireEvent(row1, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 1 }));
    fireEvent(row2, makePointerEvent('pointerover', { pointerType: 'touch', pointerId: 1 }));
    fireEvent(window, makePointerEvent('pointercancel', { pointerType: 'touch', pointerId: 1, buttons: 0 }));

    expect(journalView.querySelectorAll('.block-row--selected')).toHaveLength(0);
    expect(screen.queryByTestId('block-bulk-bar')).toBeNull();

    // Second touch gesture on a later block (pointerover fires before pointerdown on touch browsers).
    fireEvent(row4, makePointerEvent('pointerover', { pointerType: 'touch', pointerId: 2 }));
    fireEvent(row4, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 2 }));
    fireEvent(row1, makePointerEvent('pointerover', { pointerType: 'touch', pointerId: 2 }));
    fireEvent(window, makePointerEvent('pointercancel', { pointerType: 'touch', pointerId: 2, buttons: 0 }));

    expect(journalView.querySelectorAll('.block-row--selected')).toHaveLength(0);
    expect(screen.queryByTestId('block-bulk-bar')).toBeNull();

    // Pen / stylus scroll across blocks also stays free of accidental band selection.
    fireEvent(row1, makePointerEvent('pointerdown', { pointerType: 'pen', pointerId: 3 }));
    fireEvent(row4, makePointerEvent('pointerover', { pointerType: 'pen', pointerId: 3 }));
    fireEvent(window, makePointerEvent('pointercancel', { pointerType: 'pen', pointerId: 3, buttons: 0 }));

    expect(journalView.querySelectorAll('.block-row--selected')).toHaveLength(0);
    expect(screen.queryByTestId('block-bulk-bar')).toBeNull();
  });

  it('cancels touch bullet long-press on pointercancel, scroll, or finger movement without entering selection mode', async () => {
    const { journalView } = await openPhoneJournal();
    vi.useFakeTimers();

    const bullet = within(journalView).getByTestId('block-handle-j-today-1');

    // Case A: browser fires pointercancel when taking over vertical scroll.
    fireEvent(
      bullet,
      makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 10, clientX: 48, clientY: 200 }),
    );
    fireEvent(
      window,
      makePointerEvent('pointercancel', { pointerType: 'touch', pointerId: 10, buttons: 0 }),
    );
    act(() => {
      vi.advanceTimersByTime(600);
    });
    expect(journalView.querySelector('.block-row--lifted')).toBeNull();
    fireEvent(
      window,
      makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 11, buttons: 0 }),
    );
    expect(journalView.querySelector('.block-outliner--selection-mode')).toBeNull();
    expect(screen.queryByTestId('block-bulk-bar')).toBeNull();

    // Case B: scroll container scrolls while finger is down on bullet.
    fireEvent(
      bullet,
      makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 12, clientX: 48, clientY: 200 }),
    );
    const scroller = document.querySelector<HTMLElement>('.shell-main') ?? journalView;
    fireEvent.scroll(scroller);
    act(() => {
      vi.advanceTimersByTime(600);
    });
    expect(journalView.querySelector('.block-row--lifted')).toBeNull();
    fireEvent(
      window,
      makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 12, buttons: 0 }),
    );
    expect(journalView.querySelector('.block-outliner--selection-mode')).toBeNull();

    // Case C: finger travels past touch slop (> 8px) before long-press completes.
    fireEvent(
      bullet,
      makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 13, clientX: 48, clientY: 200 }),
    );
    fireEvent(
      window,
      makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 13, clientX: 48, clientY: 215 }),
    );
    act(() => {
      vi.advanceTimersByTime(600);
    });
    expect(journalView.querySelector('.block-row--lifted')).toBeNull();
    fireEvent(
      window,
      makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 13, buttons: 0 }),
    );
    expect(journalView.querySelector('.block-outliner--selection-mode')).toBeNull();
  });

  it('requires a deliberate 500ms stationary touch hold on a bullet to enter mobile selection mode without zooming', async () => {
    const { journalView } = await openPhoneJournal();
    vi.useFakeTimers();

    const bullet = within(journalView).getByTestId('block-handle-j-today-1');
    fireEvent(
      bullet,
      makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 20, clientX: 48, clientY: 200 }),
    );

    // 350ms is no longer enough to lift a block by accident.
    act(() => {
      vi.advanceTimersByTime(350);
    });
    expect(journalView.querySelector('.block-row--lifted')).toBeNull();

    // Holding to 500ms lifts the block intentionally.
    act(() => {
      vi.advanceTimersByTime(160);
    });
    expect(journalView.querySelector('[data-block-id="j-today-1"]')).toHaveClass('block-row--lifted');

    // Releasing enters mobile selection mode and suppresses any trailing click on the handle/checkbox.
    fireEvent(
      window,
      makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 20, buttons: 0 }),
    );
    fireEvent.click(within(journalView).getByTestId('block-select-j-today-1'));
    expect(journalView.querySelector('.block-outliner--selection-mode')).not.toBeNull();
    expect(journalView.querySelector('[data-block-id="j-today-1"]')).toHaveClass('block-row--selected');
    expect(screen.getByTestId('block-bulk-bar')).toBeInTheDocument();
    expect(journalView.querySelector('[data-testid="zoom-breadcrumbs"]')).toBeNull();

    // Touch scrolling while in mobile selection mode keeps the selection intact (no jump).
    const row3 = journalView.querySelector<HTMLElement>('[data-block-id="j-today-3"]')!;
    fireEvent(row3, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 21 }));
    fireEvent(row3, makePointerEvent('pointerover', { pointerType: 'touch', pointerId: 21 }));
    fireEvent(window, makePointerEvent('pointercancel', { pointerType: 'touch', pointerId: 21, buttons: 0 }));
    expect(journalView.querySelectorAll('.block-row--selected')).toHaveLength(1);
  });

  it('preserves desktop mouse drag range selection across Polish text and clears stale state on pointercancel, blur, or released button', async () => {
    const { pageView } = await openDesktopNocny2Page();
    const row2 = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-2"]')!;
    const row4 = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-4"]')!;
    expect(pageView.textContent).toContain('Prawdziwa czerń');

    // Mouse drag across rows with primary button held selects the range.
    fireEvent(row2, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 1, buttons: 1 }));
    fireEvent(row4, makePointerEvent('pointerover', { pointerType: 'mouse', pointerId: 1, buttons: 1 }));
    expect(pageView.querySelectorAll('.block-row--selected')).toHaveLength(3);
    expect(screen.getByTestId('block-bulk-bar')).toBeInTheDocument();

    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 1, buttons: 0 }));
    fireEvent.click(screen.getByTestId('block-bulk-clear'));
    expect(pageView.querySelectorAll('.block-row--selected')).toHaveLength(0);

    // If mouse button was released outside the window (no pointerup), buttons === 0 prevents stale selection.
    fireEvent(row2, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 2, buttons: 1 }));
    fireEvent(row4, makePointerEvent('pointerover', { pointerType: 'mouse', pointerId: 2, buttons: 0 }));
    expect(pageView.querySelectorAll('.block-row--selected')).toHaveLength(0);

    // pointercancel also clears the band anchor.
    fireEvent(row2, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 3, buttons: 1 }));
    fireEvent(window, makePointerEvent('pointercancel', { pointerType: 'mouse', pointerId: 3, buttons: 0 }));
    fireEvent(row4, makePointerEvent('pointerover', { pointerType: 'mouse', pointerId: 3, buttons: 1 }));
    expect(pageView.querySelectorAll('.block-row--selected')).toHaveLength(0);

    // window blur also clears the band anchor.
    fireEvent(row2, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 4, buttons: 1 }));
    fireEvent.blur(window);
    fireEvent(row4, makePointerEvent('pointerover', { pointerType: 'mouse', pointerId: 4, buttons: 1 }));
    expect(pageView.querySelectorAll('.block-row--selected')).toHaveLength(0);
  });
});
