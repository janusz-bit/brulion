import type { AppSettingsSnapshot, OutlineStyle, UiDensity } from '@/rpc';
import { setAndroidSystemBars } from '@/rpc/nativeBridge';

const appliedKeys = new Set<string>();

export const BORDERLESS_SHEET_STORAGE_KEY = 'brulion.borderlessSheet';
export const STARTUP_THEME_STORAGE_KEY = 'brulion.startupTheme';
export const UI_ZOOM_STORAGE_KEY = 'brulion.fontScale';

export interface StartupThemeHint {
  dark: boolean;
  surface?: string;
  backgroundHex?: string;
}

/**
 * Applies a lightweight startup appearance hint (`data-theme`, `data-surface`, `color-scheme`,
 * `--brulion-bg-rail`, and `<meta name="theme-color">`) before `app.bootstrap` finishes so
 * `BootFrame` paints with the active theme's ground colour on frame 1.
 */
export function applyStartupThemeHint(hint: StartupThemeHint): void {
  if (typeof document === 'undefined') {
    return;
  }
  const root = document.documentElement;
  root.dataset.theme = hint.dark ? 'dark' : 'light';
  root.style.colorScheme = hint.dark ? 'dark' : 'light';
  if (hint.surface) {
    root.dataset.surface = hint.surface;
  } else {
    delete root.dataset.surface;
  }
  if (hint.backgroundHex && /^#[0-9a-f]{6}$/i.test(hint.backgroundHex)) {
    root.style.setProperty('--brulion-bg-rail', hint.backgroundHex);
    appliedKeys.add('--brulion-bg-rail');
  } else if (appliedKeys.has('--brulion-bg-rail')) {
    root.style.removeProperty('--brulion-bg-rail');
    appliedKeys.delete('--brulion-bg-rail');
  }
  const themeMeta = document.querySelector('meta[name="theme-color"]');
  if (themeMeta) {
    const fallback = hint.dark ? '#08080a' : '#e9ecf0';
    themeMeta.setAttribute(
      'content',
      hint.backgroundHex && /^#[0-9a-f]{6}$/i.test(hint.backgroundHex)
        ? hint.backgroundHex
        : fallback,
    );
  }
}

/**
 * Synchronously hydrates the last persisted appearance hint from `localStorage` (falling back
 * to `prefers-color-scheme`) before React renders `BootFrame`.
 */
export function hydrateCachedStartupTheme(): void {
  if (typeof window === 'undefined' || typeof document === 'undefined') {
    return;
  }
  try {
    const raw = window.localStorage.getItem(STARTUP_THEME_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<StartupThemeHint>;
      if (typeof parsed.dark === 'boolean') {
        applyStartupThemeHint({
          dark: parsed.dark,
          surface: typeof parsed.surface === 'string' ? parsed.surface : undefined,
          backgroundHex:
            typeof parsed.backgroundHex === 'string' ? parsed.backgroundHex : undefined,
        });
        return;
      }
    }
  } catch (err) {
    // Ignore storage errors in restricted environments, but keep a warning in console.
    console.warn('theme: failed to hydrate cached startup theme', err);
  }
  const osDark = systemPrefersDark();
  if (osDark !== null) {
    applyStartupThemeHint({ dark: osDark });
  }
}

/**
 * Queries the host OS / WebView dark-mode preference (`prefers-color-scheme: dark`).
 * Returns `null` in environments without `window.matchMedia` (e.g. headless unit tests).
 */
export function systemPrefersDark(): boolean | null {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return null;
  }
  return window.matchMedia('(prefers-color-scheme: dark)').matches;
}

export function readBorderlessSheetPreference(): boolean {
  if (typeof window === 'undefined') {
    return true;
  }
  try {
    return window.localStorage.getItem(BORDERLESS_SHEET_STORAGE_KEY) !== 'false';
  } catch {
    return true;
  }
}

export function applyBorderlessSheetPreference(enabled: boolean): void {
  if (typeof document === 'undefined') {
    return;
  }
  document.documentElement.dataset.borderlessSheet = enabled ? 'true' : 'false';
}

const UI_ZOOM_RANGE = { min: 0.8, max: 1.4 };

/** `zoom` in the range that the next start takes as well (`readUiZoom`). */
export function clampUiZoom(zoom: number): number {
  return Math.min(UI_ZOOM_RANGE.max, Math.max(UI_ZOOM_RANGE.min, zoom));
}

