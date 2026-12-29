// SPDX-License-Identifier: MIT
//
// Canonical deterministic `VaultSnapshot` v1 fixture builder for fast UI flow specs
// (`docs/UI-FLOW-SPEC.md` §4.2).
//
// - Single source of truth for the kitchen-sink QA vault: reuses `buildQaVaultSpec` from
//   `tests/android/lib/qa-vault.mjs`.
// - Zero external dependencies (Node 22 stdlib only) and 100% deterministic JSON output:
//   no `Date.now()` or local-timezone dependence; every file map key is sorted lexicographically.
// - Encrypted note fixtures use genuine Meld Encrypt v3.0 (PBKDF2-SHA512 220,000 rounds +
//   AES-256-GCM with canonical JSON AAD) matching `rust/crates/brulion-encryption/src/meld.rs`.

import { createCipheriv, pbkdf2Sync } from 'node:crypto';
import { buildQaVaultSpec } from '../../android/lib/qa-vault.mjs';

/** Default deterministic UTC reference timestamp (2026-12-22T12:00:00.000Z). */
export const DEFAULT_FLOW_FIXED_NOW_MS = Date.UTC(2026, 11, 22, 12, 0, 0);

/** Default virtual vault root used by `brulion-wasm` (`DEFAULT_VAULT_PATH`). */
export const DEFAULT_FLOW_VAULT_PATH = '/brulion-web';

/** Snapshot schema version matching `src-wasm/src/bridge.rs::SNAPSHOT_VERSION`. */
export const FLOW_SNAPSHOT_VERSION = 1;

/** Canonical fixture IDs documented in `docs/UI-FLOW-SPEC.md` §4.2. */
export const FLOW_FIXTURE_IDS = Object.freeze([
  'empty',
  'qa-vault-pl',
  'qa-vault-en',
  'qa-vault-de',
  'encrypted-locked',
  'encrypted-unlocked',
  'sync-conflicts',
  'long-history-habits',
  'large-vault-perf',
  'code-agent-session',
]);

const FIXTURE_ID_SET = new Set(FLOW_FIXTURE_IDS);

/** Deterministic passphrase for encrypted `.mdenc` flow fixtures (never embedded in snapshot). */
export const FLOW_ENCRYPTED_FIXTURE_PASSWORD = 'brulion-qa-sejf-ąćęł-2026';

const MELD_V3_ITERATIONS = 220_000;
const meldEnvelopeCache = new Map();

function pad2(n) {
  return String(n).padStart(2, '0');
}

function resolveFixedNow(fixedNow) {
  if (fixedNow === undefined) {
    return new Date(DEFAULT_FLOW_FIXED_NOW_MS);
  }
  if (fixedNow instanceof Date) {
    if (!Number.isFinite(fixedNow.getTime())) {
      throw new RangeError('Invalid fixedNow: Date is invalid');
    }
    return new Date(fixedNow.getTime());
  }
  if (typeof fixedNow === 'number') {
    if (!Number.isFinite(fixedNow)) {
      throw new RangeError(`Invalid fixedNow timestamp: ${String(fixedNow)}`);
    }
    return new Date(Math.trunc(fixedNow));
  }
  if (typeof fixedNow === 'string') {
    const parsed = Date.parse(fixedNow);
    if (!Number.isFinite(parsed)) {
      throw new RangeError(`Invalid fixedNow ISO string: '${fixedNow}'`);
    }
    return new Date(parsed);
  }
  throw new TypeError(`Invalid fixedNow value: expected Date, number, or ISO string`);
}

/**
 * Converts a UTC `Date` into a local-calendar `Date` whose `.getFullYear()` / `.getMonth()` /
 * `.getDate()` / `.getHours()` / `.getMinutes()` match the UTC fields regardless of host `TZ`.
 * Keeps `buildQaVaultSpec(now)` 100% deterministic across time zones.
 */
function toLocalCalendarDate(utcDate) {
  return new Date(
    utcDate.getUTCFullYear(),
    utcDate.getUTCMonth(),
    utcDate.getUTCDate(),
    utcDate.getUTCHours(),
    utcDate.getUTCMinutes(),
    utcDate.getUTCSeconds(),
  );
}

