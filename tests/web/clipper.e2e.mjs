// The Web Clipper in a real Chromium (docs/CLIPPER.md "Tests"): the Chrome package a release ships
// (brulion-clipper-<version>-chrome.zip of scripts/clipper-pack.sh, unzipped: its manifest, its
// version, without the sources' tests) with brulion-cli as its native messaging host (the manifest
// `brulion-cli clip manifest` writes, in the profile's NativeMessagingHosts folder), a notebook of
// its own (BRULION_VAULT), and Polish pages served on 127.0.0.1. Browsers grant activeTab only on a
// real click, so the package's manifest also gets host_permissions for the test server's pages —
// everything else is the extension as it ships: the popup (its form, the preview, "Clip", the
// result), the background's context-menu clips (selection into the journal, a screenshot, a link, a
// picture, a whole page, under a heading), a template of one's own from the options, a hostile page
// that must leave nothing that could run in a note, and the popup without a host.
//
// All of it runs once per translation (Polish, English, German), each in a browser and a notebook
// of its own. On Linux Chromium takes the language of an extension's texts (chrome.i18n.getMessage,
// __MSG_…__) from its environment, as GLib reads it (LANGUAGE, then LC_ALL, LC_MESSAGES, LANG).
// Playwright's `locale` does not reach them: it changes only what pages see (navigator.language and
// a page's chrome.i18n.getUILanguage()), and the test runner sets it to en-US when a test names
// none; --lang changes the texts but not chrome.i18n.getUILanguage(). So the test gives the browser
// its own LANGUAGE and LANG, takes the machine's LC_* away and names the same language as `locale`:
// the result is the same whatever language the machine itself speaks.
//
// Run: scripts/web-test.sh --clipper (BRULION_CLI: the brulion-cli to use; BRULION_CLIPPER_ZIP: the
// Chrome package to load, else the test packs one with scripts/clipper-pack.sh).
import { test, expect, chromium } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { picturePng } from './lib/servers.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const cli =
  process.env.BRULION_CLI ||
  [
    join(root, 'rust/target/release/brulion-cli-rs'),
    join(root, 'rust/target/debug/brulion-cli-rs'),
    join(root, 'rust/target/release/brulion-cli'),
    join(root, 'rust/target/debug/brulion-cli'),
  ].find((p) => existsSync(p)) ||
  'brulion-cli';
const EXTENSION_ID = 'calcbkckojhmdfecpcohaangneahmkgg';

// The translations (clipper/_locales/<id>): the environment that gives the browser the language
// and the `locale` that gives it to its pages, what chrome.i18n.getUILanguage() then says, and texts
// the popup and the options page show in it.
const UI_LANGUAGES = [
  {
    id: 'pl',
    env: { LANGUAGE: 'pl', LANG: 'pl_PL.UTF-8' },
    locale: 'pl-PL',
    uiLanguage: 'pl',
    heading: 'Wytnij do Brulionu',
    clip: 'Wytnij',
    folder: 'Wycinki',
    headingLabel: 'Nagłówek',
    tags: 'gady, ogród zimą',
    picturesSaved: 'zapisane obrazki: 1',
    notConnected: 'Brulion nie jest połączony',
    fallback: 'Skopiuj stronę i wklej ją do notatki w Brulionie — na komputerze, telefonie albo w wersji przeglądarkowej.',
    optionsTitle: 'Brulion Web Clipper — opcje',
    connected: /^Połączono z brulion-cli \S+, notatnik „Notatnik”\.$/,
    checkAgain: 'Sprawdź ponownie',
  },
  {
    id: 'en',
    env: { LANGUAGE: 'en_US', LANG: 'en_US.UTF-8' },
    locale: 'en-US',
    uiLanguage: 'en-US',
    heading: 'Clip to Brulion',
    clip: 'Clip',
    folder: 'Clippings',
    headingLabel: 'Heading',
    tags: 'reptiles, winter garden',
    picturesSaved: 'pictures saved: 1',
    notConnected: 'Brulion is not connected',
    fallback: 'Copy the page and paste it into a note in Brulion — on the computer, the phone or in the browser version.',
    optionsTitle: 'Brulion Web Clipper — Options',
    connected: /^Connected to brulion-cli \S+, notebook “Notatnik”\.$/,
    checkAgain: 'Check again',
  },
  {
    id: 'de',
    env: { LANGUAGE: 'de', LANG: 'de_DE.UTF-8' },
    locale: 'de-DE',
    uiLanguage: 'de',
    heading: 'In Brulion speichern',
    clip: 'Speichern',
    folder: 'Ausschnitte',
    headingLabel: 'Überschrift',
    tags: 'Schildkröten, Gärten, Größe',
    picturesSaved: 'gespeicherte Bilder: 1',
    notConnected: 'Brulion ist nicht verbunden',
    fallback: 'Kopiere die Seite und füge sie in Brulion in eine Notiz ein — am Computer, auf dem Telefon oder in der Browser-Version.',
    optionsTitle: 'Brulion Web Clipper — Optionen',
    connected: /^Verbunden mit brulion-cli \S+, Notizbuch „Notatnik“\.$/,
    checkAgain: 'Erneut prüfen',
  },
];

