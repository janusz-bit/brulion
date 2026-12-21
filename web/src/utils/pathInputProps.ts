/**
 * Attributes for a text field that holds a file-system path, a folder name or any other literal
 * text the user types and the app takes as it stands.
 *
 * A platform keyboard or WebView may "help" with such text: macOS WebKit autocorrects a word
 * and applies smart substitutions when a word ends at a `-` or a space, and mobile keyboards
 * capitalise the first letter. In a path that rewrites what the user typed (`brl-io-x` came out
 * as `brlio-x` in the desktop end-to-end test on macOS), so a path field turns all of it off.
 */
export const PATH_INPUT_PROPS = {
  autoComplete: 'off',
  autoCorrect: 'off',
  autoCapitalize: 'off',
  spellCheck: false,
} as const;
