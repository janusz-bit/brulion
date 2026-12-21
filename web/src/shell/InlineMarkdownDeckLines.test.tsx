import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { InlineMarkdown } from './InlineMarkdown';

// docs/SYNTAX.md §15: a `question::answer` card is one line. A block of several lines (Document
// and Outliner modes draw a block's whole text through InlineMarkdown) holds one card per line.

const cards = () => screen.queryAllByTestId('inline-flashcard');
const part = (card: HTMLElement, which: 'q' | 'a') =>
  card.querySelector(`.inline-flashcard__${which}`)?.textContent;

describe('InlineMarkdown: one card per line of a deck block', () => {
  it('draws consecutive `::` and `:::` lines as distinct cards', () => {
    render(
      <InlineMarkdown
        text={'Stolica Peru :: Lima\nżółw ::: turtle\nGdańsk :: Pomorze ąćęłńóśźż'}
        flashcardDeck
      />,
    );
    const drawn = cards();
    expect(drawn).toHaveLength(3);
    expect(drawn.map((c) => c.dataset.flashcardKind)).toEqual(['basic', 'bidirectional', 'basic']);
    expect(drawn.map((c) => part(c, 'q'))).toEqual(['Stolica Peru', 'żółw', 'Gdańsk']);
    expect(drawn.map((c) => part(c, 'a'))).toEqual(['Lima', 'turtle', 'Pomorze ąćęłńóśźż']);
    expect(document.body.textContent).not.toContain('::');
  });

  it('keeps each card on a line of its own, and the text between them as text', () => {
    const { container } = render(
      <InlineMarkdown text={'a :: b\nc :: d\nzwykły wiersz\ne :: f'} flashcardDeck />,
    );
    // card, line break, card, line break, text, line break, card (the "\n" stays in the text).
    const tags = Array.from(container.childNodes).flatMap((n) =>
      n.nodeType === Node.ELEMENT_NODE ? [(n as Element).tagName] : [],
    );
    expect(tags).toEqual(['SPAN', 'BR', 'SPAN', 'BR', 'BR', 'SPAN']);
    expect(container.textContent).toContain('\nzwykły wiersz\n');
  });

  it('draws only the card lines of a mixed block as cards, the rest as the text it is', () => {
    const { container } = render(
      <InlineMarkdown
        text={'Zwykły **tekst** o żółwiu\nel perro :: pies\ndrugi wiersz\ndom ::: house'}
        flashcardDeck
      />,
    );
    expect(cards().map((c) => part(c, 'q'))).toEqual(['el perro', 'dom']);
    expect(container.querySelectorAll('strong.inline-bold')).toHaveLength(1);
    expect(container.textContent).toContain('Zwykły tekst o żółwiu\n');
    expect(container.textContent).toContain('\ndrugi wiersz\n');
  });

  it('is no card on a property line, whatever its place in the block', () => {
    const { container } = render(
      <InlineMarkdown
        text={'id:: 64a1\nStolica:: Warszawa\nStolica Peru :: Lima\ntags:: fiszki'}
        flashcardDeck
      />,
    );
    expect(cards()).toHaveLength(1);
    expect(part(cards()[0]!, 'q')).toBe('Stolica Peru');
    expect(container.textContent).toContain('id:: 64a1\nStolica:: Warszawa\n');
    expect(container.textContent).toContain('tags:: fiszki');
  });

  it('leaves code, math, wiki-link, URL and Anki cloze lines out of the cards', () => {
    const { container } = render(
      <InlineMarkdown
        text={[
          'Użyj `brulion-app-ui::palette` w kodzie',
          'Wzór $a::b$ jest tylko tekstem',
          'Zobacz [[Notatka::żółw]] jutro',
          'Strona https://example.org/a::b działa',
          'Żółw to {{c1::żółw::zwierzę}} w skorupie',
          'Vec::new() i std::vector',
          'prawdziwa karta :: odpowiedź',
        ].join('\n')}
        flashcardDeck
      />,
    );
    expect(cards()).toHaveLength(1);
    expect(part(cards()[0]!, 'q')).toBe('prawdziwa karta');
    expect(container.querySelector('code.inline-code')?.textContent).toBe(
      'brulion-app-ui::palette',
    );
    expect(container.textContent).toContain('Vec::new() i std::vector');
    expect(container.textContent).toContain('https://example.org/a::b');
  });

  it('skips a fenced code block whole, as the plugin does', () => {
    const { container } = render(
      <InlineMarkdown
        text={'przed :: karta\n```\nnie :: karta\n```\npo :: karta'}
        flashcardDeck
      />,
    );
    expect(cards().map((c) => part(c, 'q'))).toEqual(['przed', 'po']);
    expect(container.textContent).toContain('nie :: karta');
  });

  it('takes the trailing block id off the last line only', () => {
    const { container } = render(
      <InlineMarkdown text={'a :: b\nżółw :: turtle ^blok-1'} flashcardDeck />,
    );
    expect(cards().map((c) => part(c, 'a'))).toEqual(['b', 'turtle']);
    expect(screen.getByTestId('inline-block-id')).toHaveAttribute('title', '^blok-1');
    expect(container.textContent).not.toContain('^blok-1');
  });

  it('draws the lines of a block outside a deck note as text', () => {
    const { container } = render(<InlineMarkdown text={'a :: b\nc ::: d'} />);
    expect(cards()).toHaveLength(0);
    expect(container.textContent).toBe('a :: b\nc ::: d');
  });

  it('draws a single card line as before', () => {
    render(<InlineMarkdown text="el perro::dog" flashcardDeck />);
    expect(cards()).toHaveLength(1);
    expect(part(cards()[0]!, 'a')).toBe('dog');
  });
});
