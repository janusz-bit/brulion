// Clicking a wiki-link (`[[Dom]]`, `[[dom]]`, `[[Żółw]]`) that points to an encrypted note
// (`.mdenc`) opens the encrypted page itself and never creates a plain `.md` sibling beside it on
// disk.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const PASSWORD = 'Źdźbło trawy';

async function fill(app, objectName, text) {
  await app.click({ objectName });
  await app.key('Ctrl+A');
  await app.key('Backspace');
  await app.type(text);
}

async function openPage(app, file) {
  await until(
    () => app.control.call('open', { ref: file }).then(() => true, () => null),
    `the app opens ${file}`,
  );
  await app.waitFor({ route: { view: 'page', path: file } });
}

async function encryptOpenPage(app, expectedEncryptedPath) {
  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.click({ objectName: 'page-encrypt-btn' });
  await app.waitFor({ objectName: 'note-encryption-modal' });
  await fill(app, 'enc-modal-password-input', PASSWORD);
  await fill(app, 'enc-modal-confirm-input', PASSWORD);
  await app.click({ objectName: 'enc-modal-submit-btn' });
  await app.waitFor({ route: { view: 'page', path: expectedEncryptedPath } });
  await app.waitFor({ objectName: 'encrypted-note-unlocked-banner' });
  await app.click({ objectName: 'page-lock-note-btn' });
  await app.waitFor({ objectName: 'encrypted-note-lock-card' });
}

test('clicking a wiki-link to an encrypted note opens it without creating a plain .md sibling', async () => {
  const app = await session.app();
  const vault = await app.vault();

  // Create two notes (ASCII + Polish diacritics) and encrypt them through the real app UI.
  await app.writeNote('Dom.md', '- Tajny kod do bramy\n');
  await openPage(app, 'Dom.md');
  await encryptOpenPage(app, 'Dom.mdenc');

  await app.writeNote('Żółw.md', '- Kryjówka żółwia błotnego\n');
  await openPage(app, 'Żółw.md');
  await encryptOpenPage(app, 'Żółw.mdenc');

  // Write an index note containing exact-case, case-folded, and Polish diacritic wiki-links.
  await app.writeNote(
    'Spis.md',
    '- Zobacz [[Dom]], sprawdź [[dom]] oraz [[Żółw]]\n',
  );
  await openPage(app, 'Spis.md');
  await app.idle();

  for (const [linkLabel, expectedEncrypted, forbiddenPlains] of [
    ['Dom', 'Dom.mdenc', ['Dom.md', 'dom.md']],
    ['dom', 'Dom.mdenc', ['Dom.md', 'dom.md']],
    ['Żółw', 'Żółw.mdenc', ['Żółw.md', 'żółw.md']],
  ]) {
    await openPage(app, 'Spis.md');
    const pageHandle = await app.handleOf('page-view');
    const [linkBtn] = await until(
      async () => {
        const hits = await app.find({
          text: linkLabel,
          exact: true,
          type: 'button',
          within: pageHandle,
        });
        return hits.length > 0 ? hits : null;
      },
      `link button "${linkLabel}" is rendered`,
    );

    await app.click({ handle: linkBtn.handle });
    await app.waitFor({ route: { view: 'page', path: expectedEncrypted } });
    await app.waitFor({ objectName: 'encrypted-note-lock-card' });
    await app.idle();

    const entries = fs.readdirSync(vault);
    assert.ok(
      entries.includes(expectedEncrypted),
      `${linkLabel}: ${expectedEncrypted} must remain on disk (${JSON.stringify(entries)})`,
    );
    for (const forbidden of forbiddenPlains) {
      assert.equal(
        fs.existsSync(path.join(vault, forbidden)),
        false,
        `${linkLabel}: plain sibling ${forbidden} must not be created (${JSON.stringify(entries)})`,
      );
    }
  }
});
