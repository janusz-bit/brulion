// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import {
  buildMinimalPdfBytes,
  buildQaVaultSpec,
  seedQaVaultViaRpc,
  writeQaVaultToDir,
} from '../lib/qa-vault.mjs';

test('buildMinimalPdfBytes emits a structurally valid PDF-1.4 document', () => {
  const buf = buildMinimalPdfBytes('Brulion QA Test');
  const text = buf.toString('utf8');
  assert.ok(text.startsWith('%PDF-1.4\n'), 'PDF header present');
  assert.ok(text.includes('xref\n0 6\n'), 'xref table lists all 5 objects + free entry');
  assert.ok(text.includes('startxref\n'), 'startxref present');
  assert.ok(text.endsWith('%%EOF\n'), 'EOF marker present');
});

test('writeQaVaultToDir writes Polish notes, base, canvas, conflict, PDF, and SVG attachments', async () => {
  const tmp = await mkdtemp(path.join(os.tmpdir(), 'brulion-qa-vault-'));
  try {
    const fixedNow = new Date('2026-12-18T10:00:00Z');
    const spec = buildQaVaultSpec(fixedNow);
    const res = await writeQaVaultToDir(tmp, spec);

    assert.ok(res.files.includes('QA-Tablica.base'));
    assert.ok(res.files.includes('QA-Mapa.canvas'));
    assert.ok(res.files.includes('attachments/qa-sample.pdf'));
    assert.ok(res.files.includes('attachments/qa-diagram.svg'));
    assert.ok(res.files.some((f) => f.includes('.sync-conflict-')));
    assert.ok(res.files.some((f) => f.startsWith('journals/')));

    const overview = await readFile(path.join(tmp, 'Projekty/Brulion QA Przegląd.md'), 'utf8');
    assert.match(overview, /zażółć gęślą jaźń/i);
    assert.match(overview, /ąćęłńóśźż/);
    assert.match(overview, /qa-sample\.pdf/);

    const canvasJson = JSON.parse(await readFile(path.join(tmp, 'QA-Mapa.canvas'), 'utf8'));
    assert.equal(canvasJson.nodes.length, 2);
    assert.equal(canvasJson.edges.length, 1);

    const pdfBytes = await readFile(path.join(tmp, 'attachments/qa-sample.pdf'));
    assert.equal(pdfBytes.subarray(0, 8).toString('utf8'), '%PDF-1.4');
  } finally {
    await rm(tmp, { recursive: true, force: true });
  }
});

test('seedQaVaultViaRpc calls Brulion typed RPCs for pages, attachments, bases, canvas, tasks, habits, and gym', async () => {
  const calls = [];
  let nextPage = 1;
  const mockApp = {
    async rpc(method, params) {
      calls.push({ method, params });
      if (method === 'page.create') {
        return { id: `page-${nextPage++}`, title: params.title };
      }
      if (method === 'page.saveAttachment') {
        return { relativePath: `attachments/${params.filename}`, markdownLink: `![[${params.filename}]]` };
      }
      if (method === 'vault.status') {
        return { open: true, path: '/storage/emulated/0/Brulion' };
      }
      return { ok: true };
    },
  };
  const shellCommands = [];
  const mockAdb = {
    async shell(cmd) {
      shellCommands.push(cmd);
      return '';
    },
  };

  const seeded = await seedQaVaultViaRpc(mockApp, {
    spec: buildQaVaultSpec(new Date('2026-12-18T10:00:00Z')),
    adb: mockAdb,
  });

  assert.equal(seeded.pages.length, 4);
  assert.equal(seeded.attachments.length, 2);
  assert.equal(seeded.basePath, 'QA-Tablica.base');
  assert.equal(seeded.canvasId, 'QA-Mapa');
  assert.equal(seeded.conflictPushed, true);
  assert.deepEqual(seeded.warnings, []);

  const methods = new Set(calls.map((c) => c.method));
  for (const expected of [
    'page.create',
    'page.write',
    'page.saveAttachment',
    'bases.save',
    'canvas.save',
    'tasks.add',
    'habits.create',
    'gym.logSet',
  ]) {
    assert.ok(methods.has(expected), `expected RPC ${expected} to be called`);
  }
  assert.equal(shellCommands.length, 1, 'pushed Syncthing conflict file via adb');
  assert.match(shellCommands[0], /\.sync-conflict-/);
});
