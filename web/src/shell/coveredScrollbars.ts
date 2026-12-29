/**
 * WebKitGTK paints its overlay scrollbars after the whole page, over whatever lies on the scrolled
 * box, whatever the z-index or the layer. So while something is open over the page, the scrollers it
 * is over carry `data-scrollbar-covered`, and `app.css` hides their scrollbars.
 *
 * An overlay scrollbar shows only while its box scrolls or the pointer is over it, so only those
 * boxes are marked, one by one. A rule for the whole page (`:root:has(…) *`) restyles every element:
 * a menu on a page of 5,000 blocks then opened 1.5 s later.
 */

export const COVERED_ATTR = 'data-scrollbar-covered';

/**
 * What opens over the page: dialogs (the image view is one), menus, popovers and the phone's sheets.
 * `Modal`, `Popover` and `Menu` are in it; a popover drawn by hand adds its class.
 */
const OVERLAY_CLASSES = new Set([
  'b-popover',
  'eo-popover',
  'eo-sheet',
  'm10a-popover',
  'rbv-popover',
  'suite-popover',
  'notif-popover',
  't3-composer-popover',
  't3-branch-popover',
  'agents-unified-model__popover',
  'io-target__popover',
  'acp-target__menu',
  'editor-autocomplete',
  'link-hover-preview',
]);

/**
 * Large note/list containers whose inserted descendants are content rows, not overlay portals.
 * An overlay inserted later inside one of them arrives as its own `addedNodes` root and is
 * matched directly by `isOverlayElement`.
 */
const SKIP_SUBTREE_CLASSES = new Set([
  'block-outliner',
  'block-list',
  'block-row',
  'reading-body',
  'page-source-region',
  'tasks-list-col',
  'ap-list',
  'task-swipe-wrap',
  'task-row',
]);

const SKIP_SUBTREE_TAGS = new Set([
  'SVG',
  'PATH',
  'CIRCLE',
  'RECT',
  'LINE',
  'POLYLINE',
  'POLYGON',
  'SPAN',
  'P',
  'A',
  'CODE',
  'PRE',
  'EM',
  'STRONG',
  'B',
  'I',
  'IMG',
  'INPUT',
  'TEXTAREA',
  'SELECT',
  'BUTTON',
  'LABEL',
  'H1',
  'H2',
  'H3',
  'H4',
  'H5',
  'H6',
  'LI',
  'TD',
  'TH',
  'TR',
  'BR',
  'HR',
]);

const MAX_SCAN_DEPTH = 4;
const MAX_DESCENDANT_VISITS = 32;

function isOverlayElement(el: Element): boolean {
  if (el.getAttribute('data-placement') === 'inline') return false;
  if (el.getAttribute('aria-modal') === 'true') return true;
  if (el.getAttribute('role') === 'menu') return true;
  const cls = el.classList;
  for (let i = 0; i < cls.length; i += 1) {
    if (OVERLAY_CLASSES.has(cls[i]!)) return true;
  }
  return false;
}

function shouldSkipSubtree(el: Element): boolean {
  if (SKIP_SUBTREE_TAGS.has(el.tagName)) return true;
  const cls = el.classList;
  for (let i = 0; i < cls.length; i += 1) {
    if (SKIP_SUBTREE_CLASSES.has(cls[i]!)) return true;
  }
  return false;
}

function scanSmallWrapper(root: Element, look: (el: Element) => void): void {
  if (shouldSkipSubtree(root) || root.childElementCount === 0) return;
  const queue: Array<{ el: Element; depth: number }> = [];
  for (let child = root.firstElementChild; child; child = child.nextElementSibling) {
    queue.push({ el: child, depth: 1 });
  }
  let visited = 0;
  for (let i = 0; i < queue.length && visited < MAX_DESCENDANT_VISITS; i += 1) {
    const { el, depth } = queue[i]!;
    visited += 1;
    look(el);
    if (depth >= MAX_SCAN_DEPTH || shouldSkipSubtree(el)) continue;
    for (let child = el.firstElementChild; child; child = child.nextElementSibling) {
      if (queue.length >= MAX_DESCENDANT_VISITS) break;
      queue.push({ el: child, depth: depth + 1 });
    }
  }
}

