import { describe, expect, it } from 'vitest';
import { en } from './en';
import {
  ALLOWED_PHRASES,
  ALLOWED_WORDS,
  emptyUsage,
  findTitleCaseWords,
  type AllowListUsage,
} from './sentenceCase';

/**
 * Every English label is in sentence case (`docs/UI-COPY.md` §3, `DESIGN.md` "The Sentence Case
 * Rule"): "Keep local", not "Keep Local". This test scans every value of `en.ts`; the detector and
 * its reviewed exceptions (proper nouns, product names, key names, fixed phrases) are in
 * `sentenceCase.ts`. Polish and German are not scanned: German capitalises nouns, and Polish
 * capitalises by its own rules.
 */
describe('English dictionary is in sentence case', () => {
  const usage: AllowListUsage = emptyUsage();
  const entries = Object.entries(en) as [string, string][];
  const violations = entries.flatMap(([key, value]) => {
    const words = findTitleCaseWords(value, usage);
    return words.length > 0 ? [`${key}: ${JSON.stringify(value)} → ${words.join(', ')}`] : [];
  });

  it('scans the whole dictionary', () => {
    expect(entries.length).toBeGreaterThan(5000);
    expect(entries.every(([, value]) => typeof value === 'string')).toBe(true);
  });

  it('has no Title Case label (a proper noun goes in ALLOWED_WORDS or ALLOWED_PHRASES)', () => {
    expect(violations).toEqual([]);
  });

  it('keeps no allow-list entry that nothing in the dictionary needs any more', () => {
    const unusedWords = Object.keys(ALLOWED_WORDS).filter((word) => !usage.words.has(word));
    const unusedPhrases = Object.keys(ALLOWED_PHRASES).filter((phrase) => {
      if (!usage.phrases.has(phrase)) return true;
      const withoutPhrase = Object.fromEntries(
        Object.entries(ALLOWED_PHRASES).filter(([key]) => key !== phrase),
      );
      return !entries.some(
        ([, value]) =>
          value.includes(phrase) &&
          findTitleCaseWords(value, emptyUsage(), ALLOWED_WORDS, withoutPhrase).length > 0,
      );
    });
    expect({ unusedWords, unusedPhrases }).toEqual({ unusedWords: [], unusedPhrases: [] });
  });

  it('gives every allow-list entry a real reason and a capital to allow', () => {
    for (const [entry, reason] of [...Object.entries(ALLOWED_WORDS), ...Object.entries(ALLOWED_PHRASES)]) {
      expect(reason.length, `reason of "${entry}"`).toBeGreaterThanOrEqual(8);
      expect(/\p{Lu}/u.test(entry), `"${entry}" has a capital letter`).toBe(true);
    }
    for (const word of Object.keys(ALLOWED_WORDS)) {
      expect(/^\p{Lu}[\p{L}]*$/u.test(word), `"${word}" is one capitalised word`).toBe(true);
      expect(findTitleCaseWords(`and ${word}`, emptyUsage(), {}, {}), `"${word}" is not exempt by shape`).toEqual([
        word,
      ]);
    }
  });

  it('does not allow a plain common word that sentence case would lower', () => {
    for (const word of [
      'Local',
      'Import',
      'History',
      'Export',
      'Folder',
      'Mode',
      'Panel',
      'Settings',
      'Delete',
      'Space',
      'Habits',
      'Flashcards',
      'Gym',
    ]) {
      expect(Object.keys(ALLOWED_WORDS)).not.toContain(word);
    }
  });
});

