/**
 * The sentence-case detector for the English dictionary, and its reviewed exceptions.
 *
 * `docs/UI-COPY.md` §3 and `DESIGN.md` ("The Sentence Case Rule"): every English label, title,
 * button, menu item, tab and section name is in sentence case. Only the first word of a sentence
 * (or of a clause that stands on its own, see `startsClause`) and proper nouns are capitalised.
 * `sentenceCase.test.ts` runs this over every value of `en.ts`.
 *
 * What the detector calls a violation: a word that starts with a capital letter, is not at the
 * start of a clause, is not exempt by shape (below) and is not in `ALLOWED_WORDS` or inside one of
 * `ALLOWED_PHRASES`. "Keep Local" is caught on "Local", "Run Import" on "Import", "Version
 * History" on "History".
 */

/** Words that are capitalised in running text because they are names, with the reason. */
export const ALLOWED_WORDS: Readonly<Record<string, string>> = {
  Brulion: 'This app',
  Android: 'Operating system',
  Markdown: 'Format name',
  Nextcloud: 'Product, service or company name',
  Syncthing: 'Product, service or company name',
  Obsidian: 'Product, service or company name',
  Luau: "Language name (the extensions' scripting language)",
  Git: 'Product, service or company name',
  Claude: 'Product, service or company name',
  Tailscale: 'Product, service or company name',
  Ollama: 'Product, service or company name',
  Logseq: 'Product, service or company name',
  Codex: 'Product, service or company name',
  Unicode: 'Standard name',
  Anthropic: 'Product, service or company name',
  Codeberg: 'Product, service or company name',
  Forgejo: 'Product, service or company name',
  Shorts: 'YouTube Shorts, a YouTube product',
  Whisper: 'Speech-recognition model name',
  Papier: 'The "Papier 2" theme',
  Nocny: 'The "Nocny 2" theme',
  Microsoft: 'Company name ("Sign in with Microsoft", "Microsoft OneNote")',
  Notion: 'Product, service or company name',
  Evernote: 'Product, service or company name',
  Tauri: 'Product, service or company name',
  Antigravity: 'Product, service or company name',
  Vim: 'Product, service or company name',
  Tasker: 'Product, service or company name',
  Joplin: 'Product, service or company name',
  Pandoc: 'Product, service or company name',
  Excalidraw: 'Product, service or company name',
  Gemini: 'Product, service or company name',
  Mermaid: 'Diagram language name',
  Dataview: 'Obsidian plugin / query language name',
  Anki: 'Product, service or company name',
  Takeout: 'Google Takeout, a Google product',
  Todoist: 'Product, service or company name',
  Simplenote: 'Product, service or company name',
  Bear: 'Product, service or company name',
  Airtable: 'Product, service or company name',
  Chromium: 'Product, service or company name',
  Twitter: 'Product, service or company name',
  Vimeo: 'Product, service or company name',
  Spotify: 'Product, service or company name',
  Loom: 'Product, service or company name',
  Bluesky: 'Product, service or company name',
  Reddit: 'Product, service or company name',
  Figma: 'Product, service or company name',
  Epley: 'Name of the 1RM formula',
  Enter: 'Key name',
  Ctrl: 'Key name',
  Shift: 'Key name',
  Cmd: 'Key name',
  Esc: 'Key name',
  Escape: 'Key name',
  Backspace: 'Key name',
  English: 'Language name',
  Tuesday: 'Day name',
  Friday: 'Day name',
};

/**
 * Whole phrases that are written with capitals exactly as they are, with the reason. A phrase is
 * a case-sensitive match on whole words; it is blanked out before the words are checked, so the
 * words inside it need no entry of their own (and a phrase is the way to allow a common word such
 * as "Code" or "Key" in one fixed context only).
 */
export const ALLOWED_PHRASES: Readonly<Record<string, string>> = {
  'Brulion Documentation': "The documentation notebook's real name (docs/guide/en/Contents.md)",
  'Claude Code': 'Product, service or company name',
  'Agent Client Protocol': "The protocol's name (ACP)",
  'Trojan Source': 'Name of the attack (CVE-2021-42574)',
  'Microsoft To Do': 'Product, service or company name',
  'Microsoft Word': 'Product, service or company name',
  'Microsoft Application (client) ID': 'The label of the field in the Azure portal',
  'Google Keep': 'Product, service or company name',
  'Apple Notes': 'Product, service or company name',
  'Roam Research': 'Product, service or company name',
  'Trilium Notes': 'Product, service or company name',
  'JSON Canvas': 'Format name (jsoncanvas.org)',
  'Obsidian Bases': 'Obsidian feature name',
  'Meld Encrypt': 'Obsidian plugin name',
  'Web Clipper': "Brulion's browser extension",
  'Web Speech': 'Browser API name',
  'D-Bus': 'Name of the message bus',
  'Notification Center': 'macOS feature name',
  'Quick Settings': 'Android feature name',
  'Add to Home Screen': "The browser's own menu item",
  'Send Intent': "Tasker's own action name",
  'Google Play': 'Product, service or company name',
  'Android Keystore': 'Android API name',
  'Content-Type': 'HTTP header name',
  'Overwrite .stignore': 'The button the message points to (it names a file)',
  'click Unlock': 'The button the message points to',
  'the Templates folder': "The folder's real name",
  'JetBrains Mono': 'Font name',
  'Grok Build': 'Product, service or company name',
  'GitHub / GitLab / Forgejo Pages': "The forges' hosting products (GitHub Pages…)",
  'Settings → API Key': "Syncthing's own settings label",
  'Code mode': "Brulion's Code mode (a mode with a proper name)",
  'Code workspace': "Brulion's Code mode workspace",
  'Back to Journal': 'The Journal screen, named as a destination',
  'in Journal': 'The Journal screen, named as a destination',
  'Open in Agents': 'The Agents screen, named as a destination',
  '(Agents)': 'The Agents screen, named as a destination',
  'in Projects': 'The Projects screen, named as a destination',
  'in Inbox': "The folder's real name",
  'in Settings': "Brulion's Settings screen, named as a destination",
  'Open Settings → AI': "Brulion's Settings screen, named in a navigation path",
  'open Settings → AI': "Brulion's Settings screen, named in a navigation path",
  'Sync settings': 'The Sync section of Settings',
  'Delete clears': 'Keyboard Delete key instruction (baseGridHint)',
  'Press Space': 'Keyboard Space key instruction (flashcardsFlipHint)',
  'Space to drop': 'Keyboard Space key instruction in drag-and-drop hints',
  'Gym plugin': 'Name of the built-in Gym plugin',
  'Gym extension': 'Name of the built-in Gym extension',
  'Open Gym': 'Button opening the built-in Gym plugin',
  'Habits plugin': 'Name of the built-in Habits plugin',
  'Flashcards plugin': 'Name of the built-in Flashcards plugin',
  '12 May': 'Example date with month name in jump-to-date placeholder',
  'A4/Letter/Legal/A5': 'Standard paper size list (US Letter / Legal)',
  'A4/Letter': 'Standard paper size list (US Letter)',
};

