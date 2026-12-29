import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet } from '@/test/stylesheets';
import { COVERED_ATTR, hasWebKitGtkOverlayScrollbars, installCoveredScrollbars } from './coveredScrollbars';

/** `MutationObserver` calls back in a microtask. */
const observed = () => Promise.resolve();

function box(id: string, parent: Element = document.body): HTMLElement {
  const el = document.createElement('div');
  el.id = id;
  el.style.overflow = 'auto';
  el.append(document.createElement('p'));
  parent.append(el);
  return el;
}

function overlay(attributes: Record<string, string>, parent: Element = document.body): HTMLElement {
  const el = document.createElement('div');
  for (const [name, value] of Object.entries(attributes)) el.setAttribute(name, value);
  parent.append(el);
  return el;
}

const covered = () => Array.from(document.querySelectorAll(`[${COVERED_ATTR}]`), (el) => el.id);
const scroll = (el: Element) => el.dispatchEvent(new Event('scroll'));
const hover = (el: Element) =>
  el.firstElementChild!.dispatchEvent(new Event('pointerover', { bubbles: true }));

describe('the scrollbars under what is open', () => {
  let uninstall: () => void;
  beforeEach(() => {
    document.body.innerHTML = '';
    uninstall = installCoveredScrollbars();
  });
  afterEach(() => {
    uninstall();
    document.body.innerHTML = '';
  });

  it('are hidden on the boxes that scrolled or are under the pointer, until it closes', async () => {
    const page = box('page');
    const tree = box('tree');
    box('still');
    scroll(page);
    hover(tree);
    expect(covered()).toEqual([]);
    const menu = overlay({ role: 'menu' });
    await observed();
    expect(covered()).toEqual(['page', 'tree']);
    menu.remove();
    await observed();
    expect(covered()).toEqual([]);
  });

  it('are hidden also on a box that is scrolled or pointed at while something is open', async () => {
    const page = box('page');
    const tree = box('tree');
    overlay({ class: 'eo-popover' });
    await observed();
    scroll(page);
    hover(tree);
    expect(covered()).toEqual(['page', 'tree']);
  });

  it('stay on what is on top: a dialog keeps its own, a menu opened from it takes them away', async () => {
    const dialog = overlay({ role: 'dialog', 'aria-modal': 'true' });
    const body = box('dialog-body', dialog);
    await observed();
    scroll(body);
    expect(covered()).toEqual([]);
    const menu = overlay({ class: 'b-popover' }, dialog);
    const list = box('menu-list', menu);
    await observed();
    scroll(list);
    expect(covered()).toEqual(['dialog-body']);
    menu.remove();
    await observed();
    expect(covered()).toEqual([]);
  });

  it('stay in a dialog that shows a popover in place (the component gallery)', async () => {
    const dialog = overlay({ role: 'dialog', 'aria-modal': 'true' });
    const body = box('dialog-body', dialog);
    overlay({ role: 'menu', class: 'eo-popover b-popover', 'data-placement': 'inline' }, body);
    await observed();
    scroll(body);
    expect(covered()).toEqual([]);
  });

  it('come back on a box that is taken out of the page while covered and put back later', async () => {
    const page = box('page');
    scroll(page);
    const menu = overlay({ role: 'menu' });
    await observed();
    page.remove();
    menu.remove();
    await observed();
    document.body.append(page);
    await observed();
    expect(covered()).toEqual([]);
  });

  it('follow a pane that turns into a dialog in a narrow window and back in a wide one', async () => {
    const page = box('page');
    const pane = overlay({ role: 'complementary' });
    scroll(page);
    await observed();
    expect(covered()).toEqual([]);
    pane.setAttribute('aria-modal', 'true');
    await observed();
    expect(covered()).toEqual(['page']);
    pane.removeAttribute('aria-modal');
    await observed();
    expect(covered()).toEqual([]);
  });

  const under: Record<string, Record<string, string>> = {
    'an overlay without elements in it': { class: 'm10a-popover' },
    'a sheet of a narrow window': { class: 'eo-sheet b-popover-sheet', role: 'dialog' },
    'the image view': { role: 'dialog', 'aria-modal': 'true' },
  };
  for (const [what, attributes] of Object.entries(under)) {
    it(`are hidden under ${what}`, async () => {
      const page = box('page');
      scroll(page);
      overlay(attributes);
      await observed();
      expect(covered()).toEqual(['page']);
    });
  }

  it('are hidden by a rule for engines with and without scrollbar-width', () => {
    const rules = parseStylesheet(readRawStylesheet('app.css')).rules;
    const of = (selector: string) => rules.find((r) => r.selector === selector)?.declarations;
    expect(of(`:root [${COVERED_ATTR}]`)).toMatchObject([{ property: 'scrollbar-width', value: 'none' }]);
    expect(of(`:root [${COVERED_ATTR}]::-webkit-scrollbar`)).toMatchObject([
      { property: 'display', value: 'none' },
    ]);
  });

  it('does not call querySelectorAll when inserting a 500-node note subtree while still hiding scrollbars under a modal wrapper', async () => {
    const page = box('page');
    scroll(page);

    const qsaSpy = vi.spyOn(Element.prototype, 'querySelectorAll');
    const note = document.createElement('div');
    note.className = 'block-list';
    for (let i = 0; i < 500; i += 1) {
      const row = document.createElement('div');
      row.className = 'block-row';
      const body = document.createElement('span');
      body.textContent = `Blok ${i} — Zażółć gęślą jaźń`;
      row.append(body);
      note.append(row);
    }
    document.body.append(note);
    await observed();
    expect(qsaSpy).not.toHaveBeenCalled();
    expect(covered()).toEqual([]);

    // Plain 500-div fragment (no .block-list class) also avoids querySelectorAll scans
    const plain = document.createElement('div');
    for (let i = 0; i < 500; i += 1) {
      const child = document.createElement('div');
      child.textContent = `Wiersz ${i}`;
      plain.append(child);
    }
    document.body.append(plain);
    await observed();
    expect(qsaSpy).not.toHaveBeenCalled();
    expect(covered()).toEqual([]);

    // A modal backdrop inserted with a nested [aria-modal="true"] dialog still covers scrollbars
    const backdrop = document.createElement('div');
    backdrop.className = 'b-modal-backdrop';
    overlay({ role: 'dialog', 'aria-modal': 'true' }, backdrop);
    document.body.append(backdrop);
    await observed();
    expect(qsaSpy).not.toHaveBeenCalled();
    expect(covered()).toEqual(['page']);

    backdrop.remove();
    await observed();
    expect(covered()).toEqual([]);
  });
});

describe('hasWebKitGtkOverlayScrollbars', () => {
  afterEach(() => vi.restoreAllMocks());

  const on = (userAgent: string) => {
    vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(userAgent);
    return hasWebKitGtkOverlayScrollbars();
  };
  const GTK = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15';

  it('is true for WebKitGTK only: the other engines paint them where they belong', () => {
    expect(on(GTK)).toBe(true);
    expect(on('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36')).toBe(false);
    expect(on('Mozilla/5.0 (Linux; Android 16; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Mobile Safari/537.36')).toBe(false);
    expect(on('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)')).toBe(false);
  });

  it('is false for classic scrollbars, which take room: hiding them would move the page', () => {
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(50);
    vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(35);
    expect(on(GTK)).toBe(false);
  });
});
