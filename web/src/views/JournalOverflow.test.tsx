import { render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { readStylesheet } from '@/test/stylesheets';

// The journal on a phone scrolled sideways when a day held a picture, a long address or a long
// code span: the day headings, "N days with notes" and the lines between days slid off the left
// edge. jsdom lays nothing out, so these tests render the real journal at a phone's width and
// work out, from the stylesheets the app loads (in `main.tsx`'s order), what each element of the
// chain gets — overflow, max-width, min-width, overflow-wrap, where the resize handle sits.

const SHEETS = [
  'app.css',
  'nocny2-clean.css',
  'views-polish.css',
  'editor-outliner.css',
  'rich-blocks-views.css',
  'android-mobile.css',
];

const IMAGE_URL = 'https://example.com/zrzut-ekranu-ąćęłńóśźż.png';
const LONG_URL = `https://example.com/${'bardzo-długi-adres-bez-spacji-ąćęłńóśźż-'.repeat(6)}koniec`;
const LONG_CODE = `\`${'zażółć_gęślą_jaźń_'.repeat(8)}\``;

const EXTRA_BLOCKS = [
  { id: 'ovf-parent', indent: 0, text: 'Są dwa problemy: ąćęłńóśźż' },
  // A portrait screenshot with an explicit width far wider than a phone (`![alt|800](…)`).
  { id: 'ovf-image', indent: 1, text: `Zrzut ![Zrzut ekranu|800](${IMAGE_URL})` },
  { id: 'ovf-url', indent: 1, text: `Adres: ${LONG_URL}` },
  { id: 'ovf-code', indent: 2, text: `Kod: ${LONG_CODE}` },
];

/** The mock backend with today's journal day holding the blocks above. */
function journalTransport(): RpcTransport {
  const inner = createMockTransport();
  return {
    kind: inner.kind,
    subscribe: (listener) => inner.subscribe(listener),
    async call(method, params) {
      const result = await inner.call(method, params);
      if (method === 'settings.get') {
        return { ...(result as Record<string, unknown>), webPicturesShown: true };
      }
      if (method === 'journal.list') {
        const list = result as Awaited<ReturnType<RpcTransport['call']>> & {
          days: Array<{ blocks: unknown[] }>;
        };
        const first = list.days[0];
        if (first) {
          first.blocks = [
            ...first.blocks,
            ...EXTRA_BLOCKS.map((b) => ({ ...b, links: [], tags: [] })),
          ];
        }
      }
      return result;
    },
  } as RpcTransport;
}

function setViewport(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

// ---------------------------------------------------------------------------------------------
// A small cascade: the rules of the sheets that match an element, by importance, specificity
// and source order; `@media` blocks are kept when their width conditions hold at the viewport.

interface Rule {
  selector: string;
  declarations: Map<string, { value: string; important: boolean }>;
  order: number;
}

function stripComments(text: string): string {
  return text.replace(/\/\*[\s\S]*?\*\//g, '');
}

/** The index of the `}` closing the block opened at `open`. */
function blockEnd(text: string, open: number): number {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    if (text[i] === '{') depth++;
    else if (text[i] === '}') {
      depth--;
      if (depth === 0) return i;
    }
  }
  return text.length;
}

function mediaMatches(condition: string, width: number): boolean {
  return condition.split(',').some((query) => {
    const q = query.trim();
    if (/\bnot\b|print/.test(q)) return false;
    const features = [...q.matchAll(/\(([^()]+)\)/g)].map((m) => m[1]!.trim());
    return features.every((feature) => {
      const [name, raw] = feature.split(':').map((s) => s.trim());
      const px = raw ? parseFloat(raw) : NaN;
      if (name === 'max-width') return width <= px;
      if (name === 'min-width') return width >= px;
      if (name === 'hover') return raw === (width < 700 ? 'none' : 'hover');
      if (name === 'pointer' || name === 'any-pointer') return raw === (width < 700 ? 'coarse' : 'fine');
      return false;
    });
  });
}

function parseRules(text: string, width: number, rules: Rule[]): void {
  let i = 0;
  while (i < text.length) {
    const open = text.indexOf('{', i);
    if (open < 0) break;
    const prelude = text.slice(i, open).trim();
    const end = blockEnd(text, open);
    const body = text.slice(open + 1, end);
    if (prelude.startsWith('@media')) {
      if (mediaMatches(prelude.slice('@media'.length), width)) parseRules(body, width, rules);
    } else if (prelude.startsWith('@supports')) {
      parseRules(body, width, rules);
    } else if (!prelude.startsWith('@')) {
      const declarations = new Map<string, { value: string; important: boolean }>();
      for (const part of body.split(';')) {
        const colon = part.indexOf(':');
        if (colon < 0) continue;
        const name = part.slice(0, colon).trim();
        let value = part.slice(colon + 1).trim();
        const important = value.endsWith('!important');
        value = value.replace(/\s*!important$/, '');
        declarations.set(name, { value, important });
      }
      for (const selector of prelude.split(/,(?![^(]*\))/)) {
        rules.push({ selector: selector.trim(), declarations, order: rules.length });
      }
    }
    i = end + 1;
  }
}

function specificity(selector: string): number {
  const plain = selector.replace(/:where\([^)]*\)/g, '').replace(/::?[a-z-]+\(|\)/g, ' ');
  const ids = (plain.match(/#[\w-]+/g) ?? []).length;
  const classes = (plain.match(/\.[\w-]+|\[[^\]]+\]|:(?!:)[\w-]+/g) ?? []).length;
  const types = (plain.match(/(?:^|[\s>+~])[a-z][\w-]*/gi) ?? []).length;
  return ids * 10_000 + classes * 100 + types;
}

function loadRules(width: number): Rule[] {
  const rules: Rule[] = [];
  for (const sheet of SHEETS) parseRules(stripComments(readStylesheet(sheet)), width, rules);
  return rules;
}

/** The cascaded value of `property` on `el`, `undefined` when no rule sets it. */
function cascaded(rules: Rule[], el: Element, property: string): string | undefined {
  let best: { value: string; key: [number, number, number] } | undefined;
  const inline = (el as HTMLElement).style?.getPropertyValue(property);
  for (const rule of rules) {
    const declaration = rule.declarations.get(property);
    if (!declaration) continue;
    let matches = false;
    try {
      matches = el.matches(rule.selector);
    } catch {
      matches = false; // a selector jsdom cannot read (`::-webkit-scrollbar`, …)
    }
    if (!matches) continue;
    const key: [number, number, number] = [
      declaration.important ? 1 : 0,
      specificity(rule.selector),
      rule.order,
    ];
    if (
      !best ||
      key[0] > best.key[0] ||
      (key[0] === best.key[0] &&
        (key[1] > best.key[1] || (key[1] === best.key[1] && key[2] > best.key[2])))
    ) {
      best = { value: declaration.value, key };
    }
  }
  if (inline && !(best && best.key[0] === 1)) return inline;
  return best?.value;
}

/** An inherited property: the element's own value or the nearest ancestor's. */
function inherited(rules: Rule[], el: Element, property: string): string | undefined {
  for (let node: Element | null = el; node; node = node.parentElement) {
    const value = cascaded(rules, node, property);
    if (value !== undefined && value !== 'inherit') return value;
  }
  return undefined;
}

/** `overflow-x` as computed: `visible` turns `auto` (and `clip` `hidden`) beside a scrolling axis. */
function overflowX(rules: Rule[], el: Element): string {
  const x = cascaded(rules, el, 'overflow-x') ?? cascaded(rules, el, 'overflow')?.split(/\s+/)[0] ?? 'visible';
  const overflow = cascaded(rules, el, 'overflow')?.split(/\s+/);
  const y = cascaded(rules, el, 'overflow-y') ?? overflow?.[1] ?? overflow?.[0] ?? 'visible';
  const scrolls = (v: string) => v !== 'visible' && v !== 'clip';
  if (!scrolls(x) && scrolls(y)) return x === 'clip' ? 'hidden' : 'auto';
  return x;
}

async function renderJournal(width: number) {
  setViewport(width);
  render(<App client={new BrulionClient(journalTransport())} />);
  await screen.findByTestId('journal-view');
  await waitFor(() => expect(document.querySelector('.met-img')).not.toBeNull());
  return loadRules(width);
}

afterEach(() => {
  delete document.documentElement.dataset.mobileShell;
  setViewport(1024);
});

for (const width of [360, 412]) {
  describe(`the journal at a phone's ${width}px`, () => {
    it('never scrolls sideways: the sheet and the canvas keep their width', async () => {
      const rules = await renderJournal(width);
      expect(document.documentElement.dataset.mobileShell).toBe('true');
      const sheet = document.querySelector('.shell-sheet');
      const canvas = screen.getByTestId('journal-view');
      expect(sheet).not.toBeNull();
      expect(canvas.classList.contains('note-canvas--mobile')).toBe(true);
      // The scroller scrolls up and down only…
      expect(['hidden', 'clip']).toContain(overflowX(rules, sheet!));
      // …and the canvas clips what is wider without becoming a scroller itself, so the sheet's
      // scrollWidth stays its clientWidth and nothing sticky breaks.
      expect(cascaded(rules, canvas, 'overflow-x')).toBe('clip');
      expect(cascaded(rules, canvas, 'box-sizing')).toBe('border-box');
      expect(cascaded(rules, canvas, 'min-width')).toBe('0');
    });

    it('fits a picture with an explicit width to its block column, keeping its proportions', async () => {
      const rules = await renderJournal(width);
      const embed = document.querySelector('.ofm-embed--image');
      const figure = embed?.querySelector<HTMLElement>('.met-img');
      const img = figure?.querySelector('img');
      expect(embed && figure && img).toBeTruthy();
      expect(figure!.closest('.block-body--indented')).not.toBeNull();
      // `|800` is still written on the figure: the column, not the number, wins.
      expect(figure!.style.width).toBe('800px');
      expect(cascaded(rules, embed!, 'max-width')).toBe('100%');
      expect(cascaded(rules, embed!, 'min-width')).toBe('0');
      expect(cascaded(rules, figure!, 'max-width')).toBe('100%');
      expect(cascaded(rules, figure!, 'min-width')).toBe('0');
      expect(cascaded(rules, figure!, 'box-sizing')).toBe('border-box');
      expect(cascaded(rules, img!, 'width')).toBe('100%');
      expect(cascaded(rules, img!, 'max-width')).toBe('100%');
      expect(cascaded(rules, img!, 'height')).toBe('auto');
    });

    it("keeps the picture's resize handles inside its box", async () => {
      const rules = await renderJournal(width);
      const east = document.querySelector('.met-img__handle--e');
      const south = document.querySelector('.met-img__handle--s');
      expect(east && south).toBeTruthy();
      expect(parseFloat(cascaded(rules, east!, 'right') ?? 'NaN')).toBeGreaterThanOrEqual(0);
      expect(parseFloat(cascaded(rules, south!, 'bottom') ?? 'NaN')).toBeGreaterThanOrEqual(0);
    });

    it('breaks a long address, a long code span and the rest of a block inside its column', async () => {
      const rules = await renderJournal(width);
      const link = [...document.querySelectorAll('.inline-link')].find((a) =>
        (a.textContent ?? '').includes('bardzo-długi-adres'),
      );
      const code = [...document.querySelectorAll('.inline-code')].find((c) =>
        (c.textContent ?? '').includes('zażółć_gęślą_jaźń_'),
      );
      expect(link).toBeTruthy();
      expect(code).toBeTruthy();
      expect(inherited(rules, link!, 'overflow-wrap')).toBe('anywhere');
      expect(inherited(rules, code!, 'overflow-wrap')).toBe('anywhere');
      for (const el of [link!, code!]) {
        const content = el.closest('.block-content');
        expect(content).not.toBeNull();
        expect(cascaded(rules, content!, 'min-width')).toBe('0');
      }
    });
  });
}

describe('the journal on a desktop', () => {
  it('keeps the desktop sheet and the picture handles as they were', async () => {
    const rules = await renderJournal(1280);
    expect(document.documentElement.dataset.mobileShell).not.toBe('true');
    const sheet = document.querySelector('.shell-sheet');
    expect(sheet).not.toBeNull();
    // A wide view on a desktop may still scroll the sheet sideways.
    expect(overflowX(rules, sheet!)).toBe('auto');
    const east = document.querySelector('.met-img__handle--e');
    expect(cascaded(rules, east!, 'right')).toBe('-4px');
    // A picture still never grows past its column there either.
    expect(cascaded(rules, document.querySelector('.ofm-embed--image')!, 'max-width')).toBe('100%');
  });
});
