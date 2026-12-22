import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BasesMapView, formatCoordinates, projectLatLon } from './BasesMapView';
import { BaseBlockRenderer, BasesView } from './BasesView';

function cellOf(text: string, pageId?: string) {
  return {
    text,
    empty: text === '',
    markdown: text,
    error: false,
    ...(pageId ? { pageId } : {}),
  };
}

function makeMapBaseBlock(withPins = true): RichBaseBlock {
  return {
    index: 0,
    startLine: 0,
    path: 'Podróże.base',
    title: 'Podróże',
    kind: 'map',
    activeView: 0,
    views: [
      { index: 0, name: 'Mapa podróży', kind: 'map' },
      { index: 1, name: 'Tabela', kind: 'table' },
    ],
    columns: [
      { id: 'file.name', label: 'Miejsce', property: 'file.name', typeName: 'text', editable: false },
      { id: 'note.kraj', label: 'Kraj', property: 'kraj', typeName: 'text', editable: true },
      { id: 'note.opis', label: 'Opis', property: 'opis', typeName: 'text', editable: true },
    ],
    rows: withPins
      ? [
          {
            path: 'Miejsca/Warszawa.md',
            title: 'Warszawa',
            coordinates: { lat: 52.2297, lon: 21.0122 },
            markerColor: 'red',
            markerIcon: 'star',
            cells: [
              cellOf('Warszawa', 'Miejsca/Warszawa.md'),
              cellOf('Polska'),
              cellOf('Stolica nad Wisłą'),
            ],
          },
          {
            path: 'Miejsca/Łódź.md',
            title: 'Łódź — <script>xss()</script>',
            coordinates: { lat: 51.7592, lon: 19.456 },
            markerColor: 'blue',
            cells: [
              cellOf('Łódź', 'Miejsca/Łódź.md'),
              cellOf('Polska'),
              cellOf('Ulica Piotrkowska <b>test</b>'),
            ],
          },
          {
            path: 'Miejsca/Gdańsk.md',
            title: 'Gdańsk',
            coordinates: { lat: 54.352, lon: 18.6466 },
            cells: [cellOf('Gdańsk', 'Miejsca/Gdańsk.md'), cellOf('Polska'), cellOf('Bałtyk')],
          },
          {
            path: 'Miejsca/BezWspółrzędnych.md',
            title: 'Bez współrzędnych',
            cells: [cellOf('Bez współrzędnych', 'Miejsca/BezWspółrzędnych.md'), cellOf('Polska'), cellOf('')],
          },
        ]
      : [
          {
            path: 'Miejsca/BezWspółrzędnych.md',
            title: 'Bez współrzędnych',
            cells: [cellOf('Bez współrzędnych', 'Miejsca/BezWspółrzędnych.md'), cellOf('Polska'), cellOf('')],
          },
        ],
    groups: [],
    total: withPins ? 4 : 1,
    limited: false,
    mapConfig: {
      defaultZoom: 3,
      defaultCenter: { lat: 52.2, lon: 19.5 },
    },
  };
}

beforeEach(() => {
  useAppStore.setState({ language: 'pl' });
});

afterEach(() => {
  cleanup();
});