function formatUtcDate(utcDate) {
  return `${utcDate.getUTCFullYear()}-${pad2(utcDate.getUTCMonth() + 1)}-${pad2(utcDate.getUTCDate())}`;
}

function addUtcDays(utcDate, deltaDays) {
  return new Date(utcDate.getTime() + deltaDays * 24 * 60 * 60_000);
}

function utf8Entry(text) {
  return { encoding: 'utf8', data: text };
}

function base64Entry(bytes) {
  return { encoding: 'base64', data: Buffer.from(bytes).toString('base64') };
}

function sortFileMap(entries) {
  const sorted = {};
  for (const key of Object.keys(entries).sort()) {
    sorted[key] = entries[key];
  }
  return sorted;
}

function baseSettings(language = 'pl', overrides = {}) {
  return {
    language,
    dark: true,
    newLook: true,
    accent: 'coral',
    outlineStyle: 'dots',
    reduceMotion: false,
    defaultNoteMode: 'outline',
    ...overrides,
  };
}

/**
 * Builds a genuine Meld Encrypt v3.0 `.mdenc` JSON envelope matching
 * `rust/crates/brulion-encryption/src/meld.rs` byte-for-byte, using deterministic salt and IV
 * bytes so fixture output is 100% reproducible while staying genuinely decryptable by Rust WASM.
 */
function encryptMeldV3Note({ plaintext, password, hint, saltHex, ivHex }) {
  const cacheKey = `${password}\0${saltHex}\0${ivHex}\0${hint}\0${plaintext}`;
  const cached = meldEnvelopeCache.get(cacheKey);
  if (cached !== undefined) {
    return cached;
  }

  const salt = Buffer.from(saltHex, 'hex');
  const iv = Buffer.from(ivHex, 'hex');
  if (salt.length !== 16) {
    throw new RangeError('Meld v3 salt must be exactly 16 bytes');
  }
  if (iv.length !== 12) {
    throw new RangeError('Meld v3 IV must be exactly 12 bytes');
  }

  const saltB64 = salt.toString('base64');
  const ivB64 = iv.toString('base64');
  const kdf = {
    name: 'PBKDF2',
    hash: 'SHA-512',
    iterations: MELD_V3_ITERATIONS,
    salt: saltB64,
  };
  const cipher = {
    name: 'AES-GCM',
    keyLength: 256,
    iv: ivB64,
    tagLength: 128,
  };
  const aad = Buffer.from(JSON.stringify({ version: '3.0', kdf, cipher }), 'utf8');
  const key = pbkdf2Sync(Buffer.from(password, 'utf8'), salt, MELD_V3_ITERATIONS, 32, 'sha512');
  const aes = createCipheriv('aes-256-gcm', key, iv);
  aes.setAAD(aad);
  const encrypted = Buffer.concat([aes.update(Buffer.from(plaintext, 'utf8')), aes.final()]);
  const tag = aes.getAuthTag();
  const sealed = Buffer.concat([encrypted, tag]);

  const envelope = {
    version: '3.0',
    hint,
    kdf,
    cipher,
    encodedData: sealed.toString('base64'),
  };
  const serialized = `${JSON.stringify(envelope, null, 2)}\n`;
  meldEnvelopeCache.set(cacheKey, serialized);
  return serialized;
}

function buildQaVaultFiles(utcDate) {
  const spec = buildQaVaultSpec(toLocalCalendarDate(utcDate));
  const files = {};

  files[`journals/${spec.today}.md`] = utf8Entry(`${spec.journalBlocks.join('\n')}\n`);
  for (const page of spec.pages) {
    files[page.relPath] = utf8Entry(page.content);
  }
  files[spec.conflictFile.relPath] = utf8Entry(spec.conflictFile.content);
  files[spec.base.path] = utf8Entry(spec.base.yaml);
  files[`${spec.canvas.id}.canvas`] = utf8Entry(
    `${JSON.stringify({ nodes: spec.canvas.nodes, edges: spec.canvas.edges }, null, 2)}\n`,
  );

  for (const att of spec.attachments) {
    const relPath = `assets/${att.filename}`;
    if (att.mime === 'image/svg+xml') {
      files[relPath] = utf8Entry(att.bytes.toString('utf8'));
    } else {
      files[relPath] = base64Entry(att.bytes);
    }
  }

  // Canonical habit definitions matching `spec.habits` so Habits view is populated out of the box.
  files['Nawyki.md'] = utf8Entry(
    [
      '# Nawyki QA',
      '',
      '- Czytanie 20 min',
      '  habit:: codziennie',
      '- Woda',
      '  habit:: codziennie',
      '',
    ].join('\n'),
  );

  return files;
}