/** The environment of a browser that speaks `ui`'s language, whatever this machine's is. */
function browserEnvironment(ui, home) {
  const env = { ...process.env };
  for (const name of Object.keys(env)) if (name === 'LANGUAGE' || name === 'LANG' || name.startsWith('LC_')) delete env[name];
  return {
    ...env,
    ...ui.env,
    HOME: home,
    XDG_CONFIG_HOME: join(home, 'config'),
    XDG_DATA_HOME: join(home, 'data'),
    XDG_STATE_HOME: join(home, 'state'),
    XDG_CACHE_HOME: join(home, 'cache'),
    BRULION_VAULT: vault,
    // "Open in Brulion": the host starts `brulion` from PATH, here a script that writes down its arguments.
    PATH: `${join(work, 'bin')}:${env.PATH ?? ''}`,
    BRULION_TEST_OPENED: opened,
  };
}

const ARTICLE = `<!doctype html>
<html lang="pl"><head><meta charset="utf-8">
<title>Żółw stepowy w ogrodzie — Przyroda Dziś</title>
<meta property="og:title" content="Żółw stepowy w ogrodzie">
<meta property="og:site_name" content="Przyroda Dziś">
<meta name="author" content="Zofia Łęcka">
<meta property="article:published_time" content="2026-11-19T08:15:00+01:00">
<script>window.licznik = 1;</script>
</head><body>
<nav class="menu"><a href="/">Strona główna</a> · <a href="/gady">Gady</a> · <a href="/kontakt">Kontakt</a></nav>
<main><article>
<h1>Żółw stepowy w ogrodzie</h1>
<p id="pierwszy">Żółw stepowy to gad, który <b>źle znosi</b> chłodne i wilgotne jesienie, dlatego od października potrzebuje ciepłego, suchego miejsca. Więcej w <a href="/poradniki/zimowanie">poradniku o zimowaniu</a>.</p>
<figure><img src="/zdjecia/zolw.png" alt="Żółw na trawie"><figcaption>Żółw na trawie. Fot. J. Kowalski</figcaption></figure>
<p>Zimowanie trwa od listopada do marca. Przed nim żółw przestaje jeść, a jego jelita powinny być puste; temperatura w miejscu zimowania nie może spaść poniżej czterech stopni ani wzrosnąć ponad osiem.</p>
<h2>Co jeść, a czego unikać</h2>
<ul><li>Mniszek lekarski — liście i kwiaty</li><li>Koniczyna i babka lancetowata</li><li>Nie podawać owoców ani mięsa</li></ul>
<pre><code class="language-python">def temperatura(c):
    return c * 9 / 5 + 32
</code></pre>
<p>Przed zimowaniem warto zważyć żółwia i zapisywać jego wagę co dwa tygodnie: utrata ponad dziesięciu procent masy to sygnał, że trzeba go wybudzić i pokazać weterynarzowi.</p>
<p><a id="poradnik" href="/poradniki/zimowanie">Poradnik zimowania</a></p>
</article></main>
<footer>© 2026 Przyroda Dziś</footer>
</body></html>`;

// Formulas of three kinds: KaTeX's MathML with its TeX, MathJax 2's script (which Readability drops: the
// extension keeps it as an element of its copy) beside the rendered spans, and a MathML without any TeX.
const FORMULAS = `<!doctype html>
<html lang="pl"><head><meta charset="utf-8"><title>Wzory w ogrodzie</title></head><body>
<nav class="menu"><a href="/">Strona główna</a></nav>
<main><article>
<h1>Wzory w ogrodzie</h1>
<p>Ogrodnik liczy pole grządki, a potem wysiewa na niej nasiona w równych odstępach, dlatego od wiosny potrzebuje prostych wzorów, które da się zapisać na kartce i sprawdzić po pracy.</p>
<p>Pole koła: <span class="katex"><span class="katex-mathml"><math><semantics><mrow><mi>P</mi><mo>=</mo><mi>π</mi><msup><mi>r</mi><mn>2</mn></msup></mrow><annotation encoding="application/x-tex">P = \\pi r^2</annotation></semantics></math></span><span class="katex-html" aria-hidden="true"><span>PIERWSZA KOPIA</span></span></span>, a obwód: <span class="MathJax_Preview"></span><span class="MathJax" id="MathJax-Element-1-Frame"><span>DRUGA KOPIA</span></span><script type="math/tex" id="MathJax-Element-1">L = 2\\pi r</script>.</p>
<p>Średnia z pomiarów: <math><mover><mi>x</mi><mo>¯</mo></mover><mo>=</mo><mfrac><mn>1</mn><mi>n</mi></mfrac><munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover><msub><mi>x</mi><mi>i</mi></msub></math>, czyli tyle, ile wyszło po podzieleniu sumy przez liczbę grządek.</p>
<p>Wzory z kartki warto przepisać do zeszytu ogrodnika razem z datą siewu i uwagami o pogodzie, bo za rok będą potrzebne do porównania plonów z poprzednim sezonem.</p>
</article></main>
</body></html>`;

// A page with an article and an embedded frame (the same origin and another one: localhost) whose
// text the user selects: "Clip selection" must clip the frame's selection, not the page's article.
const FRAMED = (frameSrc) => `<!doctype html>
<html lang="pl"><head><meta charset="utf-8"><title>Ogród z ramką</title></head><body>
<main><article>
<h1>Ogród z ramką</h1>
<p>Artykuł strony głównej: grządki warzywne trzeba przekopać jesienią, a kompost rozłożyć cienką warstwą, żeby przez zimę zdążył się rozłożyć i wzbogacić glebę przed wiosennym siewem.</p>
<p>Artykuł strony głównej, akapit drugi: rabaty kwiatowe okrywa się gałązkami świerku dopiero po pierwszych przymrozkach, bo wcześniej rośliny mogłyby zgnić pod okryciem.</p>
<iframe id="ramka" src="${frameSrc}" width="600" height="200"></iframe>
</article></main>
</body></html>`;
const FRAME_PAGE = `<!doctype html>
<html lang="pl"><head><meta charset="utf-8"><title>Ramka</title></head><body>
<p id="tekst-ramki">Zażółć gęślą jaźń — ąćęłńóśźż</p>
</body></html>`;

