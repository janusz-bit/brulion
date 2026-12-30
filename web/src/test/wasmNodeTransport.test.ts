import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import {
  assertNodeWasmArtifact,
  buildMinimalSnapshot,
  createNodeWasmHarness,
  isWasmVitestRequired,
  NODE_WASM_ENV_DIR,
  NODE_WASM_REQUIRE_ENV,
  resolveNodeWasmArtifact,
} from './wasmNodeTransport';

const tempDirs: string[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), 'brulion-wasm-node-test-'));
  tempDirs.push(dir);
  return dir;
}

describe('wasmNodeTransport artifact discovery and strict-mode enforcement', () => {
  afterEach(() => {
    for (const dir of tempDirs.splice(0)) {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('parses BRULION_REQUIRE_WASM_VITEST strictly', () => {
    expect(isWasmVitestRequired({})).toBe(false);
    expect(isWasmVitestRequired({ [NODE_WASM_REQUIRE_ENV]: '' })).toBe(false);
    expect(isWasmVitestRequired({ [NODE_WASM_REQUIRE_ENV]: '0' })).toBe(false);
    expect(isWasmVitestRequired({ [NODE_WASM_REQUIRE_ENV]: 'false' })).toBe(false);
    expect(isWasmVitestRequired({ [NODE_WASM_REQUIRE_ENV]: '1' })).toBe(true);
    expect(isWasmVitestRequired({ [NODE_WASM_REQUIRE_ENV]: 'true' })).toBe(true);
    expect(isWasmVitestRequired({ [NODE_WASM_REQUIRE_ENV]: ' TRUE ' })).toBe(true);
  });

  it('reports missing artifact explicitly when override dir is empty or partial', () => {
    const emptyDir = makeTempDir();
    const emptyStatus = resolveNodeWasmArtifact({
      env: { [NODE_WASM_ENV_DIR]: emptyDir },
    });
    expect(emptyStatus.available).toBe(false);
    if (!emptyStatus.available) {
      expect(emptyStatus.searchedDirs).toEqual([emptyDir]);
      expect(emptyStatus.reason).toContain('brulion_wasm.js');
      expect(emptyStatus.reason).toContain('brulion_wasm_bg.wasm');
      expect(emptyStatus.reason).toContain('wasm:build:node');
    }

    const partialDir = makeTempDir();
    writeFileSync(join(partialDir, 'brulion_wasm.js'), 'export const x = 1;\n');
    const partialStatus = resolveNodeWasmArtifact({
      env: { [NODE_WASM_ENV_DIR]: partialDir },
    });
    expect(partialStatus.available).toBe(false);
    if (!partialStatus.available) {
      expect(partialStatus.reason).toContain('brulion_wasm_bg.wasm');
      expect(partialStatus.reason).not.toContain('missing: brulion_wasm.js');
    }
  });

  it('resolves artifact when both brulion_wasm.js and brulion_wasm_bg.wasm are non-empty', () => {
    const validDir = makeTempDir();
    writeFileSync(join(validDir, 'brulion_wasm.js'), 'export function wasm_build_id() { return "test"; }\n');
    writeFileSync(join(validDir, 'brulion_wasm_bg.wasm'), new Uint8Array([0x00, 0x61, 0x73, 0x6d]));

    const status = resolveNodeWasmArtifact({
      env: { [NODE_WASM_ENV_DIR]: validDir },
    });
    expect(status.available).toBe(true);
    if (status.available) {
      expect(status.dir).toBe(validDir);
      expect(status.jsPath).toBe(join(validDir, 'brulion_wasm.js'));
      expect(status.wasmPath).toBe(join(validDir, 'brulion_wasm_bg.wasm'));
    }
  });

  it('throws loudly from assertNodeWasmArtifact and createNodeWasmHarness when artifact is absent', async () => {
    const missingDir = makeTempDir();
    expect(() => assertNodeWasmArtifact({ artifactDir: missingDir })).toThrow(
      new RegExp(`${NODE_WASM_REQUIRE_ENV}=1 requires a compiled brulion-wasm module`),
    );
    await expect(createNodeWasmHarness({ artifactDir: missingDir })).rejects.toThrow(
      /wasm:build:node/,
    );
  });

  it('builds valid VaultSnapshot v1 JSON with Polish diacritics and binary entries', () => {
    const raw = buildMinimalSnapshot({
      vaultPath: '/brulion-web',
      files: {
        'Notatki/Zażółć.md': '# Zażółć gęślą jaźń\nąćęłńóśźż\n',
      },
      binaryFiles: {
        'assets/blob.bin': new Uint8Array([0xde, 0xad, 0xbe, 0xef]),
      },
      extraVaults: {
        '/brulion-extra': { 'Start.md': 'Dodatkowy notatnik\n' },
      },
    });
    const parsed = JSON.parse(raw) as {
      version: number;
      vaultPath: string;
      files: Record<string, { encoding: string; data: string }>;
      extraVaults: Record<string, Record<string, { encoding: string; data: string }>>;
    };
    expect(parsed.version).toBe(1);
    expect(parsed.vaultPath).toBe('/brulion-web');
    expect(parsed.files['Notatki/Zażółć.md']).toEqual({
      encoding: 'utf8',
      data: '# Zażółć gęślą jaźń\nąćęłńóśźż\n',
    });
    expect(parsed.files['assets/blob.bin']).toEqual({
      encoding: 'base64',
      data: Buffer.from([0xde, 0xad, 0xbe, 0xef]).toString('base64'),
    });
    expect(parsed.extraVaults['/brulion-extra']?.['Start.md']).toEqual({
      encoding: 'utf8',
      data: 'Dodatkowy notatnik\n',
    });
  });

  it('rejects unsafe snapshot paths', () => {
    expect(() => buildMinimalSnapshot({ files: { '../escape.md': 'bad' } })).toThrow(
      /invalid segment/,
    );
    expect(() => buildMinimalSnapshot({ files: { '/absolute.md': 'bad' } })).toThrow(
      /must not be absolute/,
    );
    expect(() => buildMinimalSnapshot({ files: { 'win\\path.md': 'bad' } })).toThrow(
      /Invalid snapshot relative path/,
    );
    expect(() => buildMinimalSnapshot({ vaultPath: 'relative/root' })).toThrow(
      /Invalid snapshot vaultPath/,
    );
  });
});
