import { cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { stripRenderedTaskMetadata } from './BlockItem';
import * as clickCaretOffset from './clickCaretOffset';
import {
  alignRendered,
  caretPointFromClientPoint,
  projectInline,
  sourceOffsetAtPoint,
  sourceOffsetForCaretPoint,
  type CaretPoint,
} from './clickCaretOffset';
import * as inlineMarkdown from './InlineMarkdown';
import {
  createInlineTokenRegex,
  INLINE_MAX_DEPTH,
  InlineMarkdown,
  type ClozeKinds,
  type InlineCalcResult,
} from './InlineMarkdown';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

interface Drawn {
  root: Element;
  /** The source offset for a caret right after the first drawn `needle`. */
  after: (needle: string) => number | null;
  /** The source offset for a caret right before the first drawn `needle`. */
  before: (needle: string) => number | null;
}

/**
 * Draws `shown` with the real renderer, as a block draws its text, and maps carets in what was
 * drawn to offsets in `source` (`shown` starts at `base` in it; a task's `shown` is its text
 * without the tokens the chips stand for).
 */
function draw(
  source: string,
  options: {
    shown?: string;
    base?: number;
    inlineCalcs?: InlineCalcResult[];
    clozes?: ClozeKinds;
  } = {},
): Drawn {
  const shown = options.shown ?? source;
  const { container } = render(
    <div>
      <span data-caret-root="">
        <InlineMarkdown
          text={shown}
          inlineCalcs={options.inlineCalcs}
          flashcardDeck={options.clozes !== undefined}
          clozes={options.clozes}
        />
      </span>
    </div>,
  );
  const root = container.querySelector('[data-caret-root]')!;
  const rendered =
    options.base === undefined ? { text: source, base: 0 } : { text: shown, base: options.base };
  const find = (needle: string): CaretPoint => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
      const at = (node.nodeValue ?? '').indexOf(needle);
      if (at >= 0) return { node, offset: at };
    }
    throw new Error(`"${needle}" is not drawn in one piece: ${root.textContent}`);
  };
  return {
    root,
    after: (needle) => {
      const point = find(needle);
      return sourceOffsetForCaretPoint(root, rendered, {
        node: point.node,
        offset: point.offset + needle.length,
      });
    },
    before: (needle) => sourceOffsetForCaretPoint(root, rendered, find(needle)),
  };
}

/** The offset right after the first `needle` in `source`. */
function end(source: string, needle: string): number {
  const at = source.indexOf(needle);
  if (at < 0) throw new Error(`"${needle}" is not in the source`);
  return at + needle.length;
}

describe('click caret offset: plain text', () => {
  it('lands where the click fell, counting Polish letters as one each', () => {
    const source = 'Zażółć gęślą jaźń — łączny budżet wynosi 100 zł';
    const drawn = draw(source);
    expect(drawn.before('Zażółć')).toBe(0);
    expect(drawn.after('Zaż')).toBe(3);
    expect(drawn.after('gęślą')).toBe(end(source, 'gęślą'));
    expect(drawn.after('łączny bud')).toBe(end(source, 'łączny bud'));
    expect(drawn.after('100 zł')).toBe(source.length);
  });

  it('counts an emoji as its two code units and never lands inside one', () => {
    const source = 'Plan 🚀 startu 👩‍🚀 misji żółwia';
    const drawn = draw(source);
    expect(drawn.after('Plan 🚀')).toBe(end(source, 'Plan 🚀'));
    expect(drawn.after('startu 👩‍🚀 mis')).toBe(end(source, 'startu 👩‍🚀 mis'));
    expect(drawn.after('żółwia')).toBe(source.length);

    // A position between the halves of 🚀 (no browser gives one) moves past the character.
    const text = drawn.root.firstChild!;
    const inside = source.indexOf('🚀') + 1;
    expect(
      sourceOffsetForCaretPoint(drawn.root, { text: source, base: 0 }, { node: text, offset: inside }),
    ).toBe(inside + 1);
  });

  it('a click past the last character of a line stays at that line', () => {
    const source = 'pierwsza linia\ndruga linia: żółć\ntrzecia';
    const drawn = draw(source);
    expect(drawn.after('pierwsza linia')).toBe(14);
    expect(drawn.after('żółć')).toBe(end(source, 'żółć'));
    expect(drawn.before('druga')).toBe(15);
    expect(drawn.after('trzecia')).toBe(source.length);
  });

  it('an empty text has one place', () => {
    const { container } = render(<span data-caret-root="">Zacznij pisać…</span>);
    const root = container.firstElementChild!;
    expect(
      sourceOffsetForCaretPoint(root, { text: '', base: 0 }, { node: root.firstChild!, offset: 4 }),
    ).toBe(0);
  });
});

