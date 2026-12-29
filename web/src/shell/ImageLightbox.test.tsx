import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { LockScreenOverlay } from '@/shell/LockScreenOverlay';
import {
  clampLightboxView,
  collectLightboxGallery,
  ImageLightbox,
  LIGHTBOX_MAX_ZOOM,
  LIGHTBOX_MIN_ZOOM,
  zoomLightboxViewAt,
  type LightboxImageItem,
} from '@/shell/OfmBlocks';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';

// The shared fullscreen image viewer: its zoom (buttons, keys, wheel, double click, double tap,
// pinch), its bounded pan, its gallery, and the views that open it.

const PHOTOS: LightboxImageItem[] = [
  { src: 'https://example.org/zolw.png', alt: 'Żółw na łące' },
  { src: 'https://example.org/gesi.png', alt: 'Gęsi' },
  { src: 'https://example.org/mapa.png', alt: 'Mapa źródeł' },
];

// A stage of 800 × 600 whose top-left corner is at (0, 50) — the toolbar is above it — so its
// centre is at (400, 350); the picture fitted in it is 760 × 560.
const STAGE = { left: 0, top: 50, width: 800, height: 600 };
const CENTRE = { x: 400, y: 350 };
const FITTED = { width: 760, height: 560 };

/** The picture on the stage (one without a description has no `img` role to find it by). */
function picture(): HTMLImageElement {
  const img = screen.getByTestId('ofm-lightbox-stage').querySelector('img');
  if (!img) throw new Error('no picture on the stage');
  return img;
}

/** jsdom lays nothing out: gives the stage and the picture the sizes a browser would. */
function layOut(fitted = FITTED) {
  const stage = screen.getByTestId('ofm-lightbox-stage');
  const img = picture();
  stage.getBoundingClientRect = () =>
    ({
      ...STAGE,
      x: STAGE.left,
      y: STAGE.top,
      right: STAGE.left + STAGE.width,
      bottom: STAGE.top + STAGE.height,
      toJSON: () => ({}),
    }) as DOMRect;
  Object.defineProperty(img, 'offsetWidth', { configurable: true, value: fitted.width });
  Object.defineProperty(img, 'offsetHeight', { configurable: true, value: fitted.height });
  return { stage, img };
}

function openLightbox(images: LightboxImageItem[] = [PHOTOS[0]!], initialIndex = 0, fitted = FITTED) {
  const onClose = vi.fn();
  render(<ImageLightbox images={images} initialIndex={initialIndex} onClose={onClose} />);
  const dialog = screen.getByTestId('ofm-image-lightbox');
  return { onClose, dialog, ...layOut(fitted) };
}

/** The picture's zoom and offset, read back from its transform. */
function viewOf(img: HTMLElement = picture()) {
  const found = /translate3d\((-?[\d.]+)px, (-?[\d.]+)px, 0(?:px)?\) scale\(([\d.]+)\)/.exec(
    img.style.transform,
  );
  if (!found) throw new Error(`no pan/zoom transform: "${img.style.transform}"`);
  return { x: Number(found[1]), y: Number(found[2]), zoom: Number(found[3]) };
}

const readout = () => screen.getByTestId('ofm-lightbox-zoom-value');

type PointerInit = {
  pointerId?: number;
  pointerType?: string;
  button?: number;
  clientX: number;
  clientY: number;
};

const POINTER_EVENTS = {
  pointerDown: 'pointerdown',
  pointerMove: 'pointermove',
  pointerUp: 'pointerup',
  pointerCancel: 'pointercancel',
} as const;

/** A pointer event as a browser sends it (this jsdom has no `PointerEvent` of its own). */
function pointer(
  type: keyof typeof POINTER_EVENTS,
  target: Element,
  { pointerId = 1, pointerType = 'mouse', button = 0, clientX, clientY }: PointerInit,
) {
  const event = new MouseEvent(POINTER_EVENTS[type], {
    bubbles: true,
    cancelable: true,
    clientX,
    clientY,
    button,
    buttons: type === 'pointerUp' || type === 'pointerCancel' ? 0 : 1,
  });
  Object.defineProperty(event, 'pointerId', { value: pointerId });
  Object.defineProperty(event, 'pointerType', { value: pointerType });
  fireEvent(target, event);
}

/** A press, a move and a release of one pointer, with the click a mouse sends after them. */
function drag(
  target: Element,
  from: { x: number; y: number },
  to: { x: number; y: number },
  pointerType = 'mouse',
) {
  pointer('pointerDown', target, { pointerType, clientX: from.x, clientY: from.y });
  pointer('pointerMove', target, { pointerType, clientX: to.x, clientY: to.y });
  pointer('pointerUp', target, { pointerType, clientX: to.x, clientY: to.y });
  if (pointerType === 'mouse') fireEvent.click(target, { clientX: to.x, clientY: to.y });
}

function tap(target: Element, at: { x: number; y: number }, pointerId = 1) {
  pointer('pointerDown', target, { pointerId, pointerType: 'touch', clientX: at.x, clientY: at.y });
  pointer('pointerUp', target, { pointerId, pointerType: 'touch', clientX: at.x, clientY: at.y });
  fireEvent.click(target, { clientX: at.x, clientY: at.y });
}

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

