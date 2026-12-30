import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { stopFocusTracking } from './focusReturnTracker';
import {
  DESIGN_LARGE_TEXT_CONTRAST,
  DESIGN_TEXT_CONTRAST,
  DESIGN_TOUCH_TARGET_PX,
} from './layoutMetrics';
import {
  collectLayoutHealth,
  FINDING_RULES,
  inspectPopup,
  type FindingKind,
  type LayoutFinding,
} from './layoutProbe';

// Vitest runs jsdom, which lays nothing out: sizes are mocked per element where a check reads them,
// as `ipcDomBridge.popups.test.tsx` does. Every fixture text is Polish with diacritics.

const ZAZOLC = 'Zażółć gęślą jaźń';

function setRect(el: Element, left: number, top: number, width: number, height: number): void {
  vi.spyOn(el, 'getBoundingClientRect').mockReturnValue({
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
    x: left,
    y: top,
    toJSON: () => ({}),
  } as DOMRect);
}

function mockViewport(width: number, height: number): void {
  Object.defineProperty(window, 'innerWidth', { value: width, configurable: true });
  Object.defineProperty(window, 'innerHeight', { value: height, configurable: true });
  for (const [key, value] of [
    ['clientWidth', width],
    ['clientHeight', height],
    ['scrollWidth', width],
  ] as const) {
    Object.defineProperty(document.documentElement, key, { value, configurable: true });
  }
  setRect(document.documentElement, 0, 0, width, height);
  setRect(document.body, 0, 0, width, height);
}

