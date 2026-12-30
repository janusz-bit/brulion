import { afterEach, beforeEach, expect, it } from 'vitest';
import { RpcCallError } from '@/rpc/client';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';

// 2026-12-22T12:00:00Z in Europe/Warsaw (UTC+1).
const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';

const BASE_YAML = [
  'filters:',
  '  and:',
  '    - file.inFolder("Zadania")',
  'views:',
  '  - type: table',
  '    name: "Przegląd zadań"',
  '    order:',
  '      - file.name',
  '      - note.status',
  '      - note.notatka',
  '',
].join('\n');

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'Zadania/Alfa.md': [
      '---',
      'status: otwarte',
      'notatka: "Zażółć gęślą jaźń"',
      '---',
      '',
      '# Alfa',
      'Pierwsze zadanie ąćęłńóśźż.',
      '',
    ].join('\n'),
    'Zadania/Beta.md': [
      '---',
      'status: gotowe',
      'notatka: "Źrebię w łące"',
      '---',
      '',
      '# Beta',
      'Drugie zadanie.',
      '',
    ].join('\n'),
    'Przegląd.base': BASE_YAML,
  },
});

describeWithNodeWasm('Node brulion-wasm integration: Bases evaluation & CAS edits', () => {
  let harness: NodeWasmHarness | undefined;

  beforeEach(async () => {
    harness = await createNodeWasmHarness({
      language: 'pl',
      fixedClockUtcMs: FIXED_UTC_MS,
      fixedClockTz: FIXED_TZ,
      snapshot: INITIAL_SNAPSHOT,
    });
  });

  afterEach(() => {
    harness?.dispose();
    harness = undefined;
  });

  const requireHarness = (): NodeWasmHarness => {
    if (!harness) throw new Error('NodeWasmHarness not initialized');
    return harness;
  };

  it('evaluates real .base YAML with Polish diacritics and fixed clock over MemFs', async () => {
    const h = requireHarness();
    const evalRes = await h.client.call('bases.evaluate', { path: 'Przegląd.base' });
    expect(evalRes.path).toBe('Przegląd.base');
    expect(evalRes.hash).toBeTruthy();
    expect(evalRes.result.title).toBeTruthy();
    expect(evalRes.result.rows).toHaveLength(2);

    const rowTexts = evalRes.result.rows.map((r) => r.cells.map((c) => c.text).join(' | '));
    expect(rowTexts.some((row) => row.includes('Zażółć gęślą jaźń'))).toBe(true);
    expect(rowTexts.some((row) => row.includes('Źrebię w łące'))).toBe(true);

    // Real Rust `parse_base` rejects non-YAML text with an explicit error (mock.ts accepts arbitrary text).
    await expect(
      h.client.call('bases.save', {
        path: 'Błąd.base',
        yaml: 'not valid yaml at all without mapping',
      }),
    ).rejects.toThrow(RpcCallError);
    expect(h.readVaultText('Błąd.base')).toBeNull();
  });

  it('enforces onlyNew (case-insensitive / NFC-NFD) and expectedHash CAS on bases.save', async () => {
    const h = requireHarness();
    const created = await h.client.call('bases.save', {
      path: 'Zażółć.base',
      yaml: BASE_YAML,
      onlyNew: true,
    });
    expect(created.ok).toBe(true);
    expect(created.hash).toBeTruthy();

    // Case-insensitive + NFD decomposed Polish diacritic duplicate must fail with code `exists`.
    const nfdDuplicate = 'zażółć.base'.normalize('NFD');
    await expect(
      h.client.call('bases.save', {
        path: nfdDuplicate,
        yaml: BASE_YAML,
        onlyNew: true,
      }),
    ).rejects.toMatchObject({ code: 'exists' });

    // Simulate an external edit directly on MemFs, then verify stale expectedHash fails with `conflict`.
    const updatedYaml = BASE_YAML.replace('Przegląd zadań', 'Zmieniony widok');
    h.writeVaultFile('Zażółć.base', updatedYaml);
    h.reloadVault();

    await expect(
      h.client.call('bases.save', {
        path: 'Zażółć.base',
        yaml: BASE_YAML.replace('Przegląd zadań', 'Nadpisanie'),
        expectedHash: created.hash,
      }),
    ).rejects.toMatchObject({ code: 'conflict' });

    expect(h.readVaultText('Zażółć.base')).toBe(updatedYaml);
  });

  it('applies bases.saveCells batch CAS edits against real frontmatter and refuses stale/missing rows', async () => {
    const h = requireHarness();
    const res = await h.client.call('bases.saveCells', {
      cells: [
        {
          rowPageId: 'Zadania/Alfa.md',
          property: 'note.notatka',
          expectedValue: 'Zażółć gęślą jaźń',
          value: 'Zaktualizowane: ąćęłńóśźż',
        },
        {
          rowPageId: 'Zadania/Beta.md',
          property: 'note.status',
          expectedValue: 'nieaktualne',
          value: 'archiwum',
        },
        {
          rowPageId: 'Zadania/NieIstnieje.md',
          property: 'note.status',
          value: 'gotowe',
        },
      ],
    });

    expect(res.ok).toBe(false);
    expect(res.savedCount).toBe(1);
    expect(res.refusedCount).toBe(2);
    expect(res.modifiedPages).toBe(1);

    expect(res.results[0]).toMatchObject({ index: 0, ok: true });
    expect(res.results[1]).toMatchObject({ index: 1, ok: false, code: 'conflict' });
    expect(res.results[2]).toMatchObject({ index: 2, ok: false, code: 'not_found' });

    // Verify real YAML frontmatter bytes persisted in MemFs.
    const alfa = h.readVaultText('Zadania/Alfa.md') ?? '';
    expect(alfa).toContain('Zaktualizowane: ąćęłńóśźż');
    expect(alfa).toContain('Pierwsze zadanie ąćęłńóśźż.');

    const beta = h.readVaultText('Zadania/Beta.md') ?? '';
    expect(beta).toContain('status: gotowe');
    expect(beta).not.toContain('archiwum');

    // Resetting the snapshot restores pristine state with zero leftover edits.
    h.resetSnapshot(INITIAL_SNAPSHOT, { utcMs: FIXED_UTC_MS, tzIana: FIXED_TZ });
    const restoredAlfa = h.readVaultText('Zadania/Alfa.md') ?? '';
    expect(restoredAlfa).toContain('Zażółć gęślą jaźń');
    expect(restoredAlfa).not.toContain('Zaktualizowane: ąćęłńóśźż');
  });

  it('rejects invalid fixed clock inputs loudly without corrupting shell time', () => {
    const h = requireHarness();
    expect(() => h.setFixedClock(Number.NaN, FIXED_TZ)).toThrow(RangeError);
    expect(() => h.setFixedClock(null, FIXED_TZ)).toThrow(Error);
    expect(() => h.setFixedClock(FIXED_UTC_MS, 'Nieznana/Strefa')).toThrow();
  });
});