/** What a scan of the dictionary used, so the test can fail on an entry nothing needs any more. */
export interface AllowListUsage {
  words: Set<string>;
  phrases: Set<string>;
}

export function emptyUsage(): AllowListUsage {
  return { words: new Set(), phrases: new Set() };
}

const WORD = /[\p{L}\p{N}][\p{L}\p{N}'’]*(?:-[\p{L}\p{N}][\p{L}\p{N}'’]*)*/gu;

/** A character that opens a part of a string which starts like a sentence (a quoted label, `[…]`). */
const OPENERS = /[“‘[]\s*$/u;

/** The text before a word ends a sentence or a clause that stands on its own. */
function startsClause(before: string): boolean {
  if (before.trim() === '') return true;
  // "Done. Next", "Note: Next", "e.g. Morning brief"
  if (/[.!?:]\s+$/u.test(before)) return true;
  // A new line, a segment of a metadata line ("Next: {x} · Last: {y}"), a step of a menu path
  // ("Settings → Sync"), a quoted label ("click “Start session”").
  if (/\n\s*$/u.test(before) || /[·→]\s*$/u.test(before)) return true;
  return OPENERS.test(before);
}

/**
 * Parts of a string that are not words of the sentence: `[[wikilinks]]`, `` `code` ``, a path
 * (`~/Brulion/Projects`, `pages/Meeting.md`), a URL, a `key:value` query, a `#tag`, a `{placeholder}`.
 * They are replaced by `§`, which is no letter and no clause start.
 */
function maskNonWords(text: string): string {
  return text
    .replace(/\{[^}]*\}/gu, '§')
    .replace(/`[^`]*`/gu, '§')
    .replace(/\[\[[^\]]*\]\]/gu, '§')
    .split(/(\s+)/u)
    .map((chunk) => {
      if (/^\s*$/u.test(chunk)) return chunk;
      const core = chunk.replace(/^[("'“‘]+/u, '');
      if (/^[~/]/u.test(core) || /:\/\//u.test(core)) return '§'; // a path or a URL
      if (/\/.*\.\w{1,5}(?![\p{L}\p{N}])/u.test(core)) return '§'; // pages/Meeting.md
      if (/^\p{L}[\p{L}\p{N}_]*:\S/u.test(core)) return '§'; // path:Projects, https:…
      if (/^#\S/u.test(core)) return '§'; // #Tag
      return chunk;
    })
    .join('');
}

/**
 * Every word of `value` that breaks sentence case. Exempt by shape (nothing to list): a single
 * capital letter (a key, a variable, the pronoun "I"), an acronym or a code of capitals and digits
 * (`PDF`, `A4`, `BRL1`, `AES-256-GCM`), and a name with a capital inside it (`CalDAV`, `GitHub`,
 * `KiB`, `PDFs`).
 */
export function findTitleCaseWords(
  value: string,
  usage: AllowListUsage = emptyUsage(),
  allowedWords: Readonly<Record<string, string>> = ALLOWED_WORDS,
  allowedPhrases: Readonly<Record<string, string>> = ALLOWED_PHRASES,
): string[] {
  let text = value;
  for (const phrase of Object.keys(allowedPhrases)) {
    const escaped = phrase.replace(/[.*+?^${}()|[\]\\]/gu, '\\$&');
    const re = new RegExp(`(?<![\\p{L}\\p{N}])${escaped}(?![\\p{L}\\p{N}])`, 'gu');
    text = text.replace(re, () => {
      usage.phrases.add(phrase);
      return '§';
    });
  }
  text = maskNonWords(text);
  const found: string[] = [];
  WORD.lastIndex = 0;
  for (let match = WORD.exec(text); match; match = WORD.exec(text)) {
    const before = text.slice(0, match.index);
    match[0].split('-').forEach((part, index) => {
      if (!/^\p{Lu}/u.test(part)) return;
      if (index === 0 && startsClause(before)) return;
      if (/^\p{Lu}$/u.test(part)) return; // a letter
      if (/^[\p{Lu}\p{N}]+$/u.test(part)) return; // PDF, A4
      if (/^\p{Lu}.*\p{Lu}/u.test(part) && /\p{Ll}/u.test(part)) return; // CalDAV, KiB, PDFs
      const word = part.replace(/['’]s$/u, '');
      if (Object.hasOwn(allowedWords, word)) {
        usage.words.add(word);
        return;
      }
      found.push(part);
    });
  }
  return found;
}
