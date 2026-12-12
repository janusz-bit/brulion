import type { AppSettingsSnapshot, OutlineStyle, UiDensity } from '@/rpc';
import { setAndroidSystemBars } from '@/rpc/nativeBridge';

const appliedKeys = new Set<string>();

export const BORDERLESS_SHEET_STORAGE_KEY = 'brulion.borderlessSheet';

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
      clamped === 100 ? '' : `calc(${clamped}% * var(--brulion-font-scale, 1))`;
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