describe('click caret offset: inline formatting', () => {
  const source =
    'Budżet **łączny** to *około* `100 zł` na ==święta==, ~~nie~~ na ***żółte*** wakacje';

  it('counts the markers a formatted word is written with', () => {
    const drawn = draw(source);
    expect(drawn.after('łą')).toBe(end(source, '**łą'));
    expect(drawn.after('oko')).toBe(end(source, '*oko'));
    expect(drawn.after('100')).toBe(end(source, '`100'));
    expect(drawn.after('świę')).toBe(end(source, '==świę'));
    expect(drawn.after('ni')).toBe(end(source, '~~ni'));
    expect(drawn.after('żół')).toBe(end(source, '***żół'));
    expect(drawn.after(' wakacje')).toBe(source.length);
  });

  it("puts a caret at a formatted word's edge outside its markers", () => {
    const drawn = draw(source);
    expect(drawn.before('łączny')).toBe(source.indexOf('**łączny**'));
    expect(drawn.after('łączny')).toBe(end(source, '**łączny**'));
    expect(drawn.after('100 zł')).toBe(end(source, '`100 zł`'));
    // The plain text beside them agrees.
    expect(drawn.after('Budżet ')).toBe(source.indexOf('**łączny**'));
    expect(drawn.before(' to ')).toBe(end(source, '**łączny**'));
  });

  it('a block that is one formatted word ends after its closing marker', () => {
    expect(draw('**pogrubienie**').after('pogrubienie')).toBe(15);
    expect(draw('**pogrubienie**').after('pogru')).toBe(7);
    expect(draw('`kod()`').after('kod()')).toBe(7);
  });

  it('follows nested formatting and escapes', () => {
    const nested = 'To **bardzo *ważna* sprawa** i \\*gwiazdka\\* bez kursywy';
    const drawn = draw(nested);
    expect(drawn.after('waż')).toBe(end(nested, '*waż'));
    expect(drawn.after(' spra')).toBe(end(nested, ' spra'));
    expect(drawn.after('gwiaz')).toBe(end(nested, '\\*gwiaz'));
    expect(drawn.after(' bez kur')).toBe(end(nested, ' bez kur'));
  });
});

describe('click caret offset: links and tags', () => {
  const source =
    'Zobacz [[Nocny 2 — założenia|Nocny 2]] oraz [[Żółw]] i [opis łącza](https://example.com/a) #dom/żółw koniec';

  it('maps the drawn label to where the label is written', () => {
    const drawn = draw(source);
    // The alias, not the target that starts with the same letters.
    expect(drawn.after('Noc')).toBe(end(source, '|Noc'));
    expect(drawn.after('Żó')).toBe(end(source, '[[Żó'));
    expect(drawn.after('opis łą')).toBe(end(source, '[opis łą'));
    expect(drawn.after('#dom/żó')).toBe(end(source, '#dom/żó'));
    expect(drawn.after(' kon')).toBe(end(source, ' kon'));
    expect(drawn.after(' koniec')).toBe(source.length);
  });

  it('the text after a link starts after the whole link', () => {
    const drawn = draw(source);
    expect(drawn.before(' oraz ')).toBe(end(source, '|Nocny 2]]'));
    expect(drawn.before(' i ')).toBe(end(source, '[[Żółw]]'));
    expect(drawn.after(' i ')).toBe(source.indexOf('[opis'));
    expect(drawn.before(' koniec')).toBe(end(source, '#dom/żółw'));
  });

  it('reads bare addresses, block references and a tag of two words', () => {
    const other = 'Adres https://example.com/ścieżka, ((blk-żółw)) i #[[dwa słowa]] dalej';
    const drawn = draw(other);
    expect(drawn.after('https://example.com/ści')).toBe(end(other, 'https://example.com/ści'));
    expect(drawn.after('blk-żó')).toBe(end(other, '((blk-żó'));
    expect(drawn.after('#dwa sł')).toBe(end(other, '#[[dwa sł'));
    expect(drawn.after(' dal')).toBe(end(other, ' dal'));
  });
});

