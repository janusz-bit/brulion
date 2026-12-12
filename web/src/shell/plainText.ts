/**
 * A block's Markdown as the words a reader sees, for one-line previews inside buttons (tag
 * snippets, list rows) where rendered links cannot be nested: `[[Strona|alias]]` → `alias`,
 * `[[Strona#Nagłówek]]` → `Strona › Nagłówek`, `#[[do przeczytania]]` → `#do przeczytania`,
 * `[tekst](url)` → `tekst`, emphasis, highlights, strikethrough and code marks dropped.
 * Code spans keep their content as typed.
 */
export function markdownToPreviewText(text: string): string {
  const codeSpans: string[] = [];
  let out = text.replace(/`([^`\n]+)`/g, (_m, code: string) => {
    codeSpans.push(code);
    return `\uE000${codeSpans.length - 1}\uE000`;
  });

  // Tags written as links: #[[two words]]
  out = out.replace(/#\[\[([^\]\n]+)\]\]/g, '#$1');
  // Embeds and wikilinks: ![[file]], [[target|alias]], [[target#heading]]
  out = out.replace(/!?\[\[([^\]\n]+)\]\]/g, (_m, inner: string) => {
    const pipe = inner.indexOf('|');
    if (pipe >= 0) return inner.slice(pipe + 1).trim();
    const [target, ...rest] = inner.split('#');
    const heading = rest.join('#').replace(/^\^/, '').trim();
    return heading && target ? `${target.trim()} › ${heading}` : (target || heading).trim();
  });
  // Markdown links and images: [text](url), ![alt](url)
  out = out.replace(/!?\[([^\]\n]*)\]\([^)\n]*\)/g, '$1');
  // Emphasis, highlights, strikethrough
  out = out
    .replace(/\*\*([^*\n]+)\*\*/g, '$1')
    .replace(/__([^_\n]+)__/g, '$1')
    .replace(/==([^=\n]+)==/g, '$1')
    .replace(/~~([^~\n]+)~~/g, '$1')
    .replace(/(^|[^\p{L}\p{N}*])\*([^*\n]+)\*(?![\p{L}\p{N}*])/gu, '$1$2');

  // A trailing block id (`… ^abc123`) is an anchor, not words a reader sees.
  out = out.replace(/(^|\s)\^[A-Za-z0-9][A-Za-z0-9_-]{1,31}\s*$/, '').trimEnd();

  return out.replace(/\uE000(\d+)\uE000/g, (_m, idx: string) => codeSpans[Number(idx)] ?? '');
}

/** The default flashcard deck tags (docs/SYNTAX.md §15) and Logseq's card tags. */
const FLASHCARD_DECK_TAGS = ['flashcards', 'fiszki', 'lernkarten', 'card', 'cards'];

/**
 * Whether one of `tags` (with or without `#`, any letter case) makes a note a flashcard deck:
 * a flashcard tag or a tag under one (`#flashcards/hiszpański`).
 */
export function isFlashcardDeckTags(tags: readonly string[] | null | undefined): boolean {
  return (tags ?? []).some((raw) => {
    const tag = raw.trim().replace(/^#/, '').replace(/^\[\[(.*)\]\]$/, '$1').toLowerCase();
    return FLASHCARD_DECK_TAGS.some((deck) => tag === deck || tag.startsWith(`${deck}/`));
  });
}

/** Whether a block's own text carries a flashcard tag (`#fiszki`, `#card`, `#[[card]]`). */
export function textHasFlashcardTag(text: string): boolean {
  const tags: string[] = [];
  for (const m of text.matchAll(/(?:^|[\s([,])#(\[\[[^\]\n]+\]\]|[\p{L}\p{N}_/-]+)/gu)) {
    if (m[1]) tags.push(m[1]);
  }
  return isFlashcardDeckTags(tags);
}
