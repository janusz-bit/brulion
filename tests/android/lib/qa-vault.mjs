// SPDX-License-Identifier: MIT
//
// Deterministic "kitchen-sink" QA vault generator and seeder for Brulion mobile QA.
// Populates every data type needed to unlock hidden/data-dependent mobile views and dialogs:
//   - Polish + English + German journal entries, tasks, reminders (⏰), alarms (⏰!), wiki links
//   - Nested folders, long Polish headings/strings, Markdown tables, code blocks, templates
//   - A multi-view `.base` file (table, kanban board, gallery, list, calendar)
//   - A `.canvas` file with text/note nodes and labeled edges
//   - Flashcards (`#fiszki` + `::`), habits, and gym workout sets
//   - Attachments: valid 1-page PDF (`qa-sample.pdf`) and SVG diagram (`qa-diagram.svg`)
//   - A Syncthing conflict copy (`*.sync-conflict-*.md`) for ConflictResolverModal
//
// Works both offline (writing to any directory via `writeQaVaultToDir`, e.g. for `app-control.sh`
// or `adb push`) and live against a running Android/Tauri app via `seedQaVaultViaRpc`.
// Zero external dependencies (Node 22 stdlib only).

import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';

/** Minimal, spec-valid 1-page PDF-1.4 document with clean xref offsets (no external deps). */
export function buildMinimalPdfBytes(title = 'Brulion QA Sample PDF') {
  const safe = title.replace(/[()\\]/g, '');
  const stream = `BT\n/F1 18 Tf\n72 720 Td\n(${safe}) Tj\n0 -28 Td\n/F1 12 Tf\n(Mobile PDF viewer QA fixture - page 1) Tj\nET\n`;
  const objects = [
    '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n',
    '2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n',
    '3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n',
    '4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n',
    `5 0 obj\n<< /Length ${Buffer.byteLength(stream, 'utf8')} >>\nstream\n${stream}endstream\nendobj\n`,
  ];

  let body = '%PDF-1.4\n';
  const offsets = [0];
  for (const obj of objects) {
    offsets.push(Buffer.byteLength(body, 'utf8'));
    body += obj;
  }
  const xrefPos = Buffer.byteLength(body, 'utf8');
  let xref = `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (let i = 1; i < offsets.length; i += 1) {
    xref += `${String(offsets[i]).padStart(10, '0')} 00000 n \n`;
  }
  const trailer = `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xrefPos}\n%%EOF\n`;
  return Buffer.from(body + xref + trailer, 'utf8');
}

/** Minimal valid SVG attachment for AttachmentsView and MediaFullscreen QA. */
export function buildSampleSvgBytes() {
  return Buffer.from(
    [
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180" width="320" height="180">',
      '  <rect width="320" height="180" rx="16" fill="#181920"/>',
      '  <rect x="20" y="24" width="120" height="64" rx="10" fill="#2b2e3d" stroke="#f07167" stroke-width="2"/>',
      '  <rect x="180" y="92" width="120" height="64" rx="10" fill="#2b2e3d" stroke="#7dd3fc" stroke-width="2"/>',
      '  <line x1="140" y1="56" x2="180" y2="124" stroke="#e5e7eb" stroke-width="2"/>',
      '  <text x="80" y="61" fill="#f8fafc" font-family="sans-serif" font-size="14" text-anchor="middle">Brulion QA</text>',
      '  <text x="240" y="129" fill="#f8fafc" font-family="sans-serif" font-size="13" text-anchor="middle">Zażółć ąćęł</text>',
      '</svg>',
      '',
    ].join('\n'),
    'utf8',
  );
}

function pad2(n) {
  return String(n).padStart(2, '0');
}

function formatDate(d) {
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
}

function formatDateTime(d) {
  return `${formatDate(d)} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

/**
 * Builds the deterministic kitchen-sink QA vault specification.
 *
 * @param {Date} [now]  reference timestamp (defaults to `new Date()`)
 */