describe('click caret offset: where the drawn text is not the source', () => {
  it('skips the task tokens the chips stand for', () => {
    const source = 'Kupić mleko 📅 2026-12-20 i **żółty** ser ⏫ na jutro';
    const shown = stripRenderedTaskMetadata(source);
    expect(shown).toBe('Kupić mleko i **żółty** ser na jutro');
    const drawn = draw(source, { shown });
    expect(drawn.after('Kupić mle')).toBe(9);
    expect(drawn.after('Kupić mleko')).toBe(11);
    expect(drawn.after('żół')).toBe(end(source, '**żół'));
    expect(drawn.after(' se')).toBe(end(source, ' se'));
    expect(drawn.after('na ju')).toBe(end(source, 'na ju'));
    expect(drawn.after('jutro')).toBe(source.length);
  });

  it('the end of a task whose dates trail is the end of what is drawn', () => {
    const source = 'Zapłacić czynsz 📅 2026-12-20 ⏰ 2026-12-19 18:00';
    const shown = stripRenderedTaskMetadata(source);
    expect(shown).toBe('Zapłacić czynsz');
    expect(draw(source, { shown }).after('czynsz')).toBe(15);
  });

  it('counts from where a heading, a callout or a footnote starts its text', () => {
    const heading = '## Nagłówek z **żółcią**';
    const drawn = draw(heading, { shown: 'Nagłówek z **żółcią**', base: 3 });
    expect(drawn.before('Nagłówek')).toBe(3);
    expect(drawn.after('Nagł')).toBe(7);
    expect(drawn.after('żół')).toBe(end(heading, '**żół'));
    expect(drawn.after('żółcią')).toBe(heading.length);
  });

  it('keeps its place around a calculation shown as its result', () => {
    const source = 'Razem {=2+2} zł za żółwia';
    const drawn = draw(source, {
      inlineCalcs: [{ token: '{=2+2}', expression: '2+2', result: '4' }],
    });
    expect(drawn.root.textContent).toBe('Razem 4 zł za żółwia');
    expect(drawn.after('Raz')).toBe(3);
    expect(drawn.after(' zł za żó')).toBe(end(source, ' zł za żó'));
    // On the result itself: the side of the calculation the click is nearer to.
    expect(drawn.before('4')).toBe(source.indexOf('{=2+2}'));
    expect(drawn.after('4')).toBe(end(source, '{=2+2}'));
  });

  it("finds a deck note's cloze answers where they are written", () => {
    const source = 'Stolica Polski to {{c1::Warszawa::miasto}} nad ==2;;Wisłą== i **żółw**';
    const drawn = draw(source, { clozes: { highlights: true, bold: false, curly: true } });
    expect(drawn.root.querySelectorAll('.inline-cloze')).toHaveLength(2);
    expect(drawn.after('Stolica Pol')).toBe(11);
    expect(drawn.after('Warsz')).toBe(end(source, '{{c1::Warsz'));
    expect(drawn.after('mia')).toBe(end(source, '::mia'));
    expect(drawn.after(' nad')).toBe(end(source, ' nad'));
    expect(drawn.after('Wis')).toBe(end(source, '==2;;Wis'));
    expect(drawn.after('żół')).toBe(end(source, '**żół'));
    expect(drawn.after('żółw')).toBe(source.length);
  });

  it.each([
    '<!-- żółw --> żółw żółw <!-- x -->',
    '%% żółw %% żółw żółw ^id1',
    '**żółw %% żółw %%** i `%% żółw %%` żółw %% x %%',
    '%% żółw',
  ])('takes no word of a comment for the one drawn: %s', (source) => {
    const { root } = draw(source);
    const comments = source.replace(/`[^`]*`/g, (code) => 'x'.repeat(code.length));
    const hidden = [...comments.matchAll(/%%.*?%%|<!--.*?-->/g)];
    const written = [...source.matchAll(/żółw/g)]
      .map((found) => found.index)
      .filter((at) => !hidden.some((c) => at >= c.index && at < c.index + c[0].length));
    const drawn: Array<number | null> = [];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
      for (const found of (node.nodeValue ?? '').matchAll(/żółw/g)) {
        // After the first letter: a word's edge belongs to the formatting around it.
        drawn.push(
          sourceOffsetForCaretPoint(root, { text: source, base: 0 }, { node, offset: found.index + 1 }),
        );
      }
    }
    expect(drawn).toEqual(written.map((at) => at + 1));
  });

  it('keeps its place around a comment, a formula, a footnote and a block id', () => {
    const source = 'Jawne %%ukryte%% słowo, wzór $x^2$ i przypis[^1] na końcu ^blk-1a';
    const drawn = draw(source);
    expect(drawn.after('Jaw')).toBe(3);
    expect(drawn.after(' sło')).toBe(end(source, ' sło'));
    expect(drawn.after(' i przyp')).toBe(end(source, ' i przyp'));
    expect(drawn.after(' na koń')).toBe(end(source, ' na koń'));
    // The end of the drawn line: before the id the `#` mark stands for.
    expect(drawn.after(' na końcu')).toBe(end(source, ' na końcu'));
  });

  it('a click on something beside the text lands at the nearest end of it', () => {
    const source = 'Tekst **bloku** z żółwiem';
    const { container } = render(
      <div>
        <button type="button">Do zrobienia</button>
        <span data-caret-root="">
          <InlineMarkdown text={source} />
        </span>
        <span className="chip">jutro</span>
      </div>,
    );
    const root = container.querySelector('[data-caret-root]')!;
    const rendered = { text: source, base: 0 };
    const chip = container.querySelector('.chip')!.firstChild!;
    const badge = container.querySelector('button')!.firstChild!;
    expect(sourceOffsetForCaretPoint(root, rendered, { node: chip, offset: 2 })).toBe(source.length);
    expect(sourceOffsetForCaretPoint(root, rendered, { node: badge, offset: 2 })).toBe(0);
    // A position between the children of an element, as browsers give for a gap.
    const wrap = container.firstElementChild!;
    expect(sourceOffsetForCaretPoint(root, rendered, { node: wrap, offset: 3 })).toBe(source.length);
    expect(sourceOffsetForCaretPoint(root, rendered, { node: wrap, offset: 0 })).toBe(0);
    expect(sourceOffsetForCaretPoint(root, rendered, { node: root, offset: 2 })).toBe(
      end(source, '**bloku**'),
    );
    // An offset the node does not have is its end, not an error.
    expect(sourceOffsetForCaretPoint(root, rendered, { node: chip, offset: 99 })).toBe(source.length);
  });
});