// A hostile Polish page: scripts, event handlers, frames and links to javascript:, data:text/html and
// vbscript: (in other cases, with blanks and a tab inside the scheme) amid the article's text. No
// clip of it may carry any of them into a note (FORBIDDEN), only its Polish text (HOSTILE_TEXT).
const HOSTILE = `<!doctype html>
<html lang="pl"><head><meta charset="utf-8"><title>Wrogi ogród — ąćęłńóśźż</title>
<script>window.wrogi = 1;</script>
<style>body { background: url("javascript:alert('styl')"); }</style>
</head><body onload="alert('body')">
<main><article>
<h1>Wrogi ogród</h1>
<p id="wrogi-pierwszy">Zażółć gęślą jaźń: ąćęłńóśźż i ĄĆĘŁŃÓŚŹŻ to litery, które ogrodnik zapisuje w zeszycie, gdy jesienią sadzi cebulki tulipanów i żonkili na rabacie przy płocie.<script>alert('w akapicie')</script></p>
<p>Źdźbła trawy więdną pod śniegiem, a <a href="javascript:alert(1)">źródło pierwsze</a>, <a href="  JaVaScRiPt:alert(2)">źródło drugie</a>, <a href="java&#09;script:alert(3)">źródło trzecie</a>, <a href="data:text/html,&lt;script&gt;alert(4)&lt;/script&gt;">źródło czwarte</a>, <a href="DATA:text/html;base64,PHNjcmlwdD5hbGVydCg1KTwvc2NyaXB0Pg==">źródło piąte</a> oraz <a href="vbscript:msgbox(6)">źródło szóste</a> zostają tylko tekstem.</p>
<p><img src="/nie-ma.png" onerror="alert('img')" alt="Gęś na łące"> Gęsi chodzą po łące, a <svg onload="alert('svg')" width="10" height="10"><circle r="4" onclick="alert('kółko')"></circle></svg> nic nie znaczy dla żółwia, który śpi w skrzynce z piaskiem aż do marca.</p>
<iframe src="javascript:alert('ramka')"></iframe>
<iframe src="data:text/html,&lt;script&gt;alert('ramka-dane')&lt;/script&gt;"></iframe>
<iframe srcdoc="&lt;script&gt;alert('srcdoc')&lt;/script&gt;"></iframe>
<p onclick="alert('akapit')" onmouseover="alert('mysz')">Łąka jesienią pachnie mokrymi liśćmi; ślimaki chowają się pod deskami, a jeże szukają suchego miejsca na zimę wśród gałęzi.</p>
<form action="javascript:alert('formularz')"><input name="pole" value="x" onfocus="alert('pole')"><button formaction="vbscript:msgbox(7)">Wyślij</button></form>
<object data="data:text/html,&lt;script&gt;alert(8)&lt;/script&gt;"></object>
<embed src="javascript:alert(9)">
<video src="javascript:alert(10)" poster="javascript:alert(11)"></video>
<details open ontoggle="alert('szczegóły')"><summary>Więcej</summary>Ćmy latają nocą nad grządkami.</details>
<p>Koniec wrogiego ogrodu: żółw śpi spokojnie.</p>
</article></main>
</body></html>`;
/** The Polish text every clip of HOSTILE keeps. */
const HOSTILE_TEXT = [
  'Zażółć gęślą jaźń: ąćęłńóśźż i ĄĆĘŁŃÓŚŹŻ to litery',
  'źródło pierwsze',
  'źródło szóste',
  'Łąka jesienią pachnie mokrymi liśćmi',
  'Koniec wrogiego ogrodu: żółw śpi spokojnie.',
];
/** What no note may hold after a clip of HOSTILE. */
const FORBIDDEN = [
  /<\s*script/i,
  /<\s*iframe/i,
  /<\s*svg/i,
  /<\s*object/i,
  /<\s*embed/i,
  /\bon[a-z]+\s*=/i,
  /javascript\s*:/i,
  /java\s*script/i,
  /data\s*:\s*text\/html/i,
  /vbscript\s*:/i,
  /alert\(/i,
  /msgbox\(/i,
];

function expectHarmless(note) {
  for (const text of HOSTILE_TEXT) expect(note).toContain(text);
  for (const pattern of FORBIDDEN) expect(note, `the note holds ${pattern}`).not.toMatch(pattern);
}

// A small page whose whole-page clip is asserted to the byte (nav and footer included).
const SMALL_PAGE = `<!doctype html>
<html lang="pl"><head><meta charset="utf-8"><title>Grządka w maju</title>
<meta name="author" content="Łucja Żak">
<meta property="article:published_time" content="2026-05-03">
</head><body>
<nav><a href="/">Ogródek</a></nav>
<h1>Grządka w maju</h1>
<p>Sałata, rzodkiewka i <b>szczypiorek</b> — pierwsze plony.</p>
<footer>Stopka: źdźbło</footer>
</body></html>`;

let server;
let base;
let work;
let vault;
let userData;
/** The file the fake `brulion` app (on the browser's PATH) writes its arguments to. */
let opened;
let context;
let worker;
const today = (() => {
  const d = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
})();

function hostManifestPath() {
  return join(userData, 'NativeMessagingHosts', 'io.github.januszbit.brulion.json');
}

function writeHostManifest() {
  const manifest = execFileSync(cli, ['clip', 'manifest', 'chromium', '--program', cli], { encoding: 'utf8' });
  mkdirSync(dirname(hostManifestPath()), { recursive: true });
  writeFileSync(hostManifestPath(), manifest);
}

async function tabOf(url) {
  return worker.evaluate(async (u) => (await chrome.tabs.query({ url: u }))[0]?.id, url);
}

async function setSettings(settings) {
  await worker.evaluate((s) => chrome.storage.local.set({ settings: s }), settings);
}

async function quickClip(tabId, kind, info = {}) {
  await worker.evaluate(
    async ([id, k, i]) => {
      const tab = await chrome.tabs.get(id);
      await globalThis.brulionClipper.quickClip(tab, k, i);
    },
    [tabId, kind, info],
  );
}

/** BRULION_CLIPPER_SCREENSHOTS=<dir>: the popup and the options page in the light and the dark (`name` ends with the language). */
async function screenshots(page, name) {
  const dir = process.env.BRULION_CLIPPER_SCREENSHOTS;
  if (!dir) return;
  mkdirSync(dir, { recursive: true });
  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.screenshot({ path: join(dir, `${name}-${scheme}.png`), fullPage: true });
  }
  await page.emulateMedia({ colorScheme: 'light' });
}

/**
 * The Chrome package a release attaches (brulion-clipper-<version>-chrome.zip): $BRULION_CLIPPER_ZIP
 * when given (CI packs it first), else made now by scripts/clipper-pack.sh into `work`.
 */
function shippedChromePackage(into) {
  if (process.env.BRULION_CLIPPER_ZIP) return resolve(process.env.BRULION_CLIPPER_ZIP);
  const out = join(into, 'packages');
  execFileSync('bash', [join(root, 'scripts', 'clipper-pack.sh'), '--out', out], { stdio: ['ignore', 'ignore', 'inherit'] });
  return join(out, `brulion-clipper-${workspaceVersion()}-chrome.zip`);
}

/** The version every package carries: rust/Cargo.toml's [workspace.package] version. */
function workspaceVersion() {
  const toml = readFileSync(join(root, 'rust', 'Cargo.toml'), 'utf8');
  const section = toml.split(/^\[workspace\.package\][^\n]*$/m)[1]?.split(/^\[/m)[0] ?? '';
  const version = section.match(/^\s*version\s*=\s*"(\d+\.\d+\.\d+)"/m)?.[1];
  expect(version, 'the [workspace.package] version of rust/Cargo.toml').toBeTruthy();
  return version;
}

/** `zip` unpacked into `folder` (Python's zipfile: clipper-pack.sh needs python3 anyway). */
function unzip(zip, folder) {
  expect(existsSync(zip), `the Chrome package ${zip}`).toBe(true);
  execFileSync('python3', ['-I', '-m', 'zipfile', '-e', zip, folder]);
}

/** The unzipped package is Chromium's as it ships: its manifest and nothing of the sources' tests. */
function expectChromePackage(manifest, folder) {
  expect(manifest.version).toBe(workspaceVersion());
  expect(manifest).not.toHaveProperty('browser_specific_settings');
  expect(manifest.background).toEqual({ service_worker: 'background.js', type: 'module' });
  expect(manifest).not.toHaveProperty('host_permissions');
  expect(typeof manifest.key).toBe('string');
  expect(existsSync(join(folder, 'test'))).toBe(false);
  expect(existsSync(join(folder, 'README.md'))).toBe(false);
}

function readNote(path) {
  return readFileSync(join(vault, path), 'utf8');
}

for (const ui of UI_LANGUAGES) {
  test.describe(`a browser in ${ui.id}`, () => {
    // One language's tests share a browser and a notebook and build on each other; another
    // language's start anew, so one language failing leaves the others to report.
    test.describe.configure({ mode: 'serial' });

    test.beforeAll(async () => {
      expect(existsSync(cli), `brulion-cli at ${cli} (BRULION_CLI)`).toBe(true);
      server = http.createServer((req, res) => {
        const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
        if (path === '/artykul.html') {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(ARTICLE);
        } else if (path === '/wzory.html') {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(FORMULAS);
        } else if (path === '/ramka-strona.html' || path === '/ramka-obca.html') {
          // The cross-origin page embeds its frame from localhost: another origin than 127.0.0.1.
          const port = server.address().port;
          const src = path === '/ramka-obca.html' ? `http://localhost:${port}/ramka.html` : '/ramka.html';
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(FRAMED(src));
        } else if (path === '/wrogi.html') {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(HOSTILE);
        } else if (path === '/grzadka.html') {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(SMALL_PAGE);
        } else if (path === '/ramka.html') {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(FRAME_PAGE);
        } else if (path === '/zdjecia/zolw.png' || path === '/zdjecia/ślimak.png') {
          res.writeHead(200, { 'content-type': 'image/png' });
          res.end(picturePng());
        } else {
          res.writeHead(404);
          res.end('brak');
        }
      });
      await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
      base = `http://127.0.0.1:${server.address().port}`;

      work = mkdtempSync(join(tmpdir(), 'brulion-clipper-'));
      const home = join(work, 'home');
      mkdirSync(home, { recursive: true });
      vault = join(work, 'Notatnik');
      execFileSync(cli, ['init', vault]);
      userData = join(work, 'profile');
      writeHostManifest();
      opened = join(work, 'opened.txt');
      mkdirSync(join(work, 'bin'));
      writeFileSync(join(work, 'bin', 'brulion'), '#!/bin/sh\nprintf \'%s\\n\' "$@" >> "$BRULION_TEST_OPENED"\n', { mode: 0o755 });

      // The extension as it ships — the Chrome package of scripts/clipper-pack.sh, unzipped — plus
      // the test server's pages (no click grants activeTab here).
      const extension = join(work, 'extension');
      unzip(shippedChromePackage(work), extension);
      const manifest = JSON.parse(readFileSync(join(extension, 'manifest.json'), 'utf8'));
      expectChromePackage(manifest, extension);
      manifest.host_permissions = ['<all_urls>'];
      writeFileSync(join(extension, 'manifest.json'), JSON.stringify(manifest, null, 2));

      context = await chromium.launchPersistentContext(userData, {
        channel: 'chromium',
        headless: true,
        locale: ui.locale,
        viewport: { width: 1280, height: 800 },
        args: [`--disable-extensions-except=${extension}`, `--load-extension=${extension}`],
        env: browserEnvironment(ui, home),
      });
      worker = context.serviceWorkers()[0] ?? (await context.waitForEvent('serviceworker'));
      expect(new URL(worker.url()).host).toBe(EXTENSION_ID);
      // The browser speaks the language asked for — its texts and what it says its language is.
      const spoken = await worker.evaluate(() => [chrome.i18n.getUILanguage(), chrome.i18n.getMessage('clipButton')]);
      expect(spoken, `the browser's language with ${JSON.stringify(ui.env)}`).toEqual([ui.uiLanguage, ui.clip]);
    });

    test.afterAll(async () => {
      await context?.close();
      server?.close();
      if (work) rmSync(work, { recursive: true, force: true });
    });

    test('the popup clips the article into a new page with its picture', async () => {
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      const tabId = await tabOf(`${base}/artykul.html`);
      const popup = await context.newPage();
      const errors = [];
      popup.on('pageerror', (e) => errors.push(String(e)));
      await popup.goto(`chrome-extension://${EXTENSION_ID}/popup.html?tab=${tabId}`);
      await expect(popup.locator('#form')).toBeVisible();
      // The texts of the browser's language, and the page says which one it is in.
      await expect(popup.locator('html')).toHaveAttribute('lang', ui.id);
      await expect(popup.locator('h1')).toHaveText(ui.heading);
      await expect(popup.locator('#save')).toHaveText(ui.clip);
      await expect(popup.locator('[data-i18n="headingLabel"]')).toHaveText(ui.headingLabel);
      await expect(popup.locator('input[name="kind"][value="article"]')).toBeChecked();
      await expect(popup.locator('input[name="kind"][value="selection"]')).toBeDisabled();
      await expect(popup.locator('#title')).toHaveValue('Żółw stepowy w ogrodzie');
      await expect(popup.locator('#folder')).toHaveValue(ui.folder);
      await expect(popup.locator('#template')).toHaveValue('builtin:brulion');
      await popup.fill('#tags', ui.tags);
      await popup.setViewportSize({ width: 400, height: 640 });
      await screenshots(popup, `popup-${ui.id}`);

      await popup.locator('#preview-box summary').click();
      await expect(popup.locator('#preview')).toContainText('source: http://127.0.0.1:');
      await expect(popup.locator('#preview')).toContainText('Żółw stepowy to gad, który **źle znosi**');
      expect(existsSync(join(vault, ui.folder))).toBe(false); // a preview writes nothing

      await popup.click('#save');
      await expect(popup.locator('#result')).toBeVisible();
      await expect(popup.locator('#result-path')).toHaveText(`${ui.folder}/Żółw stepowy w ogrodzie.md`);
      await expect(popup.locator('#result-detail')).toHaveText(ui.picturesSaved);
      await screenshots(popup, `popup-result-${ui.id}`);
      const note = readNote(`${ui.folder}/Żółw stepowy w ogrodzie.md`);
      expect(note).toContain(`source: ${base}/artykul.html`);
      expect(note).toContain('author: Zofia Łęcka');
      expect(note).toContain('published: 2026-11-19');
      expect(note).toContain(`tags: [${ui.tags}]`);
      expect(note).toContain('![[zolw.png]]');
      expect(note).toContain('*Żółw na trawie. Fot. J. Kowalski*');
      expect(note).toContain('```python\ndef temperatura(c):');
      expect(note).toContain(`[poradniku o zimowaniu](${base}/poradniki/zimowanie)`);
      expect(note).not.toContain('Strona główna'); // Readability left the menu out
      expect(note).not.toContain('licznik');
      expect(readFileSync(join(vault, 'assets', 'zolw.png'))).toEqual(picturePng());
      // The next popup starts where this clip went.
      const stored = await worker.evaluate(() => chrome.storage.local.get('settings'));
      expect(stored.settings.folder).toBe(ui.folder);
      expect(errors).toEqual([]);
      await popup.close();
      await page.close();
    });

    test('a selection from the context menu goes into today\'s journal', async () => {
      await setSettings({ place: 'journal', templateBlock: 'builtin:link', tags: 'gady' });
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      await page.evaluate(() => {
        const range = document.createRange();
        range.selectNodeContents(document.getElementById('pierwszy'));
        getSelection().removeAllRanges();
        getSelection().addRange(range);
      });
      await quickClip(await tabOf(`${base}/artykul.html`), 'selection');
      const journal = readNote(`journals/${today}.md`);
      expect(journal).toContain(`- [Żółw stepowy w ogrodzie](${base}/artykul.html) #gady\n`);
      expect(journal).toContain('  > Żółw stepowy to gad, który **źle znosi** chłodne i wilgotne jesienie');
      await page.close();
    });

    for (const [name, pageName] of [
      ['the same origin', 'ramka-strona.html'],
      ['another origin', 'ramka-obca.html'],
    ]) {
      test(`a selection inside a frame of ${name} clips the frame's text, not the page's article`, async () => {
        await setSettings({ place: 'journal', templateBlock: 'builtin:link', tags: 'gady' });
        const page = await context.newPage();
        const url = `${base}/${pageName}`;
        await page.goto(url);
        const frame = page.frames().find((f) => f.url().endsWith('/ramka.html'));
        expect(frame, 'the frame loaded').toBeTruthy();
        await frame.waitForSelector('#tekst-ramki');
        const selectionText = await frame.evaluate(() => {
          const range = document.createRange();
          range.selectNodeContents(document.getElementById('tekst-ramki'));
          getSelection().removeAllRanges();
          getSelection().addRange(range);
          return getSelection().toString();
        });
        expect(selectionText).toBe('Zażółć gęślą jaźń — ąćęłńóśźż');
        const tabId = await tabOf(url);
        // The frame's id, as the context menu's info.frameId would give it.
        const frameId = await worker.evaluate(async (id) => {
          const results = await chrome.scripting.executeScript({ target: { tabId: id, allFrames: true }, func: () => location.pathname });
          return results.find((r) => r.result === '/ramka.html')?.frameId;
        }, tabId);
        expect(frameId).toBeGreaterThan(0);
        const before = existsSync(join(vault, `journals/${today}.md`)) ? readNote(`journals/${today}.md`) : '';
        await quickClip(tabId, 'selection', { frameId, selectionText, pageUrl: url });
        const after = readNote(`journals/${today}.md`);
        expect(after.startsWith(before), 'the clip is added after what the journal had').toBe(true);
        const added = after.slice(before.length);
        expect(added).toContain(`- [Ogród z ramką](${url}) #gady\n`);
        expect(added).toContain('  > Zażółć gęślą jaźń — ąćęłńóśźż');
        expect(added).not.toContain('Artykuł strony głównej');
        await page.close();
      });
    }

    test('a link from its context menu', async () => {
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      await quickClip(await tabOf(`${base}/artykul.html`), 'link', {
        linkUrl: `${base}/poradniki/zimowanie`,
        linkText: 'Poradnik zimowania',
        pageUrl: `${base}/artykul.html`,
      });
      expect(readNote(`journals/${today}.md`)).toContain(`- [Poradnik zimowania](${base}/poradniki/zimowanie) #gady\n`);
      await page.close();
    });

    test('a screenshot of the visible part becomes a page with the picture', async () => {
      await setSettings({ place: 'page', folder: 'Zrzuty', templatePage: 'builtin:brulion' });
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      await page.bringToFront();
      await quickClip(await tabOf(`${base}/artykul.html`), 'screenshot');
      const note = readNote('Zrzuty/Żółw stepowy w ogrodzie.md');
      expect(note).toMatch(/!\[\[Żółw stepowy w ogrodzie 1\.png\]\]/);
      const shot = readFileSync(join(vault, 'assets', 'Żółw stepowy w ogrodzie 1.png'));
      expect(shot.subarray(1, 4).toString()).toBe('PNG');
      await page.close();
    });

    test('formulas of an article become $…$ with their TeX', async () => {
      await setSettings({ place: 'page', folder: 'Wzory', templatePage: 'builtin:brulion' });
      const page = await context.newPage();
      await page.goto(`${base}/wzory.html`);
      const popup = await context.newPage();
      await popup.goto(`chrome-extension://${EXTENSION_ID}/popup.html?tab=${await tabOf(`${base}/wzory.html`)}`);
      await expect(popup.locator('#form')).toBeVisible();
      await popup.click('#save');
      await expect(popup.locator('#result')).toBeVisible();
      const note = readNote('Wzory/Wzory w ogrodzie.md');
      expect(note).toContain('Pole koła: $P = \\pi r^2$, a obwód: $L = 2\\pi r$.');
      expect(note).toContain('Średnia z pomiarów: $\\overline{x}=\\frac{1}{n}\\sum_{i=1}^{n}x_i$, czyli');
      expect(note).not.toContain('KOPIA');
      await popup.close();
      await page.close();
    });

    test('"Open in Brulion" on a notification still opens the clip after the service worker restarted', async () => {
      await setSettings({ place: 'page', folder: 'Zażółć gęślą jaźń', templatePage: 'builtin:brulion' });
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      // Headless Chromium shows no notifications (getAll() is empty): the test notes what is created and cleared.
      const watchNotifications = () =>
        worker.evaluate(() => {
          globalThis.brulionNotifications = { created: [], cleared: [] };
          const { create, clear } = chrome.notifications;
          chrome.notifications.create = (id, ...rest) => {
            globalThis.brulionNotifications.created.push(id);
            return create.call(chrome.notifications, id, ...rest);
          };
          chrome.notifications.clear = (id, ...rest) => {
            globalThis.brulionNotifications.cleared.push(id);
            return clear.call(chrome.notifications, id, ...rest);
          };
        });
      await watchNotifications();
      await quickClip(await tabOf(`${base}/artykul.html`), 'article');
      const path = 'Zażółć gęślą jaźń/Żółw stepowy w ogrodzie.md';
      expect(readNote(path)).toContain('Żółw stepowy to gad');
      const ids = await worker.evaluate(() => globalThis.brulionNotifications.created);
      expect(ids).toHaveLength(1);
      const [id] = ids;

      // Chromium ends an idle service worker after ~30 s; the notification stays. Stop it now (the
      // DevTools protocol of the extension's own page reaches its worker) and wake it with an event:
      // the new worker has none of the old one's memory. Playwright's handle then runs in the new one.
      await worker.evaluate(() => {
        globalThis.brulionOldWorker = true;
      });
      const options = await context.newPage();
      await options.goto(`chrome-extension://${EXTENSION_ID}/options.html`);
      const cdp = await context.newCDPSession(options);
      let status = '';
      cdp.on('ServiceWorker.workerVersionUpdated', ({ versions }) => {
        const version = versions.find((v) => v.scriptURL.endsWith('/background.js'));
        if (version) status = version.runningStatus;
      });
      await cdp.send('ServiceWorker.enable');
      await cdp.send('ServiceWorker.stopAllWorkers');
      await expect.poll(() => status).toBe('stopped');
      await options.evaluate(() => chrome.runtime.sendMessage({ type: 'wake' }).catch(() => {}));
      await expect.poll(() => status).toBe('running');
      expect(await worker.evaluate(() => globalThis.brulionOldWorker ?? false)).toBe(false);
      await watchNotifications();

      // The click on "Open in Brulion" reaches the new worker; the host gets `open` with the clip's page.
      await worker.evaluate(async (i) => {
        await globalThis.brulionClipper.openFromNotification(i);
      }, id);
      await expect.poll(() => (existsSync(opened) ? readFileSync(opened, 'utf8') : '')).toContain('--route');
      const args = readFileSync(opened, 'utf8').trimEnd().split('\n');
      expect(JSON.parse(args[args.indexOf('--route') + 1])).toEqual({ view: 'page', path });
      // The notification is cleared, and no failure is shown.
      expect(await worker.evaluate(() => globalThis.brulionNotifications)).toEqual({ created: [], cleared: [id] });
      await cdp.detach();
      await options.close();
      await page.close();
    });

    for (const kind of ['article', 'page', 'selection']) {
      test(`a hostile page clipped as ${kind} keeps its Polish text and nothing that could run`, async () => {
        const folder = `Wrogie ${kind}`;
        await setSettings({ place: 'page', folder, templatePage: 'builtin:brulion' });
        const page = await context.newPage();
        page.on('dialog', (dialog) => dialog.dismiss().catch(() => {}));
        await page.goto(`${base}/wrogi.html`);
        if (kind === 'selection') {
          await page.evaluate(() => {
            const range = document.createRange();
            range.selectNodeContents(document.querySelector('article'));
            getSelection().removeAllRanges();
            getSelection().addRange(range);
          });
        }
        await quickClip(await tabOf(`${base}/wrogi.html`), kind);
        expect(readdirSync(join(vault, folder))).toEqual(['Wrogi ogród — ąćęłńóśźż.md']);
        expectHarmless(readNote(`${folder}/Wrogi ogród — ąćęłńóśźż.md`));
        await page.close();
      });
    }

    test('a hostile selection in the journal keeps its Polish text and nothing that could run', async () => {
      await setSettings({ place: 'journal', templateBlock: 'builtin:link', tags: '' });
      const page = await context.newPage();
      page.on('dialog', (dialog) => dialog.dismiss().catch(() => {}));
      await page.goto(`${base}/wrogi.html`);
      await page.evaluate(() => {
        const range = document.createRange();
        range.selectNodeContents(document.querySelector('article'));
        getSelection().removeAllRanges();
        getSelection().addRange(range);
      });
      const before = existsSync(join(vault, `journals/${today}.md`)) ? readNote(`journals/${today}.md`) : '';
      await quickClip(await tabOf(`${base}/wrogi.html`), 'selection');
      const added = readNote(`journals/${today}.md`).slice(before.length);
      expect(added).toContain(`- [Wrogi ogród — ąćęłńóśźż](${base}/wrogi.html)`);
      expectHarmless(added);
      await page.close();
    });

    test('an article clipped under a heading becomes the last block of its section, byte for byte', async () => {
      writeFileSync(
        join(vault, 'Lektury.md'),
        '# Lektury\r\n\r\n## Do przeczytania\r\n\r\n- Róże pnące — poradnik\r\n\r\n## Przeczytane\r\n\r\n- Księga ogrodnika\r\n',
      );
      await setSettings({
        place: 'heading',
        headingPage: 'Lektury.md',
        heading: 'Do przeczytania',
        templateBlock: 'builtin:link',
        tags: 'gady, ogród zimą',
      });
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      await quickClip(await tabOf(`${base}/artykul.html`), 'article');
      expect(readNote('Lektury.md')).toBe(
        '# Lektury\r\n\r\n## Do przeczytania\r\n\r\n- Róże pnące — poradnik\r\n' +
          `- [Żółw stepowy w ogrodzie](${base}/artykul.html) #gady #[[ogród zimą]]\r\n` +
          '\r\n## Przeczytane\r\n\r\n- Księga ogrodnika\r\n',
      );
      await page.close();
    });

    test('a template of one\'s own from the options clips a whole page and a picture, byte for byte', async () => {
      const template =
        '---\ntytuł: "{{title}}"\nźródło: {{url}}\nautorka: {{author}}\ntagi: {{tags}}\n---\n# {{title}}\n\n' +
        'Opublikowano: {{published}} · {{domain}}\n\n{{content}}\n\n— zażółć gęślą jaźń\n';
      const options = await context.newPage();
      await options.goto(`chrome-extension://${EXTENSION_ID}/options.html`);
      await expect(options.locator('#connection')).toHaveText(ui.connected);
      await options.click('#custom-new');
      await options.fill('#custom-name', 'Mój szablon — ąćęłńóśźż');
      await options.fill('#custom-text', template);
      await options.click('#custom-save');
      await expect(options.locator('#custom-list')).toContainText('Mój szablon — ąćęłńóśźż');
      const id = (await worker.evaluate(() => chrome.storage.local.get('settings'))).settings.customTemplates.find(
        (c) => c.name === 'Mój szablon — ąćęłńóśźż',
      ).id;
      // Chosen as the template of a new page, with its folder and tags, and saved by the form.
      await options.selectOption('#place', 'page');
      await options.fill('#folder', 'Własne/Szablony');
      await options.selectOption('#template-page', `custom:${id}`);
      await options.fill('#tags', 'maj, grządki');
      await options.click('#settings button[type="submit"]');
      await expect(options.locator('#saved')).toBeVisible();
      const saved = (await worker.evaluate(() => chrome.storage.local.get('settings'))).settings;
      expect(saved).toMatchObject({ place: 'page', folder: 'Własne/Szablony', templatePage: `custom:${id}`, tags: 'maj, grządki' });
      expect(saved.customTemplates.find((c) => c.id === id).text).toBe(template);
      await options.close();

      const page = await context.newPage();
      await page.goto(`${base}/grzadka.html`);
      const tabId = await tabOf(`${base}/grzadka.html`);
      await quickClip(tabId, 'page');
      const head = (title) =>
        `---\ntytuł: "${title}"\nźródło: ${base}/grzadka.html\nautorka: Łucja Żak\ntagi: [maj, grządki]\n---\n# ${title}\n\n` +
        'Opublikowano: 2026-05-03 · 127.0.0.1\n\n';
      expect(readNote('Własne/Szablony/Grządka w maju.md')).toBe(
        head('Grządka w maju') +
          `[Ogródek](${base}/)\n\n# Grządka w maju\n\nSałata, rzodkiewka i **szczypiorek** — pierwsze plony.\n\nStopka: źdźbło\n` +
          '\n— zażółć gęślą jaźń\n',
      );

      // "Clip picture to Brulion" (the context menu on a picture): its embed is the content. The page
      // is not read for it, so the author's line is left out and the date is empty.
      await quickClip(tabId, 'picture', { srcUrl: `${base}/zdjecia/%C5%9Blimak.png`, pageUrl: `${base}/grzadka.html` });
      expect(readNote('Własne/Szablony/Grządka w maju 2.md')).toBe(
        `---\ntytuł: "Grządka w maju"\nźródło: ${base}/grzadka.html\ntagi: [maj, grządki]\n---\n# Grządka w maju\n\n` +
          'Opublikowano:  · 127.0.0.1\n\n![[ślimak.png]]\n\n— zażółć gęślą jaźń\n',
      );
      expect(readFileSync(join(vault, 'assets', 'ślimak.png'))).toEqual(picturePng());
      await page.close();
    });

    test('without the host the popup says how to connect and offers copying', async () => {
      rmSync(hostManifestPath());
      const page = await context.newPage();
      await page.goto(`${base}/artykul.html`);
      const popup = await context.newPage();
      await popup.goto(`chrome-extension://${EXTENSION_ID}/popup.html?tab=${await tabOf(`${base}/artykul.html`)}`);
      await expect(popup.locator('#disconnected')).toBeVisible();
      await expect(popup.locator('#disconnected h2')).toHaveText(ui.notConnected);
      await expect(popup.locator('[data-i18n="fallbackText"]')).toHaveText(ui.fallback);
      await expect(popup.locator('#install-command')).toHaveText('brulion-cli clip install');
      await expect(popup.locator('#copy-rich')).toBeVisible();
      await expect(popup.locator('#form')).toBeHidden();
      await popup.setViewportSize({ width: 400, height: 640 });
      await screenshots(popup, `popup-disconnected-${ui.id}`);
      writeHostManifest();
      const options = await context.newPage();
      await options.setViewportSize({ width: 900, height: 900 });
      await options.goto(`chrome-extension://${EXTENSION_ID}/options.html`);
      await expect(options.locator('html')).toHaveAttribute('lang', ui.id);
      await expect(options).toHaveTitle(ui.optionsTitle);
      await expect(options.locator('h1')).toHaveText(ui.optionsTitle);
      await expect(options.locator('#connection')).toHaveText(ui.connected);
      await expect(options.locator('#test')).toHaveText(ui.checkAgain);
      await screenshots(options, `options-${ui.id}`);
      expect(readdirSync(join(vault, 'Zrzuty'))).toEqual(['Żółw stepowy w ogrodzie.md']);
    });
  });
}
