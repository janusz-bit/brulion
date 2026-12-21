/**
 * Engine floor: the web features the frontend uses against the engines Brulion says it runs on.
 *
 * The page is drawn by the platform's own web engine, so the minimum systems the project
 * advertises (the macOS minimum in `src-tauri/tauri.conf.json`, the release notes, the download
 * page) must ship an engine that understands every stylesheet and script in `web/src`. This
 * suite
 *
 *  1. declares the floor of every target (the macOS one is *read from* `tauri.conf.json`, so the
 *     test and the shipped bundle cannot drift apart),
 *  2. scans all stylesheets and scripts for features from the table in `engineFloor.ts` and fails
 *     when a feature that breaks an older engine needs a newer one than a target's floor,
 *  3. fails when the advertised macOS minimum is *higher* than the code needs (the floor must be
 *     the truth, not a round number), and when the release notes or the download page say
 *     anything else, and
 *  4. proves on synthetic fixtures that the checker fails on a too-new feature and passes on a
 *     guarded or in-floor one.
 *
 * To raise a floor on purpose: change the constant below *and* the advertised text. To use a
 * newer feature: guard it (`@supports`, `typeof`/`in`), give it a fallback, or raise the floor.
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  ALL_FEATURES,
  compareVersions,
  describeViolation,
  findViolations,
  lowestMacosForSafari,
  macosSafari,
  MACOS_SAFARI,
  parseVersion,
  requiredFloor,
  scanCss,
  scanScript,
  stripScriptComments,
  type Engine,
  type FeatureUse,
  type Target,
} from './engineFloor';

const STYLES_DIR = dirname(fileURLToPath(import.meta.url));
const SRC_ROOT = resolve(STYLES_DIR, '..');
const WEB_ROOT = resolve(SRC_ROOT, '..');
const REPO_ROOT = resolve(WEB_ROOT, '..');

// ---------------------------------------------------------------------------------------------
// The declared floors

/**
 * WebKitGTK 2.40 is the stable series that tracks Safari 16.4 (the lookbehind and `color-mix()`
 * engine); WebKitGTK is packaged by the distribution, so this is a requirement on the system's
 * `libwebkit2gtk-4.1`, not something the bundle can pin.
 */
const WEBKITGTK_MINIMUM = { webkitgtk: '2.40', safari: '16.4' };

/**
 * WebView2 (evergreen runtime, installed by the bootstrapper), the Android System WebView
 * (updated through the store) and Chromium-based browsers move with their updates. 117 is the
 * release that brought `subgrid` — the newest Chromium feature the stylesheets rely on.
 */
const CHROMIUM_MINIMUM = '117';

/** Firefox 121 brought `:has()`, the newest Firefox feature the stylesheets rely on. */
const FIREFOX_MINIMUM = '121';

interface TauriConfig {
  bundle: { macOS: { minimumSystemVersion: string } };
}

function readTauriConfig(): TauriConfig {
  return JSON.parse(readFileSync(resolve(REPO_ROOT, 'src-tauri/tauri.conf.json'), 'utf8')) as TauriConfig;
}

