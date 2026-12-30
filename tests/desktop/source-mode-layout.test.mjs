// Settings → Editor → Source mode in the real desktop app, and the two layout faults found next
// to it (Post-UI independent live QA, round 1):
// - the setting (`editorSourceMode`) used to be saved and never read: with it on, a note opens as
//   its Markdown and each journal day shows its file's text (an edit there reaches the file); off,
//   they are blocks again;
// - Source's syntax-highlight backdrop was taller than the textarea over it (420 px against
//   320 px), drawing ~100 px of ghost text below the box the user types in: backdrop and
//   textarea are one box now, wrapped Polish lines and a long note included;
// - a block's ⋯ button sat on top of the last glyphs of a wrapped first line: the text keeps
//   clear of it now.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const PANGRAM = 'Zażółć gęślą jaźń — pójdźże, kiń, tę chmurność w głąb flaszy, ąćęłńóśźż.';
const LONG = Array.from({ length: 4 }, () => PANGRAM).join(' ');
const NOTE = [
  '# Źródło i ⋯',
  '',
  `- ${LONG}`,
  '- Krótki wiersz',
  `- ${LONG}`,
  '',
  ...Array.from({ length: 49 }, (_, i) => `Wiersz ${i + 1}: gęś żółć ąćęłńóśźż ${'abc '.repeat(i % 9)}`),
  '',
].join('\n');

async function openNote(app, name) {
  await app.writeNote(`${name}.md`, NOTE);
  await app.control.call('open', { ref: name });
  await app.waitFor({ route: { view: 'page', path: `${name}.md` } });
}

const setSourceMode = (app, value) => app.control.call('set', { key: 'editorSourceMode', value });

async function geometryOf(app, objectName) {
  const items = await app.find({ objectName });
  assert.equal(items.length, 1, `one ${objectName} is shown`);
  return items[0];
}

test('Source mode opens notes and journal days as Markdown, off brings the blocks back', async () => {
  const app = await session.app();
  await openNote(app, 'Tryb źródłowy');
  assert.equal(await app.exists({ objectName: 'source-editor' }), false, 'blocks by default');

  // On while the note is open: it follows.
  await setSourceMode(app, true);
  await app.waitFor({ objectName: 'source-editor' });
  const editor = await geometryOf(app, 'source-editor');
  assert.ok(editor.text.includes(PANGRAM), 'the Markdown as written is in the textarea');
  assert.ok(editor.text.startsWith('# Źródło i ⋯'), 'with its heading marker, which blocks do not show');

  // A note opened afterwards is Source too.
  await app.writeNote('Drugi w źródle.md', '- ąćęłńóśźż drugi\n');
  await app.control.call('open', { ref: 'Drugi w źródle' });
  await until(async () => (await geometryOf(app, 'source-editor')).text.startsWith('- ąćęłńóśźż drugi'), 'the second note is in Source');

  // The journal: each day is its file's text, and what is typed there is written to the file.
  const journalFile = await app.journalFile();
  const first = (await app.read(journalFile)).split('\n')[0];
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  const daySource = await until(async () => {
    const items = await app.find({ type: 'textbox' });
    return items.find((i) => i.objectName?.startsWith('journal-day-source-') && i.text.startsWith(first)) ?? null;
  }, 'the journal day shows its Markdown');
  assert.equal(await app.exists({ objectName: 'outliner-append-trigger' }), false, 'no blocks beside it');
  await app.click({ objectName: daySource.objectName });
  await app.key('ctrl+End');
  await app.type(' dopisane ąćęłńóśźż');
  // Leaving the field writes the day.
  await app.key('Tab');
  await until(async () => (await app.read(journalFile)).includes('dopisane ąćęłńóśźż'), 'the typed text reached the journal file');
  assert.ok((await app.read(journalFile)).startsWith(first), 'the rest of the file is as it was');

  // Off: the day is blocks again.
  await setSourceMode(app, false);
  await app.waitFor({ objectName: daySource.objectName, gone: true });
  await app.waitFor({ objectName: 'outliner-append-trigger' });
  await app.control.call('open', { ref: 'Tryb źródłowy' });
  await app.waitFor({ route: { view: 'page', path: 'Tryb źródłowy.md' } });
  assert.equal(await app.exists({ objectName: 'source-editor' }), false, 'a note is blocks again');
});

test('Source highlight is exactly the textarea\'s box, with no ghost text below it', async () => {
  const app = await session.app();
  await setSourceMode(app, false);
  await openNote(app, 'Źródło bez duchów');
  // Source by its tab, so that the box is measured whatever the setting does.
  await app.click({ text: 'Źródło', exact: true, type: 'tab' });
  await app.waitFor({ objectName: 'source-highlight' });
  const editor = await until(async () => {
    const items = await app.find({ type: 'textbox' });
    return items.find((item) => item.text.includes(PANGRAM));
  }, 'the Source textarea shows the note');
  const highlight = await geometryOf(app, 'source-highlight');
  for (const side of ['x', 'y', 'width', 'height']) {
    assert.ok(
      Math.abs(editor.geometry[side] - highlight.geometry[side]) <= 1,
      `highlight ${side} ${highlight.geometry[side]} is the textarea's ${editor.geometry[side]}`,
    );
  }
  assert.ok(
    highlight.geometry.y + highlight.geometry.height <= editor.geometry.y + editor.geometry.height + 1,
    'the highlight ends where the textarea does',
  );
  // The note (about 55 lines) is longer than its box: both scroll inside it, never past it.
  assert.ok(editor.geometry.height <= 520, `the box is the editor's own height (${editor.geometry.height})`);
  const state = await app.state();
  assert.equal(state.layoutHealth.overflow, false, 'nothing overflows the window');
});

test('a block\'s ⋯ button never covers the text of a wrapped line', async () => {
  const app = await session.app();
  await setSourceMode(app, false);
  await openNote(app, 'Przycisk bloku');
  const paragraphs = await until(async () => {
    const items = await app.find({ text: 'Zażółć gęślą jaźń', type: 'span' });
    return items.length >= 2 ? items : null;
  }, 'the wrapped blocks are drawn');
  const buttons = await app.find({ text: 'Akcje bloku', type: 'button', visibleOnly: false });
  assert.ok(buttons.length >= 2, 'every block has its ⋯ button');
  for (const text of paragraphs) {
    assert.ok(text.geometry.height > 60, `the block wraps over several lines (${text.geometry.height} px)`);
    const button = buttons.reduce((best, b) =>
      Math.abs(b.geometry.y - text.geometry.y) < Math.abs(best.geometry.y - text.geometry.y) ? b : best,
    );
    const textRight = text.geometry.x + text.geometry.width;
    // The block keeps 32 px free; the button takes 26 of them (24 px wide, 2 px from the edge). A
    // line that fills the block to its end, as the system font of macOS makes one, leaves the 6.
    assert.ok(
      button.geometry.x - textRight >= 5.5,
      `the text ends at ${textRight}, the ⋯ button starts at ${button.geometry.x}`,
    );
  }
});