function buildEncryptedFixtureFiles(utcDate) {
  const today = formatUtcDate(utcDate);
  const regularMdenc = encryptMeldV3Note({
    plaintext: [
      '# Sejf żółwia (ąćęłńóśźż)',
      '',
      '- Tajna treść sejfu: zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ',
      '- [ ] Sprawdzić czyszczenie pamięci po zablokowaniu notatki #bezpieczeństwo',
      '',
    ].join('\n'),
    password: FLOW_ENCRYPTED_FIXTURE_PASSWORD,
    hint: 'hasło testowe żółwia',
    saltHex: '11223344556677889900aabbccddeeff',
    ivHex: '0102030405060708090a0b0c',
  });

  const journalMdenc = encryptMeldV3Note({
    plaintext: [
      `# Dziennik zaszyfrowany — ${today}`,
      '',
      '- Tajna treść sejfu dziennego: łódź, ćma i źrebię (ąćęłńóśźż)',
      `- [ ] Zweryfikować brak kopii jawnej dla ${today} #prywatne`,
      '',
    ].join('\n'),
    password: FLOW_ENCRYPTED_FIXTURE_PASSWORD,
    hint: 'dziennik testowy',
    saltHex: 'ffeeddccbbaa00998877665544332211',
    ivHex: '0c0b0a090807060504030201',
  });

  return {
    'Indeks.md': utf8Entry(
      [
        '# Notatki zaszyfrowane (QA)',
        '',
        '- Zwykła notatka z linkiem do zaszyfrowanej strony: [[Sejf żółwia]]',
        `- Dzisiejszy zaszyfrowany dziennik: [[${today}]]`,
        '- Zażółć gęślą jaźń — ąćęłńóśźż',
        '',
      ].join('\n'),
    ),
    'Tajne/Sejf żółwia.mdenc': utf8Entry(regularMdenc),
    [`journals/${today}.mdenc`]: utf8Entry(journalMdenc),
  };
}

function buildSyncConflictsFiles(utcDate) {
  const today = formatUtcDate(utcDate);
  const stamp = today.replaceAll('-', '');

  return {
    [`journals/${today}.md`]: utf8Entry(
      [
        `- Dzień testu konfliktów (${today}): [[Plan wdrożenia]] oraz [[Żółć i Łódź]]`,
        `- [ ] Rozwiązać dwa konflikty synchronizacji #sync 📅 ${today}`,
        '',
      ].join('\n'),
    ),
    'Projekty/Plan wdrożenia.md': utf8Entry(
      [
        '# Plan wdrożenia (wersja lokalna)',
        '',
        '- Etap 1: stabilizacja ąćęłńóśźż',
        '- Etap 2: lokalna zmiana na komputerze głównym',
        '',
      ].join('\n'),
    ),
    [`Projekty/Plan wdrożenia.sync-conflict-${stamp}-110000-DEV01.md`]: utf8Entry(
      [
        '# Plan wdrożenia (kopia Syncthing)',
        '',
        '- Etap 1: stabilizacja ąćęłńóśźż',
        '- Etap 2: zdalna zmiana z telefonu (źdźbło i ćma)',
        '',
      ].join('\n'),
    ),
    'Notatki/Żółć i Łódź.md': utf8Entry(
      [
        '# Żółć i Łódź (wersja lokalna)',
        '',
        '- Lokalna notatka o zażółceniu gęślej jaźni',
        '',
      ].join('\n'),
    ),
    [`Notatki/Żółć i Łódź.conflict-${stamp}-111500.md`]: utf8Entry(
      [
        '# Żółć i Łódź (kopia konfliktu WebDAV)',
        '',
        '- Zdalna wersja z serwera Nextcloud (ĄĆĘŁŃÓŚŹŻ)',
        '',
      ].join('\n'),
    ),
  };
}