/** The stored "UI & editor zoom"; 1 when none, or none that can be used, is stored. */
export function readUiZoom(): number {
  try {
    const zoom = Number.parseFloat(window.localStorage.getItem(UI_ZOOM_STORAGE_KEY) ?? '');
    return zoom === clampUiZoom(zoom) ? zoom : 1;
  } catch {
    return 1;
  }
}

/**
 * Applies the user's zoom. `--brulion-font-scale` is not the place for it: that is the system's
 * font size, which AndroidInsetsObserver.kt writes at its own times.
 */
export function applyUiZoom(zoom: number): void {
  document.documentElement.style.setProperty('--brulion-ui-zoom', String(zoom));
}

/**
 * Applies `--brulion-*` custom properties emitted by Rust (`brulion-app-ui::palette::css_variables()`)
 * onto `document.documentElement`, keeping light/dark mode, surface, density, scale, fonts,
 * derived accent tints, outline style, and reduced-motion attributes synchronized.
 */
export function applyThemeCssVars(
  cssVars: Record<string, string>,
  options: {
    dark: boolean;
    outlineStyle?: OutlineStyle;
    reduceMotion?: boolean;
    surface?: string;
    density?: UiDensity;
    interfaceScale?: number;
    uiFont?: string;
    readingFont?: string;
    monoFont?: string;
  },
): void {
  if (typeof document === 'undefined') {
    return;
  }
  const root = document.documentElement;

  for (const prevKey of appliedKeys) {
    if (!(prevKey in cssVars)) {
      root.style.removeProperty(prevKey);
      appliedKeys.delete(prevKey);
    }
  }

  for (const [key, value] of Object.entries(cssVars)) {
    if (key.startsWith('--brulion-') && value) {
      root.style.setProperty(key, value);
      appliedKeys.add(key);
    }
  }

  // Derive soft accent tint when Rust provides `--brulion-accent` without an explicit tint token.
  const accent = cssVars['--brulion-accent'];
  if (accent && /^#[0-9a-f]{6}$/i.test(accent) && !cssVars['--brulion-accent-bg']) {
    const tint = `${accent}${options.dark ? '24' : '1f'}`;
    root.style.setProperty('--brulion-accent-bg', tint);
    appliedKeys.add('--brulion-accent-bg');
  }
  if (accent && /^#[0-9a-f]{6}$/i.test(accent) && !cssVars['--brulion-margin-rule']) {
    const rule = `${accent}${options.dark ? '6b' : '55'}`;
    root.style.setProperty('--brulion-margin-rule', rule);
    appliedKeys.add('--brulion-margin-rule');
  }

  root.dataset.theme = options.dark ? 'dark' : 'light';
  root.style.colorScheme = options.dark ? 'dark' : 'light';

  if (options.surface) {
    root.dataset.surface = options.surface;
  }
  if (options.density) {
    root.dataset.density = options.density;
  }
  if (typeof options.interfaceScale === 'number' && Number.isFinite(options.interfaceScale)) {
    const clamped = Math.min(125, Math.max(85, Math.round(options.interfaceScale)));
    root.dataset.interfaceScale = String(clamped);
    root.style.fontSize =
      clamped === 100
        ? ''
        : `calc(${clamped}% * var(--brulion-font-scale, 1) * var(--brulion-ui-zoom, 1))`;
  }
  const readStoredFont = (storageKey: string): string => {
    try {
      return typeof window !== 'undefined' ? (window.localStorage.getItem(storageKey)?.trim() ?? '') : '';
    } catch {
      return '';
    }
  };
  if (options.uiFont !== undefined) {
    const nextFont = options.uiFont.trim() || readStoredFont('brulion.fontUi');
    if (nextFont) {
      root.style.setProperty('--brulion-font-ui', nextFont);
    } else {
      root.style.removeProperty('--brulion-font-ui');
    }
  }
  if (options.readingFont !== undefined) {
    const nextFont = options.readingFont.trim() || readStoredFont('brulion.fontReading');
    if (nextFont) {
      root.style.setProperty('--brulion-font-reading', nextFont);
    } else {
      root.style.removeProperty('--brulion-font-reading');
    }
  }
  if (options.monoFont !== undefined) {
    const nextFont = options.monoFont.trim() || readStoredFont('brulion.fontMono');
    if (nextFont) {
      root.style.setProperty('--brulion-font-mono', nextFont);
    } else {
      root.style.removeProperty('--brulion-font-mono');
    }
  }

  if (options.outlineStyle) {
    root.dataset.outlineStyle = options.outlineStyle;
  }
  if (typeof options.reduceMotion === 'boolean') {
    root.dataset.reduceMotion = options.reduceMotion ? 'true' : 'false';
  }

  applyBorderlessSheetPreference(readBorderlessSheetPreference());

  const themeMeta = document.querySelector('meta[name="theme-color"]');
  if (themeMeta && cssVars['--brulion-bg']) {
    themeMeta.setAttribute('content', cssVars['--brulion-bg']);
  }

  if (typeof window !== 'undefined') {
    try {
      const cached: StartupThemeHint = {
        dark: options.dark,
        surface: options.surface,
        backgroundHex: cssVars['--brulion-bg-rail'] || cssVars['--brulion-bg'],
      };
      window.localStorage.setItem(STARTUP_THEME_STORAGE_KEY, JSON.stringify(cached));
    } catch (err) {
      // Ignore storage errors (private browsing / quota), but keep a warning in console.
      console.warn('theme: failed to persist startup theme hint', err);
    }
  }

  void setAndroidSystemBars(!options.dark, cssVars['--brulion-bg']);
}

