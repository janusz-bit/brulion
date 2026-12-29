// SPDX-License-Identifier: MIT
//
// Node 22 unit tests for canonical deterministic `VaultSnapshot` v1 flow fixtures
// (`tests/web/lib/flow-fixtures.mjs`).

import assert from 'node:assert/strict';
import { createDecipheriv, pbkdf2Sync } from 'node:crypto';
import test from 'node:test';

import {
  DEFAULT_FLOW_FIXED_NOW_MS,
  FLOW_FIXTURE_IDS,
  buildFlowSnapshot,
  buildFlowSnapshotJson,
  getFlowFixtureMeta,
} from '../web/lib/flow-fixtures.mjs';

const REQUIRED_FIXTURES = [
  'empty',
  'qa-vault-pl',
  'qa-vault-en',
  'qa-vault-de',
  'encrypted-locked',
  'encrypted-unlocked',
  'sync-conflicts',
  'long-history-habits',
  'large-vault-perf',
];

function assertValidSnapshotV1(snapshot, label) {
  assert.equal(typeof snapshot, 'object', `${label}: snapshot must be an object`);
  assert.notEqual(snapshot, null, `${label}: snapshot must not be null`);
  assert.equal(snapshot.version, 1, `${label}: version must be 1`);
  assert.equal(typeof snapshot.vaultPath, 'string', `${label}: vaultPath must be a string`);
  assert.ok(
    snapshot.vaultPath.startsWith('/') && snapshot.vaultPath.length > 1,
    `${label}: vaultPath must be an absolute path`,
  );
  assert.equal(typeof snapshot.files, 'object', `${label}: files must be an object`);
  assert.notEqual(snapshot.files, null, `${label}: files must not be null`);

  const filePaths = Object.keys(snapshot.files);
  const sortedPaths = [...filePaths].sort();
  assert.deepEqual(filePaths, sortedPaths, `${label}: files keys must be sorted deterministically`);

  const filePathSet = new Set(filePaths);
  for (const [relPath, entry] of Object.entries(snapshot.files)) {
    assert.ok(relPath.length > 0, `${label}: relative path must be non-empty`);
    assert.ok(!relPath.startsWith('/') && !relPath.endsWith('/'), `${label}: invalid path ${relPath}`);
    assert.ok(!relPath.includes('\\') && !relPath.includes('\0'), `${label}: unsafe chars in ${relPath}`);
    for (const segment of relPath.split('/')) {
      assert.ok(
        segment.length > 0 && segment !== '.' && segment !== '..',
        `${label}: unsafe segment in ${relPath}`,
      );
    }
    // No path may be both a file and a folder.
    let slash = relPath.indexOf('/');
    while (slash !== -1) {
      const parent = relPath.slice(0, slash);
      assert.ok(!filePathSet.has(parent), `${label}: ${parent} is both file and folder`);
      slash = relPath.indexOf('/', slash + 1);
    }

    assert.ok(
      entry && (entry.encoding === 'utf8' || entry.encoding === 'base64'),
      `${label}: entry ${relPath} must use utf8 or base64 encoding`,
    );
    assert.equal(typeof entry.data, 'string', `${label}: entry ${relPath} data must be string`);
    if (entry.encoding === 'base64') {
      assert.match(entry.data, /^[A-Za-z0-9+/]*={0,2}$/, `${label}: valid base64 for ${relPath}`);
      assert.equal(entry.data.length % 4, 0, `${label}: base64 length mod 4 for ${relPath}`);
    }
  }

  if (snapshot.settings !== undefined) {
    assert.ok(['pl', 'en', 'de'].includes(snapshot.settings.language), `${label}: valid language`);
    assert.equal(typeof snapshot.settings.dark, 'boolean', `${label}: boolean dark`);
    assert.equal(typeof snapshot.settings.newLook, 'boolean', `${label}: boolean newLook`);
  }
}

