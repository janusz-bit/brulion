import { act, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import type { FlashcardsSettingsDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown } from './InlineMarkdown';

// docs/SYNTAX.md §15 "Settings of the cards": in a flashcard deck note the editor draws the clozes
// the notebook's cloze kinds make (`==…==`, `**…**`, `{{…}}`) and Anki's `{{c1::…}}` always.

const ALL_ON = { highlights: true, bold: true, curly: true };

function clozes(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>('[data-testid="inline-cloze"]'));
}

afterEach(() => {
  act(() => useAppStore.setState({ flashcardsSettings: null }));
});

describe('InlineMarkdown clozes in a deck note', () => {
  it('draws an Anki cloze with its number and hint, never as a macro chip', () => {
    const { container } = render(
      <InlineMarkdown text="Żółw to {{c1::żółw::zwierzę}} w skorupie" flashcardDeck />,
    );
    const [cloze] = clozes(container);
    expect(cloze).toBeDefined();
    expect(cloze!.dataset.clozeKind).toBe('anki');
    expect(cloze!.dataset.clozeNumber).toBe('1');
    expect(cloze!.querySelector('.inline-cloze__answer')?.textContent).toBe('żółw');
    expect(cloze!.querySelector('.inline-cloze__hint')?.textContent).toBe('zwierzę');
    expect(cloze!.querySelector('.inline-cloze__num')?.textContent).toBe('c1');
    expect(screen.queryByTestId('macro-chip')).toBeNull();
    expect(container.textContent).toContain('Żółw to ');
    expect(container.textContent).toContain(' w skorupie');
  });

  it('reads `{{1::…}}` and `{{C12::…}}` as Anki too', () => {
    const { container } = render(
      <InlineMarkdown text="{{1::Łódź}} i {{C12::Gniezno::pierwsza}}" flashcardDeck />,
    );
    const found = clozes(container);
    expect(found.map((c) => c.dataset.clozeNumber)).toEqual(['1', '12']);
    expect(found.map((c) => c.querySelector('.inline-cloze__answer')?.textContent)).toEqual([
      'Łódź',
      'Gniezno',
    ]);
  });

  it('draws curly clozes only when the notebook turns them on, never Logseq’s `{{cloze …}}`', () => {
    const { container, rerender } = render(
      <InlineMarkdown text="Stolica: {{Warszawa}}" flashcardDeck clozes={ALL_ON} />,
    );
    expect(clozes(container)).toHaveLength(1);
    expect(clozes(container)[0]!.dataset.clozeKind).toBe('curly');
    expect(clozes(container)[0]!.dataset.clozeNumber).toBeUndefined();

    rerender(
      <InlineMarkdown
        text="{{2;;Kraków;;dawna stolica}}"
        flashcardDeck
        clozes={ALL_ON}
      />,
    );
    const [numbered] = clozes(container);
    expect(numbered!.dataset.clozeNumber).toBe('2');
    expect(numbered!.querySelector('.inline-cloze__answer')?.textContent).toBe('Kraków');
    expect(numbered!.querySelector('.inline-cloze__hint')?.textContent).toBe('dawna stolica');

    rerender(
      <InlineMarkdown
        text="Stolica: {{Warszawa}}"
        flashcardDeck
        clozes={{ ...ALL_ON, curly: false }}
      />,
    );
    expect(clozes(container)).toHaveLength(0);

    rerender(<InlineMarkdown text="{{cloze Gdańsk}}" flashcardDeck clozes={ALL_ON} />);
    expect(clozes(container)).toHaveLength(0);
    rerender(<InlineMarkdown text="{{;;}}" flashcardDeck clozes={ALL_ON} />);
    expect(clozes(container)).toHaveLength(0);
  });

  it('draws bold clozes only when they are on; bold prose stays bold otherwise', () => {
    const { container, rerender } = render(
      <InlineMarkdown text="Port nad Motławą: **Gdańsk**" flashcardDeck clozes={ALL_ON} />,
    );
    const [bold] = clozes(container);
    expect(bold!.dataset.clozeKind).toBe('bold');
    expect(bold!.querySelector('.inline-cloze__answer')?.textContent).toBe('Gdańsk');
    expect(container.querySelector('strong.inline-bold')).toBeNull();

    rerender(
      <InlineMarkdown
        text="Port nad Motławą: **Gdańsk**"
        flashcardDeck
        clozes={{ ...ALL_ON, bold: false }}
      />,
    );
    expect(clozes(container)).toHaveLength(0);
    expect(container.querySelector('strong.inline-bold')?.textContent).toBe('Gdańsk');
  });

  it('draws a numbered highlight cloze with its hint', () => {
    const { container } = render(
      <InlineMarkdown text="Najdłuższa rzeka: ==1;;Wisła;;rzeka==" flashcardDeck clozes={ALL_ON} />,
    );
    const [hl] = clozes(container);
    expect(hl!.dataset.clozeKind).toBe('highlight');
    expect(hl!.dataset.clozeNumber).toBe('1');
    expect(hl!.querySelector('.inline-cloze__answer')?.textContent).toBe('Wisła');
    expect(hl!.querySelector('.inline-cloze__hint')?.textContent).toBe('rzeka');
  });

  it('leaves ordinary notes, code spans, cards and property lines alone', () => {
    const { container, rerender } = render(
      <InlineMarkdown text="Zwykły **tekst** i {{c1::żółw}}" clozes={ALL_ON} />,
    );
    expect(clozes(container)).toHaveLength(0);
    expect(container.querySelector('strong.inline-bold')?.textContent).toBe('tekst');

    rerender(<InlineMarkdown text="Kod `**nie**` tutaj" flashcardDeck clozes={ALL_ON} />);
    expect(clozes(container)).toHaveLength(0);
    expect(container.querySelector('code.inline-code')?.textContent).toBe('**nie**');

    // A `question::answer` line is a basic card: its bold is no cloze (§15).
    rerender(<InlineMarkdown text="**Stolica** Peru::Lima" flashcardDeck clozes={ALL_ON} />);
    expect(screen.getByTestId('inline-flashcard')).toBeInTheDocument();
    expect(clozes(container)).toHaveLength(0);

    rerender(<InlineMarkdown text="opis:: **ważne**" flashcardDeck clozes={ALL_ON} />);
    expect(clozes(container)).toHaveLength(0);
  });

  it('keeps cloze text as text (no HTML from a note)', () => {
    const { container } = render(
      <InlineMarkdown
        text={'{{c1::<img src=x onerror="alert(1)">::<script>alert(2)</script>}}'}
        flashcardDeck
      />,
    );
    const [cloze] = clozes(container);
    expect(cloze).toBeDefined();
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('script')).toBeNull();
    expect(cloze!.querySelector('.inline-cloze__answer')?.textContent).toBe(
      '<img src=x onerror="alert(1)">',
    );
  });

  it('follows the notebook’s settings from the store when no kinds are given', () => {
    const { container, rerender } = render(
      <InlineMarkdown text="**Toruń** i ==Wrocław==" flashcardDeck />,
    );
    // Defaults (the plugin's): highlights on, bold and curly off.
    expect(clozes(container).map((c) => c.dataset.clozeKind)).toEqual(['highlight']);

    act(() =>
      useAppStore.setState({
        flashcardsSettings: {
          clozeHighlights: false,
          clozeBold: true,
          clozeCurly: false,
        } as FlashcardsSettingsDto,
      }),
    );
    rerender(<InlineMarkdown text="**Toruń** i ==Wrocław==" flashcardDeck />);
    expect(clozes(container).map((c) => c.dataset.clozeKind)).toEqual(['bold']);
  });
});
