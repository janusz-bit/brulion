import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { applyThemeCssVars, UI_ZOOM_STORAGE_KEY } from '@/styles/theme';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet } from '@/test/stylesheets';
import { applyStoredTypographyPreferences, ObsidianSettingsPanels } from './ObsidianSettingsPanels';

const root = document.documentElement;

/** What a report of the Android plugin does to the root (`buildInjectionScript`, AndroidInsetsObserver.kt). */
function androidReports(fontScale: string): void {
  root.style.setProperty('--brulion-font-scale', fontScale);
  root.dataset.androidNative = 'true';
  window.dispatchEvent(new CustomEvent('brulion:insets', { detail: { fontScale: Number(fontScale) } }));
}

/** The root font size in px: jsdom does not compute `calc()` of variables, so its factors are read here. */
function rootPx(): number {
  const sheet = parseStylesheet(readRawStylesheet('app.css'))
    .rules.filter((rule) => rule.selector === 'html')
    .flatMap((rule) => rule.declarations)
    .find((declaration) => declaration.property === 'font-size');
  const size = root.style.fontSize || sheet!.value;
  const factors = /^calc\((.*)\)$/.exec(size)![1]!.split(' * ');
  return factors.reduce((px, factor) => {
    const percent = /^([\d.]+)%$/.exec(factor);
    if (percent) return (px * Number(percent[1])) / 100;
    const [, name, fallback] = /^var\((--[\w-]+), ([\d.]+)\)$/.exec(factor)!;
    return px * Number(root.style.getPropertyValue(name!) || fallback);
  }, 16);
}

const interfaceScale = (percent: number) =>
  applyThemeCssVars({}, { dark: true, interfaceScale: percent });
const slider = () => screen.getByTestId('settings-font-scale-slider');

beforeEach(() => {
  window.localStorage.clear();
  root.removeAttribute('style');
});

afterEach(() => {
  window.localStorage.clear();
  delete root.dataset.androidNative;
  delete root.dataset.interfaceScale;
  vi.restoreAllMocks();
});