function mockMedia(matching: (query: string) => boolean): void {
  window.matchMedia = ((query: string) => ({
    matches: matching(query),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    onchange: null,
    dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia;
}

function mount(html: string): void {
  document.body.innerHTML = html;
}

function ofKind(findings: LayoutFinding[], kind: FindingKind): LayoutFinding[] {
  return findings.filter((finding) => finding.kind === kind);
}

const WHITE_PAGE = 'background-color: #ffffff;';

beforeEach(() => {
  delete (window as { matchMedia?: unknown }).matchMedia;
  document.documentElement.removeAttribute('data-mobile-shell');
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.style.cssText = '';
  document.head.innerHTML = '';
});

afterEach(() => {
  stopFocusTracking();
  document.body.innerHTML = '';
  document.head.innerHTML = '';
  vi.restoreAllMocks();
});

describe('contrast', () => {
  it('flags light grey text on white (2.32:1) with the numbers that make it a finding', () => {
    document.documentElement.dataset.theme = 'light';
    document.documentElement.lang = 'pl';
    mount(`<div style="${WHITE_PAGE}"><p data-testid="faded" style="color: #aaaaaa; font-size: 16px">${ZAZOLC}</p></div>`);
    const health = collectLayoutHealth();
    const [finding] = ofKind(health.findings, 'contrast');
    expect(ofKind(health.findings, 'contrast')).toHaveLength(1);
    expect(finding).toMatchObject({
      kind: 'contrast',
      rule: FINDING_RULES.contrast,
      objectName: 'faded',
      text: ZAZOLC,
      theme: 'light',
      language: 'pl',
    });
    expect(finding!.detail).toMatchObject({ threshold: 4.5, large: false, ratio: 2.32 });
    expect(health.thresholds).toMatchObject({ textContrast: 4.5, largeTextContrast: 3 });
    expect(health.checks.contrast).toMatchObject({ scanned: 1, unmeasured: 0, truncated: false });
  });

  it('names an element without a test id by where it is, which is stable where its text is not', () => {
    mount(`<div data-testid="calendar-view" style="${WHITE_PAGE}"><span class="cal-out cal-day" style="color: #aaaaaa">30</span><p style="color: #aaaaaa">Bez klasy</p></div>`);
    const found = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(found.map((f) => f.objectName)).toEqual(['calendar-view > span.cal-out', 'calendar-view > p']);
    expect(found.map((f) => f.text)).toEqual(['30', 'Bez klasy']);
  });

  it('passes dark text on white', () => {
    mount(`<div style="${WHITE_PAGE}"><p style="color: #1f2430">${ZAZOLC}</p></div>`);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast')).toEqual([]);
    expect(health.checks.contrast.scanned).toBe(1);
  });

  it('passes text just over 4.5:1 and flags text just under it', () => {
    mount(`<div style="${WHITE_PAGE}">
      <p data-testid="over" style="color: #767676">Wystarczy</p>
      <p data-testid="under" style="color: #7f7f7f">Za mało</p></div>`);
    const found = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(found.map((f) => f.objectName)).toEqual(['under']);
  });

  it('judges large text by 3:1: 3.03:1 passes at 24 px and fails at 16 px', () => {
    mount(`<div style="${WHITE_PAGE}">
      <h1 data-testid="big" style="color: #949494; font-size: 24px">Nagłówek żółć</h1>
      <p data-testid="small" style="color: #949494; font-size: 16px">Tekst żółć</p></div>`);
    const found = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(found.map((f) => f.objectName)).toEqual(['small']);
  });

  it('judges 18.66 px bold text as large and 18 px bold as not', () => {
    mount(`<div style="${WHITE_PAGE}">
      <p data-testid="bold-large" style="color: #949494; font-size: 18.66px; font-weight: 700">Pogrubiony</p>
      <p data-testid="bold-small" style="color: #949494; font-size: 18px; font-weight: 700">Pogrubiony</p></div>`);
    const found = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(found.map((f) => f.objectName)).toEqual(['bold-small']);
  });

  it('resolves the background through transparent ancestors', () => {
    mount(`<div style="background-color: #202020"><section><div><p data-testid="on-dark" style="color: #262626">Ciemne na ciemnym</p></div></section></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'contrast').map((f) => f.objectName)).toEqual([
      'on-dark',
    ]);
  });

  it('composites a translucent background over the opaque one under it', () => {
    // Half-black over white is mid grey (3.95:1 against white text): too little for 16 px text.
    mount(`<div style="${WHITE_PAGE}"><div style="background-color: rgba(0, 0, 0, 0.5)"><p data-testid="on-grey" style="color: #ffffff">${ZAZOLC}</p></div></div>`);
    const [finding] = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(finding!.objectName).toBe('on-grey');
    expect(finding!.detail.ratio).toBeCloseTo(3.95, 1);
  });

  it('multiplies in the opacity of the ancestors', () => {
    mount(`<div style="${WHITE_PAGE}"><div style="opacity: 0.4"><p data-testid="faded" style="color: #000000">${ZAZOLC}</p></div></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'contrast').map((f) => f.objectName)).toEqual([
      'faded',
    ]);
  });

  it('skips disabled controls, as WCAG 1.4.3 does', () => {
    mount(`<div style="${WHITE_PAGE}"><button disabled style="color: #aaaaaa"><span>Usuń żółć</span></button>
      <button aria-disabled="true" style="color: #aaaaaa">Zapisz</button></div>`);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast')).toEqual([]);
    expect(health.checks.contrast.scanned).toBe(0);
  });

  it('counts a background it cannot measure and never passes it', () => {
    mount(`<div style="${WHITE_PAGE}"><div style="background-image: linear-gradient(red, blue)"><p style="color: #ffffff">${ZAZOLC}</p></div></div>`);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast')).toEqual([]);
    expect(health.checks.contrast.unmeasured).toBe(1);
    expect(health.checks.contrast.unmeasuredReasons).toEqual({ 'background image': 1 });
  });

  it('counts text under a running animation (a menu fading in) as unmeasured, not as a finding', () => {
    mount(`<div style="${WHITE_PAGE}"><div data-testid="menu" role="menu"><p style="color: #aaaaaa">${ZAZOLC}</p></div><p style="color: #aaaaaa">Poza animacją</p></div>`);
    const menu = document.querySelector('[data-testid="menu"]')!;
    document.getAnimations = (() => [
      { playState: 'running', effect: { target: menu } },
      { playState: 'finished', effect: { target: document.body } },
    ]) as unknown as typeof document.getAnimations;
    try {
      const health = collectLayoutHealth();
      expect(health.checks.contrast.unmeasuredReasons).toEqual({ animating: 1 });
      expect(ofKind(health.findings, 'contrast').map((f) => f.text)).toEqual(['Poza animacją']);
    } finally {
      delete (document as { getAnimations?: unknown }).getAnimations;
    }
  });

  it('counts a page with no opaque background at all as unmeasured', () => {
    mount(`<p style="color: #aaaaaa">${ZAZOLC}</p>`);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast')).toEqual([]);
    expect(health.checks.contrast.unmeasuredReasons).toEqual({ 'no opaque background': 1 });
  });

  it('counts text in a colour it cannot read, and invisible text, as unmeasured', () => {
    mount(`<div style="${WHITE_PAGE}"><p style="color: transparent">Ukryty</p>
      <p style="color: #aaaaaa; background-image: url(x.png)">Obraz</p></div>`);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast')).toEqual([]);
    expect(health.checks.contrast.unmeasuredReasons).toEqual({
      'transparent text': 1,
      'background image': 1,
    });
  });

  it('never prints a secret field’s text', () => {
    mount(`<div style="${WHITE_PAGE}"><p data-secret="true" style="color: #aaaaaa">hasło-żółć</p></div>`);
    const [finding] = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(finding!.text).toBe('•••');
  });

  it('cuts long text to 60 characters', () => {
    mount(`<div style="${WHITE_PAGE}"><p style="color: #aaaaaa">${'ż'.repeat(100)}</p></div>`);
    const [finding] = ofKind(collectLayoutHealth().findings, 'contrast');
    expect(finding!.text).toHaveLength(60);
    expect(finding!.text.endsWith('…')).toBe(true);
  });

  it('stops at the element limit and says so', () => {
    const spans = Array.from({ length: 300 }, (_, i) => `<span>zażółć ${i}</span>`).join('');
    mount(`<div style="${WHITE_PAGE}; color: #000000">${spans}</div>`);
    const health = collectLayoutHealth({ maxTextElements: 100 });
    expect(health.checks.contrast.scanned).toBe(100);
    expect(health.checks.contrast.truncated).toBe(true);
  });

  it('keeps at most the asked number of findings per kind', () => {
    const spans = Array.from({ length: 30 }, (_, i) => `<span style="color: #aaaaaa">zażółć ${i}</span>`).join('');
    mount(`<div style="${WHITE_PAGE}">${spans}</div>`);
    expect(ofKind(collectLayoutHealth({ maxFindingsPerKind: 5 }).findings, 'contrast')).toHaveLength(5);
  });
});

describe('target size', () => {
  function phoneButtons(): void {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<div>
      <button data-testid="small">Usuń</button>
      <button data-testid="big">Zapisz żółć</button></div>`);
    setRect(document.querySelector('[data-testid="small"]')!, 0, 0, 32, 32);
    setRect(document.querySelector('[data-testid="big"]')!, 0, 50, 120, 48);
  }

  it('flags an interactive target under 44 px at phone width', () => {
    phoneButtons();
    const health = collectLayoutHealth();
    const found = ofKind(health.findings, 'target-size');
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ objectName: 'small', text: 'Usuń', rule: FINDING_RULES['target-size'] });
    expect(found[0]!.detail).toEqual({ width: 32, height: 32, min: 44 });
    expect(health.checks.targets).toEqual({ scanned: 2, truncated: false, byArea: [], cut: [] });
    expect(health.thresholds).toMatchObject({ touchTargetPx: 44, touchTargetSource: 'design-md' });
  });

  it('measures nothing outside the phone layout, and says so', () => {
    phoneButtons();
    document.documentElement.setAttribute('data-mobile-shell', 'false');
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'target-size')).toEqual([]);
    expect(health.checks.targets).toEqual({ skipped: 'not the phone layout' });
  });

  it('measures a checkbox by its label, not by the box inside it', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<label data-testid="row"><input type="checkbox" data-testid="box" /> Zażółć</label>`);
    setRect(document.querySelector('[data-testid="box"]')!, 8, 17, 13, 13);
    setRect(document.querySelector('[data-testid="row"]')!, 0, 0, 200, 48);
    expect(ofKind(collectLayoutHealth().findings, 'target-size')).toEqual([]);
  });

  it('flags a checkbox with no label around it', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<input type="checkbox" data-testid="bare" aria-label="Zaznacz" />`);
    setRect(document.querySelector('[data-testid="bare"]')!, 0, 0, 13, 13);
    expect(ofKind(collectLayoutHealth().findings, 'target-size').map((f) => f.objectName)).toEqual(['bare']);
  });

  it('exempts a link inside a sentence and measures a link on its own', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<p>Zobacz <a href="#x" data-testid="inline">dokumentację</a> aby dowiedzieć się więcej.</p>
      <nav><a href="#y" data-testid="alone">Strona główna</a></nav>`);
    setRect(document.querySelector('[data-testid="inline"]')!, 0, 0, 90, 18);
    setRect(document.querySelector('[data-testid="alone"]')!, 0, 40, 90, 20);
    expect(ofKind(collectLayoutHealth().findings, 'target-size').map((f) => f.objectName)).toEqual(['alone']);
  });

  it('exempts inline wiki-link, tag, footnote, and macro controls inside prose while flagging sibling date/priority chips and standalone buttons', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<p>Zobacz <span class="inline-wiki-link-wrap"><button type="button" class="inline-link wiki-link" data-testid="wiki-in-p">Zażółć</button></span> dziś.</p>
      <div class="block-content">
        <button type="button" class="task-priority" data-testid="priority-sibling">A</button>
        <div class="block-text">Notatka <button type="button" class="inline-tag" data-testid="tag-in-block">#pilne</button> <button type="button" class="inline-footnote-ref" data-testid="fn-in-block">1</button> <button type="button" class="m9b-macro-chip" data-testid="macro-in-block">macro</button></div>
        <button type="button" class="b-chip b-chip--interactive block-chip" data-testid="date-chip-sibling">2026-12-21</button>
      </div>
      <div class="toolbar"><button type="button" class="inline-link" data-testid="standalone-inline-btn">Poza tekstem</button></div>`);
    for (const [id, y] of [
      ['wiki-in-p', 0],
      ['priority-sibling', 30],
      ['tag-in-block', 30],
      ['fn-in-block', 30],
      ['macro-in-block', 30],
      ['date-chip-sibling', 30],
      ['standalone-inline-btn', 80],
    ] as const) {
      setRect(document.querySelector(`[data-testid="${id}"]`)!, 0, y, 60, 20);
    }
    expect(ofKind(collectLayoutHealth().findings, 'target-size').map((f) => f.objectName)).toEqual([
      'priority-sibling',
      'date-chip-sibling',
      'standalone-inline-btn',
    ]);
  });

  it('skips disabled controls, controls that take no pointer and hidden ones', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<button disabled data-testid="a">A</button>
      <button style="pointer-events: none" data-testid="b">B</button>
      <button hidden data-testid="c">C</button>`);
    for (const id of ['a', 'b', 'c']) {
      setRect(document.querySelector(`[data-testid="${id}"]`)!, 0, 0, 20, 20);
    }
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'target-size')).toEqual([]);
    expect(health.checks.targets).toEqual({ scanned: 0, truncated: false, byArea: [], cut: [] });
  });

  it('measures elements that act as controls through their role', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<div role="menuitem" data-testid="item">Kopiuj</div>`);
    setRect(document.querySelector('[data-testid="item"]')!, 0, 0, 200, 30);
    expect(ofKind(collectLayoutHealth().findings, 'target-size').map((f) => f.objectName)).toEqual(['item']);
  });

  it('follows --brulion-touch-target when the stylesheet defines it: 44 px no longer passes 48', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    document.documentElement.style.setProperty('--brulion-touch-target', '48px');
    mount(`<button data-testid="b44">Zapisz</button>`);
    setRect(document.querySelector('[data-testid="b44"]')!, 0, 0, 44, 44);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'target-size')).toHaveLength(1);
    expect(health.thresholds).toMatchObject({ touchTargetPx: 48, touchTargetSource: 'token' });
  });

  /** jsdom presses nothing: the `:active` state is given, and the transform as engines compute it. */
  function pill(pressed: boolean, scale = 0.96): void {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    document.documentElement.style.setProperty('--brulion-press-scale', '0.96');
    mount(
      `<button data-testid="pill" style="transform: matrix(${scale}, 0, 0, ${scale}, 0, 0)">Żółw</button>`,
    );
    const el = document.querySelector<HTMLElement>('[data-testid="pill"]')!;
    setRect(el, 0, 0, 100 * scale, 44 * scale);
    const matches = el.matches.bind(el);
    vi.spyOn(el, 'matches').mockImplementation((selector: string) =>
      selector === ':active' ? pressed : matches(selector),
    );
  }

  it('judges a pressed control without the press scale', () => {
    pill(true);
    expect(ofKind(collectLayoutHealth().findings, 'target-size')).toEqual([]);
  });

  it('judges a pressed control on its way to the press scale without it', () => {
    pill(true, 0.98);
    expect(ofKind(collectLayoutHealth().findings, 'target-size')).toEqual([]);
  });

  it.each([
    ['not pressed', false, 0.96, 42.2],
    ['pressed, but smaller than a press makes it', true, 0.5, 22],
  ])('judges a control made small by another transform by what is drawn: %s', (_, pressed, scale, height) => {
    pill(pressed, scale);
    const found = ofKind(collectLayoutHealth().findings, 'target-size');
    expect(found.map((f) => f.detail)).toEqual([{ width: 100 * scale, height, min: 44 }]);
  });

  it('passes 44 px exactly and 43.6 px, and fails 43.4 px', () => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mount(`<button data-testid="a">A</button><button data-testid="b">B</button><button data-testid="c">C</button>`);
    setRect(document.querySelector('[data-testid="a"]')!, 0, 0, 44, 44);
    setRect(document.querySelector('[data-testid="b"]')!, 0, 0, 43.6, 44);
    setRect(document.querySelector('[data-testid="c"]')!, 0, 0, 44, 43.4);
    expect(ofKind(collectLayoutHealth().findings, 'target-size').map((f) => f.objectName)).toEqual(['c']);
  });
});

describe('controls reachable only by hover', () => {
  const REVEAL = `.row:hover .act { opacity: 1; }`;

  function row(extra = ''): void {
    document.head.innerHTML = `<style>${REVEAL}${extra}</style>`;
    mount(`<div class="row" style="opacity: 1">Wiersz żółć
      <button class="act" data-testid="row-check" style="opacity: 0">Zaznacz</button></div>`);
  }

  it('flags a control a stylesheet shows on :hover alone, where there is no hover', () => {
    mockMedia((query) => query.includes('hover: none'));
    row();
    const health = collectLayoutHealth();
    const found = ofKind(health.findings, 'hover-only');
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ objectName: 'row-check', rule: FINDING_RULES['hover-only'] });
    expect(found[0]!.detail).toEqual({ hiddenBy: 'opacity', revealedBy: '.row:hover .act' });
    expect(health.checks.hoverOnly).toMatchObject({ mode: 'touch-device', unreadableSheets: 0 });
  });

  it('judges a desktop window at phone width as the phone would (the shell is the phone’s)', () => {
    mockMedia((query) => query.includes('hover: hover'));
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    row();
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'hover-only')).toHaveLength(1);
    expect(health.checks.hoverOnly).toMatchObject({ mode: 'phone-shell' });
  });

  it('does nothing where a pointer can hover, and says so', () => {
    mockMedia((query) => query.includes('hover: hover'));
    row();
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'hover-only')).toEqual([]);
    expect(health.checks.hoverOnly).toEqual({ skipped: 'pointer can hover' });
  });

  it('ignores a reveal that only applies under (hover: hover)', () => {
    mockMedia((query) => query.includes('hover: none'));
    document.head.innerHTML = `<style>@media (hover: hover) { ${REVEAL} }</style>`;
    mount(`<div class="row">Wiersz<button class="act" style="opacity: 0">Zaznacz</button></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'hover-only')).toEqual([]);
  });

  it('flags a reveal inside an @media block that does apply, and into an @supports block', () => {
    mockMedia((query) => query.includes('hover: none') || query === '(min-width: 1px)');
    document.head.innerHTML = `<style>@media (min-width: 1px) { @supports (display: grid) { ${REVEAL} } }</style>`;
    mount(`<div class="row">Wiersz<button class="act" style="opacity: 0">Zaznacz</button></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'hover-only')).toHaveLength(1);
  });

  it('does not flag a control that is visible at rest', () => {
    mockMedia((query) => query.includes('hover: none'));
    document.head.innerHTML = `<style>${REVEAL}</style>`;
    mount(`<div class="row">Wiersz<button class="act" data-testid="shown">Zaznacz</button></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'hover-only')).toEqual([]);
  });

  it('does not flag a control hidden by a closed container', () => {
    mockMedia((query) => query.includes('hover: none'));
    document.head.innerHTML = `<style>${REVEAL}</style>`;
    mount(`<div class="closed" style="display: none"><div class="row"><button class="act" style="opacity: 0">Zaznacz</button></div></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'hover-only')).toEqual([]);
  });

  it('does not read a :not(:hover) rule as a reveal', () => {
    mockMedia((query) => query.includes('hover: none'));
    document.head.innerHTML = `<style>.row:not(:hover) .act { opacity: 1; }</style>`;
    mount(`<div class="row"><button class="act" style="opacity: 0">Zaznacz</button></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'hover-only')).toEqual([]);
  });

  it('flags the controls inside a hidden group once each', () => {
    mockMedia((query) => query.includes('hover: none'));
    document.head.innerHTML = `<style>.msg:hover .tools { opacity: 1; } .msg:focus-within .tools { opacity: 1; }</style>`;
    mount(`<div class="msg">Wiadomość żółć
      <div class="tools" style="opacity: 0"><button data-testid="copy">Kopiuj</button><button data-testid="edit">Edytuj</button></div></div>`);
    const found = ofKind(collectLayoutHealth().findings, 'hover-only');
    expect(found.map((f) => f.objectName)).toEqual(['copy', 'edit']);
    expect(found[0]!.detail.revealedBy).toBe('.msg:hover .tools');
  });

  it('skips a disabled control', () => {
    mockMedia((query) => query.includes('hover: none'));
    document.head.innerHTML = `<style>${REVEAL}</style>`;
    mount(`<div class="row"><button class="act" disabled style="opacity: 0">Zaznacz</button></div>`);
    expect(ofKind(collectLayoutHealth().findings, 'hover-only')).toEqual([]);
  });
});

