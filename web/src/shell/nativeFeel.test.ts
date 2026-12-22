import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it } from 'vitest';
import { installNativeAppFeel } from './nativeFeel';

const APP_CSS_PATH = resolve(dirname(fileURLToPath(import.meta.url)), '../styles/app.css');

describe('installNativeAppFeel (native app feel without browser tap/focus boxes)', () => {
  let cleanup: (() => void) | null = null;

  afterEach(() => {
    cleanup?.();
    cleanup = null;
    delete document.documentElement.dataset.inputModality;
    delete document.documentElement.dataset.nativeApp;
    document.body.innerHTML = '';
  });

  it('defaults to pointer modality, switches to keyboard on Tab/Arrows, and returns to pointer on pointerdown', () => {
    cleanup = installNativeAppFeel({ nativeApp: true });

    expect(document.documentElement.dataset.inputModality).toBe('pointer');
    expect(document.documentElement.dataset.nativeApp).toBe('true');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    expect(document.documentElement.dataset.inputModality).toBe('keyboard');

    window.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    expect(document.documentElement.dataset.inputModality).toBe('pointer');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    expect(document.documentElement.dataset.inputModality).toBe('keyboard');

    window.dispatchEvent(new Event('touchstart', { bubbles: true }));
    expect(document.documentElement.dataset.inputModality).toBe('pointer');
  });

  it('suppresses browser context menu on UI chrome in native mode, but allows it in editable inputs', () => {
    cleanup = installNativeAppFeel({ nativeApp: true });

    const btn = document.createElement('button');
    btn.textContent = 'Settings';
    const input = document.createElement('textarea');
    document.body.append(btn, input);

    const chromeMenu = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    btn.dispatchEvent(chromeMenu);
    expect(chromeMenu.defaultPrevented).toBe(true);

    const inputMenu = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    input.dispatchEvent(inputMenu);
    expect(inputMenu.defaultPrevented).toBe(false);
  });

  it('blocks accidental browser reload shortcuts (F5, Ctrl+R) in native mode only', () => {
    cleanup = installNativeAppFeel({ nativeApp: true });

    const f5 = new KeyboardEvent('keydown', { key: 'F5', bubbles: true, cancelable: true });
    window.dispatchEvent(f5);
    expect(f5.defaultPrevented).toBe(true);

    const ctrlR = new KeyboardEvent('keydown', {
      key: 'r',
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    window.dispatchEvent(ctrlR);
    expect(ctrlR.defaultPrevented).toBe(true);

    cleanup();
    cleanup = installNativeAppFeel({ nativeApp: false });
    expect(document.documentElement.dataset.nativeApp).toBeUndefined();

    const webF5 = new KeyboardEvent('keydown', { key: 'F5', bubbles: true, cancelable: true });
    window.dispatchEvent(webF5);
    expect(webF5.defaultPrevented).toBe(false);
  });

  it('configures tap-highlight removal, keyboard-only focus rings, overscroll lock, and selective text selection in app.css', () => {
    const css = readFileSync(APP_CSS_PATH, 'utf8');
    expect(css).toContain('-webkit-tap-highlight-color: transparent;');
    expect(css).toContain('overscroll-behavior: none;');
    expect(css).toContain('touch-action: manipulation;');
    expect(css).toContain(":root[data-input-modality='keyboard'] :focus-visible");
    expect(css).toContain('user-select: none;');
    expect(css).toContain('user-select: text;');
  });
});