/** The targets of the repository's declared floor, for a given advertised macOS minimum. */
function declaredTargets(macosMinimum: string): Target[] {
  const macosEngine = macosSafari(macosMinimum);
  return [
    {
      id: 'macos-wkwebview',
      label: `macOS ${macosMinimum} (WKWebView)`,
      engine: 'safari',
      floor: macosEngine,
      origin: `src-tauri/tauri.conf.json bundle.macOS.minimumSystemVersion ${macosMinimum} ships Safari ${macosEngine}`,
    },
    {
      id: 'linux-webkitgtk',
      label: `Linux WebKitGTK ${WEBKITGTK_MINIMUM.webkitgtk}`,
      engine: 'safari',
      floor: WEBKITGTK_MINIMUM.safari,
      origin: 'WEBKITGTK_MINIMUM in engineFloor.test.ts',
    },
    {
      id: 'windows-webview2',
      label: 'Windows WebView2',
      engine: 'chromium',
      floor: CHROMIUM_MINIMUM,
      origin: 'CHROMIUM_MINIMUM in engineFloor.test.ts',
    },
    {
      id: 'android-webview',
      label: 'Android System WebView',
      engine: 'chromium',
      floor: CHROMIUM_MINIMUM,
      origin: 'CHROMIUM_MINIMUM in engineFloor.test.ts',
    },
    {
      id: 'browser-safari',
      label: 'browser (Safari)',
      engine: 'safari',
      floor: WEBKITGTK_MINIMUM.safari,
      origin: 'WEBKITGTK_MINIMUM in engineFloor.test.ts',
    },
    {
      id: 'browser-chromium',
      label: 'browser (Chrome, Edge, Brave)',
      engine: 'chromium',
      floor: CHROMIUM_MINIMUM,
      origin: 'CHROMIUM_MINIMUM in engineFloor.test.ts',
    },
    {
      id: 'browser-firefox',
      label: 'browser (Firefox)',
      engine: 'firefox',
      floor: FIREFOX_MINIMUM,
      origin: 'FIREFOX_MINIMUM in engineFloor.test.ts',
    },
  ];
}

// ---------------------------------------------------------------------------------------------
// The real sources

/** Not shipped as page code: the generated WASM glue, tests, and this check itself. */
function isScanned(posixPath: string): boolean {
  if (posixPath.startsWith('wasm/') || posixPath.startsWith('test/')) return false;
  if (/\.test\.tsx?$/.test(posixPath)) return false;
  // The feature table names every feature it looks for.
  if (posixPath === 'styles/engineFloor.ts') return false;
  return true;
}

function walk(dir: string): string[] {
  const files: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = resolve(dir, entry);
    if (statSync(full).isDirectory()) files.push(...walk(full));
    else files.push(full);
  }
  return files.sort();
}

function posix(root: string, file: string): string {
  return relative(root, file).replaceAll('\\', '/');
}

function scanRepository(): { uses: FeatureUse[]; files: number } {
  const uses: FeatureUse[] = [];
  let files = 0;
  for (const file of walk(SRC_ROOT)) {
    const rel = posix(SRC_ROOT, file);
    if (!isScanned(rel)) continue;
    const shown = `web/src/${rel}`;
    if (rel.endsWith('.css')) {
      files += 1;
      uses.push(...scanCss(readFileSync(file, 'utf8'), shown));
    } else if (/\.tsx?$/.test(rel)) {
      files += 1;
      uses.push(...scanScript(readFileSync(file, 'utf8'), shown));
    }
  }
  // The service worker and other plain scripts the page loads straight from `public/`.
  for (const file of walk(resolve(WEB_ROOT, 'public'))) {
    if (!file.endsWith('.js')) continue;
    files += 1;
    uses.push(...scanScript(readFileSync(file, 'utf8'), `web/public/${posix(resolve(WEB_ROOT, 'public'), file)}`));
  }
  return { uses, files };
}

const repository = scanRepository();

/** At most three sites per feature and target, so one failure message stays readable. */
function summarise(violations: ReturnType<typeof findViolations>): string[] {
  const seen = new Map<string, number>();
  const lines: string[] = [];
  for (const violation of violations) {
    const key = `${violation.target.id}|${violation.use.feature.id}`;
    const count = (seen.get(key) ?? 0) + 1;
    seen.set(key, count);
    if (count <= 3) lines.push(describeViolation(violation));
    else if (count === 4) lines.push(`… and more uses of ${violation.use.feature.id} for ${violation.target.id}`);
  }
  return lines;
}

// ---------------------------------------------------------------------------------------------
// The real check