export function buildQaVaultSpec(now = new Date()) {
  const today = formatDate(now);
  const tomorrow = formatDate(new Date(now.getTime() + 24 * 60 * 60_000));
  const futureReminder = formatDateTime(new Date(now.getTime() + 3 * 60 * 60_000));
  const futureAlarm = formatDateTime(new Date(now.getTime() + 5 * 60 * 60_000));

  const pdfBytes = buildMinimalPdfBytes('Brulion QA PDF Fixture');
  const svgBytes = buildSampleSvgBytes();

  const baseYaml = [
    'filters:',
    '  and:',
    '    - file.hasTag("qa-baza")',
    'views:',
    '  - type: table',
    '    name: Tabela QA',
    '    order:',
    '      - file.name',
    '      - note.status',
    '      - note.priority',
    '  - type: kanban',
    '    name: Tablica QA',
    '    groupBy: status',
    '    groupOrder:',
    '      - Do zrobienia',
    '      - W trakcie',
    '      - Gotowe',
    '    order:',
    '      - file.name',
    '      - note.status',
    '  - type: gallery',
    '    name: Galeria QA',
    '    order:',
    '      - file.name',
    '      - note.status',
    '  - type: list',
    '    name: Lista QA',
    '    order:',
    '      - file.name',
    '      - note.priority',
    '  - type: calendar',
    '    name: Kalendarz QA',
    '    dateProperty: due',
    '',
  ].join('\n');

  const canvas = {
    id: 'QA-Mapa',
    title: 'QA Mapa myśli',
    nodes: [
      {
        id: 'qa-node-1',
        kind: 'text',
        x: 40,
        y: 40,
        width: 240,
        height: 110,
        text: '# Brulion Mobile QA\nZażółć gęślą jaźń — węzeł startowy',
      },
      {
        id: 'qa-node-2',
        kind: 'text',
        x: 340,
        y: 120,
        width: 240,
        height: 110,
        text: 'Sprawdź układ na telefonie (pion, poziom, wąski ekran 360px)',
      },
    ],
    edges: [
      {
        id: 'qa-edge-1',
        fromNode: 'qa-node-1',
        toNode: 'qa-node-2',
        fromSide: 'right',
        toSide: 'left',
        label: 'łączy',
      },
    ],
  };

  const pages = [
    {
      relPath: 'Projekty/Brulion QA Przegląd.md',
      title: 'Brulion QA Przegląd',
      tags: ['qa-baza', 'projekt/mobilny'],
      properties: { status: 'W trakcie', priority: 'high', due: tomorrow },
      content: [
        '---',
        'tags:',
        '  - qa-baza',
        '  - projekt/mobilny',
        'status: W trakcie',
        'priority: high',
        `due: ${tomorrow}`,
        '---',
        '# Brulion QA Przegląd — zażółć gęślą jaźń',
        '',
        '- Zwykły blok QA do menu kontekstowego i slash (ąćęłńóśźż)',
        '- Powiązana notatka: [[Długa strona z polskimi znakami]] oraz [[Fiszki QA]]',
        '- Załączniki: ![[assets/qa-diagram.svg]] oraz [[assets/qa-sample.pdf|qa-sample.pdf]]',
        '- Obliczenie inline: `= 12 * 3 + 6`',
        '- Długi bezspacyjny token testujący zawijanie: `https://example.invalid/brulion/bardzo-dlugi-segment-adresu-url-do-testu-overflow-na-telefonie-1234567890`',
        '',
        '| Kolumna | Wartość | Stan |',
        '|---|---|---|',
        '| Diakrytyki | ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ | OK |',
        '| Deutsch | ÄÖÜß Übung | OK |',
        '',
        '> [!NOTE] Test callout',
        '> Blok ostrzegawczy sprawdzający kontrast w trybie jasnym i ciemnym.',
        '',
        '```rust',
        'fn pozdrowienie() -> &\'static str { "Cześć, Brulion!" }',
        '```',
        '',
      ].join('\n'),
    },
    {
      relPath: 'Notatki/Długa strona z polskimi znakami.md',
      title: 'Długa strona z polskimi znakami',
      tags: ['qa-baza', 'notatki/test'],
      properties: { status: 'Do zrobienia', priority: 'medium', due: today },
      content: [
        '---',
        'tags:',
        '  - qa-baza',
        '  - notatki/test',
        'status: Do zrobienia',
        'priority: medium',
        `due: ${today}`,
        '---',
        '# Długa strona z polskimi znakami (ąćęłńóśźż)',
        '',
        '- Link zwrotny do [[Brulion QA Przegląd]]',
        `- [ ] Zweryfikować wszystkie 20 sekcji Ustawień #projekt/mobilny 📅 ${tomorrow}`,
        `- [ ] Sprawdzić przypomnienie ⏰ ${futureReminder}`,
        '- [x] Zainicjalizować bazowy notes testowy',
        '',
      ].join('\n'),
    },
    {
      relPath: 'Fiszki QA.md',
      title: 'Fiszki QA',
      tags: ['fiszki', 'qa-baza'],
      properties: { status: 'Gotowe', priority: 'low', due: today },
      content: [
        '---',
        'tags:',
        '  - fiszki',
        '  - qa-baza',
        'status: Gotowe',
        'priority: low',
        `due: ${today}`,
        '---',
        '# Fiszki QA #fiszki',
        '',
        'Stolica Polski :: Warszawa',
        'Skrót do szybkiego przełącznika w Brulionie :: Ctrl+K / Quick Switcher',
        'Ile sekcji Ustawień ma Brulion na Androidzie? :: 20 sekcji (w tym sekcja Android)',
        '',
      ].join('\n'),
    },
    {
      relPath: 'templates/Spotkanie QA.md',
      title: 'Spotkanie QA',
      folderId: 'templates',
      tags: ['szablon'],
      properties: {},
      content: [
        '---',
        'tags:',
        '  - szablon',
        '---',
        '# Spotkanie — {{date}}',
        '',
        '- Cel spotkania:',
        '- [ ] Podsumować ustalenia',
        '',
      ].join('\n'),
    },
  ];

  const conflictFile = {
    relPath: 'Projekty/Brulion QA Przegląd.sync-conflict-20261218-120000-QADEV01.md',
    content: [
      '# Brulion QA Przegląd (kopia konfliktu Syncthing)',
      '',
      '- Wersja z drugiego urządzenia: źdźbło i ćma nad Wisłą',
      '',
    ].join('\n'),
  };

  const journalBlocks = [
    `- Dzień QA (${today}): zażółć gęślą jaźń — [[Brulion QA Przegląd]] #qa-baza`,
    `- [ ] Przejrzeć raport pokrycia mobilnego 📅 ${today} ⏰ ${futureReminder}`,
    `- [ ] Alarm kontrolny QA 📅 ${tomorrow} ⏰! ${futureAlarm}`,
  ];

  const tasks = [
    { text: 'Przetestować widok Zadań i filtr priorytetów #qa-baza', due: today, priority: 'high' },
    { text: 'Przetestować Kalendarz na telefonie #projekt/mobilny', due: tomorrow, priority: 'medium' },
  ];

  const habits = [
    { name: 'Czytanie 20 min', scheduleKind: 'daily', kind: 'boolean' },
    { name: 'Woda', scheduleKind: 'daily', kind: 'numeric', targetValue: 2, unit: 'L' },
  ];

  const gymSets = [
    { exercise: 'Back Squat', weight: 80, reps: 5, date: today, workoutTitle: 'Trening QA' },
  ];

  const attachments = [
    { filename: 'qa-sample.pdf', bytes: pdfBytes, mime: 'application/pdf' },
    { filename: 'qa-diagram.svg', bytes: svgBytes, mime: 'image/svg+xml' },
  ];

  return {
    today,
    tomorrow,
    futureReminder,
    futureAlarm,
    pages,
    conflictFile,
    journalBlocks,
    tasks,
    habits,
    gymSets,
    base: { path: 'QA-Tablica.base', yaml: baseYaml },
    canvas,
    attachments,
  };
}