describe('Bases offline map view', () => {
  it('projects geographic coordinates deterministically using Miller Cylindrical projection', () => {
    const origin = projectLatLon(0, 0);
    expect(origin.x).toBeCloseTo(500, 1);
    expect(origin.y).toBeCloseTo(300, 1);

    const warsaw = projectLatLon(52.2297, 21.0122);
    const sydney = projectLatLon(-33.8688, 151.2093);
    // Northern hemisphere has smaller SVG y than southern; eastern hemisphere has larger x than prime meridian.
    expect(warsaw.y).toBeLessThan(origin.y);
    expect(sydney.y).toBeGreaterThan(origin.y);
    expect(warsaw.x).toBeGreaterThan(origin.x);
    expect(sydney.x).toBeGreaterThan(warsaw.x);

    expect(formatCoordinates(52.2297, 21.0122)).toBe('52.2297° N, 21.0122° E');
    expect(formatCoordinates(-33.8688, -70.6693)).toBe('33.8688° S, 70.6693° W');
  });

  it('renders offline SVG world map, interactive pins, escaped popups, controls, and note click-through', () => {
    const onOpenPage = vi.fn();
    render(<BaseBlockRenderer block={makeMapBaseBlock(true)} onOpenPage={onOpenPage} />);

    const mapView = screen.getByTestId('base-map-view');
    const svg = within(mapView).getByTestId('base-map-svg');
    // Offline vector world landmass + graticule paths, zero external images or iframes.
    expect(svg.querySelectorAll('path.base-map__land').length).toBeGreaterThan(5);
    expect(svg.querySelectorAll('line.base-map__graticule').length).toBeGreaterThan(5);
    expect(mapView.querySelector('img')).toBeNull();
    expect(mapView.querySelector('iframe')).toBeNull();

    // 3 of 4 rows have valid coordinates.
    expect(within(mapView).getByTestId('base-map-count')).toHaveTextContent('Pinezki: 3 z 4');
    expect(within(mapView).getByTestId('base-map-pin-Miejsca/Warszawa.md')).toBeInTheDocument();
    expect(within(mapView).getByTestId('base-map-pin-Miejsca/Łódź.md')).toBeInTheDocument();
    expect(within(mapView).getByTestId('base-map-pin-Miejsca/Gdańsk.md')).toBeInTheDocument();
    expect(within(mapView).queryByTestId('base-map-pin-Miejsca/BezWspółrzędnych.md')).toBeNull();

    // Click Łódź pin to open popup and confirm HTML is escaped, never injected.
    fireEvent.click(within(mapView).getByTestId('base-map-pin-Miejsca/Łódź.md'));
    const popup = within(mapView).getByTestId('base-map-popup');
    expect(within(popup).getByTestId('base-map-popup-title')).toHaveTextContent(
      'Łódź — <script>xss()</script>',
    );
    expect(within(popup).getByTestId('base-map-popup-coords')).toHaveTextContent(
      '51.7592° N, 19.4560° E',
    );
    expect(within(popup).getByText('Ulica Piotrkowska <b>test</b>')).toBeInTheDocument();
    expect(popup.querySelector('script')).toBeNull();
    expect(popup.querySelector('b')).toBeNull();

    // Click "Otwórz notatkę" navigates to the note path.
    fireEvent.click(within(popup).getByTestId('base-map-popup-open'));
    expect(onOpenPage).toHaveBeenCalledWith('Miejsca/Łódź.md');

    // Close popup, then select Warszawa via chip strip.
    fireEvent.click(within(popup).getByTestId('base-map-popup-close'));
    expect(within(mapView).queryByTestId('base-map-popup')).toBeNull();

    fireEvent.click(within(mapView).getByTestId('base-map-chip-Miejsca/Warszawa.md'));
    const wPopup = within(mapView).getByTestId('base-map-popup');
    expect(within(wPopup).getByTestId('base-map-popup-title')).toHaveTextContent('Warszawa');
    expect(within(wPopup).getByText('star')).toBeInTheDocument();

    // Zoom & world reset controls work cleanly.
    const zoomReadout = within(mapView).getByTestId('base-map-zoom-value');
    const beforeZoom = zoomReadout.textContent;
    fireEvent.click(within(mapView).getByTestId('base-map-reset'));
    expect(zoomReadout).toHaveTextContent('100%');
    fireEvent.click(within(mapView).getByTestId('base-map-zoom-in'));
    expect(zoomReadout.textContent).not.toBe('100%');
    fireEvent.click(within(mapView).getByTestId('base-map-fit'));
    expect(zoomReadout.textContent).not.toBe('');
    expect(beforeZoom).toBeTruthy();
  });

  it('shows a clean empty state when no notes have valid coordinates', () => {
    render(<BaseBlockRenderer block={makeMapBaseBlock(false)} />);

    const empty = screen.getByTestId('base-map-empty');
    expect(empty).toBeInTheDocument();
    expect(
      within(empty).getByText('Brak współrzędnych do wyświetlenia na mapie'),
    ).toBeInTheDocument();
    expect(screen.getByTestId('base-map-fit')).toBeDisabled();
  });

  it('evaluates and renders a map view end-to-end inside BasesView', async () => {
    const base = createMockTransport();
    const mapBlock = makeMapBaseBlock(true);
    const transport: RpcTransport = {
      kind: base.kind,
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'bases.list') {
          return {
            bases: [{ path: 'Podróże.base', title: 'Podróże', viewCount: 2 }],
          } as RpcResult<M>;
        }
        if (method === 'bases.evaluate') {
          return {
            path: 'Podróże.base',
            title: 'Podróże',
            result: mapBlock,
          } as RpcResult<M>;
        }
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
    };

    const client = new BrulionClient(transport);
    useAppStore.setState({
      client,
      language: 'pl',
      activeBasePath: 'Podróże.base',
    });

    render(<BasesView />);

    await waitFor(() => {
      expect(screen.getByTestId('base-map-view')).toBeInTheDocument();
    });
    expect(screen.getByTestId('base-map-pin-Miejsca/Warszawa.md')).toBeInTheDocument();
  });
});