describe('engine floor of the frontend', () => {
  const config = readTauriConfig();
  const macos = config.bundle.macOS.minimumSystemVersion;

  it('scans a believable amount of source (the walk is not silently empty)', () => {
    expect(repository.files).toBeGreaterThan(200);
    const ids = new Set(repository.uses.map((use) => use.feature.id));
    // Features the stylesheets and scripts are known to use today.
    for (const id of ['css:color-mix', 'css:has', 'css:viewport-units', 'js:regexp-lookbehind', 'js:array-at']) {
      expect(ids, `${id} should be found in web/src`).toContain(id);
    }
  });

  it('uses no feature a declared engine floor lacks (unless guarded)', () => {
    const violations = findViolations(repository.uses, declaredTargets(macos));
    expect(summarise(violations)).toEqual([]);
  });

  it('advertises exactly the macOS minimum the code needs, not a lower or a rounder one', () => {
    const needed = requiredFloor(repository.uses, 'safari');
    expect(needed, 'the frontend needs some Safari version').not.toBeNull();
    const safari = needed?.version ?? '0';
    // Apple Silicon (the only macOS build) cannot run before macOS 11.0.
    const lowest = compareVersions(lowestMacosForSafari(safari), '11.0') < 0 ? '11.0' : lowestMacosForSafari(safari);
    expect(
      macos,
      `tauri.conf.json says macOS ${macos}; the code needs Safari ${safari} (${needed?.use.file}:${needed?.use.line} ` +
        `${needed?.use.feature.description}), which the oldest macOS shipping it is ${lowest}`,
    ).toBe(lowest);
  });

  it('says the same macOS minimum in the release notes, the download page and the Rust config test', () => {
    const notes = readFileSync(resolve(REPO_ROOT, '.github/release-notes.md'), 'utf8');
    const notesRow = /\|\s*macOS ([\d.]+)\+/.exec(notes);
    expect(notesRow, 'release-notes.md has a "macOS N+" platform row').not.toBeNull();
    expect(notesRow?.[1], '.github/release-notes.md macOS row').toBe(macos);

    const page = readFileSync(resolve(REPO_ROOT, 'packaging/fdroid-repo/index.html'), 'utf8');
    const pageRow = /<b>macOS<\/b><span>([\d.]+) or later/.exec(page);
    expect(pageRow, 'the download page has a "macOS … or later" row').not.toBeNull();
    expect(pageRow?.[1], 'packaging/fdroid-repo/index.html macOS row').toBe(macos);

    const rustTest = readFileSync(resolve(REPO_ROOT, 'src-tauri/src/lib.rs'), 'utf8');
    expect(rustTest).toContain(`c["bundle"]["macOS"]["minimumSystemVersion"], "${macos}"`);
  });

  it('keeps the production build target at or below the macOS floor', () => {
    const vite = readFileSync(resolve(WEB_ROOT, 'vite.config.ts'), 'utf8');
    const target = /safari(\d+(?:\.\d+)?)/.exec(vite);
    expect(target, 'vite.config.ts names a safari build target').not.toBeNull();
    // A target newer than the floor would let esbuild emit syntax the floor cannot parse.
    expect(compareVersions(target?.[1] ?? '999', macosSafari(macos))).toBeLessThanOrEqual(0);
  });
});

describe('engine floor table', () => {
  it('has unique ids, valid versions and a reason for every progressive feature', () => {
    const ids = ALL_FEATURES.map((feature) => feature.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const feature of ALL_FEATURES) {
      for (const engine of ['safari', 'chromium', 'firefox'] as Engine[]) {
        const since = feature.since[engine];
        if (since !== null) expect(() => parseVersion(since), `${feature.id} ${engine}`).not.toThrow();
      }
      if (feature.degradation === 'progressive') {
        expect(feature.why?.length ?? 0, `${feature.id} is progressive: say what older engines show`).toBeGreaterThan(10);
      }
      expect(feature.pattern.flags, `${feature.id} pattern must be global`).toContain('g');
    }
  });

  it('keeps MACOS_SAFARI sorted and maps releases to the Safari they shipped', () => {
    for (let i = 1; i < MACOS_SAFARI.length; i += 1) {
      const [prevMac, prevSafari] = MACOS_SAFARI[i - 1] as readonly [string, string];
      const [mac, safari] = MACOS_SAFARI[i] as readonly [string, string];
      expect(compareVersions(prevMac, mac)).toBeLessThan(0);
      expect(compareVersions(prevSafari, safari)).toBeLessThan(0);
    }
    expect(macosSafari('11.0')).toBe('14.0');
    expect(macosSafari('11.7.10')).toBe('14.0');
    expect(macosSafari('13.0')).toBe('16.1');
    expect(macosSafari('13.1')).toBe('16.2');
    expect(macosSafari('13.3')).toBe('16.4');
    expect(macosSafari('14')).toBe('17.0');
    expect(lowestMacosForSafari('16.2')).toBe('13.1');
    expect(lowestMacosForSafari('16.4')).toBe('13.3');
    expect(lowestMacosForSafari('16.5')).toBe('13.4');
    expect(() => macosSafari('10.15')).toThrow(/older than/);
    expect(() => lowestMacosForSafari('99.0')).toThrow(/no macOS release/);
  });

  it('compares versions numerically, not as text', () => {
    expect(compareVersions('16.10', '16.4')).toBe(1);
    expect(compareVersions('16.4', '16.4.0')).toBe(0);
    expect(compareVersions('117', '99')).toBe(1);
    expect(() => parseVersion('16.x')).toThrow(/not a version/);
  });
});

