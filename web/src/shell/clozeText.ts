/**
 * Cloze deletions of a flashcard deck note as text (docs/SYNTAX.md §15): how one is split into its
 * number, answer and hint — shared by the inline renderer, which draws it, and by the plain-text
 * previews (the page outline), which show its answer.
 */

/** The notebook's cloze kinds (docs/SYNTAX.md §15 "Settings of the cards"). */
export interface ClozeKinds {
  highlights: boolean;
  bold: boolean;
  curly: boolean;
}

/** The plugin's defaults: `==…==` on, `**…**` and `{{…}}` off. */
export const DEFAULT_CLOZE_KINDS: ClozeKinds = { highlights: true, bold: false, curly: false };

/** A cloze deletion's parts: `[n;;]answer[;;hint]` (Anki: `[c]n::answer[::hint]`). */
export interface ClozeParts {
  answer: string;
  number: number | null;
  hint: string | null;
}

/**
 * Splits a cloze's inside as the card parser does (`parse_deletion_inside`): Anki's `c1::` /
 * `1::` prefix and `::` hint, else a `2;;` number and a `;;` hint. `null` when the answer is
 * empty (no cloze, as the parser counts none).
 */
export function parseClozeInner(inner: string, anki: boolean): ClozeParts | null {
  let number: number | null = null;
  let rest = inner;
  if (anki) {
    const prefix = /^[cC]?(\d+)::/.exec(inner);
    if (!prefix || prefix[0].length >= inner.length) return null;
    number = Number(prefix[1]);
    rest = inner.slice(prefix[0].length);
  } else {
    const prefix = /^(\d+);;/.exec(inner);
    if (prefix && prefix[0].length < inner.length) {
      number = Number(prefix[1]);
      rest = inner.slice(prefix[0].length);
    }
  }
  const sep = anki ? '::' : ';;';
  const at = rest.indexOf(sep);
  const answer = at >= 0 ? rest.slice(0, at) : rest;
  const hint = at >= 0 ? rest.slice(at + sep.length).trim() : '';
  if (!answer.trim()) return null;
  return { answer, number, hint: hint || null };
}

/** `{{…}}`'s inside as a cloze: Anki's always, a curly one when on, never Logseq's `{{cloze …}}`. */
export function curlyCloze(
  inner: string,
  curly: boolean,
): (ClozeParts & { anki: boolean }) | null {
  const anki = parseClozeInner(inner, true);
  if (anki) return { ...anki, anki: true };
  if (/^[cC]?\d+::/.test(inner)) return null;
  if (!curly || /^cloze[\s:]/.test(inner)) return null;
  const parts = parseClozeInner(inner, false);
  return parts ? { ...parts, anki: false } : null;
}

/**
 * The spans of a line that can be a cloze (`{{…}}`, `**…**`, `==…==`) and, before them, the spans
 * the inline renderer reads first and in which it draws none: a backslash escape, a code span,
 * math, a wiki-link or an embed. The same patterns, in the same order, as the renderer's tokens.
 */
const CLOZE_SPAN_RE =
  /\\[\\`*_{}[\]()#+\-.!~=$<>|]|`[^`\n]+`|\$\$[^$\n]+?\$\$|\$(?!\s)(?:[^$\n\\]|\\.)+?(?<!\s)\$|!?\[\[[^\]\n]+\]\]|\{\{[^}\n]+\}\}|\*\*\*[^\n]+?\*\*\*|\*\*[^\n]+?\*\*|==[^=\n]+?==/g;

/** As deep as the inline renderer follows emphasis inside emphasis. */
const MAX_DEPTH = 5;

/**
 * `text` with every cloze of `kinds` replaced by its answer — its braces or marks, its number and
 * its hint left out: `{{c1::gad::zwierzę}}` → `gad`, `==1;;Wisła;;rzeka==` → `Wisła`. Anki's
 * `{{c1::…}}` is one whatever the kinds are. The answer keeps its own Markdown, and all other
 * text stays as typed: code spans, `{{cloze …}}`, macros (unless `{{…}}` clozes are on), a cloze
 * with an empty answer, bold and highlights that are no clozes.
 *
 * For a line of a deck note only: what is a cloze there is prose elsewhere (see
 * `clozeAnswersOfLine` in `InlineMarkdown.tsx` for the line's own rules).
 */
export function clozeAnswersText(text: string, kinds: ClozeKinds, depth = 0): string {
  if (depth > MAX_DEPTH) return text;
  return text.replace(CLOZE_SPAN_RE, (token) => {
    if (token.startsWith('{{')) {
      return curlyCloze(token.slice(2, -2), kinds.curly)?.answer ?? token;
    }
    // Bold italic is never a cloze, but it can hold one.
    const mark = token.startsWith('***') ? '***' : token.slice(0, 2);
    if (mark !== '***' && mark !== '**' && mark !== '==') return token;
    const inner = token.slice(mark.length, -mark.length);
    const on = mark === '**' ? kinds.bold : mark === '==' ? kinds.highlights : false;
    const cloze = on ? parseClozeInner(inner, false) : null;
    return cloze ? cloze.answer : `${mark}${clozeAnswersText(inner, kinds, depth + 1)}${mark}`;
  });
}
