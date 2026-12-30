// Drawings in Excalidraw's own files, in the real app: one opened from a note of the Obsidian plugin
// or from a `.excalidraw` file goes back into that file with the new stroke, and every other byte
// stays: the note around the scene, elements and settings the board does not know. An element erased,
// saved and brought back is as it was. A new drawing with "Excalidraw note" chosen is such a note, and
// opens again; so does a file of the plugin whose link has no `.md`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { useApp } from './lib/app.mjs';
import { drawStroke } from './lib/drawing.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const fixture = (name) =>
  fs.readFileSync(fileURLToPath(new URL(`../data/drawing/${name}`, import.meta.url)), 'utf8');
const NOTE = 'Szkice z łąki.md';

/** An embedded page after the first element, and settings no program knows: `indent` is a level's. */
function withUnknown(file, indent) {
  const in2 = indent.repeat(2);
  const page = [
    `${in2}{`,
    ...['"id": "strona-www"', '"type": "embeddable"', '"x": 1.50', '"y": 2e1', '"width": 300']
      .concat(['"height": 200', '"link": "https://example.org/żółw"', '"nieznane": { "Łąka": 1.0 }'])
      .map((line, i, all) => `${in2}${indent}${line}${i + 1 < all.length ? ',' : ''}`),
    `${in2}},`,
  ].join('\n');
  const changed = file
    .replace(`"elements": [\n`, () => `"elements": [\n${page}\n`)
    .replace('"appState": {', () => `"appState": {\n${in2}"mojeUstawienie": "zażółć",`);
  assert.equal(changed.length, file.length + page.length + 1 + `\n${in2}"mojeUstawienie": "zażółć",`.length);
  return changed;
}

/** What was put into `before` to make `after`, which is otherwise the same. */
function inserted(before, after) {
  let start = 0;
  while (start < before.length && before[start] === after[start]) start += 1;
  let end = 0;
  while (end < before.length - start && before.at(-1 - end) === after.at(-1 - end)) end += 1;
  assert.equal(start + end, before.length, `changed near: ${before.slice(start, start + 200)}`);
  return after.slice(start, after.length - end);
}

/** Waits for `condition`; `what` names the step in the error. */
const wait = (app, what, condition) => app.waitFor(condition, 15_000, what);

async function openFromNote(app, label, elements) {
  await app.control.call('open', { ref: NOTE.replace(/\.md$/, '') });
  await wait(app, `${label}: the note is open`, { route: { view: 'page', path: NOTE } });
  await app.idle();
  await app.click({ text: label, exact: true });
  await wait(app, `${label}: the board shows it`, { text: `${elements} elem.`, exact: true });
}

async function saveIt(app, label) {
  await app.click({ objectName: 'drawing-save-btn' });
  await wait(app, `${label}: it is saved`, { objectName: 'drawing-unsaved-badge', gone: true });
}

async function drawAndSave(app, label, elements) {
  await app.click({ objectName: 'drawing-tool-freedraw' });
  await drawStroke(app, label);
  await wait(app, `${label}: the stroke counts`, { text: `${elements} elem.`, exact: true });
  await saveIt(app, label);
  await app.click({ objectName: 'drawing-close-btn' });
  await wait(app, `${label}: the board closed`, { objectName: 'drawing-board-modal', gone: true });
}