// ---------------------------------------------------------------------------------------------
// The checker itself, on fixtures

const safari = (floor: string): Target[] => [
  { id: 'fixture', label: `fixture Safari ${floor}`, engine: 'safari', floor, origin: 'fixture' },
];

function cssViolations(source: string, floor: string): string[] {
  return findViolations(scanCss(source, 'fixture.css'), safari(floor)).map((v) => v.use.feature.id);
}

function jsViolations(source: string, floor: string): string[] {
  return findViolations(scanScript(source, 'fixture.ts'), safari(floor)).map((v) => v.use.feature.id);
}

describe('engine floor checker: CSS fixtures', () => {
  const colorMix = '.a { color: color-mix(in srgb, red 40%, blue); }';

  it('fails a feature newer than the floor and names its site', () => {
    expect(cssViolations(colorMix, '16.1')).toEqual(['css:color-mix']);
    const [violation] = findViolations(scanCss(`\n\n${colorMix}`, 'x.css'), safari('16.1'));
    expect(describeViolation(violation as NonNullable<typeof violation>)).toContain('x.css:3');
    expect(describeViolation(violation as NonNullable<typeof violation>)).toContain('safari 16.2');
  });

  it('passes the same feature at and above its version', () => {
    expect(cssViolations(colorMix, '16.2')).toEqual([]);
    expect(cssViolations(colorMix, '17.0')).toEqual([]);
  });

  it('passes a use inside a matching @supports block and fails one outside it', () => {
    const guarded = `@supports (color: color-mix(in srgb, red, blue)) { ${colorMix} }`;
    expect(cssViolations(guarded, '14.0')).toEqual([]);
    expect(cssViolations(`${guarded}\n.b { background: color-mix(in srgb, red, blue); }`, '14.0')).toEqual(['css:color-mix']);
  });

  it('does not count the @supports condition itself, nor a block that guards another feature', () => {
    expect(scanCss('@supports (color: color-mix(in srgb, red, blue)) { .a { color: red; } }', 'f.css')).toEqual([]);
    expect(cssViolations(`@supports (display: grid) { ${colorMix} }`, '14.0')).toEqual(['css:color-mix']);
  });

  it('does not treat the fallback branch of @supports not (…) as a guard', () => {
    expect(cssViolations(`@supports not (color: color-mix(in srgb, red, blue)) { ${colorMix} }`, '14.0')).toEqual(['css:color-mix']);
  });

  it('ignores a feature named in a comment, a string or an unquoted url()', () => {
    const quiet = [
      '/* color-mix( would be nice; :has( too */',
      '.a::before { content: "color-mix(in srgb, red, blue)"; }',
      ".b { background: url(data:image/svg+xml,%3Csvg%3E&amp;color-mix(%3C/svg%3E); }",
      '.c { content: "/*"; color: red; } /* closes */ .d { color: color-mix(in srgb, red, blue); }',
    ].join('\n');
    const found = scanCss(quiet, 'f.css');
    expect(found.map((use) => [use.feature.id, use.line])).toEqual([['css:color-mix', 4]]);
  });

  it('finds the other table features: :has(), dvh, container queries, subgrid, nesting', () => {
    expect(cssViolations('.a:has(.b) { color: red; }', '15.0')).toEqual(['css:has']);
    expect(cssViolations('.a { height: 100dvh; margin-top: -2.5svh; }', '15.0')).toEqual(['css:viewport-units', 'css:viewport-units']);
    expect(cssViolations('@container card (min-width: 400px) { .a { color: red; } }', '15.5')).toEqual(['css:container-queries']);
    expect(cssViolations('.a { grid-template-columns: subgrid; }', '15.5')).toEqual(['css:subgrid']);
    expect(cssViolations('.a { & .b { color: red; } }', '16.4')).toEqual(['css:nesting']);
    expect(cssViolations('@media (width >= 600px) { .a { color: red; } }', '16.0')).toEqual(['css:media-range']);
    expect(cssViolations('.a { --pdf-preview-scale: 1; text-overflow: clip; }', '14.0')).toEqual([]);
  });

  it('does not ask a progressive feature to be guarded (an older engine just ignores it)', () => {
    expect(cssViolations('.a { scrollbar-width: none; scrollbar-color: red blue; text-wrap: balance; }', '14.0')).toEqual([]);
    // …but it is still seen, so the table can report it.
    expect(scanCss('.a { scrollbar-width: none; }', 'f.css').map((use) => use.feature.id)).toEqual(['css:scrollbar-width']);
  });

  it('checks every engine of a target list, including one whose engine lacks the feature entirely', () => {
    const violations = findViolations(scanCss('.a { color: light-dark(white, black); }', 'f.css'), [
      { id: 's', label: 'S', engine: 'safari', floor: '17.0', origin: 'fixture' },
      { id: 'c', label: 'C', engine: 'chromium', floor: '123', origin: 'fixture' },
      { id: 'f', label: 'F', engine: 'firefox', floor: '119', origin: 'fixture' },
    ]);
    expect(violations.map((v) => v.target.id)).toEqual(['s', 'f']);
  });
});

