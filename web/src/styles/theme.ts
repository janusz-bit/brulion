import type { OutlineStyle } from '@/rpc';

const appliedKeys = new Set<string>();

/**
 * Applies `--brulion-*` custom properties emitted by Rust (`brulion-app-ui::palette::css_variables()`)
 * onto `document.documentElement`, keeping light/dark mode, derived accent tints, outline style,
 * and reduced-motion attributes synchronized.
 */
export function applyThemeCssVars(
  cssVars: Record<string, string>,
  options: {
    dark: boolean;
    outlineStyle?: OutlineStyle;
    reduceMotion?: boolean;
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

  if (options.outlineStyle) {
    root.dataset.outlineStyle = options.outlineStyle;
  }
  if (typeof options.reduceMotion === 'boolean') {
    root.dataset.reduceMotion = options.reduceMotion ? 'true' : 'false';
  }

  const themeMeta = document.querySelector('meta[name="theme-color"]');
  if (themeMeta && cssVars['--brulion-bg']) {
    themeMeta.setAttribute('content', cssVars['--brulion-bg']);
  }
}
