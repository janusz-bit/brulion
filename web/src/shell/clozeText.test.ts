import { describe, expect, it } from 'vitest';
import { clozeAnswersText, DEFAULT_CLOZE_KINDS, type ClozeKinds } from './clozeText';
import { clozeAnswersOfLine } from './InlineMarkdown';

// docs/SYNTAX.md §15: a cloze as plain text is its answer — no braces or marks, number or hint.

const ALL_ON: ClozeKinds = { highlights: true, bold: true, curly: true };
const ALL_OFF: ClozeKinds = { highlights: false, bold: false, curly: false };

describe('clozeAnswersText', () => {
  it('turns Anki clozes into their answers whatever the kinds are', () => {
    for (const kinds of [DEFAULT_CLOZE_KINDS, ALL_ON, ALL_OFF]) {
      expect(clozeAnswersText('Wąż to {{c1::gad::zwierzę}}', kinds)).toBe('Wąż to gad');
      expect(clozeAnswersText('{{c1::żółw}}', kinds)).toBe('żółw');
      expect(clozeAnswersText('{{1::Łódź}} i {{C12::Gniezno::pierwsza}}', kinds)).toBe(
        'Łódź i Gniezno',
      );
    }
  });

  it('turns numbered highlight, bold and curly clozes into their answers when they are on', () => {
    expect(clozeAnswersText('Rzeka ==1;;Wisła;;rzeka==', DEFAULT_CLOZE_KINDS)).toBe('Rzeka Wisła');
    expect(clozeAnswersText('==Rysy== w ==2;;Tatrach==', DEFAULT_CLOZE_KINDS)).toBe(
      'Rysy w Tatrach',
    );
    expect(clozeAnswersText('**1;;Gdańsk;;port** i **Sopot**', ALL_ON)).toBe('Gdańsk i Sopot');
    expect(clozeAnswersText('{{2;;Kraków;;Wawel}} i {{Źrebię}}', ALL_ON)).toBe('Kraków i Źrebię');
  });

  it('leaves the marks of a kind that is off', () => {
    expect(clozeAnswersText('**1;;Gdańsk;;port**', DEFAULT_CLOZE_KINDS)).toBe('**1;;Gdańsk;;port**');
    expect(clozeAnswersText('{{2;;Kraków;;Wawel}}', DEFAULT_CLOZE_KINDS)).toBe(
      '{{2;;Kraków;;Wawel}}',
    );
    expect(clozeAnswersText('==1;;Wisła;;rzeka==', ALL_OFF)).toBe('==1;;Wisła;;rzeka==');
  });

  it('handles several clozes of different kinds on one line', () => {
    expect(
      clozeAnswersText(
        '==1;;Kopernik;;astronom== z miasta **2;;Toruń** ({{c3::gęś::ptak}}, {{4;;żuraw}})',
        ALL_ON,
      ),
    ).toBe('Kopernik z miasta Toruń (gęś, żuraw)');
  });

  it('finds a cloze inside emphasis that is none, and keeps an answer’s own Markdown', () => {
    expect(clozeAnswersText('**Ważne: ==1;;Wisła;;rzeka==**', DEFAULT_CLOZE_KINDS)).toBe(
      '**Ważne: Wisła**',
    );
    expect(clozeAnswersText('***Bardzo {{c1::ważne}}***', ALL_ON)).toBe('***Bardzo ważne***');
    expect(clozeAnswersText('{{c1::**żółw**::zwierzę}}', ALL_ON)).toBe('**żółw**');
    // An answer is not read for clozes again (the renderer draws none inside one).
    expect(clozeAnswersText('==1;;{{c2::gęś}};;ptak==', ALL_ON)).toBe('{{c2::gęś}}');
  });

  it('leaves text that is no cloze byte for byte', () => {
    for (const text of [
      '',
      'Zażółć gęślą jaźń',
      '1;;Wisła;;rzeka',
      'c1::gad::zwierzę',
      'a::b i std::vec',
      '{{cloze Gdańsk}}',
      '{{c1::}}',
      '{{c1:: ::podpowiedź}}',
      '{{;;}}',
      '==;;podpowiedź==',
      '{{c1::nie zamknięte',
      '==1;;nie zamknięte',
      'Kod `{{c1::nie}}` i `==1;;też nie==` oraz `**1;;nie**`',
      '\\{{c1::nie}}',
      '[[Strona ==1;;nie==]] i ![[plik {{c1::nie}}.png]]',
      '$a ==1;;b== c$ i $$x {{c1::y}}$$',
    ]) {
      expect(clozeAnswersText(text, ALL_ON)).toBe(text);
    }
    expect(clozeAnswersText('{{embed [[Strona]]}} i {{date}}', DEFAULT_CLOZE_KINDS)).toBe(
      '{{embed [[Strona]]}} i {{date}}',
    );
  });

  it('gives the answer as typed, HTML included (the caller renders it as text)', () => {
    expect(clozeAnswersText('{{c1::<img src=x onerror="alert(1)">::<b>x</b>}}', ALL_ON)).toBe(
      '<img src=x onerror="alert(1)">',
    );
  });

  it('stops at emphasis nested deeper than the renderer follows', () => {
    const deep = `${'**a '.repeat(8)}{{c1::gad}}${' a**'.repeat(8)}`;
    expect(() => clozeAnswersText(deep, ALL_ON)).not.toThrow();
  });
});

describe('clozeAnswersOfLine', () => {
  it('reads clozes only on a deck note’s line', () => {
    expect(clozeAnswersOfLine('Wąż to {{c1::gad::zwierzę}}', true, DEFAULT_CLOZE_KINDS)).toBe(
      'Wąż to gad',
    );
    expect(clozeAnswersOfLine('Wąż to {{c1::gad::zwierzę}}', false, ALL_ON)).toBe(
      'Wąż to {{c1::gad::zwierzę}}',
    );
    expect(clozeAnswersOfLine('==1;;Wisła;;rzeka==', false, ALL_ON)).toBe('==1;;Wisła;;rzeka==');
  });

  it('reads none on a `question::answer` card or a property line', () => {
    expect(clozeAnswersOfLine('**1;;Stolica** Peru::Lima', true, ALL_ON)).toBe(
      '**1;;Stolica** Peru::Lima',
    );
    expect(clozeAnswersOfLine('żółw:::==1;;turtle==', true, ALL_ON)).toBe('żółw:::==1;;turtle==');
    expect(clozeAnswersOfLine('opis:: ==1;;ważne==', true, ALL_ON)).toBe('opis:: ==1;;ważne==');
  });

  it('keeps a trailing block id and reads the line before it', () => {
    expect(clozeAnswersOfLine('Rzeka ==1;;Wisła;;rzeka== ^abc123', true, DEFAULT_CLOZE_KINDS)).toBe(
      'Rzeka Wisła ^abc123',
    );
    // The `::` of an Anki cloze is no card separator.
    expect(clozeAnswersOfLine('{{c1::żółw::zwierzę}} w skorupie', true, ALL_OFF)).toBe(
      'żółw w skorupie',
    );
  });
});
