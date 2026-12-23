import { describe, expect, it } from 'vitest';
import { fileMentionAt, fileMentionToken, insertFileMention } from './fileMentions';

/** `text` with the caret written as "|". */
function at(marked: string): [string, number] {
  const caret = marked.indexOf('|');
  return [marked.replace('|', ''), caret];
}

describe('fileMentionAt', () => {
  it.each([
    ['@|', { start: 0, query: '' }],
    ['Popraw @src/ma|in.rs', { start: 7, query: 'src/ma' }],
    ['Zobacz\n@Żół|', { start: 7, query: 'Żół' }],
    ['(@docs/|', { start: 1, query: 'docs/' }],
    ['[@z\u0307o|', { start: 1, query: 'z\u0307o' }],
  ])('finds the mention being written in %j', (marked, expected) => {
    expect(fileMentionAt(...at(marked))).toEqual(expected);
  });

  it.each(['|@src', 'ala@example|', '@src |', '@a@b|', '@"docs/a b|', 'bez wzmianki|', '@😀|', '|'])(
    'finds none in %j',
    (marked) => {
      expect(fileMentionAt(...at(marked))).toBeNull();
    },
  );
});

describe('fileMentionToken', () => {
  it.each([
    ['src/main.rs', false, '@src/main.rs'],
    ['Żółw/jaźń.md', false, '@Żółw/jaźń.md'],
    ['docs', true, '@docs/'],
    ['docs/a b.md', false, '@"docs/a b.md"'],
    ['Moje notatki', true, '@"Moje notatki/"'],
    // What the reader of a sent message would cut short is quoted too.
    ['app/[id].tsx', false, '@"app/[id].tsx"'],
    ['etc.', false, '@"etc."'],
  ])('names %j (folder: %s) as %j', (path, isFolder, token) => {
    expect(fileMentionToken(path, isFolder)).toBe(token);
  });
});

describe('insertFileMention', () => {
  it('replaces the whole word the caret was in and puts the caret after the space', () => {
    const [text, caret] = at('Popraw @żó|łw i resztę');
    const next = insertFileMention(text, caret, 'docs/Żółw.md', false)!;
    expect(next.text).toBe('Popraw @docs/Żółw.md i resztę');
    expect(next.text.slice(next.caret)).toBe('i resztę');
  });

  it('adds a space at the end and before a line break', () => {
    expect(insertFileMention('@d', 2, 'docs', true)).toEqual({ text: '@docs/ ', caret: 7 });
    expect(insertFileMention('@d\nx', 2, 'a b', false)).toEqual({ text: '@"a b" \nx', caret: 7 });
  });

  it('writes nothing where no mention is being written', () => {
    expect(insertFileMention('bez', 3, 'a', false)).toBeNull();
  });
});