beforeEach(() => {
  useAppStore.setState({ language: 'pl' });
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('the lightbox geometry', () => {
  const bounds = { stageW: 800, stageH: 600, imageW: 760, imageH: 560 };

  it('centres a picture that is not zoomed in and bounds the offset by its overflow', () => {
    expect(clampLightboxView({ zoom: 1, x: 120, y: -40 }, bounds)).toEqual({ zoom: 1, x: 0, y: 0 });
    expect(clampLightboxView({ zoom: 0.75, x: 120, y: -40 }, bounds)).toEqual({
      zoom: 0.75,
      x: 0,
      y: 0,
    });
    // Also for sizes read too early (a picture not fitted yet): at fit nothing is off-centre.
    const unfitted = { stageW: 800, stageH: 600, imageW: 1600, imageH: 1000 };
    expect(clampLightboxView({ zoom: 1, x: 120, y: -40 }, unfitted)).toEqual({ zoom: 1, x: 0, y: 0 });
    // At 2×: 1520 × 1120 over 800 × 600 leaves (1520 − 800) / 2 = 360 and (1120 − 600) / 2 = 260.
    expect(clampLightboxView({ zoom: 2, x: 9999, y: -9999 }, bounds)).toEqual({
      zoom: 2,
      x: 360,
      y: -260,
    });
    expect(clampLightboxView({ zoom: 2, x: -100, y: 50 }, bounds)).toEqual({
      zoom: 2,
      x: -100,
      y: 50,
    });
  });

  it('lets no axis move on which the zoomed picture still fits the stage', () => {
    // A tall picture at 2×: 400 wide stays inside 800, 1120 high overflows by 260 each way.
    const tall = { stageW: 800, stageH: 600, imageW: 200, imageH: 560 };
    expect(clampLightboxView({ zoom: 2, x: 300, y: 300 }, tall)).toEqual({ zoom: 2, x: 0, y: 260 });
  });

  it('keeps the zoom within its limits, also for a value that is no number', () => {
    expect(clampLightboxView({ zoom: 99, x: 0, y: 0 }, bounds).zoom).toBe(LIGHTBOX_MAX_ZOOM);
    expect(clampLightboxView({ zoom: 0.01, x: 0, y: 0 }, bounds).zoom).toBe(LIGHTBOX_MIN_ZOOM);
    expect(clampLightboxView({ zoom: Number.NaN, x: Number.NaN, y: 5 }, bounds)).toEqual({
      zoom: 1,
      x: 0,
      y: 0,
    });
  });

  it('zooms about a point: what was under it stays under it', () => {
    const start = { zoom: 2, x: 40, y: -30 };
    const focal = { x: 100, y: 60 };
    const next = zoomLightboxViewAt(start, 3, focal, bounds);
    expect(next.zoom).toBe(3);
    // The picture's own point under the focal point, before and after.
    const before = { x: (focal.x - start.x) / start.zoom, y: (focal.y - start.y) / start.zoom };
    const after = { x: (focal.x - next.x) / next.zoom, y: (focal.y - next.y) / next.zoom };
    expect(after.x).toBeCloseTo(before.x, 6);
    expect(after.y).toBeCloseTo(before.y, 6);
  });
});

describe('ImageLightbox zoom controls', () => {
  it('takes the focus when it opens, so its keys work at once', () => {
    const { dialog } = openLightbox();
    expect(dialog).toHaveFocus();
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(dialog).toHaveAccessibleName('Żółw na łące');
    expect(document.body).toContainElement(dialog);
  });

  it('zooms in and out with its buttons in steps of 25 %, within 50–500 %', () => {
    openLightbox();
    expect(readout()).toHaveTextContent('100%');
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });

    const zoomIn = screen.getByRole('button', { name: 'Powiększ' });
    const zoomOut = screen.getByRole('button', { name: 'Pomniejsz' });
    fireEvent.click(zoomIn);
    expect(readout()).toHaveTextContent('125%');
    expect(viewOf().zoom).toBe(1.25);
    fireEvent.click(zoomOut);
    fireEvent.click(zoomOut);
    expect(readout()).toHaveTextContent('75%');

    for (let i = 0; i < 6; i += 1) fireEvent.click(zoomOut);
    expect(readout()).toHaveTextContent('50%');
    expect(zoomOut).toHaveAttribute('aria-disabled', 'true');

    for (let i = 0; i < 30; i += 1) fireEvent.click(zoomIn);
    expect(readout()).toHaveTextContent('500%');
    expect(viewOf().zoom).toBe(5);
    expect(zoomIn).toHaveAttribute('aria-disabled', 'true');
    expect(zoomOut).not.toHaveAttribute('aria-disabled');
  });

  it('resets zoom and pan from the percentage, which says what it does', () => {
    const { stage, img } = openLightbox();
    fireEvent.keyDown(screen.getByTestId('ofm-image-lightbox'), { key: '+' });
    fireEvent.keyDown(screen.getByTestId('ofm-image-lightbox'), { key: '+' });
    fireEvent.keyDown(screen.getByTestId('ofm-image-lightbox'), { key: '+' });
    fireEvent.keyDown(screen.getByTestId('ofm-image-lightbox'), { key: '+' });
    drag(img, { x: 400, y: 350 }, { x: 460, y: 320 });
    expect(viewOf()).toEqual({ x: 60, y: -30, zoom: 2 });
    expect(stage).toHaveAttribute('data-zoomed', 'true');

    expect(readout()).toHaveAccessibleName('Powiększenie 200%, przywróć 100%');
    expect(readout()).toHaveAttribute('title', 'Przywróć 100%');
    fireEvent.click(readout());
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
    expect(readout()).toHaveTextContent('100%');
    expect(stage).not.toHaveAttribute('data-zoomed');
  });

  it('zooms with + = and −, resets with 0, and keeps those keys from the view under it', () => {
    const { dialog, img } = openLightbox();
    const underneath = vi.fn();
    window.addEventListener('keydown', underneath);
    try {
      fireEvent.keyDown(dialog, { key: '+' });
      expect(viewOf().zoom).toBe(1.25);
      fireEvent.keyDown(dialog, { key: '=' });
      expect(viewOf().zoom).toBe(1.5);
      fireEvent.keyDown(dialog, { key: '-' });
      expect(viewOf().zoom).toBe(1.25);
      fireEvent.keyDown(dialog, { key: '+' });
      fireEvent.keyDown(dialog, { key: '+' });
      fireEvent.keyDown(dialog, { key: '+' });
      drag(img, { x: 400, y: 350 }, { x: 430, y: 380 });
      expect(viewOf()).toEqual({ x: 30, y: 30, zoom: 2 });
      fireEvent.keyDown(dialog, { key: '0' });
      expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
      expect(underneath).not.toHaveBeenCalled();

      // Ctrl + 0 is the window's own zoom reset: left alone.
      fireEvent.keyDown(dialog, { key: '+' });
      fireEvent.keyDown(dialog, { key: '0', ctrlKey: true });
      expect(viewOf().zoom).toBe(1.25);
      expect(underneath).toHaveBeenCalledTimes(1);
    } finally {
      window.removeEventListener('keydown', underneath);
    }
  });

  it('keeps the middle of the stage in place when a button or a key zooms', () => {
    const { dialog, img } = openLightbox();
    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    drag(img, { x: 400, y: 350 }, { x: 500, y: 250 });
    expect(viewOf()).toEqual({ x: 100, y: -100, zoom: 2 });
    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    // The offset grows with the zoom: 100 × 3 / 2.
    expect(viewOf()).toEqual({ x: 150, y: -150, zoom: 3 });
  });
});