describe('unresolved placeholders', () => {
  it('flags an aria-label that still holds {name}', () => {
    mount(`<button aria-label="Usuń {name}" data-testid="del">x</button>`);
    const health = collectLayoutHealth();
    const found = ofKind(health.findings, 'placeholder');
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ objectName: 'del', text: 'Usuń {name}', rule: FINDING_RULES.placeholder });
    expect(found[0]!.detail).toEqual({ placeholder: 'name', in: 'aria-label' });
  });

  it('flags visible text with a placeholder, and the title, placeholder and alt attributes', () => {
    mount(`<p data-testid="msg">Zamieniono {count} wystąpień</p>
      <span title="Zażółć {date}">a</span><input placeholder="Szukaj w {folder}" /><img alt="Okładka {title}" />`);
    const found = ofKind(collectLayoutHealth().findings, 'placeholder');
    expect(found.map((f) => f.detail.placeholder)).toEqual(['count', 'date', 'folder', 'title']);
    expect(found.map((f) => f.detail.in)).toEqual(['text', 'title', 'placeholder', 'alt']);
  });

  it('ignores a note template’s {{date}}, braces with spaces and a number', () => {
    mount(`<p>Szablon {{date}}</p><p>{ count }</p><p>{1}</p>`);
    expect(ofKind(collectLayoutHealth().findings, 'placeholder')).toEqual([]);
  });

  it('ignores what the user wrote: blocks, editable text, code and preformatted text', () => {
    mount(`<div data-block-id="b1"><span class="block-text">Wstaw {count}</span></div>
      <div contenteditable="true">Edytuj {name}</div>
      <pre>{literal}</pre><code>{code}</code><kbd>{key}</kbd>
      <div data-user-text="true"><p>{agent}</p></div><textarea>{typed}</textarea>`);
    expect(ofKind(collectLayoutHealth().findings, 'placeholder')).toEqual([]);
  });

  it('ignores a placeholder in text that is not shown', () => {
    mount(`<p hidden>{count}</p>`);
    expect(ofKind(collectLayoutHealth().findings, 'placeholder')).toEqual([]);
  });
});