describe('engine floor checker: script fixtures', () => {
  it('fails a regex lookbehind below Safari 16.4 and passes at 16.4', () => {
    const literal = "const re = /(?<=\\d)px/;";
    expect(jsViolations(literal, '16.3')).toEqual(['js:regexp-lookbehind']);
    expect(jsViolations(literal, '16.4')).toEqual([]);
    expect(jsViolations('const re = /(?<!a)b/u;', '16.0')).toEqual(['js:regexp-lookbehind']);
  });

  it('finds a lookbehind built from a string, a String.raw template and a template with ${…}', () => {
    expect(jsViolations("new RegExp('(?<=x)y');", '16.0')).toEqual(['js:regexp-lookbehind']);
    expect(jsViolations('const p = String.raw`(?<![\\p{L}])a`;', '16.0')).toEqual(['js:regexp-lookbehind']);
    expect(jsViolations('const p = `${a}(?<!${b})c`;', '16.0')).toEqual(['js:regexp-lookbehind']);
  });

  it('fails newer built-ins and passes them when the floor has them', () => {
    expect(jsViolations('const g = Object.groupBy(rows, (r) => r.k);', '16.4')).toEqual(['js:group-by']);
    expect(jsViolations('const g = Object.groupBy(rows, (r) => r.k);', '17.4')).toEqual([]);
    expect(jsViolations('const { promise } = Promise.withResolvers();', '17.0')).toEqual(['js:promise-with-resolvers']);
    expect(jsViolations('const s = a.toSorted();', '15.4')).toEqual(['js:array-copy-methods']);
    expect(jsViolations('const x = list.at(-1);', '15.0')).toEqual(['js:array-at']);
    expect(jsViolations('const u = new Set(a).union(b);', '16.4')).toEqual(['js:set-methods']);
    expect(jsViolations('const m = map.values().map((x) => x);', '18.0')).toEqual(['js:iterator-helpers']);
  });

  it('accepts a feature tested by typeof or in, and rejects the same call with no test', () => {
    const idle = "window.requestIdleCallback(task);";
    expect(jsViolations(idle, '18.0')).toEqual(['js:request-idle-callback']);
    expect(jsViolations(`if (typeof window.requestIdleCallback === 'function') { ${idle} }`, '16.0')).toEqual([]);
    const segmenter = "new Intl.Segmenter(undefined, { granularity: 'grapheme' });";
    expect(jsViolations(segmenter, '14.0')).toEqual(['js:intl-segmenter']);
    expect(jsViolations(`const s = 'Segmenter' in Intl ? ${segmenter} : null;`, '14.0')).toEqual([]);
    expect(jsViolations(`const ok = typeof crypto.randomUUID === 'function' ? crypto.randomUUID() : '';`, '14.0')).toEqual([]);
    expect(jsViolations('const id = crypto.randomUUID();', '15.0')).toEqual(['js:random-uuid']);
  });

  it('treats a feature no stable Safari has as a violation at any floor, unless guarded', () => {
    expect(jsViolations('window.requestIdleCallback(task);', '26.0')).toEqual(['js:request-idle-callback']);
  });

  it('ignores features named in comments, and finds code after a comment', () => {
    const source = [
      '// Object.groupBy( is not used; (?<=x) neither',
      '/* Promise.withResolvers() */',
      "const url = 'https://example.com/a'; // list.at(0)",
      'const re = /\\/\\*/; const g = Object.groupBy(a, f);',
    ].join('\n');
    expect(scanScript(source, 'f.ts').map((use) => [use.feature.id, use.line])).toEqual([['js:group-by', 4]]);
  });

  it('is not thrown off by a division, an apostrophe in JSX text or a regex with a quote', () => {
    const source = [
      'const half = total / 2; const part = a / b / c;',
      "const el = <p>Don't panic</p>;",
      'const quote = /"(?<=a)/;',
    ].join('\n');
    expect(scanScript(source, 'f.tsx').map((use) => [use.feature.id, use.line])).toEqual([['js:regexp-lookbehind', 3]]);
  });

  it('keeps offsets: stripping comments does not move a use to another line', () => {
    const source = '/* a\nb\nc */\nconst x = a.at(0);\n';
    expect(stripScriptComments(source)).toHaveLength(source.length);
    expect(scanScript(source, 'f.ts').map((use) => use.line)).toEqual([4]);
  });
});

