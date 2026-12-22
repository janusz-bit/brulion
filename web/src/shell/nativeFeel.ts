import { isTauriRuntime } from '@/rpc/transports/tauri';

export type InputModality = 'pointer' | 'keyboard';

export interface NativeFeelOptions {
  /** Override native Tauri detection (primarily for tests). */
  nativeApp?: boolean;
  /** Override the detection of overlay scrollbars drawn over the page (primarily for tests). */
  overlayScrollbars?: boolean;
  /** Target document (defaults to global `document`). */
  doc?: Document;
  /** Target window (defaults to global `window`). */
  win?: Window;
}

const KEYBOARD_NAV_KEYS = new Set([
  'Tab',
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'Home',
  'End',
  'PageUp',
  'PageDown',
  'F6',
]);

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return !target.readOnly && !target.disabled;
  }
  if (target instanceof HTMLElement && target.isContentEditable) {
    return true;
  }
  return Boolean(target.closest('input, textarea, [contenteditable="true"], [contenteditable=""]'));
}

function hasNonEmptySelection(win: Window): boolean {
  try {
    const sel = win.getSelection?.();
    return Boolean(sel && !sel.isCollapsed && sel.toString().trim().length > 0);
  } catch {
    return false;
  }
}

/**
 * Whether the web engine is WebKitGTK with overlay scrollbars (GTK's setting; classic ones take room
 * beside the content and are painted with it).
 */
function hasWebKitGtkOverlayScrollbars(doc: Document, win: Window): boolean {
  const agent = win.navigator.userAgent;
  if (!/Linux/.test(agent) || !/AppleWebKit/.test(agent) || /Chrom|Android/.test(agent)) return false;
  const probe = doc.createElement('div');
  probe.style.cssText = 'position:absolute;visibility:hidden;width:50px;height:50px;overflow:scroll';
  doc.documentElement.append(probe);
  const overlay = probe.offsetWidth === probe.clientWidth;
  probe.remove();
  return overlay;
}

/**
 * Removes browser-like artifacts (tap highlight boxes, mouse-click focus rectangles in
 * WebKitGTK / Android WebView, browser context menus, accidental page reloads, drag ghosts)
 * while keeping full keyboard focus rings for accessibility.
 */
export function installNativeAppFeel(options: NativeFeelOptions = {}): () => void {
  const doc = options.doc ?? document;
  const win = options.win ?? window;
  const root = doc.documentElement;
  const nativeApp = options.nativeApp ?? isTauriRuntime();

  const setModality = (modality: InputModality): void => {
    if (root.dataset.inputModality !== modality) {
      root.dataset.inputModality = modality;
    }
  };

  setModality('pointer');
  if (nativeApp) {
    root.dataset.nativeApp = 'true';
  } else {
    delete root.dataset.nativeApp;
  }
  if (options.overlayScrollbars ?? hasWebKitGtkOverlayScrollbars(doc, win)) {
    root.dataset.overlayScrollbars = 'true';
  } else {
    delete root.dataset.overlayScrollbars;
  }

  const onPointerDown = (): void => {
    setModality('pointer');
  };

  const onKeyDown = (event: KeyboardEvent): void => {
    if (
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      KEYBOARD_NAV_KEYS.has(event.key)
    ) {
      setModality('keyboard');
    }

    if (!nativeApp) return;

    const lower = event.key.toLowerCase();
    const mod = event.ctrlKey || event.metaKey;

    // Prevent browser reload (F5 / Ctrl+R / Cmd+R / Ctrl+Shift+R) and browser print dialog (Ctrl+P)
    if (event.key === 'F5' || (mod && lower === 'r') || (mod && !event.shiftKey && lower === 'p')) {
      event.preventDefault();
      return;
    }

    // Prevent WebView browser history navigation (Alt+Left / Alt+Right)
    if (event.altKey && !mod && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) {
      event.preventDefault();
    }
  };

  const onContextMenu = (event: MouseEvent): void => {
    if (!nativeApp) return;
    if (isEditableElement(event.target) || hasNonEmptySelection(win)) {
      return;
    }
    event.preventDefault();
  };

  const onDragStart = (event: DragEvent): void => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest('[draggable="true"]')) return;
    if (event.target.closest('img, svg, a, button')) {
      event.preventDefault();
    }
  };

  win.addEventListener('pointerdown', onPointerDown, { capture: true, passive: true });
  win.addEventListener('mousedown', onPointerDown, { capture: true, passive: true });
  win.addEventListener('touchstart', onPointerDown, { capture: true, passive: true });
  win.addEventListener('keydown', onKeyDown, { capture: true });
  doc.addEventListener('contextmenu', onContextMenu, { capture: true });
  doc.addEventListener('dragstart', onDragStart, { capture: true });

  return () => {
    win.removeEventListener('pointerdown', onPointerDown, true);
    win.removeEventListener('mousedown', onPointerDown, true);
    win.removeEventListener('touchstart', onPointerDown, true);
    win.removeEventListener('keydown', onKeyDown, true);
    doc.removeEventListener('contextmenu', onContextMenu, true);
    doc.removeEventListener('dragstart', onDragStart, true);
  };
}