describe('ImageLightbox drag panning', () => {
  it('pans a zoomed picture with the pointer and stops at its edges', () => {
    const { dialog, stage, img, onClose } = openLightbox();
    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    expect(viewOf().zoom).toBe(2);

    pointer('pointerDown', img, { clientX: 300, clientY: 300 });
    expect(stage).not.toHaveAttribute('data-dragging');
    pointer('pointerMove', img, { clientX: 420, clientY: 230 });
    expect(stage).toHaveAttribute('data-dragging', 'true');
    expect(viewOf()).toEqual({ x: 120, y: -70, zoom: 2 });
    // Following the pointer, not gliding after it.
    expect(img.className).not.toContain('ofm-lightbox__img--smooth');

    // At 2× the picture overflows the stage by 360 and 260: no further.
    pointer('pointerMove', img, { clientX: 3000, clientY: -3000 });
    expect(viewOf()).toEqual({ x: 360, y: -260, zoom: 2 });
    pointer('pointerMove', img, { clientX: -3000, clientY: 3000 });
    expect(viewOf()).toEqual({ x: -360, y: 260, zoom: 2 });

    // Back from beyond the edge at once: the offset is counted from where the drag began.
    pointer('pointerMove', img, { clientX: 310, clientY: 320 });
    expect(viewOf()).toEqual({ x: 10, y: 20, zoom: 2 });
    pointer('pointerUp', img, { clientX: 310, clientY: 320 });
    expect(stage).not.toHaveAttribute('data-dragging');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('does not move a picture that fits the stage', () => {
    const { dialog, img } = openLightbox();
    drag(img, { x: 300, y: 300 }, { x: 500, y: 420 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });

    // A small picture zoomed to 150 % still fits: nothing to pan to.
    layOut({ width: 200, height: 150 });
    fireEvent.keyDown(dialog, { key: '+' });
    fireEvent.keyDown(dialog, { key: '+' });
    drag(img, { x: 300, y: 300 }, { x: 500, y: 420 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1.5 });
  });

  it('pans with one finger too', () => {
    const { dialog, img } = openLightbox();
    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    drag(img, { x: 300, y: 300 }, { x: 250, y: 380 }, 'touch');
    expect(viewOf()).toEqual({ x: -50, y: 80, zoom: 2 });
  });

  it('never closes on the click that ends a drag, wherever the drag began', () => {
    const { dialog, stage, onClose } = openLightbox();
    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    // On the empty stage beside the picture: the release's click lands on the stage itself.
    drag(stage, { x: 10, y: 60 }, { x: 200, y: 200 });
    expect(onClose).not.toHaveBeenCalled();
    expect(viewOf()).toEqual({ x: 190, y: 140, zoom: 2 });
  });

  it('ignores the right mouse button and a press on a gallery button', () => {
    const { dialog, img } = openLightbox(PHOTOS);
    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    pointer('pointerDown', img, { button: 2, clientX: 300, clientY: 300 });
    pointer('pointerMove', img, { clientX: 400, clientY: 400 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 2 });

    const next = screen.getByRole('button', { name: 'Następny obraz' });
    pointer('pointerDown', next, { clientX: 780, clientY: 350 });
    pointer('pointerMove', next, { clientX: 600, clientY: 350 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 2 });
  });
});

describe('ImageLightbox wheel zoom', () => {
  it('zooms toward the cursor and takes the wheel from the page', () => {
    const { stage } = openLightbox();
    // 100 px right of and below the stage's centre.
    const at = { clientX: CENTRE.x + 100, clientY: CENTRE.y + 100 };
    const notPrevented = fireEvent.wheel(stage, { deltaY: -100, ...at });
    expect(notPrevented).toBe(false);

    const zoomed = viewOf();
    expect(zoomed.zoom).toBeCloseTo(Math.exp(0.2), 3);
    // The point under the cursor stays there: offset = focal − focal × zoom.
    expect(zoomed.x).toBeCloseTo(100 - 100 * zoomed.zoom, 3);
    expect(zoomed.y).toBeCloseTo(100 - 100 * zoomed.zoom, 3);
    expect(readout()).toHaveTextContent('122%');

    fireEvent.wheel(stage, { deltaY: -100, ...at });
    const again = viewOf();
    expect(again.zoom).toBeCloseTo(Math.exp(0.4), 2);
    expect(again.x).toBeCloseTo(100 - 100 * again.zoom, 1);

    // Out again: back at 100 % the picture is centred.
    fireEvent.wheel(stage, { deltaY: 100, ...at });
    fireEvent.wheel(stage, { deltaY: 100, ...at });
    expect(viewOf().zoom).toBeCloseTo(1, 2);
    fireEvent.wheel(stage, { deltaY: 100, ...at });
    expect(viewOf().x).toBe(0);
    expect(viewOf().y).toBe(0);
  });

  it('stays within 50–500 % and bounds the offset while zooming at a corner', () => {
    const { stage } = openLightbox();
    for (let i = 0; i < 40; i += 1) fireEvent.wheel(stage, { deltaY: -400, clientX: 0, clientY: 50 });
    // The stage's top-left corner: the picture's own corner cannot come further in than the edge.
    expect(viewOf().zoom).toBe(5);
    expect(viewOf().x).toBeCloseTo((760 * 5 - 800) / 2, 6);
    expect(viewOf().y).toBeCloseTo((560 * 5 - 600) / 2, 6);
    for (let i = 0; i < 40; i += 1) fireEvent.wheel(stage, { deltaY: 400, clientX: 0, clientY: 50 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 0.5 });
  });

  it("reads a touchpad's pinch (Ctrl + wheel) as a zoom of the picture, not of the window", () => {
    const { stage } = openLightbox();
    expect(fireEvent.wheel(stage, { deltaY: -10, ctrlKey: true, clientX: 400, clientY: 350 })).toBe(
      false,
    );
    expect(viewOf().zoom).toBeCloseTo(Math.exp(0.1), 3);
  });
});

describe('ImageLightbox double click and double tap', () => {
  it('toggles between fit and 250 % about the point double-clicked', () => {
    const { img, onClose } = openLightbox();
    fireEvent.doubleClick(img, { clientX: CENTRE.x + 100, clientY: CENTRE.y - 60 });
    // 100 − 100 × 2.5 and −60 + 60 × 2.5.
    expect(viewOf()).toEqual({ x: -150, y: 90, zoom: 2.5 });
    expect(img.className).toContain('ofm-lightbox__img--smooth');
    expect(readout()).toHaveTextContent('250%');

    fireEvent.doubleClick(img, { clientX: 20, clientY: 80 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('goes back to fit from any other zoom', () => {
    const { dialog, img } = openLightbox();
    fireEvent.keyDown(dialog, { key: '+' });
    fireEvent.doubleClick(img, { clientX: 500, clientY: 400 });
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
  });

  it('toggles on a double tap, once, though the WebView may send a dblclick as well', () => {
    const { img, onClose } = openLightbox();
    const at = { x: CENTRE.x - 80, y: CENTRE.y + 40 };

    tap(img, at);
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
    tap(img, { x: at.x + 6, y: at.y - 4 });
    // About the second tap: −74 + 74 × 2.5 and 36 − 36 × 2.5.
    expect(viewOf()).toEqual({ x: 111, y: -54, zoom: 2.5 });
    fireEvent.doubleClick(img, { clientX: at.x, clientY: at.y });
    expect(viewOf().zoom).toBe(2.5);

    tap(img, at);
    tap(img, at);
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('does not take two taps far apart, or a tap and a drag, for a double tap', () => {
    const { img } = openLightbox();
    tap(img, { x: 200, y: 200 });
    tap(img, { x: 500, y: 500 });
    expect(viewOf().zoom).toBe(1);

    tap(img, { x: 300, y: 300 });
    drag(img, { x: 300, y: 300 }, { x: 340, y: 300 }, 'touch');
    tap(img, { x: 300, y: 300 });
    expect(viewOf().zoom).toBe(1);
  });
});

describe('ImageLightbox pinch', () => {
  const finger = (id: number, x: number, y: number): PointerInit => ({
    pointerId: id,
    pointerType: 'touch',
    clientX: x,
    clientY: y,
  });

  it('zooms with two fingers about their midpoint and pans with it', () => {
    const { stage, img, onClose } = openLightbox();
    // Two fingers 200 px apart around the stage's centre.
    pointer('pointerDown', img, finger(1, 300, 350));
    pointer('pointerDown', img, finger(2, 500, 350));
    expect(stage).toHaveAttribute('data-dragging', 'true');

    // Spread to 400 px about the same midpoint: twice the zoom, nothing shifts.
    pointer('pointerMove', img, finger(1, 200, 350));
    pointer('pointerMove', img, finger(2, 600, 350));
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 2 });
    expect(img.className).not.toContain('ofm-lightbox__img--smooth');

    // Both fingers 70 px right and 40 px down: the picture goes with them.
    pointer('pointerMove', img, finger(1, 270, 390));
    pointer('pointerMove', img, finger(2, 670, 390));
    expect(viewOf()).toEqual({ x: 70, y: 40, zoom: 2 });

    // One finger lifts: the other goes on panning from where the picture is.
    pointer('pointerUp', img, finger(2, 670, 390));
    expect(stage).toHaveAttribute('data-dragging', 'true');
    pointer('pointerMove', img, finger(1, 300, 350));
    expect(viewOf()).toEqual({ x: 100, y: 0, zoom: 2 });
    pointer('pointerUp', img, finger(1, 300, 350));
    expect(stage).not.toHaveAttribute('data-dragging');
    expect(readout()).toHaveTextContent('200%');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('keeps the point between the fingers under them when it is off-centre', () => {
    const { img } = openLightbox();
    // Midpoint 100 px right of and 50 px above the centre.
    pointer('pointerDown', img, finger(1, 450, 300));
    pointer('pointerDown', img, finger(2, 550, 300));
    pointer('pointerMove', img, finger(1, 350, 300));
    pointer('pointerMove', img, finger(2, 650, 300));
    // 100 → 300 px apart is 3×; offset = focal − focal × 3.
    expect(viewOf()).toEqual({ x: -200, y: 100, zoom: 3 });
  });

  it('stays within 50–500 % and never closes, also when it began beside the picture', () => {
    const { stage, onClose } = openLightbox();
    pointer('pointerDown', stage, finger(1, 390, 350));
    pointer('pointerDown', stage, finger(2, 410, 350));
    pointer('pointerMove', stage, finger(2, 790, 350));
    expect(viewOf().zoom).toBe(5);
    pointer('pointerMove', stage, finger(2, 391, 350));
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 0.5 });
    pointer('pointerUp', stage, finger(2, 391, 350));
    pointer('pointerUp', stage, finger(1, 390, 350));
    // A WebView may still send a click after the fingers lift.
    fireEvent.click(stage, { clientX: 390, clientY: 350 });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('ignores a third finger and ends cleanly on a cancelled touch', () => {
    const { stage, img } = openLightbox();
    pointer('pointerDown', img, finger(1, 300, 350));
    pointer('pointerDown', img, finger(2, 500, 350));
    pointer('pointerDown', img, finger(3, 400, 500));
    pointer('pointerMove', img, finger(3, 100, 100));
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
    pointer('pointerMove', img, finger(2, 700, 350));
    expect(viewOf().zoom).toBe(2);

    pointer('pointerCancel', img, finger(1, 300, 350));
    pointer('pointerCancel', img, finger(2, 700, 350));
    pointer('pointerUp', img, finger(3, 100, 100));
    expect(stage).not.toHaveAttribute('data-dragging');
    // A cancelled touch is no tap: the next single tap does not complete a double tap.
    tap(img, { x: 400, y: 350 });
    expect(viewOf().zoom).toBe(2);
  });
});

describe('ImageLightbox gallery', () => {
  it('goes to the next and the previous picture, each at fit', () => {
    const { dialog } = openLightbox(PHOTOS, 1);
    expect(dialog).toHaveAccessibleName('Gęsi');
    expect(within(dialog).getByText('Gęsi (2/3)')).toBeInTheDocument();

    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    drag(layOut().img, { x: 400, y: 350 }, { x: 480, y: 300 });
    expect(viewOf()).toEqual({ x: 80, y: -50, zoom: 2 });

    fireEvent.click(screen.getByRole('button', { name: 'Następny obraz' }));
    expect(within(dialog).getByText('Mapa źródeł (3/3)')).toBeInTheDocument();
    const third = layOut().img;
    expect(third).toHaveAttribute('src', 'https://example.org/mapa.png');
    expect(viewOf(third)).toEqual({ x: 0, y: 0, zoom: 1 });
    // The new picture does not glide in from the old one's place.
    expect(third.className).not.toContain('ofm-lightbox__img--smooth');
    expect(readout()).toHaveTextContent('100%');

    fireEvent.doubleClick(third, { clientX: 500, clientY: 400 });
    expect(viewOf(third).zoom).toBe(2.5);
    fireEvent.click(screen.getByRole('button', { name: 'Poprzedni obraz' }));
    expect(layOut().img).toHaveAttribute('src', 'https://example.org/gesi.png');
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
  });

  it('goes round with the arrow keys and resets zoom and pan', () => {
    const { dialog, onClose } = openLightbox(PHOTOS, 0);
    fireEvent.keyDown(dialog, { key: 'ArrowLeft' });
    expect(within(dialog).getByText('Mapa źródeł (3/3)')).toBeInTheDocument();
    const { img } = layOut();
    for (let i = 0; i < 8; i += 1) fireEvent.keyDown(dialog, { key: '+' });
    drag(img, { x: 400, y: 350 }, { x: 300, y: 400 });
    expect(viewOf()).toEqual({ x: -100, y: 50, zoom: 3 });

    fireEvent.keyDown(dialog, { key: 'ArrowRight' });
    expect(within(dialog).getByText('Żółw na łące (1/3)')).toBeInTheDocument();
    expect(viewOf()).toEqual({ x: 0, y: 0, zoom: 1 });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('shows no gallery buttons for a single picture and names an untitled one', () => {
    const { dialog } = openLightbox([{ src: 'https://example.org/x.png', alt: '' }]);
    expect(screen.queryByRole('button', { name: 'Następny obraz' })).not.toBeInTheDocument();
    expect(dialog).toHaveAccessibleName('Podgląd obrazu');
    fireEvent.keyDown(dialog, { key: 'ArrowRight' });
    expect(layOut().img).toHaveAttribute('src', 'https://example.org/x.png');
  });

  it('collects the pictures a view shows, opened at the one tapped', () => {
    const { container } = render(
      <div>
        <img className="ofm-embed__img" src="/a.png" alt="A" />
        <img className="other" src="/skip.png" alt="skip" />
        <p>
          <img className="ofm-embed__img" src="/b.png" alt="Bąk" />
        </p>
        <img className="ofm-embed__img" src="/a.png" alt="A" />
      </div>,
    );
    const nodes = container.querySelectorAll('img.ofm-embed__img');
    const all = [
      { src: '/a.png', alt: 'A' },
      { src: '/b.png', alt: 'Bąk' },
      { src: '/a.png', alt: 'A' },
    ];
    expect(collectLightboxGallery(container, { src: '/b.png', alt: 'Bąk' })).toEqual({
      images: all,
      index: 1,
    });
    // Two embeds of one file: the element tapped tells them apart.
    expect(collectLightboxGallery(container, { src: '/a.png', alt: 'A' }, nodes[2])).toEqual({
      images: all,
      index: 2,
    });
    // A picture the view does not hold is shown alone.
    expect(collectLightboxGallery(container, { src: '/z.png', alt: 'Z' })).toEqual({
      images: [{ src: '/z.png', alt: 'Z' }],
      index: 0,
    });
    expect(collectLightboxGallery(null, { src: '/z.png', alt: 'Z' }).images).toHaveLength(1);
  });

  it('preserves data-vault-path on collected gallery items', () => {
    const { container } = render(
      <div>
        <img
          className="ofm-embed__img"
          src="asset://localhost/a.png"
          alt="A"
          data-vault-path="assets/zdjęcie-żółw.png"
        />
        <img className="ofm-embed__img" src="https://example.org/b.png" alt="B" />
      </div>,
    );
    expect(
      collectLightboxGallery(container, {
        src: 'asset://localhost/a.png',
        alt: 'A',
        vaultPath: 'assets/zdjęcie-żółw.png',
      }),
    ).toEqual({
      images: [
        { src: 'asset://localhost/a.png', alt: 'A', vaultPath: 'assets/zdjęcie-żółw.png' },
        { src: 'https://example.org/b.png', alt: 'B' },
      ],
      index: 0,
    });
  });
});

describe('ImageLightbox Variant A copy, share and save actions', () => {
  afterEach(() => {
    delete window.__TAURI_INTERNALS__;
    useAppStore.setState({ platform: 'web' });
    setViewportWidth(1280);
  });

  it('renders desktop toolbar actions (Copy, Save copy, Reveal) without a footer bar and handles Ctrl+C', async () => {
    const invoke = vi.fn().mockResolvedValue({ ok: true, status: 'copied' });
    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: (p: string) => p,
      transformCallback: () => 1,
    };
    useAppStore.setState({ platform: 'linux' });
    setViewportWidth(1280);

    const { dialog } = openLightbox([
      {
        src: 'asset://localhost/zdj.png',
        alt: 'zdjęcie-żółw.png',
        vaultPath: 'assets/zdjęcie-żółw.png',
      },
    ]);

    expect(within(dialog).queryByTestId('ofm-lightbox-footer')).not.toBeInTheDocument();
    expect(within(dialog).getByTestId('ofm-lightbox-copy')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ofm-lightbox-save')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ofm-lightbox-reveal')).toBeInTheDocument();
    expect(within(dialog).queryByTestId('ofm-lightbox-share')).not.toBeInTheDocument();

    fireEvent.keyDown(dialog, { key: 'c', ctrlKey: true });
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'vault_copy_image',
        { relPath: 'assets/zdjęcie-żółw.png' },
        undefined,
      );
    });
    expect(await within(dialog).findByTestId('ofm-lightbox-status')).toHaveTextContent(
      'Skopiowano obraz do schowka',
    );
  });

  it('renders a dedicated bottom action footer on phone width (Android: Copy + Share) with no duplicate buttons', async () => {
    const invoke = vi.fn().mockResolvedValue({ ok: true, status: 'shared' });
    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: (p: string) => p,
      transformCallback: () => 1,
    };
    useAppStore.setState({ platform: 'android' });
    setViewportWidth(412);

    const { dialog } = openLightbox([
      {
        src: 'asset://localhost/zdj.jpg',
        alt: 'zdjęcie-góry.jpg',
        vaultPath: 'assets/zdjęcie-góry.jpg',
      },
    ]);

    const footer = within(dialog).getByTestId('ofm-lightbox-footer');
    expect(within(dialog).getAllByTestId('ofm-lightbox-copy')).toHaveLength(1);
    expect(within(footer).getByTestId('ofm-lightbox-copy')).toBeInTheDocument();
    expect(within(footer).getByTestId('ofm-lightbox-share')).toBeInTheDocument();
    expect(within(dialog).queryByTestId('ofm-lightbox-save')).not.toBeInTheDocument();

    fireEvent.click(within(footer).getByTestId('ofm-lightbox-share'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'vault_share_image',
        {
          relPath: 'assets/zdjęcie-góry.jpg',
          title: 'zdjęcie-góry.jpg',
          chooserTitle: 'Udostępnij',
        },
        undefined,
      );
    });

    // Tab focus trap still wraps cleanly across top toolbar and bottom footer buttons.
    const buttons = within(dialog).getAllByRole('button');
    const first = buttons[0]!;
    const last = buttons[buttons.length - 1]!;
    last.focus();
    fireEvent.keyDown(last, { key: 'Tab' });
    expect(first).toHaveFocus();
  });
});

describe('ImageLightbox closing', () => {
  it('closes on Escape, on its close button and on Android Back', () => {
    const { dialog, onClose } = openLightbox();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Zamknij' }));
    expect(onClose).toHaveBeenCalledTimes(2);
    let handled = false;
    act(() => {
      handled = handleAndroidBack();
    });
    expect(handled).toBe(true);
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it('closes on a click on the empty stage, not on the picture or the toolbar', () => {
    const { stage, img, onClose } = openLightbox(PHOTOS);
    pointer('pointerDown', img, { clientX: 400, clientY: 350 });
    pointer('pointerUp', img, { clientX: 400, clientY: 350 });
    fireEvent.click(img, { clientX: 400, clientY: 350 });
    fireEvent.click(screen.getByText('Żółw na łące (1/3)'));
    fireEvent.click(readout());
    expect(onClose).not.toHaveBeenCalled();

    pointer('pointerDown', stage, { clientX: 10, clientY: 60 });
    pointer('pointerUp', stage, { clientX: 10, clientY: 60 });
    fireEvent.click(stage, { clientX: 10, clientY: 60 });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('does not pass its clicks on to the view that opened it', () => {
    const onViewClick = vi.fn();
    render(
      <div role="presentation" onClick={onViewClick} onPointerDown={onViewClick}>
        <ImageLightbox images={PHOTOS} initialIndex={0} onClose={() => {}} />
      </div>,
    );
    const { stage, img } = layOut();
    pointer('pointerDown', img, { clientX: 400, clientY: 350 });
    fireEvent.click(img);
    fireEvent.click(stage);
    fireEvent.click(screen.getByRole('button', { name: 'Powiększ' }));
    expect(onViewClick).not.toHaveBeenCalled();
  });

  it('keeps Tab among its own buttons', () => {
    const { dialog } = openLightbox(PHOTOS);
    const buttons = within(dialog).getAllByRole('button');
    const first = buttons[0]!;
    const last = buttons[buttons.length - 1]!;
    last.focus();
    fireEvent.keyDown(last, { key: 'Tab' });
    expect(first).toHaveFocus();
    fireEvent.keyDown(first, { key: 'Tab', shiftKey: true });
    expect(last).toHaveFocus();
  });

  it('handles Escape and arrow keys immediately after lock and unlock without clicking', () => {
    const initialLock = useAppStore.getState().lockStatus;
    const photos: LightboxImageItem[] = [
      { src: 'https://example.org/zolc.png', alt: 'Żółć' },
      { src: 'https://example.org/gesi.png', alt: 'Gęsi' },
      { src: 'https://example.org/mapa.png', alt: 'Mapa źródeł' },
    ];
    const onClose = vi.fn();
    render(
      <>
        <ImageLightbox images={photos} initialIndex={0} onClose={onClose} />
        <LockScreenOverlay />
      </>,
    );
    try {
      const dialog = screen.getByTestId('ofm-image-lightbox');
      expect(dialog).toHaveAccessibleName('Żółć');
      expect(within(dialog).getByText('Żółć (1/3)')).toBeInTheDocument();

      // Lock over the lightbox: Escape and arrows do nothing to the lightbox behind the lock.
      act(() =>
        useAppStore.setState({
          lockStatus: { ...initialLock, locked: true, pinConfigured: true },
        }),
      );
      expect(screen.getByTestId('lock-screen-overlay')).toBeInTheDocument();
      fireEvent.keyDown(document.body, { key: 'ArrowRight' });
      fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(within(dialog).getByText('Żółć (1/3)')).toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();

      // Unlock: focus is lost to body unless restored, and keys must work immediately without clicking.
      act(() =>
        useAppStore.setState({
          lockStatus: { ...initialLock, locked: false },
        }),
      );
      expect(screen.queryByTestId('lock-screen-overlay')).toBeNull();
      expect(dialog).toHaveFocus();

      // Even if focus drops to document.body, arrows and Escape still work immediately via useOverlay.
      (document.activeElement as HTMLElement | null)?.blur?.();
      fireEvent.keyDown(document.body, { key: 'ArrowRight' });
      expect(within(dialog).getByText('Gęsi (2/3)')).toBeInTheDocument();
      fireEvent.keyDown(document.body, { key: 'ArrowLeft' });
      expect(within(dialog).getByText('Żółć (1/3)')).toBeInTheDocument();

      fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      useAppStore.setState({ lockStatus: initialLock });
    }
  });
});

describe('the lightbox stylesheet', () => {
  const source = readStylesheet('views-polish.css').replace(/\/\*[\s\S]*?\*\//g, '');
  const rule = (selector: string): string => {
    const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const found = new RegExp(`(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`).exec(source);
    if (!found) throw new Error(`no rule for ${selector}`);
    return found[1]!;
  };

  it('clips the zoomed picture to a stage no touch can scroll or pinch', () => {
    const stage = rule('.ofm-lightbox__stage');
    expect(stage).toContain('overflow: hidden');
    expect(stage).toContain('touch-action: none');
    expect(stage).toContain('user-select: none');
    expect(stage).not.toContain('overflow: auto');
    expect(rule('.ofm-lightbox--viewer')).toContain('touch-action: none');
  });

  it('keeps the toolbar and the gallery buttons above the picture', () => {
    expect(rule('.ofm-lightbox__img')).toMatch(/z-index: auto;/);
    expect(rule('.ofm-lightbox__toolbar')).toMatch(/z-index: var\(--brulion-z-sticky\);/);
    expect(rule('.ofm-lightbox__stage .ofm-lightbox__nav')).toMatch(
      /z-index: var\(--brulion-z-raised\);/,
    );
  });

  it("keeps the toolbar under a phone's status bar and the stage over its gesture bar", () => {
    expect(rule('.ofm-lightbox__toolbar')).toContain(
      'max(env(safe-area-inset-top, 0px), var(--brulion-safe-top))',
    );
    expect(rule('.ofm-lightbox--viewer')).toContain(
      'max(env(safe-area-inset-bottom, 0px), var(--brulion-safe-bottom))',
    );
  });

  it('glides only when asked to, in the motion tokens, and shows what a drag will do', () => {
    expect(rule('.ofm-lightbox__img')).not.toContain('transition');
    expect(rule('.ofm-lightbox__img--smooth')).toContain(
      'transition: transform var(--brulion-duration) var(--brulion-ease-enter)',
    );
    expect(source).toMatch(/\.ofm-lightbox__stage\[data-zoomed='true'\][^{]*\{\s*cursor: grab;/);
    expect(source).toMatch(/\.ofm-lightbox__stage\[data-dragging='true'\][^{]*\{\s*cursor: grabbing;/);
  });
});

// ---- The views that open it ---------------------------------------------------------------------

/** The mock notebook with two pictures written into the journal's first two days. */
function journalWithPictures(): RpcTransport {
  const base = createMockTransport({ language: 'pl' });
  return {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const result = await base.call(method, params);
      if (method === 'settings.get') {
        return { ...(result as RpcResult<'settings.get'>), webPicturesShown: true } as RpcResult<M>;
      }
      if (method === 'journal.list') {
        const journal = result as RpcResult<'journal.list'>;
        const pictures = [
          '![Żółw](https://example.org/zolw.png)',
          '![Gęsi](https://example.org/gesi.png)',
        ];
        journal.days.forEach((day, i) => {
          const first = day.blocks[0];
          if (first && pictures[i]) first.text = pictures[i]!;
        });
      }
      return result;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

describe('the views that open the lightbox', () => {
  beforeEach(() => {
    window.localStorage.clear();
    useAppStore.getState().dispose();
    setViewportWidth(1280);
  });

  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it("opens a journal picture in the fullscreen viewer, with the stream's pictures as its gallery", async () => {
    render(<App client={new BrulionClient(journalWithPictures())} />);
    const journal = await screen.findByTestId('journal-view');
    const second = await waitFor(() => {
      const found = journal.querySelector('img.ofm-embed__img[alt="Gęsi"]');
      expect(found).not.toBeNull();
      return found as HTMLImageElement;
    });
    expect(journal.querySelectorAll('img.ofm-embed__img')).toHaveLength(2);

    fireEvent.click(second);
    const dialog = await screen.findByTestId('ofm-image-lightbox');
    // The old cramped modal is gone.
    expect(screen.queryByTestId('journal-image-lightbox')).not.toBeInTheDocument();
    expect(dialog).toHaveAccessibleName('Gęsi');
    expect(dialog).toHaveFocus();
    expect(within(dialog).getByText('Gęsi (2/2)')).toBeInTheDocument();
    expect(within(dialog).getByRole('img')).toHaveAttribute('src', 'https://example.org/gesi.png');

    // It zooms, and its gallery reaches the other day's picture.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Powiększ' }));
    expect(within(dialog).getByTestId('ofm-lightbox-zoom-value')).toHaveTextContent('125%');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Poprzedni obraz' }));
    expect(within(dialog).getByText('Żółw (1/2)')).toBeInTheDocument();
    expect(within(dialog).getByTestId('ofm-lightbox-zoom-value')).toHaveTextContent('100%');

    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByTestId('ofm-image-lightbox')).not.toBeInTheDocument();
    expect(screen.getByTestId('journal-view')).toBeInTheDocument();
  });

  it('closes the journal picture on Android Back and on a click beside it', async () => {
    render(<App client={new BrulionClient(journalWithPictures())} />);
    const journal = await screen.findByTestId('journal-view');
    const first = await waitFor(() => {
      const found = journal.querySelector('img.ofm-embed__img[alt="Żółw"]');
      expect(found).not.toBeNull();
      return found as HTMLImageElement;
    });

    fireEvent.click(first);
    await screen.findByTestId('ofm-image-lightbox');
    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('ofm-image-lightbox')).not.toBeInTheDocument();

    fireEvent.click(first);
    fireEvent.click(await screen.findByTestId('ofm-lightbox-stage'));
    expect(screen.queryByTestId('ofm-image-lightbox')).not.toBeInTheDocument();
  });

  it("opens the attachment drawer's picture in the fullscreen viewer and closes it before the drawer", async () => {
    render(<App client={new BrulionClient(createMockTransport())} />);
    await screen.findByTestId('journal-view');
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');
    const card = within(view).getByTestId('attachment-card-att-nocny2-layers');
    fireEvent.click(within(card).getByRole('button', { name: 'nocny2-layers-diagram.svg' }));
    const drawer = await screen.findByTestId('attachment-preview-drawer');
    const preview = within(drawer).getByTestId('attachment-image-preview');
    expect(screen.queryByTestId('ofm-image-lightbox')).not.toBeInTheDocument();

    const open = within(preview).getByRole('button', {
      name: 'Otwórz obraz: nocny2-layers-diagram.svg',
    });
    // A click leaves the focus on the button; the viewer gives it back when it closes.
    open.focus();
    fireEvent.click(open);
    const dialog = await screen.findByTestId('ofm-image-lightbox');
    expect(dialog).toHaveFocus();
    expect(dialog).toHaveAccessibleName('nocny2-layers-diagram.svg');
    expect(picture()).toHaveAttribute('src', within(preview).getByRole('img').getAttribute('src'));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Powiększ' }));
    expect(within(dialog).getByTestId('ofm-lightbox-zoom-value')).toHaveTextContent('125%');

    // Escape closes the viewer and leaves the drawer; the next one closes the drawer.
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByTestId('ofm-image-lightbox')).not.toBeInTheDocument();
    expect(screen.getByTestId('attachment-preview-drawer')).toBeInTheDocument();
    expect(open).toHaveFocus();

    // Android Back: the viewer first, then the drawer.
    fireEvent.click(open);
    await screen.findByTestId('ofm-image-lightbox');
    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('ofm-image-lightbox')).not.toBeInTheDocument();
    expect(screen.getByTestId('attachment-preview-drawer')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('attachment-preview-drawer')).not.toBeInTheDocument();
  }, 20_000); // The whole app is rendered and the attachments' view loaded: slow on a loaded runner.
});