describe('engine floor checker: the advertised macOS minimum', () => {
  const sources = repository.uses;

  it('would have failed with the old minimum 11.0: macOS 11 ships Safari 14.0', () => {
    const old = findViolations(sources, declaredTargets('11.0').filter((target) => target.id === 'macos-wkwebview'));
    const features = new Set(old.map((violation) => violation.use.feature.id));
    // The lookbehind regexes fail the whole script chunk; the stylesheets lose colour mixing.
    expect(features.has('js:regexp-lookbehind')).toBe(true);
    expect(features.has('css:color-mix')).toBe(true);
    expect(features.has('css:has')).toBe(true);
  });

  it('would have failed with macOS 13.0 – 13.2: Safari 16.1–16.3 has no regex lookbehind', () => {
    for (const minimum of ['13.0', '13.1', '13.2']) {
      const found = findViolations(sources, declaredTargets(minimum).filter((target) => target.id === 'macos-wkwebview'));
      expect(new Set(found.map((violation) => violation.use.feature.id)).has('js:regexp-lookbehind'), minimum).toBe(true);
    }
  });

  it('passes with the shipped macOS minimum, but a minimum above the need is rejected as untrue', () => {
    const needed = requiredFloor(sources, 'safari');
    expect(needed?.version).toBe('16.4');
    expect(lowestMacosForSafari('16.4')).toBe(readTauriConfig().bundle.macOS.minimumSystemVersion);
    expect(lowestMacosForSafari('16.4')).not.toBe('14.0');
  });
});