describe('click caret offset: any text', () => {
  const sources = [
    'Zażółć **gęślą *jaźń*** — `kod` [[Strona|alias]] #tag ==znak== ~~skreślone~~ koniec',
    '**niedomknięte pogrubienie i [[niedomknięty link oraz `kod',
    '[[]] [](x) ** ** `` $$ {{}} (()) #',
    '\\\\ \\* \\_ \\[ ___ *** ===',
    '<u>pod</u> <mark class="red">zna**cz**nik</mark> x<sub>2</sub> <br> <kbd>Ctrl</kbd>+<kbd>Ż</kbd>',
    'jan.kowalski@example.com www.example.com/ż https://example.com/a_b_c?x=1&y=2.',
    '[etykieta][odnośnik] [^1] ^[wtrącony przypis] [12:34] ![obraz](a.png) ![[plik.png|200]]',
    '{{embed [[Strona]]}} {{c1::żółw::zwierzę}} {=1+1} $E=mc^2$ $$\\sum_i i$$',
    'pytanie o żółwia :: odpowiedź **tak** %%komentarz%% <!-- drugi --> ^id-9',
    '👩‍🚀🚀 zażółć 🇵🇱 \ud83d samotna połówka',
    'linia pierwsza\n\n  wcięta **druga**\n\ttabulator\nostatnia',
    '',
    ' ',
  ];

  it('answers an offset in the source for every place in the drawn text, in order', () => {
    for (const source of sources) {
      const { container, unmount } = render(
        <span data-caret-root="">
          <InlineMarkdown text={source} flashcardDeck={source.includes(' :: ')} />
        </span>,
      );
      const root = container.firstElementChild!;
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      let last = 0;
      for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
        const length = (node.nodeValue ?? '').length;
        for (let offset = 0; offset <= length; offset += 1) {
          const mapped = sourceOffsetForCaretPoint(root, { text: source, base: 0 }, { node, offset });
          const where = `${JSON.stringify(source)} at ${JSON.stringify(node.nodeValue)}:${offset}`;
          expect(mapped, where).not.toBeNull();
          expect(Number.isInteger(mapped), where).toBe(true);
          expect(mapped!, where).toBeGreaterThanOrEqual(0);
          expect(mapped!, where).toBeLessThanOrEqual(source.length);
          if (!node.parentElement?.closest('[aria-hidden="true"], .inline-block-id')) {
            expect(mapped!, where).toBeGreaterThanOrEqual(last);
            last = mapped!;
          }
        }
      }
      unmount();
    }
  });

  it('projects what the renderer draws for text it knows', () => {
    for (const source of sources.slice(0, 6)) {
      const { container, unmount } = render(
        <span>
          <InlineMarkdown text={source} />
        </span>,
      );
      expect(projectInline(source).text, source).toBe(container.textContent);
      unmount();
    }
  });

  it('shares one inline token regex factory from InlineMarkdown instead of duplicating it', () => {
    expect('INLINE_TOKEN_RE' in clickCaretOffset).toBe(false);
    expect(typeof createInlineTokenRegex).toBe('function');

    const factorySpy = vi.spyOn(inlineMarkdown, 'createInlineTokenRegex');
    const source = 'Przed **zewnętrzne *środkowe* dalej** i **żółw**';
    const projection = projectInline(source);
    expect(projection.text).toBe('Przed zewnętrzne środkowe dalej i żółw');
    // Outer text + **zewnętrzne *środkowe* dalej** + *środkowe* + **żółw** = 4 fresh instances.
    expect(factorySpy).toHaveBeenCalledTimes(4);
    const returned = factorySpy.mock.results.map((r) => r.value);
    expect(new Set(returned).size).toBe(4);
  });

  it('returns fresh stateless RegExp instances with no lastIndex leakage across calls', () => {
    const first = createInlineTokenRegex();
    const second = createInlineTokenRegex();
    expect(first).not.toBe(second);
    expect(first.flags).toBe('gu');
    expect(first.lastIndex).toBe(0);
    expect(second.lastIndex).toBe(0);

    // Interleaved exec() calls on two instances keep independent cursors.
    const textA = '**żółć** i *gęślą* oraz `kod`';
    const textB = '[[Nocny 2|alias]] i #dom/żółw';
    expect(first.exec(textA)?.[0]).toBe('**żółć**');
    expect(first.lastIndex).toBeGreaterThan(0);
    expect(second.exec(textB)?.[0]).toBe('[[Nocny 2|alias]]');
    expect(first.exec(textA)?.[0]).toBe('*gęślą*');
    expect(second.exec(textB)?.[0]).toBe(' #dom/żółw');
    expect(first.exec(textA)?.[0]).toBe('`kod`');

    // Mutating lastIndex on a previously obtained instance never leaks into future calls,
    // projectInline(), or InlineMarkdown rendering.
    first.lastIndex = 999;
    const third = createInlineTokenRegex();
    expect(third.lastIndex).toBe(0);
    expect(third.exec(textA)?.[0]).toBe('**żółć**');

    const nestedSource =
      'Start **zewnętrzne *środkowe ==cytrynowe ~~skreślone~~==* dalej** i <mark data-color="green"><u>pod **żółw**</u></mark> [[Strona|łącze]] $x^2$ {{c1::gęślą::ptak}} koniec';
    const drawn = draw(nestedSource, { clozes: { highlights: true, bold: false, curly: true } });
    expect(drawn.after('skreś')).toBe(end(nestedSource, '~~skreś'));
    expect(drawn.after(' dal')).toBe(end(nestedSource, ' dal'));
    expect(drawn.after(' dalej')).toBe(end(nestedSource, ' dalej**'));
    expect(drawn.after('żół')).toBe(end(nestedSource, '**żół'));
    expect(drawn.after('żółw')).toBe(end(nestedSource, '**żółw**</u></mark>'));
    expect(drawn.after('łącze')).toBe(end(nestedSource, '|łącze]]'));
    expect(drawn.after('gęś')).toBe(end(nestedSource, '{{c1::gęś'));
    expect(drawn.after('koniec')).toBe(nestedSource.length);
  });

  it('stops recursing past INLINE_MAX_DEPTH identically in InlineMarkdown and projectInline', () => {
    expect(INLINE_MAX_DEPTH).toBe(5);
    const deep = '<mark>***__==~~*`żółć`*~~==__***</mark> dalej';
    const drawn = draw(deep);
    expect(drawn.root.textContent).toBe('`żółć` dalej');
    expect(projectInline(deep).text).toBe('`żółć` dalej');
    expect(drawn.after('`żół')).toBe(end(deep, '`żół'));
    expect(drawn.after('dalej')).toBe(deep.length);
  });

  it('gives the offsets of the projection from the base it is told', () => {
    const projection = projectInline('a **b** c', 10);
    expect(projection.text).toBe('a b c');
    expect(projection.before).toEqual([10, 11, 12, 17, 18]);
    expect(projection.after).toEqual([11, 12, 17, 18, 19]);
  });

  it('lines up a long text that differs at both ends', () => {
    const middle = 'zażółć gęślą jaźń '.repeat(400);
    const source = `⏫ 📅 2026-12-20 ${middle}koniec 🔁 every day`;
    const rendered = `${middle}koniec`;
    const match = alignRendered(rendered, source);
    const lead = source.indexOf(middle);
    for (const at of [0, 1, 17, 1000, 5000, rendered.length - 1]) {
      expect(match[at], String(at)).toBe(lead + at);
    }
  });

  it('pairs the characters the two texts share, in order', () => {
    expect(Array.from(alignRendered('abc', 'abc'))).toEqual([0, 1, 2]);
    expect(Array.from(alignRendered('ac', 'abc'))).toEqual([0, 2]);
    expect(Array.from(alignRendered('a4c', 'a{=2+2}c'))).toEqual([0, -1, 7]);
    expect(Array.from(alignRendered('', 'abc'))).toEqual([]);
    expect(Array.from(alignRendered('xyz', ''))).toEqual([-1, -1, -1]);
  });
});

