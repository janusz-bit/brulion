/** U+00AD, the soft hyphen: a place where a line may break, drawn as "-" only when it does. */
export const SOFT_HYPHEN = '\u00AD';

/**
 * The text of a label in the 90 px tablet rail, with a soft hyphen at the syllable break of the
 * long words that are shown there and do not fit one line in 82 px: Synchroni-zacja…,
 * Zsynchroni-zowano, Synchroni-siert…. WebKitGTK has no hyphenation dictionary, so `hyphens: auto`
 * does nothing there, while it follows a soft hyphen. Only the tablet rail's text carries them:
 * the tooltip, the accessible name and the phone's chrome keep the shared string.
 */
export function tabletRailLabel(label: string): string {
  return label.replace(/(synchroni)(?=\p{L})/giu, `$1${SOFT_HYPHEN}`);
}