/** Verifies a Meld Encrypt v3.0 `.mdenc` JSON payload using Node's native Web/OpenSSL crypto. */
function decryptMeldV3Note(mdencJsonText, password) {
  const envelope = JSON.parse(mdencJsonText);
  assert.equal(envelope.version, '3.0');
  assert.equal(envelope.kdf.name, 'PBKDF2');
  assert.equal(envelope.kdf.hash, 'SHA-512');
  assert.ok(envelope.kdf.iterations >= 220_000 && envelope.kdf.iterations <= 2_000_000);
  assert.equal(envelope.cipher.name, 'AES-GCM');
  assert.equal(envelope.cipher.keyLength, 256);
  assert.equal(envelope.cipher.tagLength, 128);

  const salt = Buffer.from(envelope.kdf.salt, 'base64');
  const iv = Buffer.from(envelope.cipher.iv, 'base64');
  const sealed = Buffer.from(envelope.encodedData, 'base64');
  assert.equal(salt.length, 16);
  assert.equal(iv.length, 12);
  assert.ok(sealed.length >= 16);

  const aad = Buffer.from(
    JSON.stringify({
      version: '3.0',
      kdf: {
        name: 'PBKDF2',
        hash: 'SHA-512',
        iterations: envelope.kdf.iterations,
        salt: envelope.kdf.salt,
      },
      cipher: {
        name: 'AES-GCM',
        keyLength: 256,
        iv: envelope.cipher.iv,
        tagLength: 128,
      },
    }),
    'utf8',
  );

  const key = pbkdf2Sync(Buffer.from(password, 'utf8'), salt, envelope.kdf.iterations, 32, 'sha512');
  const ciphertext = sealed.subarray(0, sealed.length - 16);
  const tag = sealed.subarray(sealed.length - 16);
  const decipher = createDecipheriv('aes-256-gcm', key, iv);
  decipher.setAAD(aad);
  decipher.setAuthTag(tag);
  return Buffer.concat([decipher.update(ciphertext), decipher.final()]).toString('utf8');
}

test('FLOW_FIXTURE_IDS exposes all required canonical fixture IDs', () => {
  for (const id of REQUIRED_FIXTURES) {
    assert.ok(FLOW_FIXTURE_IDS.includes(id), `FLOW_FIXTURE_IDS must include '${id}'`);
  }
  assert.ok(Number.isSafeInteger(DEFAULT_FLOW_FIXED_NOW_MS));
});

test('every canonical fixture builds deterministically and matches VaultSnapshot v1 schema', () => {
  const fixedNow = new Date(Date.UTC(2026, 11, 22, 12, 0, 0));
  for (const fixtureId of FLOW_FIXTURE_IDS) {
    const snapA = buildFlowSnapshot(fixtureId, { fixedNow });
    const snapB = buildFlowSnapshot(fixtureId, { fixedNow: fixedNow.getTime() });
    const jsonA = buildFlowSnapshotJson(fixtureId, { fixedNow });
    const jsonB = buildFlowSnapshotJson(fixtureId, { fixedNow: fixedNow.getTime() });

    assertValidSnapshotV1(snapA, fixtureId);
    assert.deepEqual(snapA, snapB, `${fixtureId}: repeated object builds must be identical`);
    assert.equal(jsonA, jsonB, `${fixtureId}: repeated JSON builds must be byte-identical`);
    assert.deepEqual(JSON.parse(jsonA), snapA, `${fixtureId}: JSON round-trip must match object`);
  }
});

test('empty fixture has zero vault files and clean defaults', () => {
  const snap = buildFlowSnapshot('empty');
  assert.deepEqual(Object.keys(snap.files), []);
  assert.equal(snap.settings?.language, 'pl');
});

test('qa-vault-{pl,en,de} reuse buildQaVaultSpec with Polish diacritics, PDF, SVG, Base, Canvas, and language settings', () => {
  for (const lang of ['pl', 'en', 'de']) {
    const snap = buildFlowSnapshot(`qa-vault-${lang}`, {
      fixedNow: new Date(Date.UTC(2026, 11, 22, 12, 0, 0)),
    });
    assert.equal(snap.settings?.language, lang);
    assert.ok('journals/2026-12-22.md' in snap.files, `qa-vault-${lang}: today journal present`);
    assert.ok('QA-Tablica.base' in snap.files, `qa-vault-${lang}: .base file present`);
    assert.ok('QA-Mapa.canvas' in snap.files, `qa-vault-${lang}: .canvas file present`);
    assert.ok('assets/qa-sample.pdf' in snap.files, `qa-vault-${lang}: PDF attachment present`);
    assert.equal(snap.files['assets/qa-sample.pdf'].encoding, 'base64');
    assert.ok(
      Buffer.from(snap.files['assets/qa-sample.pdf'].data, 'base64')
        .toString('utf8')
        .startsWith('%PDF-1.4\n'),
    );
    assert.ok('assets/qa-diagram.svg' in snap.files, `qa-vault-${lang}: SVG attachment present`);
    const allUtf8 = Object.values(snap.files)
      .filter((e) => e.encoding === 'utf8')
      .map((e) => e.data)
      .join('\n');
    assert.ok(allUtf8.includes('ąćęłńóśźż'), `qa-vault-${lang}: must preserve Polish diacritics`);
  }
});