describe('click caret offset: the caret under a point', () => {
  const withDocument = (methods: Record<string, unknown>, run: () => void) => {
    const doc = document as unknown as Record<string, unknown>;
    const saved = Object.keys(methods).map((key) => [key, doc[key]] as const);
    Object.assign(doc, methods);
    try {
      run();
    } finally {
      for (const [key, value] of saved) {
        if (value === undefined) delete doc[key];
        else doc[key] = value;
      }
    }
  };

  it('is unknown where the document cannot tell (then the click places nothing)', () => {
    const { root } = draw('Zażółć gęślą jaźń');
    expect(caretPointFromClientPoint(document, 10, 10)).toBeNull();
    expect(sourceOffsetAtPoint(root, { text: 'Zażółć gęślą jaźń', base: 0 }, 10, 10)).toBeNull();
  });

  it('reads caretPositionFromPoint, and caretRangeFromPoint where that is all there is', () => {
    const source = 'Zażółć **gęślą** jaźń';
    const { root } = draw(source);
    const bold = root.querySelector('strong')!.firstChild!;
    const rendered = { text: source, base: 0 };

    const caretPositionFromPoint = vi.fn(() => ({ offsetNode: bold, offset: 2 }));
    withDocument({ caretPositionFromPoint }, () => {
      expect(sourceOffsetAtPoint(root, rendered, 120, 14)).toBe(end(source, '**gę'));
    });
    expect(caretPositionFromPoint).toHaveBeenCalledWith(120, 14);

    const range = document.createRange();
    range.setStart(bold, 3);
    range.collapse(true);
    const caretRangeFromPoint = vi.fn(() => range);
    withDocument({ caretRangeFromPoint }, () => {
      expect(sourceOffsetAtPoint(root, rendered, 130, 14)).toBe(end(source, '**gęś'));
    });
    expect(caretRangeFromPoint).toHaveBeenCalledWith(130, 14);

    // No answer from the first is not the end: the second is asked.
    withDocument({ caretPositionFromPoint: () => null, caretRangeFromPoint }, () => {
      expect(sourceOffsetAtPoint(root, rendered, 130, 14)).toBe(end(source, '**gęś'));
    });
    withDocument(
      {
        caretPositionFromPoint: () => {
          throw new Error('no caret here');
        },
      },
      () => {
        expect(sourceOffsetAtPoint(root, rendered, 1, 1)).toBeNull();
      },
    );
  });

  it('lands at the end of a formatted line when clicked past its right edge even if WebKit returns container:0 or null', () => {
    const source = 'Budżet **łącXzny** `100 zł`.';
    const { root } = draw(source);
    const parentDiv = root.parentElement!;
    const rendered = { text: source, base: 0 };

    // Lay all text nodes of `root` on one visual line spanning x = 100..260, y = 10..30.
    const origGetClientRects = Range.prototype.getClientRects;
    Range.prototype.getClientRects = function (this: Range) {
      const box = new DOMRect(100, 10, 160, 20);
      return [box] as unknown as DOMRectList;
    };
    try {
      // macOS WKWebView quirk: clicking 24px past the right edge of inline formatted text
      // can return the parent container at offset 0, root at offset 0, or null.
      withDocument(
        { caretPositionFromPoint: () => ({ offsetNode: parentDiv, offset: 0 }) },
        () => {
          expect(sourceOffsetAtPoint(root, rendered, 284, 20)).toBe(source.length);
        },
      );
      withDocument(
        { caretPositionFromPoint: () => ({ offsetNode: root, offset: 0 }) },
        () => {
          expect(sourceOffsetAtPoint(root, rendered, 284, 20)).toBe(source.length);
        },
      );
      withDocument({ caretPositionFromPoint: () => null }, () => {
        expect(sourceOffsetAtPoint(root, rendered, 284, 20)).toBe(source.length);
      });
      // Clicking below the last line also lands at the end.
      withDocument(
        { caretPositionFromPoint: () => ({ offsetNode: parentDiv, offset: 0 }) },
        () => {
          expect(sourceOffsetAtPoint(root, rendered, 120, 40)).toBe(source.length);
        },
      );
      // Clicking to the left of the text still lands at the start (not overridden).
      withDocument(
        { caretPositionFromPoint: () => ({ offsetNode: parentDiv, offset: 0 }) },
        () => {
          expect(sourceOffsetAtPoint(root, rendered, 90, 20)).toBe(0);
        },
      );
    } finally {
      Range.prototype.getClientRects = origGetClientRects;
    }
  });

  it('projects formatted Markdown link labels (inline code, bold) and file:// links identically to InlineMarkdown', () => {
    const samples = [
      'Notatnik w [`/home/dinosaur/Brulion/notatnik`](file:///home/dinosaur/Brulion/notatnik).',
      'Zobacz [**Rust**](https://en.wikipedia.org/wiki/Rust_(programming_language)) i [Plik](file:///tmp/Note%20(1).md).',
    ];
    for (const source of samples) {
      const { container, unmount } = render(
        <span>
          <InlineMarkdown text={source} />
        </span>,
      );
      expect(projectInline(source).text, source).toBe(container.textContent);
      unmount();
    }
  });
});

