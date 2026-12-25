import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createRef, type ComponentType, type ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DrawingElementDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { combinedBounds, DrawingSelectionBar, turnedBounds } from './InkControls';

/** The bar of a selection in the page: what it looks at, and when it looks again. */

type Area = [x: number, y: number, width: number, height: number];
let areas: Map<string, Area>;

const place = (name: string, ...area: Area) => areas.set(name, area);
const bar = () => {
  const { left, top, visibility } = screen.getByTestId('drawing-selection-bar').style;
  return visibility === 'hidden' ? null : [Number.parseFloat(left), Number.parseFloat(top)];
};

function show(
  onStage = <i className="ink-zoom" data-area="zoom" />,
  wrapper?: ComponentType<{ children: ReactNode }>,
) {
  const canvas = createRef<SVGSVGElement>();
  const nothing = () => {};
  render(
    <>
      <div className="ink-stage" data-area="stage">
        <svg ref={canvas} data-area="stage" />
        {onStage}
        <DrawingSelectionBar
          canvas={canvas}
          view={{ x: 0, y: 0, scale: 1 }}
          // (All of the canvas: the bar stands at the top of it.)
          bounds={{ x: 0, y: 0, width: 600, height: 400 }}
          count={1}
          canGroup={false}
          canUngroup={false}
          onGroup={nothing}
          onUngroup={nothing}
          onOrder={nothing}
          onDuplicate={nothing}
          onDelete={nothing}
        />
      </div>
      <div className="ink-stage" data-area="other stage">
        <i className="ink-zoom" data-area="other zoom" />
      </div>
    </>,
    { wrapper },
  );
}

beforeEach(() => {
  areas = new Map([
    ['stage', [100, 100, 600, 400]],
    ['zoom', [112, 450, 100, 40]],
  ]);
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const name = this.classList.contains('ink-selbar') ? 'bar' : this.getAttribute('data-area');
    const none: Area = [0, 0, 0, 0];
    const size: Area = [0, 0, 300, 40];
    return new DOMRect(...(name === 'bar' ? size : (areas.get(name ?? '') ?? none)));
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  useAppStore.setState(useAppStore.getInitialState(), true);
});

describe('the bar of a selection', () => {
  it('looks at what lies over its own canvas, not over another one', () => {
    place('zoom', 112, 450, 576, 40);
    place('other zoom', 250, 100, 300, 40);
    show();
    expect(bar()).toEqual([150, 8]);
  });

  it('stays clear of a message in the corner of the window, which would lie over it', () => {
    place('message', 200, 100, 400, 60);
    render(<div className="b-toast" data-area="message" />);
    show();
    expect(bar()).toEqual([150, 68]);
  });

  it("stays clear of a phone's navigation over the view", () => {
    place('zoom', 112, 100, 576, 260);
    place('navigation', 150, 420, 500, 50);
    render(<div className="mobile-pill" data-area="navigation" />);
    show();
    expect(bar()).toEqual([150, 268]);
    // There it has 52 px between the zoom and the navigation, and here too little.
    cleanup();
    place('navigation', 150, 400, 500, 50);
    render(<div className="mobile-pill" data-area="navigation" />);
    show();
    expect(bar()).toBeNull();
  });

  it('stays clear of "Save" at the lower edge of a phone\'s dialog, over the canvas that scrolls', () => {
    const inDialog = () =>
      show(undefined, ({ children }) => (
        <div className="b-modal">
          {children}
          <div className="drawing-board__footer-actions" data-area="actions" />
        </div>
      ));
    // The phone's navigation lies under a dialog.
    place('navigation', 100, 360, 600, 140);
    render(<div className="mobile-pill" data-area="navigation" />);
    place('zoom', 112, 100, 576, 260);
    place('actions', 100, 420, 600, 60);
    inDialog();
    expect(bar()).toEqual([150, 268]);
    // There it has 60 px between the zoom and the buttons, and here too little.
    cleanup();
    place('actions', 100, 400, 600, 60);
    inDialog();
    expect(bar()).toBeNull();
  });

  it('may cover a message on its own canvas where nothing else is free', () => {
    place('stage', 100, 100, 600, 120);
    place('zoom', 112, 165, 100, 40);
    place('message', 200, 110, 400, 60);
    show(
      <>
        <i className="ink-zoom" data-area="zoom" />
        <i className="b-toast" data-area="message" />
      </>,
    );
    expect(bar()).toEqual([150, 8]);
  });

  it('hears that the window or a keyboard leaves less of the canvas to see', () => {
    const viewport = Object.assign(new EventTarget(), {
      offsetLeft: 0,
      offsetTop: 0,
      width: 1000,
      height: 800,
    });
    vi.stubGlobal('visualViewport', viewport);
    place('tools', 100, 100, 600, 200);
    show(<i className="ink-dock" data-area="tools" />);
    expect(bar()).toEqual([150, 208]);
    // Half of what is under the tools is gone, and then all of it.
    const hears = (from: EventTarget, height: number) => {
      viewport.height = height;
      act(() => void from.dispatchEvent(new Event('resize')));
      return bar();
    };
    expect(hears(viewport, 320)).toBeNull();
    expect(hears(window, 400)).toEqual([150, 208]);
    expect(hears(viewport, 40)).toBeNull();
    viewport.height = 800;
    fireEvent.scroll(document);
    expect(bar()).toEqual([150, 208]);
  });
});

describe('what a turned element takes up', () => {
  const plank = { id: 'a', kind: 'rect', x: 0, y: 90, width: 200, height: 20, points: [] };
  const turned = (rotation: number) =>
    turnedBounds({ ...plank, strokeColor: '#000', strokeWidth: 1, rotation } as DrawingElementDto);

  it('is the box around it as it is seen', () => {
    expect(turned(0)).toEqual({ x: 0, y: 90, width: 200, height: 20 });
    const upright = turned(Math.PI / 2);
    for (const [key, value] of Object.entries({ x: 90, y: 0, width: 20, height: 200 })) {
      expect(upright[key as keyof typeof upright], key).toBeCloseTo(value);
    }
    expect(turned(-Math.PI / 4).width).toBeCloseTo(220 * Math.SQRT1_2);
    expect(combinedBounds([], turnedBounds)).toBeNull();
  });
});