function buildLongHistoryHabitsFiles(utcDate) {
  const totalDays = 365;
  const startDate = formatUtcDate(addUtcDays(utcDate, -(totalDays - 1)));
  const files = {
    'Nawyki.md': utf8Entry(
      [
        '# Nawyki wieloletnie (ąćęłńóśźż)',
        '',
        '- Medytacja',
        '  habit:: codziennie',
        `  start:: ${startDate}`,
        '- Bieganie #zdrowie',
        '  habit:: pn, śr, pt',
        `  start:: ${startDate}`,
        '- Czytanie 20 min',
        '  habit:: 5 razy w tygodniu',
        `  start:: ${startDate}`,
        '',
      ].join('\n'),
    ),
    'Plany/Trening A.md': utf8Entry(
      [
        '# Trening A',
        '',
        '- [[Przysiad]] 100 kg 5×5',
        '- [[Wyciskanie leżąc]] 75 kg 4×6',
        '- [[Podciąganie]] MC 3×8',
        '- [[Deska]] 3×60 s',
        '',
      ].join('\n'),
    ),
  };

  for (let offset = totalDays - 1; offset >= 0; offset -= 1) {
    const dayDate = addUtcDays(utcDate, -offset);
    const iso = formatUtcDate(dayDate);
    const idx = totalDays - 1 - offset;
    const dow = dayDate.getUTCDay(); // 0 = Sun, 1 = Mon, ...

    const lines = [`- Podsumowanie dnia ${iso} (dzień #${idx + 1}, ąćęłńóśźż)`];

    // Meditation: mostly done, occasional skip or open.
    if (idx % 17 === 0) {
      lines.push(`- [-] Medytacja #nawyk ❌ ${iso}`);
    } else if (idx % 29 === 0) {
      lines.push('- [ ] Medytacja #nawyk');
    } else {
      lines.push(`- [x] Medytacja #nawyk ✅ ${iso}`);
    }

    // Running on Mon / Wed / Fri.
    if (dow === 1 || dow === 3 || dow === 5) {
      if (idx % 19 === 0) {
        lines.push(`- [-] Bieganie #zdrowie #nawyk ❌ ${iso}`);
      } else {
        lines.push(`- [x] Bieganie #zdrowie #nawyk ✅ ${iso}`);
      }
    }

    // Reading 5x/week.
    if (dow !== 0 && dow !== 6) {
      lines.push(`- [x] Czytanie 20 min #nawyk ✅ ${iso}`);
    }

    // Gym workout on Mon / Thu with deterministic progressive overload.
    if (dow === 1 || dow === 4) {
      const progressionKg = Math.min(40, Math.floor(idx / 14) * 2.5);
      const squatWeight = String(80 + progressionKg).replace('.', ',');
      const benchWeight = String(60 + Math.floor(progressionKg * 0.75)).replace('.', ',');
      lines.push('- Trening A #trening');
      lines.push('  plan:: [[Trening A]]');
      lines.push(`  - [x] [[Przysiad]] ${squatWeight} kg 5×5 @8`);
      lines.push(`  - [x] [[Wyciskanie leżąc]] ${benchWeight} kg 4×6 @7,5`);
      lines.push('  - [x] [[Podciąganie]] MC × 10, 8, 8');
    }

    files[`journals/${iso}.md`] = utf8Entry(`${lines.join('\n')}\n`);
  }

  return files;
}

