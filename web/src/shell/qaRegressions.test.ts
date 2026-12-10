import { describe, expect, it } from 'vitest';
import { journalDayRichSignature } from '@/views/journalRichBlocks';
import { fuzzyScore } from './fuzzy';
import { markdownToPreviewText } from './plainText';

describe('fuzzyScore (command palette)', () => {
  it('keeps prefix and substring matches first', () => {
    expect(fuzzyScore('zmień', 'Zmień język')).toBeGreaterThan(fuzzyScore('zmień', 'Nowa strona'));
    expect(fuzzyScore('jezyk', 'Zmień język')).toBeGreaterThan(0);
  });

  it('matches the starts of several words in order', () => {
    expect(fuzzyScore('zm jez', 'Zmień język')).toBe(55);
    expect(fuzzyScore('nowa str', 'Nowa strona w folderze')).toBe(85);
    expect(fuzzyScore('now fol', 'Nowa strona w folderze')).toBe(55);
  });

  it('does not match letters scattered over a long description', () => {
    expect(fuzzyScore('zmien', 'Zaległe, dziś i przypomnienia')).toBe(0);
    expect(fuzzyScore('zmień', 'Strony oznaczone #theme lub właściwością theme:: nadpisują tokeny')).toBe(0);
  });

  it('still accepts a compact subsequence', () => {
    expect(fuzzyScore('dzn', 'dziennik')).toBeGreaterThan(0);
  });
});

describe('markdownToPreviewText', () => {
  it('shows wikilinks as their words', () => {
    expect(markdownToPreviewText('Przejrzeć [[Remont mieszkania]] i zamówić farbę')).toBe(
      'Przejrzeć Remont mieszkania i zamówić farbę',
    );
    expect(markdownToPreviewText('Pierwszy dzień z [[Witaj w Brulionie|Brulionem]]')).toBe(
      'Pierwszy dzień z Brulionem',
    );
    expect(markdownToPreviewText('Obiad: [[Przepisy#Pierogi ruskie]]')).toBe(
      'Obiad: Przepisy › Pierogi ruskie',
    );
  });

  it('turns bracketed tags into plain tags', () => {
    expect(markdownToPreviewText('Lalka — Bolesław Prus #[[do przeczytania]]')).toBe(
      'Lalka — Bolesław Prus #do przeczytania',
    );
  });

  it('drops emphasis, highlights and link syntax but keeps code as typed', () => {
    expect(markdownToPreviewText('**Fiszki** i ==ser== oraz ~~stare~~ [strona](https://x.pl)')).toBe(
      'Fiszki i ser oraz stare strona',
    );
    expect(markdownToPreviewText('Wiersz z `::` i `[[nie link]]` to *fiszka*')).toBe(
      'Wiersz z :: i [[nie link]] to fiszka',
    );
  });
});

describe('journalDayRichSignature', () => {
  const day = (texts: string[]) => ({ blocks: texts.map((text, i) => ({ id: `b${i}`, indent: 0, text })) });

  it('is null for a day without rich content', () => {
    expect(journalDayRichSignature(day(['Spacer po parku, 8 km #zdrowie', 'zażółć gęślą jaźń']))).toBeNull();
  });

  it('marks days with calc blocks, inline calculations, embeds and tables', () => {
    expect(journalDayRichSignature(day(['Wydatki dnia:', '```calc\nKawa: 14 zł\nsuma\n```']))).not.toBeNull();
    expect(journalDayRichSignature(day(['Razem: `= 2 + 2`']))).not.toBeNull();
    expect(journalDayRichSignature(day(['![[plan-mieszkania.svg]]']))).not.toBeNull();
    expect(journalDayRichSignature(day(['| a | b |\n| - | - |\n| 1 | 2 |']))).not.toBeNull();
  });

  it('changes when the text changes', () => {
    const a = journalDayRichSignature(day(['```calc\nKawa: 14 zł\n```']));
    const b = journalDayRichSignature(day(['```calc\nKawa: 15 zł\n```']));
    expect(a).not.toBe(b);
  });
});

describe('withoutTitleHeading', () => {
  it('hides a leading H1 that repeats the title (case and diacritics folded)', async () => {
    const { withoutTitleHeading } = await import('@/views/PageView');
    const blocks = [{ text: '# Witaj w Brulionie' }, { text: 'Akapit' }];
    expect(withoutTitleHeading(blocks, 'Witaj w Brulionie')).toEqual([{ text: 'Akapit' }]);
    expect(withoutTitleHeading([{ text: '# ZAŻÓŁĆ' }, { text: 'x' }], 'zażółć')).toEqual([{ text: 'x' }]);
  });

  it('keeps a different heading, a lone heading and H2s', async () => {
    const { withoutTitleHeading } = await import('@/views/PageView');
    const other = [{ text: '# Inny tytuł' }, { text: 'x' }];
    expect(withoutTitleHeading(other, 'Strona')).toBe(other);
    const lone = [{ text: '# Strona' }];
    expect(withoutTitleHeading(lone, 'Strona')).toBe(lone);
    const h2 = [{ text: '## Strona' }, { text: 'x' }];
    expect(withoutTitleHeading(h2, 'Strona')).toBe(h2);
  });
});

describe('InlineMarkdown bracketed tags', () => {
  it('renders #[[do przeczytania]] as one tag', async () => {
    const { render, screen, fireEvent } = await import('@testing-library/react');
    const { InlineMarkdown } = await import('./InlineMarkdown');
    const { createElement } = await import('react');
    const clicked: string[] = [];
    render(
      createElement(InlineMarkdown, {
        text: 'Lalka — Bolesław Prus #[[do przeczytania]] i #czytanie',
        onClickTag: (tag: string) => clicked.push(tag),
      }),
    );
    const tag = screen.getByRole('button', { name: '#do przeczytania' });
    fireEvent.click(tag);
    expect(clicked).toEqual(['do przeczytania']);
    expect(screen.getByRole('button', { name: '#czytanie' })).toBeInTheDocument();
  });
});