/**
 * Writes the kitchen-sink QA vault directly to a local filesystem directory
 * (ready for `scripts/app-control.sh` or `adb push` onto a device/emulator).
 */
export async function writeQaVaultToDir(targetDir, spec = buildQaVaultSpec()) {
  const written = [];

  async function put(relPath, content) {
    const abs = path.join(targetDir, relPath);
    await mkdir(path.dirname(abs), { recursive: true });
    await writeFile(abs, content);
    written.push(relPath);
  }

  // Journal file for today (`journals/YYYY-MM-DD.md`).
  await put(`journals/${spec.today}.md`, `${spec.journalBlocks.join('\n')}\n`);

  for (const page of spec.pages) {
    await put(page.relPath, page.content);
  }

  await put(spec.conflictFile.relPath, spec.conflictFile.content);
  await put(spec.base.path, spec.base.yaml);
  await put(
    `${spec.canvas.id}.canvas`,
    `${JSON.stringify({ nodes: spec.canvas.nodes, edges: spec.canvas.edges }, null, 2)}\n`,
  );

  for (const att of spec.attachments) {
    await put(`assets/${att.filename}`, att.bytes);
  }

  return { targetDir, files: written.sort(), spec };
}

/**
 * Seeds a running Brulion Android/Tauri instance through its own typed RPC (`app.rpc(...)`),
 * plus optional conflict file push via `adb` when available.
 *
 * Returns a summary of created IDs so the sweep runner can open seeded pages, bases, canvases,
 * and PDFs deterministically.
 */
