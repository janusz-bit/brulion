// Edits in the outliner whose notes other Markdown programs read as the app shows them (the real
// app, the notes read from the disk):
//   * Tab under a number that stands behind spaces: the child stood before its parent's text, so to
//     other programs it was no list item, only more of that text;
//   * Alt+Up on the tenth item: its number loses a digit, and its wrapped line stayed where it was;
//   * code typed into a block and left without its closing line: it took in the blocks after it,
//     and they were gone from the outline once the note was read again. The line that the app
//     writes for it belongs to the note, not to the field: typing goes on in the code;
//   * a word typed above code that stands before the block's text: the code lost its indentation.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

async function openNote(app, name) {
  await app.control.call('open', { ref: name });
  await app.waitFor({ route: { view: 'page', path: `${name}.md` } });
}

async function noteBecomes(app, name, text) {
  const read = () => app.read(`${name}.md`);
  await until(async () => (await read()) === text, 'the edit is in the file').catch(() => {});
  assert.equal(await read(), text);
}

for (const { what, name, before, block, key, afterwards } of [
  {
    what: 'Tab under a number that stands behind spaces gives a child to every program',
    name: 'Dziecko pod numerem',
    before: '  10. Żółw i gęś\n  11. Karma dla żółwia\n',
    block: 'Karma dla żółwia',
    key: 'Tab',
    afterwards: '  10. Żółw i gęś\n      1. Karma dla żółwia\n',
  },
  {
    what: 'Alt+Up on the tenth item takes its wrapped line along with its shorter number',
    name: 'Numer o cyfrę krótszy',
    before: '9. Żółw i gęś\n10. Ryba\n    w jeziorze\n',
    block: 'Ryba',
    key: 'Alt+Up',
    afterwards: '9. Ryba\n   w jeziorze\n10. Żółw i gęś\n',
  },
]) {
  test(what, async () => {
    const app = await session.app();
    await app.writeNote(`${name}.md`, before);
    await openNote(app, name);
    await app.click({ text: block });
    await app.key(key);
    await noteBecomes(app, name, afterwards);
    await app.idle();
    await app.assertNoJsErrors();
  });
}

test('code typed into a block and not closed leaves the blocks after it in the outline', async () => {
  let app = await session.app();
  const name = 'Kod bez końca';
  await app.writeNote(`${name}.md`, '- Żółw i gęś\n\t- Karma dla żółwia\n- Ryba\n');
  await openNote(app, name);
  await app.openBlock({ text: 'Żółw i gęś', exact: true });
  await app.key('End');
  await app.key('Shift+Return');
  await app.type('~~~js');
  await app.key('Shift+Return');
  await app.type('let ż = 1;');
  await app.idle();
  // Whatever has been saved so far, the field holds what was typed. (Its text is told in one line.)
  await app.blockEditor('Żółw i gęś ~~~js let ż = 1;');

  await app.openBlock({ text: 'Ryba', exact: true });
  const saved = '- Żółw i gęś\n  ~~~js\n  let ż = 1;\n  ~~~\n\t- Karma dla żółwia\n- Ryba\n';
  await noteBecomes(app, name, saved);

  app = await session.restart();
  await openNote(app, name);
  for (const text of ['Karma dla żółwia', 'Ryba']) {
    await app.openBlock({ text, exact: true }); // a block of its own, not a line of the code
    await app.key('Escape');
  }
  assert.equal(await app.read(`${name}.md`), saved, 'the note is as it was after a restart');
  await app.assertNoJsErrors();
});

test('typing goes on in the code after Tab, Shift+Tab and Alt+Up', async () => {
  const app = await session.app();
  const name = 'Kod w punkcie, który się przesuwa';
  await app.writeNote(`${name}.md`, '- Ryba\n- Żółw i gęś\n\t- Karma dla żółwia\n');
  await openNote(app, name);
  await app.openBlock({ text: 'Żółw i gęś', exact: true });
  await app.key('End');
  await app.key('Shift+Return');
  await app.type('~~~js');
  await app.key('Shift+Return');
  await app.type('let ż = 1;');
  let field = 'Żółw i gęś ~~~js let ż = 1;';
  for (const [key, typed] of [
    ['Tab', ' // ą'],
    ['Shift+Tab', ' // ę'],
    ['Alt+Up', ' // ń'],
  ]) {
    await app.key(key);
    await app.type(typed);
    field += typed;
    await app.blockEditor(field);
  }
  await app.key('Escape');
  await noteBecomes(
    app,
    name,
    '- Żółw i gęś\n  ~~~js\n  let ż = 1; // ą // ę // ń\n  ~~~\n\t- Karma dla żółwia\n- Ryba\n',
  );
  await app.assertNoJsErrors();
});

test('a word typed in a block leaves the indentation of its code as it was', async () => {
  const app = await session.app();
  const name = 'Przepis na wydanie';
  await app.writeNote(
    `${name}.md`,
    '10. Kompilacja\n  ```make\n  all: żółw\n  \tcc -o żółw a.c\n  ```\n11. Gotowe\n',
  );
  await openNote(app, name);
  await app.openBlock({ text: 'Kompilacja' }, 'Kompilacja ```make all: żółw cc -o żółw a.c ```');
  await app.key('Control+Home');
  await app.key('End');
  await app.type(' i testy');
  await app.key('Escape');
  await noteBecomes(
    app,
    name,
    '10. Kompilacja i testy\n    ```make\n    all: żółw\n    \tcc -o żółw a.c\n    ```\n11. Gotowe\n',
  );
  await app.assertNoJsErrors();
});