describe("the user's zoom and Android's font size", () => {
  it("keeps the size Android reported before the shell started, with no zoom stored", () => {
    androidReports('1.15');
    applyStoredTypographyPreferences();
    expect(rootPx()).toBeCloseTo(18.4, 5);
    // Before a report, in a browser or on a computer: the page's own size.
    root.style.removeProperty('--brulion-font-scale');
    expect(rootPx()).toBe(16);
  });

  it('multiplies the size by a stored zoom, whichever comes first', () => {
    window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, '1.1');
    androidReports('1.15');
    applyStoredTypographyPreferences();
    expect(rootPx()).toBeCloseTo(16 * 1.15 * 1.1, 5);

    root.removeAttribute('style');
    applyStoredTypographyPreferences();
    expect(rootPx()).toBeCloseTo(16 * 1.1, 5);
    androidReports('1.15');
    expect(rootPx()).toBeCloseTo(16 * 1.15 * 1.1, 5);
  });

  it.each([
    [100, '1.15', '1.1', 20.24],
    [110, '1.15', '1.1', 22.264],
    [110, '1.15', null, 20.24],
    [110, null, '1.1', 19.36],
    [100, null, '0.85', 13.6],
    [85, null, '1.25', 17],
    [125, '0.85', '1.4', 23.8],
  ])('at the interface scale %i with Android at %s and the zoom %s the root is %d px', (scale, android, zoom, px) => {
    if (zoom) window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, zoom);
    if (android) androidReports(android);
    applyStoredTypographyPreferences();
    interfaceScale(scale);
    expect(rootPx()).toBeCloseTo(px, 5);
  });

  it.each(['', 'żółć', 'NaN', '0', '-1.1', '0.79', '1.41', 'Infinity'])(
    'takes a stored zoom it cannot use (%j) for none',
    (stored) => {
      window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, stored);
      androidReports('1.15');
      applyStoredTypographyPreferences();
      expect(rootPx()).toBeCloseTo(18.4, 5);
      expect(useAppStore.getState().uiZoom).toBe(1);
    },
  );

  it('keeps the zoom set with the slider after the next report, a change of theme and a restart', () => {
    androidReports('1.15');
    applyStoredTypographyPreferences();
    const { unmount } = render(<ObsidianSettingsPanels />);
    fireEvent.change(slider(), { target: { value: '1.1' } });
    expect(screen.getByTestId('settings-font-scale-row')).toHaveTextContent('(110%)');
    expect(rootPx()).toBeCloseTo(20.24, 5);

    androidReports('1.15'); // the keyboard
    expect(rootPx()).toBeCloseTo(20.24, 5);
    applyThemeCssVars({ '--brulion-bg': '#fbfcfd' }, { dark: false, interfaceScale: 100 });
    androidReports('1.15');
    expect(rootPx()).toBeCloseTo(20.24, 5);
    androidReports('1.30'); // Android's own size changed
    expect(rootPx()).toBeCloseTo(16 * 1.3 * 1.1, 5);

    unmount();
    root.removeAttribute('style');
    act(() => useAppStore.getState().dispose());
    androidReports('1.15');
    applyStoredTypographyPreferences();
    expect(rootPx()).toBeCloseTo(20.24, 5);
    render(<ObsidianSettingsPanels />);
    expect(slider()).toHaveValue('1.1');
  });

  it('applies a zoom the storage refuses until the next start', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('pełny', 'QuotaExceededError');
    });
    render(<ObsidianSettingsPanels />);
    fireEvent.change(slider(), { target: { value: '1.2' } });
    expect(rootPx()).toBeCloseTo(19.2, 5);
    expect(slider()).toHaveValue('1.2');
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it('resets the zoom with the look at once and leaves the size Android asked for', async () => {
    window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, '1.1');
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    });
    androidReports('1.15');
    act(() => applyStoredTypographyPreferences());
    render(<ObsidianSettingsPanels />);
    expect(slider()).toHaveValue('1.1');

    await act(async () => {
      await useAppStore.getState().resetLook();
    });
    expect(rootPx()).toBeCloseTo(18.4, 5);
    expect(window.localStorage.getItem(UI_ZOOM_STORAGE_KEY)).toBeNull();
    expect(slider()).toHaveValue('1');
    expect(screen.getByTestId('settings-font-scale-row')).toHaveTextContent('(100%)');
  });

  describe('while the reset of the look waits for the commands', () => {
    let answer: { let: () => void; fail: (err: Error) => void };
    let reset: Promise<void>;

    beforeEach(async () => {
      const mock = createMockTransport();
      const transport: RpcTransport = { ...mock, call: (method, params) => mock.call(method, params) };
      window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, '1.25');
      await act(async () => {
        await useAppStore.getState().bootstrap(new BrulionClient(transport));
      });
      act(() => applyStoredTypographyPreferences());
      render(<ObsidianSettingsPanels />);
      expect(slider()).toHaveValue('1.25');

      const held = new Promise<void>((resolve, reject) => {
        answer = { let: resolve, fail: reject };
      });
      const asked = new Promise<void>((resolve) => {
        transport.call = async (method, params) => {
          if (method === 'commands.list') {
            resolve();
            await held;
          }
          return mock.call(method, params);
        };
      });
      await act(async () => {
        reset = useAppStore.getState().resetLook();
        await asked;
      });
    });

    it('shows the zoom the page has, also when they do not come', async () => {
      expect(rootPx()).toBe(16);
      expect(slider()).toHaveValue('1');
      answer.fail(new Error('brak listy poleceń'));
      await act(() => expect(reset).rejects.toThrow('brak listy poleceń'));
      expect(rootPx()).toBe(16);
      expect(slider()).toHaveValue('1');
    });

    it('keeps a zoom set meanwhile', async () => {
      fireEvent.change(slider(), { target: { value: '1.1' } });
      answer.let();
      await act(() => reset);
      expect(rootPx()).toBeCloseTo(17.6, 5);
      expect(window.localStorage.getItem(UI_ZOOM_STORAGE_KEY)).toBe('1.1');
      expect(slider()).toHaveValue('1.1');
    });
  });

  it.each([
    [2, 1.4],
    [0.1, 0.8],
    [1.25, 1.25],
  ])('sets %d as a zoom that the next start takes too', (asked, used) => {
    act(() => useAppStore.getState().setUiZoom(asked));
    expect(useAppStore.getState().uiZoom).toBe(used);
    expect(rootPx()).toBeCloseTo(16 * used, 5);
    act(() => useAppStore.getState().restoreUiZoom());
    expect(useAppStore.getState().uiZoom).toBe(used);
  });
});
