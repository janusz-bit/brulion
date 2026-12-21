/**
 * Engine floor: which web features the frontend uses, and the oldest engine each one needs.
 *
 * Brulion's page runs in whatever web engine the platform brings: WKWebView (macOS), WebKitGTK
 * (Linux), WebView2 (Windows), the Android System WebView, and the visitor's own browser for the
 * WASM build. The advertised minimum systems have to ship engines that understand the stylesheets
 * and scripts, otherwise the app starts but is half-drawn or does not start at all (a regex
 * literal the engine cannot parse fails the whole script chunk).
 *
 * This module is the pure part of that check (no file access): the table of features with the
 * engine version each needs, scanners for stylesheets and scripts, and the arithmetic against a
 * declared floor. `engineFloor.test.ts` feeds it the real sources and the real
 * `src-tauri/tauri.conf.json`, and proves with synthetic fixtures that a too-new feature fails.
 *
 * Versions are the first stable release with the feature enabled by default (MDN / caniuse
 * compatibility data). `null` means no stable release of that engine ships it, so only a guarded
 * use is acceptable.
 *
 * Known limits of the scanners (they read text, not a syntax tree): a feature name inside a
 * string is found in scripts (a `new RegExp('(?<=…)')` must be found), and JSX text containing a
 * `//` hides the rest of its line. Both are accepted: the scanners are a floor guard, not a
 * parser.
 */

export type Engine = 'safari' | 'chromium' | 'firefox';

/** The first stable version of each engine that supports a feature (`null`: none does). */
export type Since = Record<Engine, string | null>;

export type Degradation =
  /** An older engine breaks: a script fails to parse, or a layout rule is lost. */
  | 'breaks'
  /** An older engine ignores it and the result is merely less polished (`why` says how). */
  | 'progressive';

export interface Feature {
  id: string;
  kind: 'css' | 'js';
  description: string;
  /** A global regular expression that finds a use in comment- and string-free CSS / script text. */
  pattern: RegExp;
  since: Since;
  degradation: Degradation;
  /** Required for `progressive`: what an engine without the feature shows instead. */
  why?: string;
  /**
   * What makes a use safe in an older engine. CSS: an `@supports` condition that this expression
   * matches. JS: the property name that must be tested in the same file (`typeof x.name`,
   * `'name' in x`).
   */
  guard?: { supports: RegExp } | { detect: string };
}

const NOT = '(?<![\\w-])';

function css(
  id: string,
  description: string,
  pattern: RegExp,
  since: Since,
  extra: Pick<Feature, 'degradation' | 'why' | 'guard'> = { degradation: 'breaks' },
): Feature {
  return { id, kind: 'css', description, pattern, since, ...extra };
}

function js(
  id: string,
  description: string,
  pattern: RegExp,
  since: Since,
  extra: Pick<Feature, 'degradation' | 'why' | 'guard'> = { degradation: 'breaks' },
): Feature {
  return { id, kind: 'js', description, pattern, since, ...extra };
}

const v = (safari: string | null, chromium: string | null, firefox: string | null): Since => ({
  safari,
  chromium,
  firefox,
});

