import { describe, expect, it } from 'vitest';
import { de } from './de';
import { en } from './en';
import { pl } from './pl';
import { IDENTICAL_POLISH_FORMS } from './pluralAllowList';

/**
 * A string whose noun follows a number has to be a plural triple (`<base>One`, `<base>Few`,
 * `<base>Many`, rendered with `tp()`): "1 plików", "2 pages" and "1 Dateien" are wrong in the
 * language they are in. This test finds the strings that still carry one fixed form, in all three
 * dictionaries, and keeps the triples whole. A sentence with several counts is built from
 * fragments (each one a triple) and carries no noun after a number itself.
 */

type Dict = Record<string, string>;
type Language = 'pl' | 'en' | 'de';

/** Placeholders that carry a number a noun can follow; every name is in some Polish string. */
export const NUMERIC_PARAMS = [
  'count', 'n', 'pages', 'assets', 'notes', 'matches', 'occurrences', 'words', 'chars', 'nodes',
  'edges', 'tokens', 'days', 'reviews', 'cards', 'chunks', 'total', 'needed', 'prose', 'noSpaces',
  'done', 'shown', 'selected', 'enabled', 'received', 'deleted', 'have', 'minutes', 'current',
  'longest', 'uploaded', 'downloaded', 'merged', 'sets', 'files', 'reps', 'min', 'pinned',
  'granted', 'position', 'pos', 'week', 'rows', 'cols', 'tasks', 'threads', 'peers', 'events',
] as const;

/** Words that follow a number in Polish without changing with it, with the reason. */
export const POLISH_INVARIANT_AFTER: Record<string, string> = {
  min: 'unit',
  s: 'unit',
  d: 'unit',
  z: 'preposition',
  do: 'preposition',
  w: 'preposition',
  na: 'preposition',
  i: 'conjunction',
  więcej: 'adverb ("5 więcej")',
  dziś: 'adverb',
  ukończono: 'impersonal past form, same for every count',
  worktree: 'indeclinable loanword',
};

/** English words ending in "s" that are not plural nouns. */
const ENGLISH_NOT_NOUNS: Record<string, string> = {
  across: 'preposition ("{matches} across {pages}")',
};

/** Abbreviations end in a dot and never change ("str.", "Min.", "Elem."); so do one-letter units ("T"). */
function isAbbreviation(word: string): boolean {
  return word.endsWith('.') || /^\p{L}$/u.test(word);
}

const WORD_AFTER_NUMBER = new RegExp(`\\{(${NUMERIC_PARAMS.join('|')})\\}\\s+(\\p{L}[\\p{L}.-]*)`, 'gu');
const FORM_SUFFIX = /^(.*)(One|Few|Many)$/;

export interface FixedForm {
  key: string;
  language: Language;
  param: string;
  word: string;
}

/** The base keys that have all three forms in `dict`. */
export function completeTriples(dict: Dict): Set<string> {
  const bases = new Set<string>();
  for (const key of Object.keys(dict)) {
    const match = FORM_SUFFIX.exec(key);
    if (match?.[1] && match[2] === 'One' && `${match[1]}Few` in dict && `${match[1]}Many` in dict) {
      bases.add(match[1]);
    }
  }
  return bases;
}

/** Whether `key` is one of the three forms of a complete triple. */
function isTripleForm(key: string, triples: Set<string>): boolean {
  const match = FORM_SUFFIX.exec(key);
  return Boolean(match?.[1] && triples.has(match[1]));
}

/** The words after a number that stand in one fixed form in `value` (by the rule of `language`). */
export function wordsAfterNumber(value: string, language: Language): Array<[string, string]> {
  const found: Array<[string, string]> = [];
  for (const match of value.matchAll(WORD_AFTER_NUMBER)) {
    const param = match[1] ?? '';
    const word = match[2] ?? '';
    if (isAbbreviation(word)) continue;
    if (language === 'pl') {
      if (word.toLowerCase() in POLISH_INVARIANT_AFTER) continue;
      found.push([param, word]);
    } else if (language === 'en') {
      // English nouns take "-s"; "waiting", "unread", "more" and "of" stay as they are.
      if (/^[a-z]{2,}s$/.test(word) && !(word in ENGLISH_NOT_NOUNS)) found.push([param, word]);
    } else if (/^\p{Lu}/u.test(word)) {
      // German nouns are capitalised; adjectives, verbs and prepositions after a number are not.
      found.push([param, word]);
    }
  }
  return found;
}