function scrolls(el: Element): boolean {
  return /auto|scroll/.test(getComputedStyle(el).overflow);
}

/**
 * Whether the engine is WebKitGTK with overlay scrollbars (GTK's setting; classic ones take room
 * beside the content, are painted with it, and hiding them would move it).
 */
export function hasWebKitGtkOverlayScrollbars(): boolean {
  const agent = navigator.userAgent;
  if (!/Linux/.test(agent) || !/AppleWebKit/.test(agent) || /Chrom|Android/.test(agent)) return false;
  const probe = document.createElement('div');
  probe.style.cssText = 'position:absolute;visibility:hidden;width:50px;height:50px;overflow:scroll';
  document.documentElement.append(probe);
  const overlay = probe.offsetWidth === probe.clientWidth;
  probe.remove();
  return overlay;
}

/** Keeps the marks up to date; returns the uninstall. */
export function installCoveredScrollbars(): () => void {
  /** The overlays on the page, in the order they opened. */
  const open = new Set<Element>();
  /** The boxes that have scrolled since the last look at them. */
  const scrolled = new Set<Element>();
  const marked = new Set<Element>();
  let hovered: Element | null = null;

  /** Only what is on top keeps its scrollbars. */
  const covered = (box: Element): boolean => {
    const top = [...open].at(-1);
    return top !== undefined && !top.contains(box);
  };

  const update = (): void => {
    const boxes = new Set([...marked, ...scrolled]);
    if (open.size > 0) {
      for (let el = hovered; el; el = el.parentElement) {
        if (scrolls(el)) boxes.add(el);
      }
    }
    for (const box of boxes) {
      if (!box.isConnected) {
        scrolled.delete(box);
        // (It may be put back when nothing is open any more.)
        if (marked.delete(box)) box.removeAttribute(COVERED_ATTR);
      } else if (covered(box)) {
        box.setAttribute(COVERED_ATTR, '');
        marked.add(box);
      } else if (marked.delete(box)) {
        box.removeAttribute(COVERED_ATTR);
      }
    }
  };

  const observer = new MutationObserver((records) => {
    let changed = false;
    const look = (el: Element): void => {
      if (el.isConnected && isOverlayElement(el) && !open.has(el)) {
        open.add(el);
        changed = true;
      }
    };
    for (const { type, target, addedNodes } of records) {
      if (type === 'attributes') look(target as Element);
      for (const node of addedNodes) {
        if (!(node instanceof Element)) continue;
        look(node);
        // Check shallow portal/modal wrappers without running a 16-branch querySelectorAll
        // over large note/view DOM subtrees.
        scanSmallWrapper(node, look);
      }
    }
    for (const overlay of open) {
      if (!overlay.isConnected || !isOverlayElement(overlay)) {
        open.delete(overlay);
        changed = true;
      }
    }
    if (changed) update();
  });
  observer.observe(document.body, {
    childList: true,
    subtree: true,
    // A pane that is a dialog in a narrow window only (`ChatSidePane`) stays where it is.
    attributeFilter: ['aria-modal'],
  });

  const onScroll = (event: Event): void => {
    if (!(event.target instanceof Element) || scrolled.has(event.target)) return;
    for (const box of scrolled) if (!box.isConnected) scrolled.delete(box);
    scrolled.add(event.target);
    if (open.size > 0) update();
  };
  const onPointerOver = (event: Event): void => {
    hovered = event.target instanceof Element ? event.target : null;
    if (open.size > 0) update();
  };
  window.addEventListener('scroll', onScroll, { capture: true, passive: true });
  window.addEventListener('pointerover', onPointerOver, { capture: true, passive: true });

  return () => {
    observer.disconnect();
    window.removeEventListener('scroll', onScroll, true);
    window.removeEventListener('pointerover', onPointerOver, true);
    for (const box of marked) box.removeAttribute(COVERED_ATTR);
  };
}
