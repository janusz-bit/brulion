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

  return out.replace(/\uE000(\d+)\uE000/g, (_m, idx: string) => codeSpans[Number(idx)] ?? '');
}