test('encrypted-locked and encrypted-unlocked contain real decryptable Meld Encrypt v3.0 .mdenc notes with honest metadata', () => {
  const fixedNow = new Date(Date.UTC(2026, 11, 22, 12, 0, 0));
  const locked = buildFlowSnapshot('encrypted-locked', { fixedNow });
  const unlocked = buildFlowSnapshot('encrypted-unlocked', { fixedNow });

  const lockedMeta = getFlowFixtureMeta('encrypted-locked');
  const unlockedMeta = getFlowFixtureMeta('encrypted-unlocked');
  assert.equal(lockedMeta.unlockOnBoot, false);
  assert.equal(unlockedMeta.unlockOnBoot, true);
  assert.ok(lockedMeta.encryptedNotes.length >= 2);
  assert.ok(unlockedMeta.encryptedNotes.length >= 2);

  for (const [label, snap, meta] of [
    ['encrypted-locked', locked, lockedMeta],
    ['encrypted-unlocked', unlocked, unlockedMeta],
  ]) {
    // VaultSnapshot itself never leaks plaintext secrets or unlocks keys by itself.
    const serialized = JSON.stringify(snap);
    assert.ok(!serialized.includes('Tajna treść sejfu'), `${label}: ciphertext must not leak plaintext`);

    for (const noteMeta of meta.encryptedNotes) {
      assert.ok(noteMeta.path.endsWith('.mdenc'), `${label}: expected .mdenc path`);
      const entry = snap.files[noteMeta.path];
      assert.ok(entry && entry.encoding === 'utf8', `${label}: ${noteMeta.path} must be utf8 JSON`);
      // No plaintext twin beside the .mdenc file.
      const plainTwin = noteMeta.path.replace(/\.mdenc$/, '.md');
      assert.ok(!(plainTwin in snap.files), `${label}: must not ship plaintext twin ${plainTwin}`);

      const decrypted = decryptMeldV3Note(entry.data, noteMeta.password);
      assert.ok(
        decrypted.includes('ąćęłńóśźż'),
        `${label}: decrypted ${noteMeta.path} must preserve Polish diacritics`,
      );
      assert.ok(decrypted.includes('Tajna treść sejfu'), `${label}: decrypted body matches`);
    }
  }
});

test('sync-conflicts fixture includes base notes and both .conflict- and .sync-conflict- copies', () => {
  const snap = buildFlowSnapshot('sync-conflicts');
  const paths = Object.keys(snap.files);
  assert.ok(paths.some((p) => p.includes('.sync-conflict-')), 'must include Syncthing conflict copy');
  assert.ok(paths.some((p) => p.includes('.conflict-')), 'must include Brulion conflict copy');
  const combined = Object.values(snap.files)
    .map((e) => e.data)
    .join('\n');
  assert.ok(combined.includes('ąćęłńóśźż'));
});

test('long-history-habits fixture spans multi-year daily notes with canonical habit and gym syntax', () => {
  const snap = buildFlowSnapshot('long-history-habits', {
    fixedNow: new Date(Date.UTC(2026, 11, 22, 12, 0, 0)),
  });
  const journals = Object.keys(snap.files).filter((p) => p.startsWith('journals/'));
  assert.ok(journals.length >= 180, `expected >= 180 historical daily notes, got ${journals.length}`);
  assert.ok(journals.some((p) => p.startsWith('journals/2025-')), 'must span into previous year');
  assert.ok(journals.some((p) => p.startsWith('journals/2026-')), 'must include current year');
  assert.ok('Nawyki.md' in snap.files, 'must define habits in Nawyki.md');
  assert.ok(snap.files['Nawyki.md'].data.includes('habit::'), 'must use canonical habit:: syntax');
  const anyGym = journals.some((p) => snap.files[p].data.includes('#trening'));
  assert.ok(anyGym, 'must include canonical #trening gym entries');
});

test('large-vault-perf fixture scales deterministically with Polish diacritics and wikilinks', () => {
  const snap = buildFlowSnapshot('large-vault-perf', { noteCount: 120 });
  const mdFiles = Object.keys(snap.files).filter((p) => p.endsWith('.md'));
  assert.ok(mdFiles.length >= 120, `expected >= 120 notes, got ${mdFiles.length}`);
  const sampleText = Object.values(snap.files)
    .map((e) => e.data)
    .join('\n');
  assert.ok(sampleText.includes('ąćęłńóśźż'));
  assert.ok(sampleText.includes('[['));
});

test('unknown fixture IDs and invalid fixedNow inputs throw explicit errors', () => {
  assert.throws(() => buildFlowSnapshot('nonexistent-fixture'), /Unknown flow fixture/);
  assert.throws(() => buildFlowSnapshot(''), /Unknown flow fixture/);
  assert.throws(() => getFlowFixtureMeta('nonexistent-fixture'), /Unknown flow fixture/);
  assert.throws(
    () => buildFlowSnapshot('empty', { fixedNow: Number.NaN }),
    /Invalid fixedNow/,
  );
  assert.throws(
    () => buildFlowSnapshot('empty', { fixedNow: new Date('invalid') }),
    /Invalid fixedNow/,
  );
  assert.throws(
    () => buildFlowSnapshot('large-vault-perf', { noteCount: 0 }),
    /Invalid noteCount/,
  );
});