export const CSS_FEATURES: readonly Feature[] = [
  css('css:color-mix', 'color-mix()', new RegExp(`${NOT}color-mix\\(`, 'g'), v('16.2', '111', '113'), {
    degradation: 'breaks',
    guard: { supports: /color-mix\(/ },
  }),
  css('css:oklch', 'oklch() / oklab()', new RegExp(`${NOT}(?:oklch|oklab)\\(`, 'g'), v('15.4', '111', '113')),
  css('css:lab-color', 'lab() / lch() / color()', new RegExp(`${NOT}(?:lab|lch|color)\\(`, 'g'), v('15.0', '111', '113')),
  css('css:light-dark', 'light-dark()', new RegExp(`${NOT}light-dark\\(`, 'g'), v('17.5', '123', '120')),
  css(
    'css:relative-color',
    'relative colour syntax (a colour function with from)',
    new RegExp(`${NOT}(?:rgb|rgba|hsl|hsla|hwb|oklch|oklab|lab|lch|color)\\(\\s*from\\s`, 'g'),
    v('16.4', '119', '128'),
  ),
  css('css:has', ':has()', /:has\(/g, v('15.4', '105', '121'), { degradation: 'breaks', guard: { supports: /selector\(\s*:has/ } }),
  css(
    'css:viewport-units',
    'dynamic / small / large viewport units (dvh, svh, lvh …)',
    /\d*\.?\d+(?:d|s|l)v(?:h|w|i|b|min|max)\b/g,
    v('15.4', '108', '101'),
  ),
  css(
    'css:container-queries',
    'container queries (@container, container-type, cq units)',
    new RegExp(`@container\\b|${NOT}container(?:-type|-name)?\\s*:|\\d*\\.?\\d+cq(?:w|h|i|b|min|max)\\b`, 'g'),
    v('16.0', '105', '110'),
  ),
  css(
    'css:subgrid',
    'grid subgrid',
    /grid-template-(?:columns|rows)\s*:[^;{}]*\bsubgrid\b/g,
    v('16.0', '117', '71'),
    { degradation: 'breaks', guard: { supports: /subgrid/ } },
  ),
  css('css:nesting', 'CSS nesting (&)', /&/g, v('16.5', '112', '117')),
  css('css:layer', '@layer', /@layer\b/g, v('15.4', '99', '97')),
  css('css:property', '@property', /@property\b/g, v('16.4', '85', '128')),
  css('css:starting-style', '@starting-style', /@starting-style\b/g, v('17.5', '117', '129'), {
    degradation: 'progressive',
    why: 'only the entry animation of a newly shown element is lost',
  }),
  css('css:overflow-clip', 'overflow: clip', new RegExp(`${NOT}overflow(?:-[xy])?\\s*:\\s*clip\\b`, 'g'), v('16.0', '90', '81')),
  css('css:focus-visible', ':focus-visible', /:focus-visible\b/g, v('15.4', '86', '85')),
  css('css:is-where', ':is() / :where()', /:(?:is|where)\(/g, v('14.0', '88', '78')),
  css('css:aspect-ratio', 'aspect-ratio', new RegExp(`${NOT}aspect-ratio\\s*:`, 'g'), v('15.0', '88', '89')),
  css('css:inset', 'inset', new RegExp(`${NOT}inset(?:-inline|-block)?(?:-start|-end)?\\s*:`, 'g'), v('14.1', '87', '66')),
  css(
    'css:individual-transforms',
    'translate / rotate / scale properties',
    new RegExp(`${NOT}(?:translate|rotate|scale)\\s*:`, 'g'),
    v('14.1', '104', '72'),
  ),
  css(
    'css:math-functions',
    'round() / mod() / rem()',
    new RegExp(`${NOT}(?:round|mod|rem)\\(`, 'g'),
    v('15.4', '125', '118'),
  ),
  css(
    'css:trig-functions',
    'sin() / cos() / pow() / sqrt() / hypot() / log() / exp()',
    new RegExp(`${NOT}(?:sin|cos|tan|asin|acos|atan|atan2|pow|sqrt|hypot|log|exp)\\(`, 'g'),
    v('15.4', '111', '108'),
  ),
  css('css:user-invalid', ':user-invalid / :user-valid', /:user-(?:in)?valid\b/g, v('16.5', '119', '88')),
  css('css:popover-open', ':popover-open', /:popover-open\b/g, v('17.0', '114', '125')),
  css('css:content-visibility', 'content-visibility', new RegExp(`${NOT}content-visibility\\s*:`, 'g'), v('18.0', '85', '125'), {
    degradation: 'progressive',
    why: 'an optimisation only: the content is laid out as usual',
  }),
  css(
    'css:scrollbar-width',
    'scrollbar-width',
    new RegExp(`${NOT}scrollbar-width\\s*:`, 'g'),
    v('18.2', '121', '64'),
    { degradation: 'progressive', why: 'the native scrollbar stays where `thin` or `none` was asked for' },
  ),
  css(
    'css:scrollbar-color',
    'scrollbar-color',
    new RegExp(`${NOT}scrollbar-color\\s*:`, 'g'),
    v('18.2', '121', '64'),
    { degradation: 'progressive', why: 'the scrollbar keeps the system colours' },
  ),
  css(
    'css:scrollbar-gutter',
    'scrollbar-gutter',
    new RegExp(`${NOT}scrollbar-gutter\\s*:`, 'g'),
    v('18.2', '94', '97'),
    { degradation: 'progressive', why: 'the content shifts by one scrollbar width when it starts to scroll' },
  ),
  css('css:text-wrap-balance', 'text-wrap: balance', new RegExp(`${NOT}text-wrap\\s*:\\s*balance\\b`, 'g'), v('17.5', '114', '121'), {
    degradation: 'progressive',
    why: 'the lines of a short heading break greedily instead of evenly',
  }),
  css('css:accent-color', 'accent-color', new RegExp(`${NOT}accent-color\\s*:`, 'g'), v('15.4', '93', '92'), {
    degradation: 'progressive',
    why: 'checkboxes and radios keep the system accent',
  }),
  css('css:overscroll-behavior', 'overscroll-behavior', new RegExp(`${NOT}overscroll-behavior(?:-[xy])?\\s*:`, 'g'), v('16.0', '63', '59'), {
    degradation: 'progressive',
    why: 'scroll chaining and rubber-banding stay as the platform has them',
  }),
  css(
    'css:media-range',
    '@media range syntax (width >= 600px)',
    /@media[^{;]*(?:<=|>=|<|>)/g,
    v('16.4', '104', '63'),
  ),
];

export const JS_FEATURES: readonly Feature[] = [
  js('js:regexp-lookbehind', 'regular expression lookbehind (?<=…) / (?<!…)', /\(\?<[=!]/g, v('16.4', '62', '78')),
  js('js:array-at', 'Array / String .at()', /\.at\(/g, v('15.4', '92', '90')),
  js('js:structured-clone', 'structuredClone()', /(?<![\w.$])structuredClone\(/g, v('15.4', '98', '94'), {
    degradation: 'breaks',
    guard: { detect: 'structuredClone' },
  }),
  js('js:object-hasown', 'Object.hasOwn()', /\bObject\.hasOwn\(/g, v('15.4', '93', '92')),
  js('js:find-last', 'Array .findLast() / .findLastIndex()', /\.findLast(?:Index)?\(/g, v('15.4', '97', '104')),
  js('js:array-copy-methods', 'Array .toSorted() / .toReversed() / .toSpliced()', /\.to(?:Sorted|Reversed|Spliced)\(/g, v('16.0', '110', '115')),
  js('js:array-from-async', 'Array.fromAsync()', /\bArray\.fromAsync\(/g, v('16.4', '121', '115')),
  js('js:group-by', 'Object.groupBy() / Map.groupBy()', /\b(?:Object|Map)\.groupBy\(/g, v('17.4', '117', '119')),
  js('js:promise-with-resolvers', 'Promise.withResolvers()', /\bPromise\.withResolvers\(/g, v('17.4', '119', '121')),
  js('js:promise-try', 'Promise.try()', /\bPromise\.try\(/g, v('18.2', '128', '134')),
  js(
    'js:set-methods',
    'Set .union() / .intersection() / .difference() / .isSubsetOf() …',
    /\.(?:union|intersection|difference|symmetricDifference|isSubsetOf|isSupersetOf|isDisjointFrom)\(/g,
    v('17.0', '122', '127'),
  ),
  js('js:well-formed-strings', 'String .isWellFormed() / .toWellFormed()', /\.(?:isWellFormed|toWellFormed)\(/g, v('16.4', '111', '119')),
  js('js:abort-signal-timeout', 'AbortSignal.timeout()', /\bAbortSignal\.timeout\(/g, v('16.0', '103', '100')),
  js('js:abort-signal-any', 'AbortSignal.any()', /\bAbortSignal\.any\(/g, v('17.4', '116', '124')),
  js('js:url-canparse', 'URL.canParse()', /\bURL\.canParse\(/g, v('17.0', '120', '115')),
  js('js:iterator-helpers', 'iterator helpers (.values().map(), Iterator.from())', /\bIterator\.from\(|\.(?:values|keys|entries)\(\)\.(?:map|filter|take|drop|flatMap|reduce|some|every|find|toArray|forEach)\(/g, v('18.4', '122', '131')),
  js('js:duration-format', 'Intl.DurationFormat', /\bIntl\.DurationFormat\b/g, v('18.4', '129', '136')),
  js('js:compression-stream', 'CompressionStream / DecompressionStream', /\b(?:De)?CompressionStream\b/g, v('16.4', '80', '113'), {
    degradation: 'breaks',
    guard: { detect: 'CompressionStream' },
  }),
  js('js:random-uuid', 'crypto.randomUUID()', /\.randomUUID\(/g, v('15.4', '92', '95'), {
    degradation: 'breaks',
    guard: { detect: 'randomUUID' },
  }),
  js('js:intl-segmenter', 'Intl.Segmenter', /\bIntl\.Segmenter\b/g, v('14.1', '87', '125'), {
    degradation: 'breaks',
    guard: { detect: 'Segmenter' },
  }),
  js('js:request-idle-callback', 'requestIdleCallback()', /\brequestIdleCallback\(/g, v(null, '47', '55'), {
    degradation: 'breaks',
    guard: { detect: 'requestIdleCallback' },
  }),
  js('js:check-visibility', 'Element.checkVisibility()', /\.checkVisibility\(/g, v('17.4', '105', '106'), {
    degradation: 'breaks',
    guard: { detect: 'checkVisibility' },
  }),
  js('js:eye-dropper', 'EyeDropper', /\bnew EyeDropper\(/g, v(null, '95', null), {
    degradation: 'breaks',
    guard: { detect: 'EyeDropper' },
  }),
  js('js:popover-api', 'Popover API (popover attribute, .showPopover())', /\.(?:show|hide|toggle)Popover\(|\bpopover=/g, v('17.0', '114', '125')),
  js('js:inert', 'inert attribute', /\binert[=:]/g, v('15.5', '102', '112')),
];

export const ALL_FEATURES: readonly Feature[] = [...CSS_FEATURES, ...JS_FEATURES];

// ---------------------------------------------------------------------------------------------
// Versions

/** `"16.4"` → `[16, 4]`; throws on anything that is not dot-separated integers. */
export function parseVersion(text: string): number[] {
  const parts = text.trim().split('.');
  const numbers = parts.map((part) => (/^\d+$/.test(part) ? Number(part) : Number.NaN));
  if (numbers.length === 0 || numbers.some(Number.isNaN)) {
    throw new Error(`not a version: ${JSON.stringify(text)}`);
  }
  return numbers;
}

export function compareVersions(a: string, b: string): number {
  const left = parseVersion(a);
  const right = parseVersion(b);
  for (let i = 0; i < Math.max(left.length, right.length); i += 1) {
    const diff = (left[i] ?? 0) - (right[i] ?? 0);
    if (diff !== 0) return diff < 0 ? -1 : 1;
  }
  return 0;
}

/**
 * The Safari / WKWebView version each macOS release shipped with (`minimumSystemVersion` in
 * `src-tauri/tauri.conf.json` is a macOS version, and WKWebView is the system's WebKit).
 *
 * This is the engine the *system itself* brings. A user on an older macOS can raise it by
 * updating Safari (Apple ships Safari updates for the two previous releases), but an installer
 * cannot rely on that, so the advertised minimum counts only what the OS ships.
 */
export const MACOS_SAFARI: ReadonlyArray<readonly [macos: string, safari: string]> = [
  ['11.0', '14.0'],
  ['12.0', '15.0'],
  ['13.0', '16.1'],
  ['13.1', '16.2'],
  ['13.2', '16.3'],
  ['13.3', '16.4'],
  ['13.4', '16.5'],
  ['14.0', '17.0'],
  ['14.1', '17.1'],
  ['14.2', '17.2'],
  ['14.4', '17.4'],
  ['14.5', '17.5'],
  ['15.0', '18.0'],
  ['15.1', '18.1'],
  ['15.2', '18.2'],
  ['15.4', '18.4'],
  ['26.0', '26.0'],
];

/** The Safari version the given macOS release ships (the newest table row not above it). */
export function macosSafari(macos: string): string {
  let found: string | null = null;
  for (const [release, safari] of MACOS_SAFARI) {
    if (compareVersions(release, macos) <= 0) found = safari;
  }
  if (found === null) {
    throw new Error(`macOS ${macos} is older than the oldest release in MACOS_SAFARI`);
  }
  return found;
}

/** The lowest macOS release whose Safari is at least `safari`. */
export function lowestMacosForSafari(safari: string): string {
  for (const [release, shipped] of MACOS_SAFARI) {
    if (compareVersions(shipped, safari) >= 0) return release;
  }
  throw new Error(`no macOS release in MACOS_SAFARI ships Safari ${safari}`);
}

// ---------------------------------------------------------------------------------------------
// Scanning

export interface FeatureUse {
  feature: Feature;
  file: string;
  /** 1-based. */
  line: number;
  /** The trimmed source line, for the failure message. */
  text: string;
  /** Inside a matching `@supports` block, or tested by `typeof` / `in` in the same script. */
  guarded: boolean;
}

/**
 * Blanks comments, string contents and unquoted `url(…)` contents of a stylesheet, keeping every
 * newline and offset, so a feature named in a comment or in `content: "…"` is not a use.
 */
export function cleanCss(source: string): string {
  const blankOut = (text: string): string => text.replace(/[^\n]/g, ' ');
  let out = '';
  let i = 0;
  while (i < source.length) {
    const ch = source[i] as string;
    if (ch === '/' && source[i + 1] === '*') {
      const end = source.indexOf('*/', i + 2);
      const stop = end === -1 ? source.length : end + 2;
      out += blankOut(source.slice(i, stop));
      i = stop;
    } else if (ch === '"' || ch === "'") {
      let j = i + 1;
      while (j < source.length && source[j] !== ch && source[j] !== '\n') j += source[j] === '\\' ? 2 : 1;
      const stop = Math.min(j + 1, source.length);
      out += ch + blankOut(source.slice(i + 1, stop - 1)) + (source[j] === ch ? ch : '');
      i = stop;
    } else if (/^url\(\s*[^\s"')]/i.test(source.slice(i, i + 24))) {
      const end = source.indexOf(')', i);
      const stop = end === -1 ? source.length : end;
      out += 'url(' + blankOut(source.slice(i + 4, stop));
      i = stop;
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

interface SupportsBlock {
  /** Offset of `@supports`. */
  start: number;
  /** Offset of the `{` that opens the block. */
  open: number;
  /** Offset of the matching `}`. */
  end: number;
  condition: string;
}

function findSupportsBlocks(clean: string): SupportsBlock[] {
  const blocks: SupportsBlock[] = [];
  const at = /@supports\b/g;
  for (let m = at.exec(clean); m !== null; m = at.exec(clean)) {
    const open = clean.indexOf('{', m.index);
    if (open === -1) break;
    let depth = 0;
    let end = clean.length;
    for (let i = open; i < clean.length; i += 1) {
      const ch = clean[i];
      if (ch === '{') depth += 1;
      else if (ch === '}') {
        depth -= 1;
        if (depth === 0) {
          end = i;
          break;
        }
      }
    }
    blocks.push({ start: m.index, open, end, condition: clean.slice(m.index + '@supports'.length, open).trim() });
  }
  return blocks;
}

function lineOf(source: string, offset: number): number {
  let line = 1;
  for (let i = 0; i < offset; i += 1) if (source.charCodeAt(i) === 10) line += 1;
  return line;
}

function lineText(source: string, line: number): string {
  return (source.split('\n')[line - 1] ?? '').trim().slice(0, 160);
}

/** Every use of a CSS feature in `source`, with whether an `@supports` block guards it. */
export function scanCss(source: string, file: string, features: readonly Feature[] = CSS_FEATURES): FeatureUse[] {
  const clean = cleanCss(source);
  const supports = findSupportsBlocks(clean);
  const uses: FeatureUse[] = [];
  for (const feature of features) {
    if (feature.kind !== 'css') continue;
    const pattern = new RegExp(feature.pattern.source, feature.pattern.flags.includes('g') ? feature.pattern.flags : `${feature.pattern.flags}g`);
    for (let m = pattern.exec(clean); m !== null; m = pattern.exec(clean)) {
      if (m[0].length === 0) {
        pattern.lastIndex += 1;
        continue;
      }
      // The condition of an `@supports` rule tests the feature; it is not a use of it.
      if (supports.some((block) => m.index >= block.start && m.index < block.open)) continue;
      const guard = feature.guard;
      const guarded =
        guard !== undefined &&
        'supports' in guard &&
        supports.some(
          (block) =>
            m.index > block.open &&
            m.index < block.end &&
            !/^not\b/.test(block.condition) &&
            guard.supports.test(block.condition),
        );
      const line = lineOf(source, m.index);
      uses.push({ feature, file, line, text: lineText(source, line), guarded });
    }
  }
  return uses.sort((a, b) => a.line - b.line);
}

/**
 * Blanks the comments of a script (`//` and block comments), keeping newlines and offsets.
 * Strings, template literals and regular expression literals are kept: a lookbehind inside
 * `new RegExp('(?<=x)')` or `String.raw` is a real use. A string ends at its line's end, so one
 * apostrophe of JSX text cannot swallow the file.
 */
export function stripScriptComments(source: string): string {
  let out = '';
  let i = 0;
  // The last significant character, to tell a regular expression from a division.
  let prev = '';
  const regexAfter = new Set(['', '(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '+', '-', '*', '%', '<', '>', '~', '^']);
  const templateDepth: number[] = [];
  let braceDepth = 0;
  while (i < source.length) {
    const ch = source[i] as string;
    const next = source[i + 1];
    if (ch === '/' && next === '/') {
      const end = source.indexOf('\n', i);
      const stop = end === -1 ? source.length : end;
      out += ' '.repeat(stop - i);
      i = stop;
      continue;
    }
    if (ch === '/' && next === '*') {
      const end = source.indexOf('*/', i + 2);
      const stop = end === -1 ? source.length : end + 2;
      out += source.slice(i, stop).replace(/[^\n]/g, ' ');
      i = stop;
      continue;
    }
    if (ch === '"' || ch === "'") {
      let j = i + 1;
      while (j < source.length && source[j] !== ch && source[j] !== '\n') j += source[j] === '\\' ? 2 : 1;
      const stop = Math.min(j + 1, source.length);
      out += source.slice(i, stop);
      i = stop;
      prev = ch;
      continue;
    }
    if (ch === '`') {
      let j = i + 1;
      while (j < source.length && source[j] !== '`') {
        if (source[j] === '\\') j += 2;
        else if (source[j] === '$' && source[j + 1] === '{') break;
        else j += 1;
      }
      if (source[j] === '$') {
        templateDepth.push(braceDepth);
        braceDepth += 1;
        out += source.slice(i, j + 2);
        i = j + 2;
        prev = '{';
        continue;
      }
      const stop = Math.min(j + 1, source.length);
      out += source.slice(i, stop);
      i = stop;
      prev = '`';
      continue;
    }
    if (ch === '{') braceDepth += 1;
    if (ch === '}') {
      braceDepth -= 1;
      if (templateDepth.length > 0 && templateDepth[templateDepth.length - 1] === braceDepth) {
        // Back in the template text after a `${…}`.
        templateDepth.pop();
        let j = i + 1;
        while (j < source.length && source[j] !== '`') {
          if (source[j] === '\\') j += 2;
          else if (source[j] === '$' && source[j + 1] === '{') break;
          else j += 1;
        }
        if (source[j] === '$') {
          templateDepth.push(braceDepth);
          braceDepth += 1;
          out += source.slice(i, j + 2);
          i = j + 2;
          prev = '{';
          continue;
        }
        const stop = Math.min(j + 1, source.length);
        out += source.slice(i, stop);
        i = stop;
        prev = '`';
        continue;
      }
    }
    if (ch === '/' && (regexAfter.has(prev) || /(?:^|[^\w$.])(?:return|typeof|case|in|of|delete|void|throw|else|do|yield|await)\s*$/.test(out.slice(-12)))) {
      let j = i + 1;
      let inClass = false;
      while (j < source.length && source[j] !== '\n') {
        const c = source[j];
        if (c === '\\') j += 1;
        else if (c === '[') inClass = true;
        else if (c === ']') inClass = false;
        else if (c === '/' && !inClass) break;
        j += 1;
      }
      if (source[j] === '/') {
        const stop = j + 1;
        out += source.slice(i, stop);
        i = stop;
        prev = '/';
        // A regex literal ends an operand: what follows is `.`, a flag or an operator.
        continue;
      }
    }
    out += ch;
    if (!/\s/.test(ch)) prev = ch === ')' || ch === ']' || /[\w$]/.test(ch) ? 'a' : ch;
    i += 1;
  }
  return out;
}

/** Every use of a script feature in `source`, with whether the same file tests for it. */
export function scanScript(source: string, file: string, features: readonly Feature[] = JS_FEATURES): FeatureUse[] {
  const clean = stripScriptComments(source);
  const uses: FeatureUse[] = [];
  for (const feature of features) {
    if (feature.kind !== 'js') continue;
    const pattern = new RegExp(feature.pattern.source, feature.pattern.flags.includes('g') ? feature.pattern.flags : `${feature.pattern.flags}g`);
    const guard = feature.guard;
    const guardName = guard !== undefined && 'detect' in guard ? guard.detect : null;
    const guarded =
      guardName !== null &&
      new RegExp(`typeof\\s+[\\w.$]*\\b${guardName}\\b|['"]${guardName}['"]\\s+in\\b`).test(clean);
    for (let m = pattern.exec(clean); m !== null; m = pattern.exec(clean)) {
      if (m[0].length === 0) {
        pattern.lastIndex += 1;
        continue;
      }
      const line = lineOf(source, m.index);
      uses.push({ feature, file, line, text: lineText(source, line), guarded });
    }
  }
  return uses.sort((a, b) => a.line - b.line);
}

// ---------------------------------------------------------------------------------------------
// Floors

export interface Target {
  id: string;
  label: string;
  engine: Engine;
  /** The oldest engine version the target is declared to run on. */
  floor: string;
  /** Where the floor comes from, for the failure message. */
  origin: string;
}

export interface Violation {
  target: Target;
  use: FeatureUse;
  /** `null`: no stable release of the engine has it. */
  needs: string | null;
}

/** Whether `use` breaks on `target`: not guarded, not progressive, and newer than the floor. */
export function violates(use: FeatureUse, target: Target): Violation | null {
  if (use.guarded || use.feature.degradation === 'progressive') return null;
  const needs = use.feature.since[target.engine];
  if (needs !== null && compareVersions(needs, target.floor) <= 0) return null;
  return { target, use, needs };
}

export function findViolations(uses: readonly FeatureUse[], targets: readonly Target[]): Violation[] {
  const out: Violation[] = [];
  for (const target of targets) {
    for (const use of uses) {
      const violation = violates(use, target);
      if (violation !== null) out.push(violation);
    }
  }
  return out;
}

export function describeViolation({ target, use, needs }: Violation): string {
  const need = needs === null ? 'is in no stable release' : `needs ${target.engine} ${needs}`;
  return `${use.file}:${use.line} ${use.feature.description} ${need}; ${target.label} is declared ${target.engine} ${target.floor} (${target.origin}) — ${use.text}`;
}

/**
 * The newest version of `engine` that any unguarded, non-progressive use needs: what the code
 * really requires of that engine. `null` when no use needs a specific version. A use of a
 * feature no stable release has (`since` is `null`) is skipped here; `findViolations` reports it.
 */
export function requiredFloor(uses: readonly FeatureUse[], engine: Engine): { version: string; use: FeatureUse } | null {
  let best: { version: string; use: FeatureUse } | null = null;
  for (const use of uses) {
    if (use.guarded || use.feature.degradation === 'progressive') continue;
    const needs = use.feature.since[engine];
    if (needs === null) continue;
    if (best === null || compareVersions(needs, best.version) > 0) best = { version: needs, use };
  }
  return best;
}
