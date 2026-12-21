import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  applyThemeCssVars,
  hydrateCachedStartupTheme,
  STARTUP_THEME_STORAGE_KEY,
} from '@/styles/theme';
import {
  revealDesktopWindowAfterFirstPaint,
  waitForFirstPaint,
  type DesktopStartupTheme,
} from './desktopFirstPaint';

describe('desktopFirstPaint', () => {
  beforeEach(() => {
    document.documentElement.dataset.theme = 'dark';
    delete document.documentElement.dataset.surface;
    document.documentElement.style.removeProperty('--brulion-bg-rail');
    document.documentElement.style.colorScheme = '';
    window.localStorage.removeItem(STARTUP_THEME_STORAGE_KEY);
    let meta = document.querySelector('meta[name="theme-color"]');
    if (!meta) {
      meta = document.createElement('meta');
      meta.setAttribute('name', 'theme-color');
      document.head.appendChild(meta);
    }
    meta.setAttribute('content', '#08080a');
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('is a no-op outside the Tauri runtime', async () => {
    const invokeFn = vi.fn();
    await revealDesktopWindowAfterFirstPaint({
      isTauri: () => false,
      invokeFn,
    });
    expect(invokeFn).not.toHaveBeenCalled();
  });

  it('applies persisted light theme before signalling first paint', async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const startupTheme: DesktopStartupTheme = {
      dark: false,
      themeMode: 'light',
      newLook: true,
      lightSurface: 'papier2',
      darkSurface: 'nocny2',
      backgroundHex: '#e9ecf0',
    };
    const invokeFn = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      if (cmd === 'desktop_get_startup_theme') {
        return startupTheme;
      }
      return undefined;
    });

    await revealDesktopWindowAfterFirstPaint({
      isTauri: () => true,
      invokeFn,
      prefersDark: () => true,
      waitPaint: async () => {
        // Theme attributes must already be set before the paint barrier completes.
        expect(document.documentElement.dataset.theme).toBe('light');
        expect(document.documentElement.dataset.surface).toBe('papier2');
        expect(document.documentElement.style.getPropertyValue('--brulion-bg-rail')).toBe('#e9ecf0');
        expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe(
          '#e9ecf0',
        );
      },
    });

    expect(calls).toEqual([
      { cmd: 'desktop_get_startup_theme', args: undefined },
      { cmd: 'desktop_mark_first_paint', args: { dark: false } },
    ]);
  });

  it('reconciles system themeMode with OS prefers-color-scheme and reports resolved dark flag', async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const startupTheme: DesktopStartupTheme = {
      dark: true,
      themeMode: 'system',
      newLook: true,
      lightSurface: 'papier2',
      darkSurface: 'nocny2',
      backgroundHex: '#08080a',
    };
    const invokeFn = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      if (cmd === 'desktop_get_startup_theme') {
        return startupTheme;
      }
      return undefined;
    });

    await revealDesktopWindowAfterFirstPaint({
      isTauri: () => true,
      invokeFn,
      prefersDark: () => false,
      waitPaint: async () => {},
    });

    expect(document.documentElement.dataset.theme).toBe('light');
    expect(document.documentElement.dataset.surface).toBe('papier2');
    expect(calls).toEqual([
      { cmd: 'desktop_get_startup_theme', args: undefined },
      { cmd: 'desktop_mark_first_paint', args: { dark: false } },
    ]);
  });

  it('still calls desktop_mark_first_paint if reading startup theme fails', async () => {
    const calls: string[] = [];
    const invokeFn = vi.fn(async (cmd: string) => {
      calls.push(cmd);
      if (cmd === 'desktop_get_startup_theme') {
        throw new Error('startup theme unavailable');
      }
      return undefined;
    });

    await revealDesktopWindowAfterFirstPaint({
      isTauri: () => true,
      invokeFn,
      waitPaint: async () => {},
    });

    expect(calls).toEqual(['desktop_get_startup_theme', 'desktop_mark_first_paint']);
  });

  it('waitForFirstPaint resolves within maxWaitMs even when hidden-window rAF is stalled', async () => {
    vi.useFakeTimers();
    const rafSpy = vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation(() => 1);
    let resolved = false;
    const p = waitForFirstPaint(80).then(() => {
      resolved = true;
    });
    expect(rafSpy).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(79);
    expect(resolved).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    await p;
    expect(resolved).toBe(true);
  });

  it('persists and synchronously hydrates cached startup theme across reloads', () => {
    applyThemeCssVars(
      { '--brulion-bg': '#fbfcfd', '--brulion-bg-rail': '#e9ecf0' },
      { dark: false, surface: 'papier2' },
    );

    // Reset DOM to initial index.html dark state before simulating next boot.
    document.documentElement.dataset.theme = 'dark';
    delete document.documentElement.dataset.surface;
    document.documentElement.style.removeProperty('--brulion-bg-rail');

    hydrateCachedStartupTheme();
    expect(document.documentElement.dataset.theme).toBe('light');
    expect(document.documentElement.dataset.surface).toBe('papier2');
    expect(document.documentElement.style.getPropertyValue('--brulion-bg-rail')).toBe('#e9ecf0');
  });
});
