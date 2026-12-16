import { describe, expect, it } from 'vitest';
import { extractNoteFootnotes, extractReferenceLinks } from './OfmBlocks';

const BT3 = '```';
const BT4 = '````';

describe('extractNoteFootnotes — code fences', () => {
  it('keeps definitions inside a 4-backtick fence that contains a 3-backtick example', () => {
    const md = [
      'Tekst z przypisem[^real].',
      BT4 + 'markdown',
      BT3,
      '[^1]: inside fence',
      '[ref]: https://example.com',
      BT3,
      '[^1]: still inside fence',
      BT4,
      '',
      '[^real]: Prawdziwy przypis — zażółć',
      '[after]: https://after.example.com',
    ].join('\n');
    const { definitions, defLineIndices } = extractNoteFootnotes(md);
    expect(definitions.map((d) => d.id)).toEqual(['real']);
    expect(definitions[0]!.text).toBe('Prawdziwy przypis — zażółć');
    expect([...defLineIndices]).toEqual([9]);

    const refs = extractReferenceLinks(md);
    expect(refs.has('ref')).toBe(false);
    expect(refs.get('after')).toBe('https://after.example.com');
  });

  it('does not close a tilde fence on backticks (and vice versa)', () => {
    const tilde = ['~~~', BT3, '[^2]: inside tilde fence', BT3, '[^3]: still inside', '~~~', '[^4]: out'].join(
      '\n',
    );
    const t = extractNoteFootnotes(tilde);
    expect(t.definitions.map((d) => d.id)).toEqual(['4']);
    expect([...t.defLineIndices]).toEqual([6]);

    const backtick = [BT3 + 'text', '~~~', '[^5]: inside backtick fence', '~~~', '[x]: https://x.pl', BT3].join(
      '\n',
    );
    const b = extractNoteFootnotes(backtick);
    expect(b.definitions).toEqual([]);
    expect(b.defLineIndices.size).toBe(0);
    expect(extractReferenceLinks(backtick).size).toBe(0);
  });

  it('needs a closing fence at least as long as the opening one', () => {
    const md = ['~~~~', '~~~', '[^6]: inside', '~~~~~', '[^7]: after'].join('\n');
    const { definitions } = extractNoteFootnotes(md);
    expect(definitions.map((d) => d.id)).toEqual(['7']);
  });

  it('does not close a fence on a line with an info string', () => {
    const md = [BT3, BT3 + 'js', '[^8]: inside', BT3, '[^9]: after'].join('\n');
    expect(extractNoteFootnotes(md).definitions.map((d) => d.id)).toEqual(['9']);
  });

  it('ignores fences indented four or more spaces and backtick info strings with backticks', () => {
    const md = ['    ' + BT3, '[^a]: real', BT3 + ' a`b', '[^b]: also real'].join('\n');
    expect(extractNoteFootnotes(md).definitions.map((d) => d.id)).toEqual(['a', 'b']);
  });

  it('ignores inline footnotes inside fenced code', () => {
    const md = [BT4, 'kod ^[nie przypis] i [^x]', BT3, BT4, 'Tekst ^[prawdziwy]'].join('\n');
    const { definitions } = extractNoteFootnotes(md);
    expect(definitions.map((d) => d.text)).toEqual(['prawdziwy']);
  });

  it('handles CRLF line endings', () => {
    const md = [
      'Tekst[^c].',
      BT4,
      '[^c]: fake',
      '[r]: https://fake.example.com',
      BT3,
      BT4 + '  ',
      '[^c]: Żółw',
      '[r]: https://real.example.com',
    ].join('\r\n');
    const { definitions, defLineIndices } = extractNoteFootnotes(md);
    expect(definitions.map((d) => [d.id, d.text])).toEqual([['c', 'Żółw']]);
    expect([...defLineIndices]).toEqual([6]);
    expect(extractReferenceLinks(md).get('r')).toBe('https://real.example.com');
  });
});

describe('extractNoteFootnotes — inline footnotes', () => {
  const inlineTexts = (md: string) =>
    extractNoteFootnotes(md)
      .definitions.filter((d) => d.inline)
      .map((d) => d.text);

  it('keeps wikilinks inside an inline footnote whole', () => {
    expect(inlineTexts('Zdanie^[see [[Strona główna]]] dalej.')).toEqual(['see [[Strona główna]]']);
  });

  it('keeps wikilinks with aliases and markdown links with Polish text', () => {
    expect(
      inlineTexts('A^[zobacz [[Zażółć gęślą jaźń|ąćęłńóśźż]] i [link](https://example.pl)] B'),
    ).toEqual(['zobacz [[Zażółć gęślą jaźń|ąćęłńóśźż]] i [link](https://example.pl)']);
    expect(inlineTexts('^[link [opis](https://example.com) i [[Zażółć|alias]]]')).toEqual([
      'link [opis](https://example.com) i [[Zażółć|alias]]',
    ]);
  });

  it('finds several inline footnotes and references on one line', () => {
    const md = 'A^[pierwszy [[X]]] B[^n] C^[drugi] D\n\n[^n]: Nazwany';
    const { definitions } = extractNoteFootnotes(md);
    expect(definitions.map((d) => [d.id, d.text, d.inline])).toEqual([
      ['inline-1', 'pierwszy [[X]]', true],
      ['n', 'Nazwany', false],
      ['inline-2', 'drugi', true],
    ]);
  });

  it('respects escaped brackets and inline code inside an inline footnote', () => {
    expect(inlineTexts('A^[tekst \\] dalej] B')).toEqual(['tekst \\] dalej']);
    expect(inlineTexts('A^[kod `]` tu] B')).toEqual(['kod `]` tu']);
  });

  it('survives unclosed and malformed inline footnotes', () => {
    expect(inlineTexts('^[unclosed [[wikilink')).toEqual([]);
    expect(inlineTexts('^[unclosed [[wikilink]] ^[ok]')).toEqual(['ok']);
    expect(inlineTexts('^[]^[')).toEqual([]);
    expect(inlineTexts('^['.repeat(2000))).toEqual([]);
  });

  it('handles inline footnotes with CRLF', () => {
    expect(inlineTexts('A^[[[Strona główna]]]\r\nB^[ąę]\r\n')).toEqual(['[[Strona główna]]', 'ąę']);
  });
});
