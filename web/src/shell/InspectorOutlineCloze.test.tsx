import { cleanup, render, screen } from '@testing-library/react';
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type FlashcardsSettingsDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown } from './InlineMarkdown';
import { Inspector } from './Inspector';

// The page outline ("Konspekt") names a heading by the words the page shows. In a flashcard deck
// note the editor draws a cloze as its answer (docs/SYNTAX.md §15 "Clozes in the editor"), so the
// outline shows the answer too, never `{{c1::…}}` or `1;;…;;…`.

const DEFAULT_KINDS = { clozeHighlights: true, clozeBold: false, clozeCurly: false };
const ALL_KINDS = { clozeHighlights: true, clozeBold: true, clozeCurly: true };

function showOutline(
  headings: string[],
  options: { tags?: string[]; settings?: Partial<FlashcardsSettingsDto> } = {},
) {
  const state = useAppStore.getState();
  act(() =>
    useAppStore.setState({
      activePage: { ...state.activePage!, tags: options.tags ?? ['fiszki'] },
      activePageOutline: headings.map((text, i) => ({ id: `h${i}`, level: 2, text })),
      flashcardsSettings: (options.settings ?? DEFAULT_KINDS) as FlashcardsSettingsDto,
      inspectorTab: 'outline',
    } as never),
  );
  render(<Inspector />);
  return headings.map((_, i) => screen.getByTestId(`inspector-outline-h${i}`).textContent);
}

describe('Inspector outline in a flashcard deck note', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    await useAppStore.getState().openPage(pageId);
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
  });

  it('shows an Anki cloze as its answer, without the number and the hint', () => {
    expect(
      showOutline([
        'Wąż to {{c1::gad::zwierzę}}',
        '{{c1::żółw}} w skorupie',
        '{{1::Łódź}} i {{C12::Gniezno::pierwsza stolica}}',
      ]),
    ).toEqual(['Wąż to gad', 'żółw w skorupie', 'Łódź i Gniezno']);
  });

  it('shows a numbered highlight cloze as its answer', () => {
    expect(
      showOutline([
        'Najdłuższa rzeka: ==1;;Wisła;;rzeka==',
        '==2;;Toruń== i ==Rysy==',
        'Astronom ==1;;Kopernik;;astronom== z miasta ==2;;Toruń== ({{c3::gęś::ptak}})',
      ]),
    ).toEqual(['Najdłuższa rzeka: Wisła', 'Toruń i Rysy', 'Astronom Kopernik z miasta Toruń (gęś)']);
  });

  it('follows the notebook’s cloze kinds for bold and curly clozes', () => {
    const headings = ['Port: **1;;Gdańsk;;nad Motławą**', 'Stolica: {{2;;Kraków;;Wawel}} i {{Źrebię}}'];
    expect(showOutline(headings, { settings: ALL_KINDS })).toEqual([
      'Port: Gdańsk',
      'Stolica: Kraków i Źrebię',
    ]);
    cleanup();
    // Off (the defaults): bold is bold prose and `{{…}}` a macro, as the page draws them.
    expect(showOutline(headings)).toEqual([
      'Port: 1;;Gdańsk;;nad Motławą',
      'Stolica: {{2;;Kraków;;Wawel}} i {{Źrebię}}',
    ]);
  });

  it('leaves what is no cloze as it was', () => {
    expect(
      showOutline([
        'Zażółć gęślą jaźń: 1;;2 i a::b',
        'Kod `{{c1::nie}}` i `==1;;też nie==`',
        'Makro {{embed [[Strona]]}} i {{c1::}} oraz ====',
        'Ścieżka \\{{c1::nie}} i [[Strona ==1;;nie==|Źródło]]',
      ]),
    ).toEqual([
      'Zażółć gęślą jaźń: 1;;2 i a::b',
      'Kod {{c1::nie}} i ==1;;też nie==',
      'Makro {{embed Strona}} i {{c1::}} oraz ====',
      'Ścieżka \\{{c1::nie}} i Źródło',
    ]);
    cleanup();
    // With every kind on: Logseq's `{{cloze …}}`, an empty answer, a `question::answer` card's
    // bold and a property line's highlight are still no clozes.
    expect(
      showOutline(
        ['{{cloze Gdańsk}} i {{;;}}', '**1;;Stolica** Peru::Lima', 'opis:: ==1;;ważne=='],
        { settings: ALL_KINDS },
      ),
    ).toEqual(['{{cloze Gdańsk}} i {{;;}}', '1;;Stolica Peru::Lima', 'opis:: 1;;ważne']);
  });

  it('shows the words the editor draws for the same line', () => {
    const lines = [
      'Wąż to {{c1::gad::zwierzę}} w trawie',
      'Astronom ==1;;Kopernik;;astronom== z miasta **2;;Toruń** ({{4;;żuraw}}, {{Źrebię}})',
      '**Ważne: ==1;;Wisła;;rzeka==** i ***bardzo {{c2::żółte}}***',
      'Kod `{{c1::nie}}` i ==Rysy== oraz **Gdańsk**',
      '==1;;**Łódź**;;miasto== nad ~~==2;;Odrą==~~ *{{c3::Wartą}}*',
    ];
    for (const settings of [DEFAULT_KINDS, ALL_KINDS]) {
      const clozes = {
        highlights: settings.clozeHighlights,
        bold: settings.clozeBold,
        curly: settings.clozeCurly,
      };
      const drawn = lines.map((text) => {
        const { container, unmount } = render(
          <InlineMarkdown text={text} flashcardDeck clozes={clozes} />,
        );
        // The outline leaves a cloze's number and hint out.
        container
          .querySelectorAll('.inline-cloze__num, .inline-cloze__hint')
          .forEach((el) => el.remove());
        const words = container.textContent;
        unmount();
        return words;
      });
      const outline = showOutline(lines, { settings });
      cleanup();
      if (settings === ALL_KINDS) expect(outline).toEqual(drawn);
      // With `{{…}}` clozes off the page draws `{{4;;żuraw}}` as a macro chip: compare the rest.
      else expect(outline.filter((_, i) => i !== 1)).toEqual(drawn.filter((_, i) => i !== 1));
    }
  });

  it('reads a heading with a flashcard tag as a deck line in any note', () => {
    expect(
      showOutline(['Gady #fiszki {{c1::gad::zwierzę}}', 'Zwykły {{c1::gad::zwierzę}}'], {
        tags: ['dom'],
      }),
    ).toEqual(['Gady #fiszki gad', 'Zwykły {{c1::gad::zwierzę}}']);
  });

  it('keeps cloze text as text (no HTML from a note)', () => {
    const [text] = showOutline(['{{c1::<img src=x onerror="alert(1)">::<b>x</b>}}']);
    expect(text).toBe('<img src=x onerror="alert(1)">');
    expect(screen.getByTestId('inspector-outline-h0').querySelector('img')).toBeNull();
  });
});