function buildLargeVaultPerfFiles(utcDate, noteCount) {
  if (!Number.isInteger(noteCount) || noteCount < 1 || noteCount > 10_000) {
    throw new RangeError(`Invalid noteCount: ${String(noteCount)} (expected integer 1..=10000)`);
  }

  const today = formatUtcDate(utcDate);
  const folders = ['Projekty', 'Wiedza', 'Archiwum', 'Notatki'];
  const topics = ['żółw', 'łódź', 'ćwiczenie', 'źródło', 'gęśl', 'świt', 'ząb', 'łąka'];
  const files = {};

  files[`journals/${today}.md`] = utf8Entry(
    [
      `- Dziennik wydajnościowy (${today}): [[Notatka-0001]] [[Notatka-${String(noteCount).padStart(4, '0')}]]`,
      `- [ ] Przetestować wyszukiwanie i graf dla ${noteCount} stron #wydajność 📅 ${today}`,
      '',
    ].join('\n'),
  );

  for (let i = 1; i <= noteCount; i += 1) {
    const id = String(i).padStart(4, '0');
    const prevId = String(i === 1 ? noteCount : i - 1).padStart(4, '0');
    const nextId = String(i === noteCount ? 1 : i + 1).padStart(4, '0');
    const hubId = String(((i - 1) % 10) + 1).padStart(4, '0');
    const folder = folders[(i - 1) % folders.length];
    const topic = topics[(i - 1) % topics.length];
    const status = i % 3 === 0 ? 'Gotowe' : i % 3 === 1 ? 'W trakcie' : 'Do zrobienia';

    const relPath = `${folder}/Notatka-${id}.md`;
    files[relPath] = utf8Entry(
      [
        '---',
        'tags:',
        `  - temat/${topic}`,
        '  - wydajność',
        `status: ${status}`,
        `order: ${i}`,
        '---',
        `# Notatka ${id} — ${topic} (ąćęłńóśźż)`,
        '',
        `- Powiązania: [[Notatka-${prevId}]] · [[Notatka-${nextId}]] · [[Notatka-${hubId}]]`,
        `- Treść syntetyczna nr ${i}: zażółć gęślą jaźń, ĄĆĘŁŃÓŚŹŻ, blok roboczy.`,
        i % 4 === 0 ? `- [ ] Zadanie kontrolne dla notatki ${id} #wydajność 📅 ${today}` : '- Zwykły akapit bez zadania',
        '',
      ].join('\n'),
    );
  }

  return files;
}

function buildCodeAgentSessionFiles(utcDate) {
  const today = formatUtcDate(utcDate);
  const thread = {
    id: 'acp-flow-thread',
    title: 'Add tablespoons to unit converter',
    project: 'pantry',
    branch: 'main',
    model: 'bench-large',
    mode: 'build',
    state: 'waiting',
    updatedAgo: '1m',
    unread: false,
    changedFilesCount: 1,
    updatedAtMs: utcDate.getTime(),
    notesAccess: true,
    acpAgentId: 'bench',
    acpSessionId: 'acp-scripted-acp-1',
    envMode: 'local',
    messages: [
      {
        id: 'acp-msg-user-1',
        role: 'user',
        text: 'Add tablespoons to pantry/units.py and verify unit tests (zażółć gęślą jaźń).',
        timestamp: `${today}T12:00:00Z`,
      },
      {
        id: 'acp-msg-asst-1',
        role: 'assistant',
        text: 'I updated `pantry/units.py` to add `tbsp` (14.79 ml). Please choose rounding precision before finalizing.',
        thinking:
          'The converter keeps its units in one table; tablespoons are missing, so I will add them and run the tests.',
        timestamp: `${today}T12:00:10Z`,
        changedFiles: ['pantry/units.py'],
        plan: [
          { id: 'plan-1', label: 'Read the unit converter', status: 'done' },
          { id: 'plan-2', label: 'Add tablespoons to the units', status: 'done' },
          { id: 'plan-3', label: 'Run the tests', status: 'waiting' },
        ],
        question: {
          id: 'uxb-q-1',
          prompt: 'Which rounding precision should convert() use for tablespoons?',
          allowCustom: true,
          options: [
            { id: '2dp', label: 'Two decimal places', description: 'Matches tsp and cup output' },
            { id: '3dp', label: 'Three decimal places', description: 'Preserves finer lab measurements' },
          ],
        },
      },
    ],
  };

  return {
    [`journals/${today}.md`]: utf8Entry(
      [
        `- Sesja agenta ACP (${today}): [[Plan konwertera]]`,
        '- [ ] Zatwierdzić zmianę dla `pantry/units.py` #agents',
        '',
      ].join('\n'),
    ),
    'Plan konwertera.md': utf8Entry(
      [
        '# Plan konwertera',
        '',
        '- Brakująca jednostka: `tbsp` (14.79 ml)',
        '- Testy w `pantry/units.py`',
        '',
      ].join('\n'),
    ),
    '.brulion/chats/acp-flow-thread.json': utf8Entry(`${JSON.stringify(thread, null, 2)}\n`),
    'pantry/units.py': utf8Entry(
      [
        'UNITS_ML = {',
        '    "ml": 1.0,',
        '    "l": 1000.0,',
        '    "tsp": 4.93,',
        '    "cup": 240.0,',
        '}',
        '',
      ].join('\n'),
    ),
  };
}