describe('the probe as a whole', () => {
  it('keeps the geometry the older probes reported', () => {
    mockViewport(1200, 800);
    mount(`<div role="menu" data-testid="block-menu" data-placement="above">
      <button role="menuitem" data-testid="copy">Kopiuj</button></div>`);
    const menu = document.querySelector('[data-testid="block-menu"]')!;
    const copy = document.querySelector('[data-testid="copy"]')!;
    setRect(menu, 120, 200, 220, 140);
    setRect(copy, 128, 210, 204, 32);
    document.elementFromPoint = vi.fn(() => copy);
    const health = collectLayoutHealth();
    expect(health).toMatchObject({
      scrollWidth: 1200,
      clientWidth: 1200,
      overflow: false,
      renderError: null,
      overflowing: [],
      clippedPopups: [],
    });
    expect(health.popups[0]).toMatchObject({
      objectName: 'block-menu',
      role: 'menu',
      placement: 'above',
      clippedEdges: [],
      obscuredItems: [],
      coveredBy: [],
      clippedByAncestors: [],
    });
    expect(health.bodyLength).toBeGreaterThan(0);
    expect(health.probeMs).toBeGreaterThanOrEqual(0);
  });

  it('lists the elements that make the page overflow sideways', () => {
    mockViewport(400, 800);
    Object.defineProperty(document.documentElement, 'scrollWidth', { value: 640, configurable: true });
    mount(`<div class="wide card" data-testid="wide">Szeroki żółć</div><div data-testid="narrow">Wąski</div>`);
    setRect(document.querySelector('[data-testid="wide"]')!, 0, 0, 640, 40);
    setRect(document.querySelector('[data-testid="narrow"]')!, 0, 50, 300, 40);
    const health = collectLayoutHealth();
    expect(health.overflow).toBe(true);
    expect(health.overflowing).toEqual([
      { tag: 'div', testid: 'wide', cls: 'wide.card', right: 640, width: 640 },
    ]);
  });

  it('reports a render error', () => {
    mount(`<div data-testid="render-error">Błąd renderowania: żółć</div>`);
    expect(collectLayoutHealth().renderError).toBe('Błąd renderowania: żółć');
  });
});

describe('popups', () => {
  function popup(): { menu: Element; item: Element } {
    mockViewport(412, 915);
    mount(`<div data-testid="host"><div role="menu" data-testid="zoom-menu">
      <button role="menuitem" data-testid="zoom-100">100%</button></div></div>
      <div data-testid="mobile-pill"></div>`);
    const menu = document.querySelector('[data-testid="zoom-menu"]')!;
    const item = document.querySelector('[data-testid="zoom-100"]')!;
    setRect(menu, 100, 700, 200, 120);
    setRect(item, 108, 710, 180, 40);
    setRect(document.querySelector('[data-testid="host"]')!, 0, 0, 412, 915);
    setRect(document.querySelector('[data-testid="mobile-pill"]')!, 8, 800, 396, 60);
    return { menu, item };
  }

  it('flags a popup the phone’s pill is drawn over (the safe area is the window minus fixed chrome)', () => {
    const { item } = popup();
    const pill = document.querySelector('[data-testid="mobile-pill"]')!;
    document.elementFromPoint = vi.fn((_x: number, y: number) => (y >= 800 ? pill : item));
    const health = collectLayoutHealth();
    expect(health.popups[0]!.coveredBy).toEqual(['mobile-pill']);
    expect(health.clippedPopups).toHaveLength(1);
  });

  it('lets a popup that is above the pill cover it', () => {
    const { menu, item } = popup();
    document.elementFromPoint = vi.fn(() => menu.contains(item) ? item : menu);
    const health = collectLayoutHealth();
    expect(health.popups[0]!.coveredBy).toEqual([]);
    expect(health.clippedPopups).toEqual([]);
  });

  it('flags a popup cut off by a scrolling ancestor (the PDF zoom menu in its toolbar)', () => {
    const { item } = popup();
    const host = document.querySelector('[data-testid="host"]') as HTMLElement;
    host.style.overflow = 'auto';
    setRect(host, 0, 0, 412, 740);
    document.elementFromPoint = vi.fn(() => item);
    const health = collectLayoutHealth();
    expect(health.popups[0]!.clippedByAncestors).toEqual(['host:bottom']);
    expect(health.clippedPopups).toHaveLength(1);
  });

  it('does not blame a clipping ancestor for a fixed popup', () => {
    const { menu, item } = popup();
    const host = document.querySelector('[data-testid="host"]') as HTMLElement;
    host.style.overflow = 'hidden';
    (menu as HTMLElement).style.position = 'fixed';
    setRect(host, 0, 0, 412, 300);
    document.elementFromPoint = vi.fn(() => item);
    expect(collectLayoutHealth().popups[0]!.clippedByAncestors).toEqual([]);
  });

  it('inspectPopup measures one popup for the Node-side judge, with the same two new signals', () => {
    const { item } = popup();
    const pill = document.querySelector('[data-testid="mobile-pill"]')!;
    const host = document.querySelector('[data-testid="host"]') as HTMLElement;
    host.style.overflow = 'auto';
    setRect(host, 0, 0, 412, 740);
    document.elementFromPoint = vi.fn((_x: number, y: number) => (y >= 800 ? pill : item));
    const raw = inspectPopup('[data-testid="zoom-menu"]')!;
    expect(raw.objectName).toBe('zoom-menu');
    expect(raw.viewport).toEqual({ width: 412, height: 915 });
    expect(raw.rect).toMatchObject({ left: 100, top: 700, width: 200, height: 120 });
    expect(raw.items).toEqual([
      { objectName: 'zoom-100', text: '100%', visible: true, enabled: true, onScreen: true, obscured: false },
    ]);
    expect(raw.coveredBy).toEqual(['mobile-pill']);
    expect(raw.clippedByAncestors).toEqual(['host:bottom']);
    expect(inspectPopup('[data-testid="missing"]')).toBeNull();
  });
});

describe('visually hidden text', () => {
  afterEach(() => {
    for (const key of ['clientWidth', 'clientHeight', 'scrollWidth'] as const) {
      Object.defineProperty(document.documentElement, key, { value: 0, configurable: true });
    }
  });

  it('skips visually hidden .sr-only text (1×1, clipped) that is never drawn', () => {
    mockViewport(412, 915);
    mount(`<div style="${WHITE_PAGE}">
      <span data-testid="sr-clip" style="position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); color: #cccccc">Krok 2 z 4 żółć</span>
      <span data-testid="sr-path" style="position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); color: #cccccc">Krok 3 z 4</span>
      <p data-testid="visible" style="color: #cccccc">Widoczny tekst</p></div>`);
    for (const id of ['sr-clip', 'sr-path']) {
      setRect(document.querySelector(`[data-testid="${id}"]`)!, 10, 10, 1, 1);
    }
    setRect(document.querySelector('[data-testid="visible"]')!, 10, 40, 200, 20);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast').map((f) => f.objectName)).toEqual(['visible']);
    expect(health.checks.contrast.scanned).toBe(1);
  });

  it('still probes a small visible element that is not clipped', () => {
    mockViewport(412, 915);
    mount(`<div style="${WHITE_PAGE}"><span data-testid="dot" style="color: #cccccc">1</span></div>`);
    setRect(document.querySelector('[data-testid="dot"]')!, 10, 10, 1, 1);
    expect(ofKind(collectLayoutHealth().findings, 'contrast').map((f) => f.objectName)).toEqual(['dot']);
  });

  it('skips text and controls nested inside a visually hidden .sr-only ancestor (such as <table class="sr-only">)', () => {
    mockViewport(412, 915);
    mount(`<div style="${WHITE_PAGE}">
      <table data-testid="sr-table" style="position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0);">
        <tbody><tr><td data-testid="sr-cell" style="color: #cccccc">Ukryta komórka żółć</td></tr></tbody>
      </table>
      <span data-testid="sr-space" style="position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); color: #cccccc">Spacje</span>
      <p data-testid="visible" style="color: #cccccc">Widoczny tekst</p>
    </div>`);
    setRect(document.querySelector('[data-testid="sr-table"]')!, 10, 10, 1, 1);
    setRect(document.querySelector('[data-testid="sr-cell"]')!, 10, 10, 80, 18);
    setRect(document.querySelector('[data-testid="sr-space"]')!, 10, 10, 1, 1);
    setRect(document.querySelector('[data-testid="visible"]')!, 10, 40, 200, 20);
    const health = collectLayoutHealth();
    expect(ofKind(health.findings, 'contrast').map((f) => f.objectName)).toEqual(['visible']);
  });
});

