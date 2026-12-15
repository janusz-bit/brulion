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
import { formatCoordinates, projectLatLon } from './BasesMapView';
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