test('a drawing opened from an Excalidraw file goes back into it, and nothing else there changes', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const plain = withUnknown(fixture('obsidian_json.excalidraw.md'), '\t').replace(
    'tags: [excalidraw]\n',
    'tags: [excalidraw]\nmoje-pole: "żółw na łące"\n',
  );
  const files = [
    { label: 'z wtyczki', file: 'Szkice/Żółw.excalidraw.md', text: plain, elements: 2 },
    {
      label: 'ze strony',
      file: 'Szkice/Łąka.excalidraw',
      text: withUnknown(fixture('excalidraw_shapes.excalidraw'), '  '),
      elements: 16,
    },
  ];
  const compressed = fixture('obsidian_mixed.excalidraw.md');
  const packed = path.join(vault, 'Szkice/Ściśnięty.excalidraw.md');
  fs.mkdirSync(path.join(vault, 'Szkice'), { recursive: true });
  for (const { file, text } of files) fs.writeFileSync(path.join(vault, file), text);
  fs.writeFileSync(packed, compressed);
  await app.writeNote(
    NOTE,
    [
      ...files,
      { file: 'Szkice/Ściśnięty.excalidraw.md', label: 'ściśnięty' },
      // As Obsidian writes a link to such a file.
      { file: 'Szkice/Ściśnięty.excalidraw', label: 'jak w Obsidianie' },
    ]
      .map(({ file, label }) => `- [[${file}|${label}]]\n`)
      .join(''),
  );

  for (const { label, file, text, elements } of files) {
    await openFromNote(app, label, elements);
    await drawAndSave(app, label, elements + 1);
    const added = inserted(text, fs.readFileSync(path.join(vault, file), 'utf8'));
    const element = JSON.parse(`[${added.replace(/^\s*,|,\s*$/g, '')}]`);
    assert.deepEqual(element.map((e) => e.type), ['freedraw'], `${file}: ${added}`);
  }

  // Compressed, only the scene's block changes, and the drawing opens with the stroke.
  await openFromNote(app, 'ściśnięty', 5);
  await drawAndSave(app, 'ściśnięty', 6);
  const [head, tail] = [/^[^]*```compressed-json\n/, /\n```\n[^`]*$/].map((part) => part.exec(compressed)[0]);
  const saved = fs.readFileSync(packed, 'utf8');
  assert.ok(saved.startsWith(head) && saved.endsWith(tail) && saved !== compressed);
  await openFromNote(app, 'jak w Obsidianie', 6);
  await drawAndSave(app, 'jak w Obsidianie', 7);
  assert.notEqual(fs.readFileSync(packed, 'utf8'), saved);

  const there = fs.readdirSync(path.join(vault, 'Szkice')).sort();
  const names = [...files.map(({ file }) => file), 'Szkice/Ściśnięty.excalidraw.md'].map((f) => path.basename(f));
  assert.deepEqual(there, names.sort(), 'nothing beside the files');
  assert.equal(fs.existsSync(path.join(vault, 'assets/Szkice')), false, 'nothing beside the files');
});

test('an element erased, saved and brought back has all the board does not know of it', async () => {
  const app = await session.app();
  const file = path.join(await app.vault(), 'Szkice/Mur.excalidraw');
  const elements = [
    {
      id: 'strzałka',
      type: 'arrow',
      x: 10,
      y: 10,
      width: 40,
      height: 0,
      points: [[0, 0], [40, 0]],
      startBinding: { elementId: 'mur', focus: 0.25, gap: 4 },
      endArrowhead: 'triangle',
      version: 2,
    },
    {
      id: 'mur',
      type: 'rectangle',
      // (Wherever the canvas is pressed, it is on this one.)
      x: -4000,
      y: -4000,
      width: 9000,
      height: 9000,
      backgroundColor: '#ffc9c9',
      fillStyle: 'hachure',
      roughness: 2,
      boundElements: [{ id: 'strzałka', type: 'arrow' }],
      link: '[[Plan żółwia]]',
      customData: { moje: ['źdźbło', 1.5] },
      version: 3,
    },
  ];
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ type: 'excalidraw', version: 2, elements, appState: {}, files: {} }));
  await app.writeNote(NOTE, '- [[Szkice/Mur.excalidraw|mur]]\n');
  const inFile = () => JSON.parse(fs.readFileSync(file, 'utf8')).elements;

  await openFromNote(app, 'mur', 2);
  await app.click({ objectName: 'drawing-tool-select' });
  await app.click({ objectName: 'drawing-svg-canvas' });
  await app.key('Delete');
  await wait(app, 'the wall is erased', { text: '1 elem.', exact: true });
  await saveIt(app, 'erased');
  assert.deepEqual(inFile().map((e) => e.id), ['strzałka']);

  await app.click({ objectName: 'drawing-undo-btn' });
  await wait(app, 'the wall is back', { text: '2 elem.', exact: true });
  await saveIt(app, 'brought back');
  const [arrow, wall] = inFile();
  assert.deepEqual(arrow, elements[0]);
  // (Only how often and when it changed.)
  assert.ok(wall.version > 3 && wall.updated > 0, JSON.stringify(wall));
  for (const key of ['version', 'versionNonce', 'updated', 'isDeleted']) delete wall[key];
  const { version, ...was } = elements[1];
  assert.deepEqual({ ...wall, ...was }, wall, `${version}: ${JSON.stringify(wall)}`);
});

test('a new drawing with "Excalidraw note" chosen is a note of the plugin, and opens again', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const wanted = 'assets/Nowy żółw.svg';
  const made = 'assets/Nowy żółw.excalidraw.md';
  const note = `- [[${wanted}|nowy żółw]]\n- [[${made}|jeszcze raz]]\n`;
  await app.writeNote(NOTE, note);
  await openFromNote(app, 'nowy żółw', 0);
  await app.click({ objectName: 'drawing-format-excalidraw' });
  await drawAndSave(app, 'nowy żółw', 1);

  const text = fs.readFileSync(path.join(vault, made), 'utf8');
  assert.match(
    text,
    /^---\n\nexcalidraw-plugin: parsed\n[^]*\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```compressed-json\n[A-Za-z0-9+/=\n]+\n```\n%%$/,
  );
  assert.equal(fs.existsSync(path.join(vault, wanted)), false);
  // A note shows such an embed as the plugin's text: it goes in only when that is ticked, and then
  // with the folder typed, where the drawing got a name by the clock.
  const noteNow = () => fs.readFileSync(path.join(vault, NOTE), 'utf8');
  assert.equal(noteNow(), note);
  await openFromNote(app, 'jeszcze raz', 1);
  await app.click({ objectName: 'drawing-close-btn' });

  await openFromNote(app, 'nowy żółw', 0);
  await app.click({ objectName: 'drawing-format-excalidraw' });
  await app.click({ objectName: 'drawing-insert-checkbox' });
  await app.click({ objectName: 'drawing-filename-input' });
  await app.key('Ctrl+A');
  await app.type('Szkice/');
  await drawAndSave(app, 'w folderze', 1);
  const embed = /!\[\[(Szkice\/drawing-\d{14}\.excalidraw\.md)\]\]/.exec(noteNow());
  assert.ok(embed, noteNow());
  assert.match(fs.readFileSync(path.join(vault, embed[1]), 'utf8'), /^excalidraw-plugin: parsed$/m);
});