describe('a control drawn small whose touch area is larger', () => {
  /** jsdom hit-tests nothing: the areas here are what `elementFromPoint` answers, topmost first. */
  function mockHits(areas: ReadonlyArray<readonly [string, number, number, number, number]>): void {
    document.elementFromPoint = (x: number, y: number) => {
      const found = areas.find(
        ([, left, top, width, height]) => x >= left && x < left + width && y >= top && y < top + height,
      );
      return found ? document.querySelector(`[data-testid="${found[0]}"]`) : document.body;
    };
  }

  function phone(html: string): void {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mockViewport(360, 800);
    mount(html);
  }

  const small = () => ofKind(collectLayoutHealth().findings, 'target-size').map((f) => f.objectName);

  afterEach(() => {
    Reflect.deleteProperty(document, 'elementFromPoint');
  });

  it('passes when a hit test finds it on the whole 44 px square', () => {
    phone('<button data-testid="x">×</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    mockHits([['x', 88, 88, 44, 44]]);
    expect(small()).toEqual([]);
  });

  it('fails when a corner of the square is not its own', () => {
    phone('<button data-testid="x">×</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    mockHits([['x', 88, 92, 44, 36]]);
    expect(small()).toEqual(['x']);
  });

  it("fails when another control's area reaches into the square", () => {
    phone('<button data-testid="x">×</button><button data-testid="y">Żółw</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    setRect(document.querySelector('[data-testid="y"]')!, 125, 88, 60, 44);
    // The small one is drawn on top of its neighbour's left edge.
    mockHits([
      ['x', 88, 88, 44, 44],
      ['y', 125, 88, 60, 44],
    ]);
    expect(small()).toEqual(['x']);
  });

  it("judges a control another control's area covers whole, and that control too", () => {
    phone('<button data-testid="a">×</button><button data-testid="b">Żółw</button>');
    setRect(document.querySelector('[data-testid="a"]')!, 100, 100, 20, 20);
    setRect(document.querySelector('[data-testid="b"]')!, 130, 100, 30, 20);
    // B's enlarged area lies over all of A.
    mockHits([['b', 90, 78, 92, 64]]);
    expect(small()).toEqual(['a', 'b']);
  });

  it('judges a control another control covers', () => {
    phone('<button data-testid="x">×</button><button data-testid="y">Żółw</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    setRect(document.querySelector('[data-testid="y"]')!, 60, 60, 120, 120);
    mockHits([['y', 60, 60, 120, 120]]);
    expect(small()).toEqual(['x']);
  });

  it("judges a control under the phone's pill", () => {
    phone('<button data-testid="x">×</button><nav data-testid="mobile-pill"></nav>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 740, 20, 20);
    mockHits([['mobile-pill', 0, 700, 360, 100]]);
    expect(small()).toEqual(['x']);
  });

  it.each([
    ['inside the window', '<div role="dialog" data-testid="over"></div>'],
    ['on the scrim around the window', '<div data-testid="over"><div role="dialog" data-testid="sheet"></div></div>'],
    ['on the scrim before the window', '<div aria-hidden="true" data-testid="over"></div><aside role="dialog" data-testid="sheet"></aside>'],
  ])('does not judge a control under an open window: %s', (_where, overlay) => {
    phone(`<button data-testid="x">×</button>${overlay}`);
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    for (const el of document.querySelectorAll('[data-testid="over"], [data-testid="sheet"]')) {
      setRect(el, 0, 0, 360, 800);
    }
    mockHits([['over', 0, 0, 360, 800]]);
    expect(small()).toEqual([]);
  });

  it('judges a control under an enlarged area that spills out of a window', () => {
    phone('<button data-testid="x">×</button><div role="listbox" data-testid="list"><button data-testid="y">Żółw</button></div>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    setRect(document.querySelector('[data-testid="list"]')!, 0, 200, 360, 100);
    setRect(document.querySelector('[data-testid="y"]')!, 0, 200, 360, 44);
    mockHits([['y', 0, 80, 360, 164]]);
    expect(small()).toEqual(['x']);
  });

  it('tests a wide, low control to the ends of its area, not only in the middle', () => {
    phone('<button data-testid="x">Żółty staw</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 20, 100, 200, 20);
    mockHits([['x', 98, 88, 44, 44]]);
    expect(small()).toEqual(['x']);
    mockHits([['x', 20, 88, 200, 44]]);
    expect(small()).toEqual([]);
  });

  it('passes an area grown upwards only, from the bottom edge', () => {
    phone('<button data-testid="x">W trakcie</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 72, 20);
    mockHits([['x', 100, 76, 72, 44]]);
    expect(small()).toEqual([]);
  });

  it('fails an area grown downwards only', () => {
    phone('<button data-testid="x">W trakcie</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 72, 20);
    mockHits([['x', 100, 100, 72, 44]]);
    expect(small()).toEqual(['x']);
  });

  it('stops at its time budget and says that it was cut', () => {
    phone('<button data-testid="x">×</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    mockHits([]);
    let clock = 0;
    const spy = vi.spyOn(performance, 'now').mockImplementation(() => (clock += 10));
    try {
      const health = collectLayoutHealth({ budgetMs: 1 });
      expect(health.checks.targets).toEqual({ scanned: 0, truncated: true, byArea: [], cut: [] });
    } finally {
      spy.mockRestore();
    }
  });

  it('does not count a neighbour that an open window covers', () => {
    phone('<button data-testid="x">×</button><button data-testid="y">Żółw</button><div role="dialog" data-testid="over"></div>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    // Just below the small one's area, within what it would need itself.
    setRect(document.querySelector('[data-testid="y"]')!, 90, 134, 60, 8);
    setRect(document.querySelector('[data-testid="over"]')!, 0, 133, 360, 600);
    mockHits([
      ['x', 88, 88, 44, 44],
      ['over', 0, 133, 360, 600],
    ]);
    expect(small()).toEqual([]);
  });

  it('names what passes by its area alone, so that a reader knows it was judged', () => {
    phone('<button data-testid="x">Żółw</button><button data-testid="y">Staw</button>');
    setRect(document.querySelector('[data-testid="x"]')!, 100, 100, 20, 20);
    setRect(document.querySelector('[data-testid="y"]')!, 200, 100, 80, 44);
    mockHits([['x', 88, 88, 44, 44]]);
    expect(collectLayoutHealth().checks.targets).toEqual({
      scanned: 2,
      truncated: false,
      byArea: [{ objectName: 'x', text: 'Żółw' }],
      cut: [],
    });
  });

  describe('with a part of its area out of view', () => {
    const at = (testid: string) => document.querySelector(`[data-testid="${testid}"]`)!;

    /** What a scrolling area still scrolls: up to its start (`above`) and to its end (`below`). */
    function setScroll(testid: string, above: number, below: number, sideways = [0, 0]): void {
      const el = at(testid);
      const { width, height } = el.getBoundingClientRect();
      const [before = 0, after = 0] = sideways;
      for (const [key, value] of [
        ['clientWidth', width],
        ['scrollWidth', before + width + after],
        ['scrollLeft', before],
        ['clientHeight', height],
        ['scrollHeight', above + height + below],
        ['scrollTop', above],
      ] as const) {
        Object.defineProperty(el, key, { value, configurable: true });
      }
    }

    /** A list at (0, 100), 360×400 px (to y = 500) unless said otherwise. */
    function phoneList(inside: string, above: number, below: number, height = 400): void {
      phone(`<div data-testid="list" style="overflow-x: hidden; overflow-y: auto">${inside}</div>`);
      setRect(at('list'), 0, 100, 360, height);
      setScroll('list', above, below);
    }

    /** A control drawn 20×20 px in the middle of a 44 px square. */
    function drawIn(testid: string, left: number, top: number): void {
      setRect(at(testid), left + 12, top + 12, 20, 20);
    }

    function judged(): { small: string[]; cut: string[] } {
      const { findings, checks } = collectLayoutHealth();
      const cut = 'cut' in checks.targets ? checks.targets.cut.map((name) => name.objectName) : [];
      return { small: ofKind(findings, 'target-size').map((f) => f.objectName), cut };
    }

    const LATER = { small: [], cut: ['x'] };
    const SMALL = { small: ['x'], cut: [] };

    it.each([
      ['a scroll clears it', 436, 0, 14, LATER],
      ['a scroll clears it, and the first pixel the footer has a part of', 435.6, 0, 14, LATER],
      ['the scroll left is a pixel too short', 436, 60, 13, SMALL],
      ['the list is at its end', 436, 60, 0, SMALL],
    ])('under a sticky footer: %s', (_what, top, above, below, expected) => {
      // The accent colours of the introduction in a window 656 px high.
      phoneList(
        '<button data-testid="x">Żółty</button><footer data-testid="bar" style="position: sticky; bottom: 0"></footer>',
        above,
        below,
      );
      drawIn('x', 88, 406);
      setRect(at('bar'), 0, top, 360, 500 - top);
      mockHits([
        ['bar', 0, top, 360, 500 - top],
        ['x', 88, 406, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it.each([
      ['the bottom edge: a scroll brings it in', 470, 0, 14, LATER],
      ['the bottom edge: the scroll left is a pixel too short', 470, 60, 13, SMALL],
      ['the bottom edge: the list is at its end', 470, 60, 0, SMALL],
      ['the top edge: a scroll brings it in', 86, 14, 0, LATER],
      ['the top edge: the list is at its start', 86, 0, 60, SMALL],
    ])('past %s', (_what, top, above, below, expected) => {
      phoneList('<button data-testid="x">Żółty</button>', above, below);
      drawIn('x', 88, top);
      mockHits([['x', 88, Math.max(top, 100), 44, 30]]);
      expect(judged()).toEqual(expected);
    });

    it("past the list's edge at which it is placed without being held there", () => {
      phoneList('<button data-testid="x" style="position: absolute; bottom: 0">Żółty</button>', 0, 12);
      drawIn('x', 88, 468);
      mockHits([['x', 88, 468, 44, 32]]);
      expect(judged()).toEqual(LATER);
    });

    it("past the bottom edge of a list that ends in the middle of a pixel: that pixel is the control's", () => {
      phoneList('<button data-testid="x">Żółty</button>', 0, 13);
      setRect(at('list'), 0, 100.4, 360, 400);
      drawIn('x', 88, 470);
      mockHits([['x', 88, 470, 44, 30.4]]);
      expect(judged()).toEqual(LATER);
    });

    it.each([
      ['bottom', 760, 760, 0, 4, LATER],
      ['bottom, and the list is a pixel short of it', 760, 760, 60, 3, SMALL],
      ['top', -4, 0, 4, 0, LATER],
      ['top, and the list is a pixel short of it', -4, 0, 3, 60, SMALL],
    ])('past the edge of the window, in a list that goes on beyond it: %s', (_what, top, seen, above, below, expected) => {
      phoneList('<button data-testid="x">Żółty</button>', above, below);
      // (jsdom has no `visible` of its own: without it the page would be an area that cuts.)
      document.documentElement.style.cssText = 'overflow-x: visible; overflow-y: visible';
      setRect(at('list'), 0, -50, 360, 900);
      setScroll('list', above, below);
      drawIn('x', 88, top);
      mockHits([['x', 88, seen, 44, 40]]);
      expect(judged()).toEqual(expected);
    });

    it('past the border of a list, which shows nothing of it', () => {
      phone('<div data-testid="list" style="overflow-x: auto; overflow-y: auto"><button data-testid="x">Żółty</button></div>');
      setRect(at('list'), 10, 110, 340, 380);
      setScroll('list', 6, 0, [6, 0]);
      setRect(at('list'), 0, 100, 360, 400);
      for (const side of ['clientLeft', 'clientTop']) {
        Object.defineProperty(at('list'), side, { value: 10, configurable: true });
      }
      drawIn('x', 4, 104);
      mockHits([['x', 10, 110, 38, 38]]);
      expect(judged()).toEqual(LATER);
    });

    it('takes a last pixel of a list for the rounding it is, not for a scroll left', () => {
      phoneList('<button data-testid="x">Żółty</button>', 60, 1);
      drawIn('x', 88, 457);
      mockHits([['x', 88, 457, 44, 43]]);
      expect(judged()).toEqual(SMALL);
      setScroll('list', 60, 2);
      expect(judged()).toEqual(LATER);
    });

    it('still finds a control whose area in view is not its own', () => {
      phoneList('<button data-testid="x">Żółty</button>', 60, 60);
      drawIn('x', 88, 470);
      mockHits([['x', 100, 482, 20, 18]]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['in the middle', 200, 'static'],
      ['at its edge just now', 446, 'absolute; bottom: 0'],
    ])('still finds a control that something in the list lies over, scrolled wherever: %s', (_what, top, position) => {
      phoneList(
        `<button data-testid="x">Żółty</button><span data-testid="label" style="position: ${position}">żaba</span>`,
        60,
        60,
      );
      drawIn('x', 88, top);
      setRect(at('label'), 88, top + 34, 80, 20);
      mockHits([
        ['label', 88, top + 34, 80, 20],
        ['x', 88, top, 44, 44],
      ]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['43 px between them: never in view whole', 143, SMALL],
      ['44 px between them', 144, LATER],
    ])('between a sticky header and a sticky footer, %s', (_what, footer, expected) => {
      phoneList(
        `<header data-testid="head" style="position: sticky; top: 0"></header><button data-testid="x">Żółty</button>
        <footer data-testid="foot" style="position: sticky; bottom: 0"></footer>`,
        60,
        60,
        footer - 36,
      );
      // The header is over the list down to y = 136, the footer from `footer` + 36 on.
      setRect(at('head'), 0, 100, 360, 36);
      setRect(at('foot'), 0, footer + 36, 360, 28);
      drawIn('x', 88, 150);
      mockHits([
        ['head', 0, 100, 360, 36],
        ['foot', 0, footer + 36, 360, 28],
        ['x', 88, 150, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it.each([
      ['a scroll clears both', 50, LATER],
      ['the scroll left clears one of them', 49, SMALL],
    ])('under two bars, one below the other: %s', (_what, above, expected) => {
      phoneList(
        `<header data-testid="head" style="position: sticky; top: 0"></header>
        <nav data-testid="tabs" style="position: sticky; top: 30px"></nav><button data-testid="x">Żółty</button>`,
        above,
        0,
      );
      setRect(at('head'), 0, 100, 360, 30);
      setRect(at('tabs'), 0, 130, 360, 30);
      drawIn('x', 88, 110);
      mockHits([
        ['head', 0, 100, 360, 30],
        ['tabs', 0, 130, 360, 30],
        ['x', 88, 110, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it('finds one in a list too low for it, however far that scrolls', () => {
      phoneList('<button data-testid="x">Żółty</button>', 500, 500, 40);
      drawIn('x', 88, 98);
      mockHits([['x', 88, 100, 44, 40]]);
      expect(judged()).toEqual(SMALL);
    });

    it('finds one whose area a box that does not scroll cuts off, in a list that does', () => {
      phoneList(
        '<div data-testid="row" style="overflow-x: hidden; overflow-y: hidden"><button data-testid="x">Żółty</button></div>',
        60,
        60,
      );
      setRect(at('row'), 0, 200, 360, 30);
      setScroll('row', 0, 14);
      drawIn('x', 88, 193);
      mockHits([['x', 88, 200, 44, 30]]);
      expect(judged()).toEqual(SMALL);
    });

    it('finds one in a sticky header that the edge of the list cuts: no scroll moves it', () => {
      phoneList(
        '<header data-testid="head" style="position: sticky; top: 0"><button data-testid="x">Żółty</button></header>',
        60,
        60,
      );
      setRect(at('head'), 0, 100, 360, 24);
      drawIn('x', 88, 90);
      mockHits([['x', 88, 100, 44, 34]]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['held at the edge of the list', 100, 0, LATER],
      // (Half a pixel or so is rounding.)
      ['held at the edge of a list with a padding', 100.6, 16, LATER],
      ['held inside the padding of the list', 116.6, 16, LATER],
      ['in its own place, from where it scrolls along', 176, 0, SMALL],
    ])('under a sticky heading %s', (_what, top, padding, expected) => {
      const height = 24;
      phoneList(
        '<h2 data-testid="head" style="position: sticky; top: 0">Środa</h2><button data-testid="x">Żółty</button>',
        60,
        60,
      );
      (at('list') as HTMLElement).style.paddingTop = `${padding}px`;
      setRect(at('head'), 0, top, 360, height);
      drawIn('x', 88, top + height - 10);
      mockHits([
        ['head', 0, top, 360, height],
        ['x', 88, top + height - 10, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it.each([
      ['the inner list can go on', 14, 0, LATER],
      ['the inner list is at its end, and the outer one takes the footer along', 0, 60, SMALL],
    ])('under a sticky footer of a list in a list: %s', (_what, inner, outer, expected) => {
      phoneList(
        `<div data-testid="inner" style="overflow-x: hidden; overflow-y: auto"><button data-testid="x">Żółty</button>
        <footer data-testid="bar" style="position: sticky; bottom: 0"></footer></div>`,
        outer,
        outer,
      );
      setRect(at('inner'), 0, 200, 360, 200);
      setScroll('inner', 60, inner);
      setRect(at('bar'), 0, 360, 360, 40);
      drawIn('x', 88, 330);
      mockHits([
        ['bar', 0, 360, 360, 40],
        ['x', 88, 330, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it.each([
      ['the table can go on sideways', 80, 0, LATER],
      ['the table can go on 10 px, and the area around it takes the corner along', 10, 100, SMALL],
    ])('under the corner of a table once scrolled into view: %s', (_what, inner, outer, expected) => {
      phone(
        `<div data-testid="list" style="overflow-x: auto; overflow-y: hidden">
        <div data-testid="table" style="overflow-x: auto; overflow-y: auto"><div data-testid="corner" style="position: sticky; top: 0; left: 0"></div>
        <button data-testid="x">Żółty</button></div></div>`,
      );
      setRect(at('list'), 0, 100, 360, 400);
      setScroll('list', 0, 0, [outer, 0]);
      setRect(at('table'), 40, 200, 300, 76);
      setScroll('table', 0, 14, [inner, 0]);
      setRect(at('corner'), 40, 200, 100, 40);
      drawIn('x', 60, 246);
      mockHits([
        ['corner', 40, 200, 100, 40],
        ['x', 60, 246, 44, 30],
      ]);
      expect(judged()).toEqual(expected);
    });

    it.each([
      // (The phone's note is such a box: the sheet around it holds what sticks in it.)
      ['a box that clips sideways', 'overflow-x: clip; overflow-y: visible'],
      ['a box that clips up and down', 'overflow-x: visible; overflow-y: clip'],
      ['a box that shows all of it', 'overflow-x: visible; overflow-y: visible'],
    ])("finds one in a sticky header, in %s, that the list's edge cuts", (_what, style) => {
      phoneList(
        `<div data-testid="canvas" style="${style}"><header data-testid="head" style="position: sticky; top: 0">
        <button data-testid="x">Żółty</button></header></div>`,
        60,
        60,
      );
      setRect(at('canvas'), 0, 40, 360, 520);
      setScroll('canvas', 0, 0);
      setRect(at('head'), 0, 100, 360, 24);
      drawIn('x', 88, 90);
      mockHits([['x', 88, 100, 44, 34]]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['sideways', 'overflow-x: clip; overflow-y: visible', 0, 418, 360, 20],
      ['up and down', 'overflow-x: visible; overflow-y: clip', 100, 100, 20, 400],
    ])('takes a box that clips %s for no edge the other way', (_what, style, left, top, width, height) => {
      phoneList(
        `<div data-testid="box" style="${style}"><button data-testid="x">Żółty</button></div>
        <footer data-testid="bar" style="position: sticky; bottom: 0"></footer>`,
        0,
        14,
      );
      setRect(at('box'), left, top, width, height);
      setScroll('box', 0, 0);
      setRect(at('bar'), 0, 436, 360, 64);
      drawIn('x', 88, 406);
      mockHits([
        ['bar', 0, 436, 360, 64],
        ['x', 88, 406, 44, 44],
      ]);
      expect(judged()).toEqual(LATER);
    });

    it('scrolls a heading that an inner list holds along with the outer one', () => {
      phoneList(
        `<header data-testid="head" style="position: sticky; top: 0"></header>
        <div data-testid="inner" style="overflow-x: hidden; overflow-y: auto"><h2 data-testid="day" style="position: sticky; top: 0">
        <button data-testid="x">Żółty</button></h2></div>`,
        36,
        60,
      );
      // The inner list starts right at the edge of the outer one, under that one's header.
      setRect(at('head'), 0, 100, 360, 36);
      setRect(at('inner'), 0, 100, 360, 200);
      setScroll('inner', 60, 60);
      setRect(at('day'), 0, 100, 360, 44);
      drawIn('x', 88, 100);
      mockHits([
        ['head', 0, 100, 360, 36],
        ['x', 88, 100, 44, 44],
      ]);
      expect(judged()).toEqual(LATER);
    });

    it('scrolls a sticky heading, with the control in it, into view from below', () => {
      phoneList(
        '<h2 data-testid="head" style="position: sticky; top: 0"><button data-testid="x">Żółty</button></h2>',
        0,
        60,
      );
      setRect(at('head'), 0, 474, 360, 44);
      drawIn('x', 88, 474);
      mockHits([['x', 88, 474, 44, 26]]);
      expect(judged()).toEqual(LATER);
    });

    it('finds one in a sticky footer that a sticky header lies over: no scroll parts them', () => {
      phoneList(
        `<footer data-testid="foot" style="position: sticky; bottom: 0"><button data-testid="x">Żółty</button></footer>
        <header data-testid="head" style="position: sticky; top: 0"></header>`,
        60,
        60,
        80,
      );
      setRect(at('head'), 0, 100, 360, 40);
      setRect(at('foot'), 0, 136, 360, 44);
      drawIn('x', 88, 136);
      mockHits([
        ['head', 0, 100, 360, 40],
        ['x', 88, 136, 44, 44],
      ]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['that can go on', 24, LATER],
      ['at its end', 23, SMALL],
    ])("under the phone's pill, over a list %s", (_what, below, expected) => {
      phoneList('<button data-testid="x">Żółty</button>', 0, below);
      document.body.insertAdjacentHTML(
        'beforeend',
        `<div data-testid="wrap" style="position: fixed; pointer-events: none"><nav data-testid="mobile-pill" style="pointer-events: auto">
        <span data-testid="tab"></span></nav></div>`,
      );
      setRect(at('tab'), 98, 460, 20, 20);
      setRect(at('wrap'), 0, 0, 360, 800);
      setRect(at('mobile-pill'), 10, 440, 340, 60);
      drawIn('x', 88, 420);
      mockHits([
        ['tab', 78, 440, 60, 60],
        ['mobile-pill', 10, 440, 340, 60],
        ['x', 88, 420, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it("under the phone's pill, when that stands in the list it is over", () => {
      phoneList(
        '<button data-testid="x">Żółty</button><nav data-testid="mobile-pill" style="position: fixed"></nav>',
        0,
        24,
      );
      setRect(at('mobile-pill'), 10, 440, 340, 60);
      drawIn('x', 88, 420);
      mockHits([
        ['mobile-pill', 10, 440, 340, 60],
        ['x', 88, 420, 44, 44],
      ]);
      expect(judged()).toEqual(LATER);
    });

    it('finds one in a fixed box that the edge of the window cuts: the list it stands in does not move it', () => {
      phoneList('<div data-testid="fab" style="position: fixed"><button data-testid="x">Żółty</button></div>', 0, 400);
      setRect(at('fab'), 88, 760, 44, 44);
      drawIn('x', 88, 760);
      mockHits([['x', 88, 760, 44, 40]]);
      expect(judged()).toEqual(SMALL);
    });

    it('finds one under an enlarged area that spills out of a bar', () => {
      phoneList(
        `<button data-testid="x">Żółty</button><footer data-testid="bar" style="position: sticky; bottom: 0">
        <button data-testid="y">Żółw</button></footer>`,
        60,
        0,
      );
      setRect(at('bar'), 0, 456, 360, 44);
      setRect(at('y'), 88, 456, 44, 44);
      drawIn('x', 88, 406);
      mockHits([
        ['y', 88, 440, 44, 60],
        ['bar', 0, 456, 360, 44],
        ['x', 88, 406, 44, 44],
      ]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['first column: a scroll clears it', 'left', 0, 40, [20, 0], LATER],
      ['first column: the scroll left is a pixel too short', 'left', 0, 40, [19, 60], SMALL],
      ['last column: a scroll clears it', 'right', 300, 270, [0, 14], LATER],
      ['last column: the scroll left is a pixel too short', 'right', 300, 270, [60, 13], SMALL],
    ])('in a strip, under its sticky %s', (_what, side, column, left, sideways, expected) => {
      phoneList(
        `<div data-testid="strip" style="overflow-x: auto; overflow-y: hidden"><button data-testid="x">Żółty</button>
        <span data-testid="column" style="position: sticky; ${side}: 0">Środa</span></div>`,
        60,
        60,
      );
      setRect(at('strip'), 0, 200, 360, 44);
      setScroll('strip', 0, 0, sideways);
      setRect(at('column'), column, 200, 60, 44);
      drawIn('x', left, 200);
      mockHits([
        ['column', column, 200, 60, 44],
        ['x', left, 200, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it.each([
      ['43 px between them: never in view whole', 103, SMALL],
      ['44 px between them', 104, LATER],
    ])('between the sticky first and last columns of a strip, %s', (_what, last, expected) => {
      phoneList(
        `<div data-testid="strip" style="overflow-x: auto; overflow-y: hidden"><button data-testid="x">Żółty</button>
        <span data-testid="first" style="position: sticky; left: 0"></span><span data-testid="last" style="position: sticky; right: 0"></span></div>`,
        60,
        60,
      );
      setRect(at('strip'), 0, 200, 160, 44);
      setScroll('strip', 0, 0, [60, 60]);
      setRect(at('first'), 0, 200, 60, 44);
      setRect(at('last'), last, 200, 160 - last, 44);
      drawIn('x', 66, 200);
      mockHits([
        ['first', 0, 200, 60, 44],
        ['last', last, 200, 160 - last, 44],
        ['x', 66, 200, 44, 44],
      ]);
      expect(judged()).toEqual(expected);
    });

    it("finds one under a strip's sticky column, which the list takes along from under the pill", () => {
      phoneList(
        `<div data-testid="strip" style="overflow-x: auto; overflow-y: hidden"><button data-testid="x">Żółty</button>
        <span data-testid="column" style="position: sticky; right: 0">Środa</span></div>`,
        0,
        100,
      );
      document.body.insertAdjacentHTML('beforeend', '<nav data-testid="mobile-pill" style="position: fixed"></nav>');
      setRect(at('strip'), 0, 400, 360, 44);
      setScroll('strip', 0, 0, [60, 0]);
      setRect(at('column'), 300, 400, 60, 44);
      setRect(at('mobile-pill'), 0, 380, 290, 120);
      drawIn('x', 276, 400);
      mockHits([
        ['mobile-pill', 0, 380, 290, 120],
        ['column', 300, 400, 60, 44],
        ['x', 276, 400, 44, 44],
      ]);
      expect(judged()).toEqual(SMALL);
    });

    it.each([
      ['scrolls sideways', 'auto', [0, 14], LATER],
      ['always shows its scroll bar', 'scroll', [0, 14], LATER],
      ['scrolls sideways, at its end', 'auto', [90, 0], SMALL],
      ['cannot be scrolled by a finger', 'hidden', [0, 14], SMALL],
    ])('past the side of a strip that %s', (_what, overflow, sideways, expected) => {
      phoneList(
        `<div data-testid="strip" style="overflow-x: ${overflow}; overflow-y: hidden"><button data-testid="x">Żółty</button></div>`,
        60,
        60,
      );
      setRect(at('strip'), 0, 200, 360, 44);
      setScroll('strip', 0, 0, sideways);
      drawIn('x', 330, 200);
      mockHits([['x', 330, 200, 30, 44]]);
      expect(judged()).toEqual(expected);
    });

    it('follows the strip and the list it is in, each its own way', () => {
      phoneList(
        '<div data-testid="strip" style="overflow-x: auto; overflow-y: hidden"><button data-testid="x">Żółty</button></div><p data-testid="text">żaba</p>',
        0,
        14,
      );
      setRect(at('strip'), 0, 470, 360, 44);
      setScroll('strip', 0, 0, [0, 14]);
      setRect(at('text'), 0, 100, 360, 370);
      drawIn('x', 330, 470);
      mockHits([
        ['x', 330, 470, 30, 30],
        ['text', 0, 100, 360, 370],
      ]);
      expect(judged()).toEqual(LATER);
      setScroll('list', 0, 13);
      expect(judged()).toEqual(SMALL);
    });

    it('leaves one grown upwards from its bottom edge for later, too', () => {
      phoneList('<button data-testid="x">W trakcie</button>', 10, 0);
      setRect(at('x'), 100, 114, 72, 20);
      mockHits([['x', 100, 100, 72, 34]]);
      expect(judged()).toEqual(LATER);
      setScroll('list', 9, 0);
      expect(judged()).toEqual(SMALL);
    });

    it('still finds one that shares an area wholly in view, whatever a scroll brings of the other', () => {
      phoneList('<button data-testid="x">Żółty</button><button data-testid="y">Żółw</button>', 60, 60);
      // Centred on it, y = 100 to 144, with the neighbour in it; grown upwards from y = 88.
      setRect(at('x'), 100, 112, 32, 20);
      setRect(at('y'), 134, 100, 60, 44);
      mockHits([
        ['x', 94, 100, 44, 44],
        ['y', 134, 100, 60, 44],
      ]);
      expect(judged()).toEqual(SMALL);
    });

    type Rect = [left: number, top: number, width: number, height: number];
    it.each<[string, [number, number], Rect, Rect, string[]]>([
      ['above the list', [150, 156], [160, 192, 24, 20], [150, 200, 44, 24], ['y']],
      ['below the list', [150, 400], [160, 388, 24, 20], [150, 376, 44, 24], ['y']],
      ['left of the list', [56, 250], [92, 262, 20, 20], [100, 250, 24, 44], ['y']],
      ['right of the list', [260, 250], [248, 262, 20, 20], [236, 250, 24, 44], ['y']],
      ['above the list, the neighbour drawn large enough', [150, 156], [150, 178, 44, 46], [150, 200, 44, 24], []],
    ])("does not count a neighbour's area where the edge of its list cuts it off: %s", (_what, x, y, seen, cut) => {
      phone(
        '<button data-testid="x">×</button><div data-testid="list" style="overflow-x: auto; overflow-y: auto"><button data-testid="y">Żółw</button></div>',
      );
      // The one right beside the list, the other in it and scrolled half out.
      setRect(at('list'), 100, 200, 160, 200);
      setScroll('list', 60, 60, [60, 60]);
      drawIn('x', ...x);
      setRect(at('y'), ...y);
      mockHits([
        ['x', ...x, 44, 44],
        ['y', ...seen],
      ]);
      expect(judged()).toEqual({ small: [], cut });
    });

    it('counts of a neighbour the area it has once a scroll shows all of it', () => {
      phoneList('<button data-testid="y">W trakcie</button><button data-testid="x">×</button>', 10, 0);
      // Grown upwards from its bottom edge (y = 134), right above the other's area.
      setRect(at('y'), 88, 114, 72, 20);
      drawIn('x', 88, 134);
      mockHits([
        ['y', 88, 100, 72, 34],
        ['x', 88, 134, 44, 44],
      ]);
      expect(judged()).toEqual({ small: [], cut: ['y'] });
    });
  });
});

describe('the probe’s thresholds are DESIGN.md’s', () => {
  const designMdPath = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', 'DESIGN.md');
  const design = readFileSync(designMdPath, 'utf8').replace(/\s+/g, ' ');
  const rule = /keep text ≥ ([\d.]+):1, large text and marks ≥ ([\d.]+):1, touch targets ≥ (\d+) px/.exec(
    design,
  );

  it('finds the rule in the "Do\'s and Don\'ts" section', () => {
    expect(rule).not.toBeNull();
  });

  it('agrees on the text contrast, the large-text contrast and the touch target', () => {
    expect(Number(rule![1])).toBe(DESIGN_TEXT_CONTRAST);
    expect(Number(rule![2])).toBe(DESIGN_LARGE_TEXT_CONTRAST);
    expect(Number(rule![3])).toBe(DESIGN_TOUCH_TARGET_PX);
  });
});