describe('BasesMapView touch areas of pins close together', () => {
  /** Warszawa's and Łódź's markers 17 px apart, as at 360 px; Gdańsk's farther away. */
  const MARKERS: Record<string, { left: number; top: number }> = {
    'Miejsca/Warszawa.md': { left: 117, top: 100 },
    'Miejsca/Łódź.md': { left: 100, top: 100 },
    'Miejsca/Gdańsk.md': { left: 100, top: 20 },
  };

  beforeEach(() => {
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      const pin = this.closest('.base-map__pin')?.getAttribute('data-pin-path');
      const at = pin ? MARKERS[pin] : undefined;
      return at ? new DOMRect(at.left - 5, at.top - 5, 10, 10) : new DOMRect(0, 0, 320, 310);
    });
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  const block = makeMapBaseBlock();
  const show = () =>
    render(
      <BasesMapView
        columns={block.columns}
        rows={block.rows}
        localizeColumnLabel={(column) => column.label}
      />,
    );
  const pin = (path: string) => screen.getByTestId(`base-map-pin-${path}`);
  const hitArea = (path: string) => pin(path).querySelector('.base-map__pin-hit')!;
  /** jsdom has no PointerEvent: a MouseEvent carries the coordinates and the finger (1 is the first). */
  const point = (
    what: 'down' | 'move' | 'up' | 'cancel',
    el: Element,
    clientX: number,
    clientY: number,
    pointerId = 1,
  ) =>
    fireEvent(
      el,
      Object.assign(
        new MouseEvent(`pointer${what}`, { bubbles: true, button: 0, clientX, clientY }),
        { pointerId, isPrimary: pointerId === 1 },
      ),
    );
  const selected = () =>
    screen
      .getAllByRole('button')
      .filter((el) => el.classList.contains('base-map__pin') && el.dataset.selected === 'true')
      .map((el) => el.dataset.pinPath);

  it('selects the pin whose marker was tapped, though a neighbour’s touch area lies over it', () => {
    show();
    // Łódź is drawn after Warszawa: a finger on Warszawa's marker meets Łódź's circle.
    fireEvent.click(hitArea('Miejsca/Łódź.md'), { clientX: 117, clientY: 100, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Warszawa.md']);

    // The selected pin is drawn last; its circle does not take the neighbour's tap either.
    fireEvent.click(hitArea('Miejsca/Warszawa.md'), { clientX: 100, clientY: 100, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Łódź.md']);
  });

  it('takes a tap on a marker itself, and a key, for that pin', () => {
    show();
    fireEvent.click(pin('Miejsca/Łódź.md').querySelector('.base-map__pin-drop')!, {
      clientX: 117,
      clientY: 100,
      detail: 1,
    });
    expect(selected()).toEqual(['Miejsca/Łódź.md']);
    fireEvent.keyDown(pin('Miejsca/Gdańsk.md'), { key: 'Enter' });
    expect(selected()).toEqual(['Miejsca/Gdańsk.md']);
  });

  it('moves the map when a drag starts on a touch area, and selects nothing after it', () => {
    show();
    const viewBox = () => screen.getByTestId('base-map-svg').getAttribute('viewBox');
    const before = viewBox();
    const area = hitArea('Miejsca/Łódź.md');
    point('down', area, 100, 100);
    point('move', area, 140, 120);
    point('up', area, 140, 120);
    fireEvent.click(area, { clientX: 140, clientY: 120, detail: 1 });
    expect(viewBox()).not.toBe(before);
    expect(selected()).toEqual([]);

    // The next tap counts again, a finger's small slip included.
    point('down', area, 100, 100);
    point('move', area, 104, 101);
    point('up', area, 104, 101);
    fireEvent.click(area, { clientX: 104, clientY: 101, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Łódź.md']);
  });

  it('takes the tap of a second finger on a marker, and the first one keeps dragging the map', () => {
    show();
    const viewBox = () => screen.getByTestId('base-map-svg').getAttribute('viewBox');
    const area = hitArea('Miejsca/Łódź.md');
    point('down', area, 100, 100, 1);
    point('move', area, 140, 120, 1);
    const marker = pin('Miejsca/Gdańsk.md').querySelector('.base-map__pin-drop')!;
    point('down', marker, 100, 20, 2);
    const dragged = viewBox();
    point('move', marker, 130, 60, 2);
    point('up', marker, 130, 60, 2);
    expect(viewBox()).toBe(dragged);
    fireEvent.click(marker, { clientX: 100, clientY: 20, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Gdańsk.md']);

    point('move', area, 180, 160, 1);
    expect(viewBox()).not.toBe(dragged);
    point('up', area, 180, 160, 1);
    fireEvent.click(area, { clientX: 180, clientY: 160, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Gdańsk.md']);
  });

  it('takes the tap of the first finger on a marker after the second one dragged the map', () => {
    show();
    const marker = pin('Miejsca/Gdańsk.md').querySelector('.base-map__pin-drop')!;
    const area = hitArea('Miejsca/Łódź.md');
    point('down', marker, 100, 20, 1);
    point('down', area, 100, 100, 2);
    point('move', area, 140, 120, 2);
    point('up', area, 140, 120, 2);
    point('up', marker, 100, 20, 1);
    fireEvent.click(marker, { clientX: 100, clientY: 20, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Gdańsk.md']);
  });

  it('forgets a drag whose end never came when the next press begins', () => {
    show();
    const stage = screen.getByTestId('base-map-stage');
    point('down', hitArea('Miejsca/Łódź.md'), 100, 100);
    point('move', hitArea('Miejsca/Łódź.md'), 140, 120);
    expect(stage).toHaveAttribute('data-dragging', 'true');

    const marker = pin('Miejsca/Łódź.md').querySelector('.base-map__pin-drop')!;
    point('down', marker, 100, 100);
    expect(stage).not.toHaveAttribute('data-dragging');
    point('up', marker, 100, 100);
    fireEvent.click(marker, { clientX: 100, clientY: 100, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Łódź.md']);
  });

  it('ends a drag the system takes over, and the next click selects', () => {
    show();
    const stage = screen.getByTestId('base-map-stage');
    const viewBox = () => screen.getByTestId('base-map-svg').getAttribute('viewBox');
    const area = hitArea('Miejsca/Łódź.md');
    point('down', area, 100, 100);
    point('move', area, 140, 120);
    expect(stage).toHaveAttribute('data-dragging', 'true');
    point('cancel', area, 140, 120);
    expect(stage).not.toHaveAttribute('data-dragging');
    const left = viewBox();
    point('move', area, 180, 160);
    expect(viewBox()).toBe(left);

    fireEvent.click(area, { clientX: 100, clientY: 100, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Łódź.md']);
  });

  it('takes a click without a press of its own some time after a drag (a screen reader)', () => {
    const now = vi.spyOn(performance, 'now').mockReturnValue(1_000);
    show();
    const area = hitArea('Miejsca/Łódź.md');
    point('down', area, 100, 100);
    point('move', area, 140, 120);
    point('up', area, 140, 120);
    now.mockReturnValue(1_500);
    fireEvent.click(area, { clientX: 100, clientY: 100, detail: 1 });
    expect(selected()).toEqual(['Miejsca/Łódź.md']);
  });

  it('takes a click with no place on the screen for the pin it was sent to', () => {
    show();
    // (0, 0) is nearest to Gdańsk's marker.
    fireEvent.click(hitArea('Miejsca/Warszawa.md'), { clientX: 0, clientY: 0, detail: 0 });
    expect(selected()).toEqual(['Miejsca/Warszawa.md']);
  });
});