export async function seedQaVaultViaRpc(app, { spec = buildQaVaultSpec(), adb = null } = {}) {
  const createdPages = [];
  const seeded = {
    pages: [],
    attachments: [],
    basePath: spec.base.path,
    canvasId: spec.canvas.id,
    conflictPushed: false,
    warnings: [],
  };

  // Save attachments first so their actual vault paths exist when pages reference them.
  const savedPaths = new Map();
  for (const att of spec.attachments) {
    const saved = await app.rpc('page.saveAttachment', {
      filename: att.filename,
      base64Data: att.bytes.toString('base64'),
    });
    if (saved?.path) savedPaths.set(att.filename, saved.path);
    seeded.attachments.push({ filename: att.filename, result: saved });
  }

  for (const page of spec.pages) {
    const created = await app.rpc(
      'page.create',
      page.folderId ? { title: page.title, folderId: page.folderId } : { title: page.title },
    );
    let content = page.content;
    for (const [filename, savedPath] of savedPaths.entries()) {
      content = content.replaceAll(`assets/${filename}`, savedPath);
    }
    await app.rpc('page.write', { pageId: created.id, content });
    createdPages.push({ title: page.title, id: created.id });
    seeded.pages.push({ title: page.title, id: created.id });
  }

  await app.rpc('bases.save', { path: spec.base.path, yaml: spec.base.yaml });
  await app.rpc('canvas.save', { canvas: spec.canvas });

  for (const task of spec.tasks) {
    await app.rpc('tasks.add', {
      text: task.text,
      due: task.due,
      journalDate: task.due,
      priority: task.priority,
    });
  }

  for (const habit of spec.habits) {
    try {
      await app.rpc('habits.create', habit);
    } catch (err) {
      seeded.warnings.push(`habits.create(${habit.name}): ${err.message}`);
    }
  }

  for (const set of spec.gymSets) {
    try {
      await app.rpc('gym.logSet', set);
    } catch (err) {
      seeded.warnings.push(`gym.logSet(${set.exercise}): ${err.message}`);
    }
  }

  // If adb is provided and vault lives on writable storage, drop a Syncthing conflict file too.
  if (adb) {
    try {
      const status = await app.rpc('vault.status');
      if (status?.open && status.path && status.path.startsWith('/storage/')) {
        const destDir = path.posix.join(status.path, path.posix.dirname(spec.conflictFile.relPath));
        const destFile = path.posix.join(status.path, spec.conflictFile.relPath);
        const b64 = Buffer.from(spec.conflictFile.content, 'utf8').toString('base64');
        await adb.shell(
          `mkdir -p '${destDir.replace(/'/g, `'\\''`)}' && printf '%s' '${b64}' | base64 -d > '${destFile.replace(/'/g, `'\\''`)}'`,
        );
        seeded.conflictPushed = true;
      }
    } catch (err) {
      seeded.warnings.push(`conflict file push skipped: ${err.message}`);
    }
  }

  return seeded;
}