/** Every string outside a plural triple that has a noun after a number. */
export function findFixedForms(dicts: Record<Language, Dict>): FixedForm[] {
  const hits: FixedForm[] = [];
  for (const language of ['pl', 'en', 'de'] as Language[]) {
    const dict = dicts[language];
    const triples = completeTriples(dicts.pl);
    for (const [key, value] of Object.entries(dict)) {
      if (isTripleForm(key, triples)) continue;
      for (const [param, word] of wordsAfterNumber(value, language)) {
        hits.push({ key, language, param, word });
      }
    }
  }
  return hits;
}

/** `(s)`, `(es)` and `(en)` hacks: a noun that pretends to know its count. */
const HACK = /\p{L}\((s|es|en|e|n)\)/u;

export function findPluralHacks(dicts: Record<Language, Dict>): string[] {
  const hits: string[] = [];
  for (const language of ['en', 'de'] as Language[]) {
    for (const [key, value] of Object.entries(dicts[language])) {
      if (HACK.test(value)) hits.push(`${language}.${key}: ${value}`);
    }
  }
  return hits;
}

export interface TripleProblem {
  base: string;
  problem: string;
}

/** Partial triples, English and German forms that differ for no reason, Polish forms that are one. */
export function checkTriples(
  dicts: Record<Language, Dict>,
  identicalPolishAllowed: ReadonlySet<string> = new Set(),
): TripleProblem[] {
  const problems: TripleProblem[] = [];
  const bases = new Map<string, Set<string>>();
  for (const key of Object.keys(dicts.pl)) {
    const match = FORM_SUFFIX.exec(key);
    if (match?.[1] && match[2]) {
      const forms = bases.get(match[1]) ?? new Set<string>();
      forms.add(match[2]);
      bases.set(match[1], forms);
    }
  }
  for (const [base, forms] of bases) {
    if (forms.size !== 3) {
      problems.push({ base, problem: `has only ${[...forms].join('+')}: add the missing form(s)` });
      continue;
    }
    for (const language of ['pl', 'en', 'de'] as Language[]) {
      for (const form of ['One', 'Few', 'Many']) {
        if (!(`${base}${form}` in dicts[language])) {
          problems.push({ base, problem: `${base}${form} is missing in ${language}` });
        }
      }
    }
    for (const language of ['en', 'de'] as Language[]) {
      if (dicts[language][`${base}Few`] !== dicts[language][`${base}Many`]) {
        problems.push({ base, problem: `${language}: Few differs from Many, but only One and Many are ever used` });
      }
    }
    const [one = '', few = '', many = ''] = ['One', 'Few', 'Many'].map((form) => dicts.pl[`${base}${form}`]);
    if (one === few && few === many && !identicalPolishAllowed.has(base)) {
      if (wordsAfterNumber(one, 'pl').length > 0) {
        problems.push({ base, problem: 'the three Polish forms are the same although a noun follows the number' });
      }
    }
  }
  return problems;
}

const dictionaries: Record<Language, Dict> = { pl, en, de };