/**
 * Reflects editor & display settings onto `document.documentElement` data attributes and
 * `--brulion-measure` without introducing any non-token custom properties.
 */
export function applyEditorSettingsToDom(settings: Partial<AppSettingsSnapshot> | null): void {
  if (typeof document === 'undefined' || !settings) {
    return;
  }
  const root = document.documentElement;
  if (settings.editorWidth) {
    root.dataset.editorWidth = settings.editorWidth;
    const measureMap: Record<string, string> = {
      narrow: '560px',
      normal: '680px',
      wide: '860px',
      full: '100%',
    };
    const nextMeasure = measureMap[settings.editorWidth];
    if (nextMeasure) {
      root.style.setProperty('--brulion-measure', nextMeasure);
    }
  }
  if (typeof settings.pictureFrames === 'boolean') {
    root.dataset.pictureFrames = settings.pictureFrames ? 'true' : 'false';
  }
  if (typeof settings.lightPictureBacking === 'boolean') {
    root.dataset.lightPictureBacking = settings.lightPictureBacking ? 'true' : 'false';
  }
  if (typeof settings.codeLineNumbers === 'boolean') {
    root.dataset.codeLineNumbers = settings.codeLineNumbers ? 'true' : 'false';
  }
  if (typeof settings.typewriterScrolling === 'boolean') {
    root.dataset.typewriterScrolling = settings.typewriterScrolling ? 'true' : 'false';
  }
  if (typeof settings.sidebarWidth === 'number' && Number.isFinite(settings.sidebarWidth)) {
    root.style.setProperty('--brulion-tree-width', `${clampSidebarWidth(settings.sidebarWidth)}px`);
  }
}

export const DEFAULT_SIDEBAR_WIDTH = 248;
export const MIN_SIDEBAR_WIDTH = 200;
export const MAX_SIDEBAR_WIDTH = 420;

export function clampSidebarWidth(raw: number): number {
  if (!Number.isFinite(raw)) {
    return DEFAULT_SIDEBAR_WIDTH;
  }
  return Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, Math.round(raw)));
}

const TOKEN_HEX_FALLBACKS: Record<string, string> = {
  '--brulion-fg': '#ededf0',
  '--brulion-accent': '#ff7a66',
  '--brulion-link': '#86b7ff',
  '--brulion-success': '#7fd1a8',
  '--brulion-danger': '#ff5d7a',
  '--brulion-agent': '#b9a2ff',
  '--brulion-warning-text': '#f2b33d',
};

/**
 * Resolves a CSS custom property reference like `var(--brulion-accent)` into a portable hex color
 * for persisted SVG drawings, falling back to Nocny 2 defaults when running outside a full browser.
 */
export function resolveTokenColorForSvg(color: string): string {
  const match = /^var\((--brulion-[a-z0-9-]+)\)$/.exec(color.trim());
  if (!match) {
    return color;
  }
  const token = match[1]!;
  if (typeof document !== 'undefined' && typeof getComputedStyle === 'function') {
    const value = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
    if (value && /^#[0-9a-f]{3,8}$/i.test(value)) {
      return value;
    }
  }
  return TOKEN_HEX_FALLBACKS[token] ?? '#ededf0';
}