describe('findTitleCaseWords', () => {
  const find = (value: string) => findTitleCaseWords(value);

  describe('catches Title Case', () => {
    it.each([
      ['Keep Local', ['Local']],
      ['Run Import', ['Import']],
      ['Version History', ['History']],
      ['Open Folder', ['Folder']],
      ['Add New Page From Template', ['New', 'Page', 'From', 'Template']],
      ['Multi-Page PDF', ['Page']],
      ['Sketch / Drawing', ['Drawing']],
      ['Reset to default Theme', ['Theme']],
      ['Save {name} Settings Now', ['Settings', 'Now']],
      ['Save Settings', ['Settings']],
      ['Open Settings', ['Settings']],
      ['Confirm Delete', ['Delete']],
      ['Disk Space', ['Space']],
      ['Daily Habits', ['Habits']],
      ['Review Flashcards', ['Flashcards']],
      ['Click "Start" Now', ['Start', 'Now']],
      ['Use "foo" Bar', ['Bar']],
      ['{count} Notes', ['Notes']],
      ['Opened {name} Today', ['Today']],
      ['Push / Sync Now', ['Sync', 'Now']],
      ['Zero-Knowledge encryption', ['Knowledge']],
      ['Next · Last Backup', ['Backup']],
    ])('%s', (value, expected) => {
      expect(find(value)).toEqual(expected);
    });

    it('catches a word that is not the first of its sentence or of its clause after a colon', () => {
      expect(find('Saved. Next Page opens.')).toEqual(['Page']);
      expect(find('Note: Open Page')).toEqual(['Page']);
    });

    it('catches a capital inside a quoted button name that is not its first word', () => {
      expect(find('Click “Start Session” to begin')).toEqual(['Session']);
    });

    it('catches a possessive of a word that is not a name', () => {
      expect(find('Open the Page’s menu')).toEqual(['Page’s']);
    });
  });

  describe('passes sentence case', () => {
    it.each([
      'Keep local',
      'Run import',
      'Version history',
      'Open folder',
      'Import / export',
      'Push / sync now',
      'End-to-end encryption (zero-knowledge)',
      'New page from template',
      'e.g. Morning brief',
      'Task · Reminder',
      '{count} notes',
      '{name} is ready',
      'Loading…',
      '',
    ])('%s', (value) => {
      expect(find(value)).toEqual([]);
    });

    it('multi-sentence prose: every sentence starts with a capital', () => {
      expect(find('Nothing to show. Add a page! Is it synced? Yes: Done.')).toEqual([]);
      expect(find('First line\nSecond line')).toEqual([]);
    });

    it('a step of a menu path and a quoted label start with a capital', () => {
      expect(find('Settings → Sync → New page')).toEqual([]);
      expect(find('Settings → Sync Now')).toEqual(['Now']);
      expect(find('Open Settings → AI')).toEqual([]);
      expect(find('Choose “Decode image…”, or paste its text.')).toEqual([]);
      expect(find('[Embedded binary: 3 KiB]')).toEqual([]);
    });

    it('acronyms, codes and names with a capital inside', () => {
      expect(find('Export to PDF and HTML')).toEqual([]);
      expect(find('Use AES-256-GCM with a BRL1 header on A4')).toEqual([]);
      expect(find('Sync CalDAV tasks with GitHub and WebDAV')).toEqual([]);
      expect(find('Download 3 PDFs and 2 URLs (12 MiB)')).toEqual([]);
      expect(find('Press Ctrl+Z, or X to close')).toEqual([]);
    });

    it('a single letter, the pronoun I, a key or a variable', () => {
      expect(find('Then I press Z')).toEqual([]);
    });

    it('paths, URLs, queries, tags, wikilinks, code and placeholders are not words', () => {
      expect(find('Folder ~/Brulion/Projects')).toEqual([]);
      expect(find('Save to pages/Meeting.md')).toEqual([]);
      expect(find('Open https://example.com/Some/Path')).toEqual([]);
      expect(find('Filter by tag:#work or path:Projects')).toEqual([]);
      expect(find('Type #Tag or [[Some Page]]')).toEqual([]);
      expect(find('Use `Some Code` here')).toEqual([]);
    });

    it('proper nouns and key names that are listed', () => {
      expect(find('Sign in with Microsoft')).toEqual([]);
      expect(find('Import from Obsidian and Logseq')).toEqual([]);
      expect(find('Press Ctrl+Enter or Shift+Enter')).toEqual([]);
      expect(find('Change this later in Settings → Sync')).toEqual([]);
      expect(find('It works on Android’s keyboard')).toEqual([]);
    });
  });

  describe('allow-list rules', () => {
    it('a listed phrase is allowed only as the whole phrase', () => {
      expect(find('Connect Claude Code locally')).toEqual([]);
      expect(find('Connect Claude Code Locally')).toEqual(['Locally']);
      expect(find('Open Code workspace')).toEqual([]);
      expect(find('Open Code')).toEqual(['Code']);
      expect(find('Scan QR Code')).toEqual(['Code']);
    });

    it('a listed word is allowed only as the whole word', () => {
      expect(find('Use Luau scripts')).toEqual([]);
      expect(find('Use Luaus scripts')).toEqual(['Luaus']);
    });

    it('records what it used, so the test can find an entry nothing needs', () => {
      const usage = emptyUsage();
      findTitleCaseWords('Connect Claude Code to Luau', usage);
      expect([...usage.phrases]).toEqual(['Claude Code']);
      expect([...usage.words]).toEqual(['Luau']);
    });

    it('takes the lists as arguments (the tests of the detector use their own)', () => {
      expect(findTitleCaseWords('Open Thing', emptyUsage(), {}, {})).toEqual(['Thing']);
      expect(findTitleCaseWords('Open Thing', emptyUsage(), { Thing: 'a test name' }, {})).toEqual([]);
      expect(findTitleCaseWords('Open Big Thing', emptyUsage(), {}, { 'Big Thing': 'a test name' })).toEqual([]);
    });
  });
});