describe('plural coverage of the dictionaries', () => {
  it('has no noun after a number outside a plural triple, in pl, en and de', () => {
    const hits = findFixedForms(dictionaries).map(
      (h) => `${h.language}.${h.key}: "{${h.param}} ${h.word}" — make it a One/Few/Many triple`,
    );
    expect(hits).toEqual([]);
  });

  it('has no "(s)" / "(en)" plural hacks in English or German', () => {
    expect(findPluralHacks(dictionaries)).toEqual([]);
  });

  it('keeps every triple whole in all three languages', () => {
    const problems = checkTriples(dictionaries, new Set(Object.keys(IDENTICAL_POLISH_FORMS)));
    expect(problems.map((p) => `${p.base}: ${p.problem}`)).toEqual([]);
  });

  it('has the same placeholders in the One, Few and Many form of every triple', () => {
    const triples = completeTriples(pl);
    const bad: string[] = [];
    for (const base of triples) {
      for (const language of ['pl', 'en', 'de'] as Language[]) {
        const names = (form: string) =>
          [...(dictionaries[language][`${base}${form}`] ?? '').matchAll(/\{(\w+)\}/g)]
            .map((m) => m[1])
            .sort()
            .join(',');
        if (names('Few') !== names('Many')) bad.push(`${language}.${base}: Few and Many differ`);
        // The singular may drop the number ("An agent is answering") but never add a placeholder.
        for (const name of names('One').split(',').filter(Boolean)) {
          if (!names('Many').split(',').includes(name)) bad.push(`${language}.${base}One: {${name}} is not in Many`);
        }
        if (!names('Many').split(',').includes('count')) bad.push(`${language}.${base}Many has no {count}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it('lists only reviewed exceptions that are still needed, each with a reason', () => {
    const triples = completeTriples(pl);
    for (const [base, reason] of Object.entries(IDENTICAL_POLISH_FORMS)) {
      expect(reason?.length ?? 0, `${base}: the reason is too short`).toBeGreaterThanOrEqual(15);
      expect(triples.has(base), `${base} is no triple any more: remove the entry`).toBe(true);
      const forms = ['One', 'Few', 'Many'].map((f) => pl[`${base}${f}` as keyof typeof pl]);
      expect(
        new Set(forms).size === 1,
        `${base} now has different Polish forms: remove the entry`,
      ).toBe(true);
    }
    for (const [word, reason] of Object.entries(POLISH_INVARIANT_AFTER)) {
      expect(reason.length, `${word}: the reason is too short`).toBeGreaterThanOrEqual(4);
    }
  });

  it('names no placeholder that no Polish string uses', () => {
    const used = new Set<string>();
    for (const value of Object.values(pl)) for (const m of value.matchAll(/\{(\w+)\}/g)) used.add(m[1] ?? '');
    expect(NUMERIC_PARAMS.filter((name) => !used.has(name))).toEqual([]);
  });

  it('keeps every word of the invariant list in use (no stale entries)', () => {
    const seen = new Set<string>();
    for (const value of Object.values(pl)) {
      for (const match of value.matchAll(WORD_AFTER_NUMBER)) seen.add((match[2] ?? '').toLowerCase());
    }
    expect(Object.keys(POLISH_INVARIANT_AFTER).filter((word) => !seen.has(word))).toEqual([]);
    const seenEnglish = new Set<string>();
    for (const value of Object.values(en)) {
      for (const match of value.matchAll(WORD_AFTER_NUMBER)) seenEnglish.add((match[2] ?? '').toLowerCase());
    }
    expect(Object.keys(ENGLISH_NOT_NOUNS).filter((word) => !seenEnglish.has(word))).toEqual([]);
  });
});

describe('the detector on fixture dictionaries (a failing and a passing case each)', () => {
  const fixture = (pl: Dict, en: Dict = {}, de: Dict = {}): Record<Language, Dict> => ({ pl, en, de });

  it('flags a Polish noun in one fixed form', () => {
    expect(findFixedForms(fixture({ a: '{count} plików' })).map((h) => h.word)).toEqual(['plików']);
    expect(findFixedForms(fixture({ a: 'Zamieniono {count} wystąpień na {pages} stronach' })).map((h) => h.word)).toEqual([
      'wystąpień',
      'stronach',
    ]);
    expect(findFixedForms(fixture({ a: '{pages} stron' })).map((h) => h.word)).toEqual(['stron']);
    expect(findFixedForms(fixture({ a: '{count} ćwiczeń · ostatnio {when}' })).map((h) => h.word)).toEqual(['ćwiczeń']);
  });

  it('passes label style, units, abbreviations and prepositions in Polish', () => {
    expect(findFixedForms(fixture({ a: 'Pliki: {count}' }))).toEqual([]);
    expect(findFixedForms(fixture({ a: 'Ostrzeżenia ({count})' }))).toEqual([]);
    expect(findFixedForms(fixture({ a: '{count} min' }))).toEqual([]);
    expect(findFixedForms(fixture({ a: '{count} str.' }))).toEqual([]);
    expect(findFixedForms(fixture({ a: '{done} z {total}' }))).toEqual([]);
  });

  it('passes the forms of a complete triple and flags a partial one', () => {
    const whole = { aOne: '{count} plik', aFew: '{count} pliki', aMany: '{count} plików' };
    expect(findFixedForms(fixture(whole))).toEqual([]);
    const partial = { aOne: '{count} plik', aFew: '{count} pliki' };
    expect(findFixedForms(fixture(partial)).length).toBeGreaterThan(0);
    expect(checkTriples(fixture(partial)).map((p) => p.base)).toEqual(['a']);
    expect(checkTriples(fixture(whole, { aOne: 'x', aFew: 'y', aMany: 'y' }, { aOne: 'x', aFew: 'y', aMany: 'y' }))).toEqual(
      [],
    );
  });

  it('flags English and German nouns and passes their adjectives', () => {
    expect(findFixedForms(fixture({}, { a: '{count} files' })).map((h) => `${h.language}:${h.word}`)).toEqual([
      'en:files',
    ]);
    expect(findFixedForms(fixture({}, { a: '{count} waiting' }))).toEqual([]);
    expect(findFixedForms(fixture({}, {}, { a: '{count} Dateien' })).map((h) => `${h.language}:${h.word}`)).toEqual([
      'de:Dateien',
    ]);
    expect(findFixedForms(fixture({}, {}, { a: '{count} ausgewählt' }))).toEqual([]);
    expect(findFixedForms(fixture({}, {}, { a: '{count} Min.' }))).toEqual([]);
    expect(findFixedForms(fixture({}, {}, { a: '{count} T' }))).toEqual([]); // the unit "Tage"
    expect(findFixedForms(fixture({}, { a: '{matches} across {pages}' }))).toEqual([]);
  });

  it('flags "(s)" and "(en)" hacks', () => {
    expect(findPluralHacks(fixture({}, { a: 'Synced with {count} conflict(s)' }))).toHaveLength(1);
    expect(findPluralHacks(fixture({}, {}, { a: '{count} Konflikt(en)' }))).toHaveLength(1);
    expect(findPluralHacks(fixture({}, { a: 'Synced with {count} conflicts' }, { a: 'Konflikte' }))).toEqual([]);
  });

  it('flags a triple whose English Few differs from Many and one whose Polish forms are identical', () => {
    const pl3 = { aOne: '{count} plik', aFew: '{count} pliki', aMany: '{count} plików' };
    const en3 = { aOne: '{count} file', aFew: '{count} file', aMany: '{count} files' };
    expect(checkTriples(fixture(pl3, en3, en3)).map((p) => p.problem)).toEqual([
      'en: Few differs from Many, but only One and Many are ever used',
      'de: Few differs from Many, but only One and Many are ever used',
    ]);
    const same = { aOne: 'Kopie: {count}', aFew: 'Kopie: {count}', aMany: 'Kopie: {count}' };
    const en2 = { aOne: 'x', aFew: 'y', aMany: 'y' };
    expect(checkTriples(fixture(same, en2, en2))).toEqual([]); // label style: no noun after the number
    const sameNoun = { aOne: '{count} kopii', aFew: '{count} kopii', aMany: '{count} kopii' };
    expect(checkTriples(fixture(sameNoun, en2, en2)).map((p) => p.problem)).toEqual([
      'the three Polish forms are the same although a noun follows the number',
    ]);
    expect(checkTriples(fixture(sameNoun, en2, en2), new Set(['a']))).toEqual([]);
  });
});
