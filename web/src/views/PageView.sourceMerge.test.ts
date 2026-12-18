import { describe, expect, it } from 'vitest';
import { mergeSourceDraft } from './PageView';

/** `mergeSourceDraft`'s text and whether both versions of some lines were kept. */
function merge(base: string, draft: string, outside: string) {
  const { text, keptBoth } = mergeSourceDraft(base, draft, outside);
  return { text, keptBoth };
}

describe('mergeSourceDraft: a Source draft and a change made outside it', () => {
  it('takes lines only one of them changed from that one', () => {
    expect(
      merge(
        '# Notatka\n\n- Pierwsza linia\n- Druga linia\n',
        '# Notatka\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n',
        '# Notatka\n\n- Pierwsza linia\n- Druga linia\n- Notatka z telefonu: żółw\n',
      ),
    ).toEqual({
      text: '# Notatka\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n- Notatka z telefonu: żółw\n',
      keptBoth: false,
    });
  });

  it('keeps both versions of a line both changed: the outside one, the draft right below', () => {
    expect(
      merge(
        '- pierwszy\n- drugi blok\n- trzeci\n',
        '- pierwszy\n- drugi blok — moje: ąćęłńóśźż\n- trzeci\n',
        '- pierwszy\n- drugi blok z dysku: żółw\n- trzeci\n- czwarty z dysku\n',
      ),
    ).toEqual({
      text: '- pierwszy\n- drugi blok z dysku: żółw\n- drugi blok — moje: ąćęłńóśźż\n- trzeci\n- czwarty z dysku\n',
      keptBoth: true,
    });
  });

  it('does not take a line added right after the line typed in for a change of that line', () => {
    // The usual case: the last line is being typed in, and another device appends below it.
    expect(merge('- a\n- b\n', '- a\n- b: żółć\n', '- a\n- b\n- z telefonu\n')).toEqual({
      text: '- a\n- b: żółć\n- z telefonu\n',
      keptBoth: false,
    });
    expect(merge('- a\n- b\n', '- a: żółć\n- b\n', '- z telefonu\n- a\n- b\n')).toEqual({
      text: '- z telefonu\n- a: żółć\n- b\n',
      keptBoth: false,
    });
  });

  it('keeps lines the draft added around a line that changed outside', () => {
    expect(merge('- b\n', '- a\n- b\n- c\n', '- B z dysku\n')).toEqual({
      text: '- a\n- B z dysku\n- c\n',
      keptBoth: false,
    });
  });

  it('keeps both when both add lines at the same place: the outside ones first', () => {
    expect(merge('- a\n', '- a\n- moje', '- a\n- z telefonu\n')).toEqual({
      text: '- a\n- z telefonu\n- moje',
      keptBoth: false,
    });
    expect(merge('', 'moje\n', 'z telefonu\n')).toEqual({
      text: 'z telefonu\nmoje\n',
      keptBoth: false,
    });
  });

  it('keeps what was typed in a line removed outside, and a line changed outside that the draft removed', () => {
    expect(merge('- a\n- b\n- c\n', '- a\n- b: moje\n- c\n', '- a\n- c\n')).toEqual({
      text: '- a\n- b: moje\n- c\n',
      keptBoth: true,
    });
    expect(merge('- a\n- b\n- c\n', '- a\n- c\n', '- a\n- b z dysku\n- c\n')).toEqual({
      text: '- a\n- b z dysku\n- c\n',
      keptBoth: true,
    });
  });

  it('takes the same change made by both once', () => {
    expect(merge('- a\n- b\n', '- a\n- b!\n', '- a\n- b!\n')).toEqual({
      text: '- a\n- b!\n',
      keptBoth: false,
    });
  });

  it('compares lines without their line endings and keeps the draft’s', () => {
    // A textarea gives a CRLF note back with `\n`: that alone is no change of any line.
    expect(merge('- a\r\n- b\r\n', '- a: żółć\n- b\n', '- a\r\n- b\r\n- c\r\n')).toEqual({
      text: '- a: żółć\n- b\n- c\n',
      keptBoth: false,
    });
    expect(merge('- a\r\n- b\r\n', '- a: żółć\r\n- b\r\n', '- a\n- b\n- c\n')).toEqual({
      text: '- a: żółć\r\n- b\r\n- c\r\n',
      keptBoth: false,
    });
    // Nothing changed outside but the line endings: the draft as it is.
    expect(merge('- a\r\n- b\r\n', '- a: żółć\n- b\n', '- a\n- b\n')).toEqual({
      text: '- a: żółć\n- b\n',
      keptBoth: false,
    });
  });

  it('ends every line but the last with a line break, whichever text it came from', () => {
    expect(merge('- a\n- b', '- a: moje\n- b', '- a\n- b\n- c')).toEqual({
      text: '- a: moje\n- b\n- c',
      keptBoth: false,
    });
    // The draft removed the last line break; the outside change is elsewhere.
    expect(merge('- a\n- b\n', '- a\n- b', '- a z dysku\n- b\n')).toEqual({
      text: '- a z dysku\n- b',
      keptBoth: false,
    });
  });

  it('says where a caret of the draft is in the merged text', () => {
    const base = '# Notatka\n\n- Pierwsza linia\n- Druga linia\n';
    const draft = '# Notatka\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n';
    const outside = '# Notatka z dysku\n- Z telefonu: żółw\n\n- Pierwsza linia\n- Druga linia\n';
    const merged = mergeSourceDraft(base, draft, outside);
    expect(merged.text).toBe(
      '# Notatka z dysku\n- Z telefonu: żółw\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n',
    );
    // In a line the draft keeps: the same place of that line.
    expect(merged.mapOffset(draft.indexOf(' jaźń'))).toBe(merged.text.indexOf(' jaźń'));
    expect(merged.mapOffset(draft.indexOf('- Druga'))).toBe(merged.text.indexOf('- Druga'));
    // In a line the outside change replaced: where its replacement starts.
    expect(merged.mapOffset(4)).toBe(0);
    // After the last line break: the end of the note.
    expect(merged.mapOffset(draft.length)).toBe(merged.text.length);
    // A draft without a last line break: its end is in its last line.
    const typing = mergeSourceDraft('- a\n', '- a\n- moje', '- a\n- z telefonu\n');
    expect(typing.mapOffset('- a\n- moje'.length)).toBe(typing.text.length);
  });

  it('never loses a line either of them wrote, whatever the three texts are', () => {
    // A fixed pseudo-random walk over small notes made of few distinct lines, so that the same
    // line is often there twice and both often touch the same place.
    let seed = 20261218;
    const random = (n: number) => {
      seed = (seed * 1103515245 + 12345) & 0x7fffffff;
      return seed % n;
    };
    const words = ['zażółć', 'gęślą', 'jaźń', 'żółw', 'łąka', ''];
    const note = (lines: string[], crlf: boolean, finalBreak: boolean) =>
      lines.join(crlf ? '\r\n' : '\n') + (finalBreak && lines.length > 0 ? (crlf ? '\r\n' : '\n') : '');
    const edit = (lines: string[], mark: string) => {
      const next = [...lines];
      for (let n = random(3); n >= 0; n -= 1) {
        const at = random(next.length + 1);
        const kind = random(3);
        if (kind === 0) next.splice(at, 0, `${words[random(words.length)]} ${mark}${random(4)}`);
        else if (kind === 1 && next.length > 0) next.splice(Math.min(at, next.length - 1), 1);
        else if (next.length > 0) next[Math.min(at, next.length - 1)] += ` ${mark}${random(4)}`;
      }
      return next;
    };
    const linesOf = (text: string) => text.split(/\r?\n/);

    for (let round = 0; round < 400; round += 1) {
      const baseLines = Array.from({ length: random(7) }, () => words[random(words.length)]!);
      const draftLines = edit(baseLines, 'moje');
      const outsideLines = edit(baseLines, 'z-dysku');
      const base = note(baseLines, random(2) === 0, random(2) === 0);
      const draft = note(draftLines, false, random(2) === 0);
      const outside = note(outsideLines, random(2) === 0, random(2) === 0);
      const merged = mergeSourceDraft(base, draft, outside);
      const kept = linesOf(merged.text);
      const context = JSON.stringify({ base, draft, outside, merged: merged.text });
      for (const line of [...draftLines, ...outsideLines]) {
        if (!baseLines.includes(line)) expect(kept, context).toContain(line);
      }
      // No line comes from nowhere, and no line break is doubled or lost between lines.
      for (const line of kept) {
        expect([...baseLines, ...draftLines, ...outsideLines, ''], context).toContain(line);
      }
      // Nothing changed outside: the draft. Nothing typed: the note as it is outside.
      expect(mergeSourceDraft(base, draft, base).text, context).toBe(draft);
      expect(linesOf(mergeSourceDraft(base, base, outside).text), context).toEqual(
        linesOf(outside),
      );
      // A caret stays inside the text.
      for (let offset = 0; offset <= draft.length; offset += 1) {
        const mapped = merged.mapOffset(offset);
        expect(mapped, context).toBeGreaterThanOrEqual(0);
        expect(mapped, context).toBeLessThanOrEqual(merged.text.length);
      }
    }
  });
});
