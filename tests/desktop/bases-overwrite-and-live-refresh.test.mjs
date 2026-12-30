// Desktop E2E regression tests for P1: Bases overwrite protection & live external refresh:
// 1. With `Książki.base` in the notebook, pressing "Nowa baza", typing "Książki", and pressing
//    Enter is refused with an honest message, keeps the typed text in the input field, and leaves
//    `Książki.base` untouched on disk.
// 2. While `Książki.base` is open, another program writes a new matching note (`Solaris.md`) to
//    disk; the open base table updates live to show `Solaris` without reopening the base.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const ORIGINAL_BASE_YAML = [
  'filters:',
  '  and:',
  '    - file.hasTag("książka")',
  'views:',
  '  - type: table',
  '    name: Książki',
  '    order:',
  '      - file.name',
  '      - note.status',
  '',
].join('\n');

const EXTERNAL_BASE_YAML = [
  'filters:',
  '  and:',
  '    - file.hasTag("książka")',
  'views:',
  '  - type: table',
  '    name: Zewnętrzna',
  '    order:',
  '      - file.name',
  '      - note.status',
  '      - note.author',
  '',
].join('\n');

test('New base refuses an existing name, YAML save refuses external change, and open base refreshes live', async () => {
  const app = await session.app();
  const vault = await app.vault();

  await app.writeNote(
    'Wiedźmin.md',
    '---\ntags: [książka]\nstatus: Do przeczytania\nauthor: Sapkowski\n---\n# Wiedźmin\n',
  );
  const baseFile = path.join(vault, 'Książki.base');
  fs.writeFileSync(baseFile, ORIGINAL_BASE_YAML);

  await until(
    () => app.control.call('open', { ref: 'Książki.base' }).then(() => true, () => false),
    'Książki.base indexed and opened',
  );
  await app.waitFor({ objectName: 'bases-view' }, 20_000);
  await app.waitFor({ text: 'Wiedźmin' }, 15_000);

  // 1. "New base" with the name of an existing base must be refused without replacing the file.
  await app.click({ objectName: 'bases-new-btn' });
  await app.waitFor({ objectName: 'bases-new-input' }, 10_000);
  await app.click({ objectName: 'bases-new-input' });
  await app.type('Książki');
  await app.key('Enter');

  await app.waitFor({ text: 'już istnieje' }, 10_000, 'refusal toast for duplicate base name');
  assert.equal(
    fs.readFileSync(baseFile, 'utf8'),
    ORIGINAL_BASE_YAML,
    'Książki.base on disk must remain byte-for-byte intact',
  );
  assert.equal(
    await app.exists({ objectName: 'bases-new-input' }),
    true,
    'new base input stays open with the typed name',
  );

  // Close the create bar before checking live refresh.
  await app.click({ objectName: 'bases-new-btn' });

  // 2. Another program writes a matching note directly to disk: open base must show it live.
  fs.writeFileSync(
    path.join(vault, 'Solaris.md'),
    '---\ntags: [książka]\nstatus: Planowana\nauthor: Lem\n---\n# Solaris\n',
  );
  await app.waitFor({ text: 'Solaris' }, 15_000, 'externally created note appears live in open base');

  // 3. YAML save over an externally modified `.base` file must refuse and keep external version.
  await app.click({ objectName: 'bases-yaml-toggle-btn' });
  await app.waitFor({ objectName: 'bases-yaml-editor' }, 10_000);
  await app.click({ objectName: 'bases-yaml-editor' });
  await app.type('# lokalna zmiana ąćęłńóśźż\n');
  fs.writeFileSync(baseFile, EXTERNAL_BASE_YAML);

  await app.click({ objectName: 'bases-yaml-save-btn' });
  await app.waitFor(
    { text: 'zmienił się poza Brulionem' },
    10_000,
    'refusal toast when YAML file changed externally',
  );
  assert.equal(
    fs.readFileSync(baseFile, 'utf8'),
    EXTERNAL_BASE_YAML,
    'externally modified Książki.base must stay intact on disk',
  );
});