/**
 * Returns fixture metadata (e.g. encrypted note paths & test passphrases for `encrypted-*`
 * fixtures) without embedding secrets into the `VaultSnapshot` JSON itself.
 */
export function getFlowFixtureMeta(fixtureId, opts = {}) {
  if (typeof fixtureId !== 'string' || !FIXTURE_ID_SET.has(fixtureId)) {
    throw new RangeError(
      `Unknown flow fixture '${String(fixtureId)}'. Expected one of: ${FLOW_FIXTURE_IDS.join(', ')}`,
    );
  }
  const utcDate = resolveFixedNow(opts.fixedNow);
  const today = formatUtcDate(utcDate);

  if (fixtureId === 'encrypted-locked' || fixtureId === 'encrypted-unlocked') {
    return {
      fixtureId,
      unlockOnBoot: fixtureId === 'encrypted-unlocked',
      encryptedNotes: [
        {
          path: 'Tajne/Sejf żółwia.mdenc',
          password: FLOW_ENCRYPTED_FIXTURE_PASSWORD,
          hint: 'hasło testowe żółwia',
        },
        {
          path: `journals/${today}.mdenc`,
          password: FLOW_ENCRYPTED_FIXTURE_PASSWORD,
          hint: 'dziennik testowy',
        },
      ],
    };
  }

  return {
    fixtureId,
    unlockOnBoot: false,
    encryptedNotes: [],
  };
}

/**
 * Builds a deterministic `VaultSnapshot` v1 object matching `src-wasm/src/bridge.rs`.
 *
 * @param {string} fixtureId one of `FLOW_FIXTURE_IDS`
 * @param {{ fixedNow?: Date | number | string, vaultPath?: string, noteCount?: number }} [opts]
 */
export function buildFlowSnapshot(fixtureId, opts = {}) {
  if (typeof fixtureId !== 'string' || !FIXTURE_ID_SET.has(fixtureId)) {
    throw new RangeError(
      `Unknown flow fixture '${String(fixtureId)}'. Expected one of: ${FLOW_FIXTURE_IDS.join(', ')}`,
    );
  }

  const utcDate = resolveFixedNow(opts.fixedNow);
  const vaultPath = opts.vaultPath ?? DEFAULT_FLOW_VAULT_PATH;
  if (typeof vaultPath !== 'string' || !vaultPath.startsWith('/') || vaultPath.length <= 1) {
    throw new RangeError(`Invalid vaultPath: '${String(vaultPath)}'`);
  }

  let files;
  let settings;

  switch (fixtureId) {
    case 'empty':
      files = {};
      settings = baseSettings('pl');
      break;
    case 'qa-vault-pl':
      files = buildQaVaultFiles(utcDate);
      settings = baseSettings('pl');
      break;
    case 'qa-vault-en':
      files = buildQaVaultFiles(utcDate);
      settings = baseSettings('en');
      break;
    case 'qa-vault-de':
      files = buildQaVaultFiles(utcDate);
      settings = baseSettings('de');
      break;
    case 'encrypted-locked':
    case 'encrypted-unlocked':
      files = buildEncryptedFixtureFiles(utcDate);
      settings = baseSettings('pl');
      break;
    case 'sync-conflicts':
      files = buildSyncConflictsFiles(utcDate);
      settings = baseSettings('pl');
      break;
    case 'long-history-habits':
      files = buildLongHistoryHabitsFiles(utcDate);
      settings = baseSettings('pl');
      break;
    case 'large-vault-perf':
      files = buildLargeVaultPerfFiles(utcDate, opts.noteCount ?? 250);
      settings = baseSettings('pl');
      break;
    case 'code-agent-session':
      files = buildCodeAgentSessionFiles(utcDate);
      settings = baseSettings('en');
      break;
    default:
      throw new RangeError(`Unknown flow fixture '${fixtureId}'`);
  }

  return {
    version: FLOW_SNAPSHOT_VERSION,
    vaultPath,
    files: sortFileMap(files),
    settings,
  };
}

/**
 * Serializes a canonical fixture snapshot to deterministic JSON ready for
 * `WasmBridge.importSnapshot(...)`.
 */
export function buildFlowSnapshotJson(fixtureId, opts = {}) {
  return JSON.stringify(buildFlowSnapshot(fixtureId, opts));
}
