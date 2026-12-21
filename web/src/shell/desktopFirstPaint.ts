import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from '@/rpc';
import { applyStartupThemeHint, systemPrefersDark } from '@/styles/theme';

export interface DesktopStartupTheme {
  dark: boolean;
  themeMode: 'system' | 'light' | 'dark';
  newLook: boolean;
  lightSurface: string;
  darkSurface: string;
  backgroundHex: string;
}

export interface DesktopFirstPaintDeps {
  isTauri?: () => boolean;
  invokeFn?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  prefersDark?: () => boolean | null;
  waitPaint?: () => Promise<void>;
}

/**
 * Waits for up to two animation frames so the compositor commits the first themed paint, bounded
 * by `maxWaitMs` so hidden-window `requestAnimationFrame` throttling (WebKitGTK / WKWebView /
 * WebView2) never stalls window reveal.
 */
export function waitForFirstPaint(maxWaitMs = 100): Promise<void> {
  return new Promise((resolve) => {
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      resolve();
    };
    const timer = setTimeout(finish, maxWaitMs);
    if (typeof requestAnimationFrame === 'function') {
      requestAnimationFrame(() => {
        requestAnimationFrame(finish);
      });
    } else {
      finish();
    }
  });
}

/**
 * Synchronises the startup theme with Rust (`desktop_get_startup_theme`, which bypasses the
 * notebook `StartupGate`), ensures the themed first frame has been laid out and painted, and
 * signals `desktop_mark_first_paint` so the hidden desktop window maps with zero unpainted flash.
 *
 * Always signals `desktop_mark_first_paint` even on error so the window never waits for the
 * Rust safety fallback timer unnecessarily.
 */
export async function revealDesktopWindowAfterFirstPaint(
  deps: DesktopFirstPaintDeps = {},
): Promise<void> {
  const inTauri = deps.isTauri ?? isTauriRuntime;
  if (!inTauri()) {
    return;
  }
  const call = deps.invokeFn ?? invoke;
  const osDarkFn = deps.prefersDark ?? systemPrefersDark;
  const waitPaint = deps.waitPaint ?? (() => waitForFirstPaint(100));

  let resolvedDark: boolean | null = null;
  try {
    const theme = (await call('desktop_get_startup_theme')) as DesktopStartupTheme;
    const osDark = theme.themeMode === 'system' ? osDarkFn() : null;
    const effectiveDark = osDark ?? theme.dark;
    resolvedDark = effectiveDark;
    const surface = effectiveDark ? theme.darkSurface : theme.lightSurface;
    applyStartupThemeHint({
      dark: effectiveDark,
      surface,
      backgroundHex: effectiveDark === theme.dark ? theme.backgroundHex : undefined,
    });
    if (typeof document !== 'undefined') {
      // Force style & layout recalc before waiting for compositor commit.
      void document.documentElement.offsetHeight;
    }
    await waitPaint();
  } catch (err) {
    // Fall through to reveal so the window never remains hidden.
    console.warn('desktopFirstPaint: failed to sync startup theme', err);
  }

  try {
    await call('desktop_mark_first_paint', { dark: resolvedDark });
  } catch (err) {
    // Rust's bounded safety fallback timer still guarantees window reveal.
    console.warn('desktopFirstPaint: failed to mark first paint', err);
  }
}
