import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';
import { useAppStore } from './appStore';

const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';
const SECRET_MARKER = 'ZażółćGęśląJaźń';
const SECRET_CONTENT = `# Sejf testowy\n\nTajne hasło: ${SECRET_MARKER} ąćęłńóśźż.\n`;
const PASSWORD = 'mocne-hasło-testowe-ąćęłń';
const HINT = 'polska podpowiedź';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'Sejf.md': SECRET_CONTENT,
  },
});

/** Collects appStore state keys whose serialized JSON still contains `needle`. */
function leakingStoreKeys(needle: string): string[] {
  const state = useAppStore.getState() as unknown as Record<string, unknown>;
  const leaks: string[] = [];
  for (const [key, value] of Object.entries(state)) {
    if (key === 'client' || typeof value === 'function') continue;
    let json: string | undefined;
    try {
      json = JSON.stringify(value);
    } catch {
      continue;
    }
    if (json?.includes(needle)) {
      leaks.push(key);
    }
  }
  return leaks;
}

describeWithNodeWasm('Node brulion-wasm integration: appStore encrypted note round-trip', () => {
  let harness: NodeWasmHarness | undefined;

  beforeEach(async () => {
    harness = await createNodeWasmHarness({
      language: 'pl',
      fixedClockUtcMs: FIXED_UTC_MS,
      fixedClockTz: FIXED_TZ,
      snapshot: INITIAL_SNAPSHOT,
    });
    await useAppStore.getState().bootstrap(harness.client);
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    harness?.dispose();
    harness = undefined;
  });

  it('encrypts, locks without leaking plaintext, rejects wrong password, unlocks, and decrypts permanently over real MemFs', async () => {
    if (!harness) throw new Error('NodeWasmHarness not initialized');
    const h = harness;

    // 1. Open plaintext note via real Rust backend.
    await useAppStore.getState().navigate({ destination: 'page', pageId: 'Sejf.md' });
    expect(useAppStore.getState().activePage?.content).toContain(SECRET_MARKER);

    // 2. Encrypt note with Polish password + hint.
    const encrypted = await useAppStore.getState().encryptNote('Sejf.md', PASSWORD, HINT);
    expect(encrypted.ok).toBe(true);
    expect(encrypted.pageId.endsWith('.mdenc')).toBe(true);

    // Plaintext file must be removed from MemFs and ciphertext must not contain plaintext.
    expect(h.readVaultText('Sejf.md')).toBeNull();
    const cipherText = h.readVaultText(encrypted.pageId);
    expect(cipherText).not.toBeNull();
    expect(cipherText).not.toContain(SECRET_MARKER);

    // 3. Lock the note via appStore — every decrypted copy must be scrubbed from Zustand state.
    await useAppStore.getState().lockEncryptedNote(encrypted.pageId);
    expect(useAppStore.getState().activePage?.unlocked).toBe(false);
    expect(leakingStoreKeys(SECRET_MARKER)).toEqual([]);

    // Real Rust shell refuses writes to locked `.mdenc` note with `note_locked`.
    await expect(
      h.client.call('page.write', {
        pageId: encrypted.pageId,
        content: 'nieautoryzowana zmiana',
      }),
    ).rejects.toMatchObject({ code: 'note_locked' });

    // 4. Wrong password must fail and leave note locked.
    const wrong = await useAppStore.getState().unlockEncryptedNote(encrypted.pageId, 'złe-hasło');
    expect(wrong.ok).toBe(false);
    expect(useAppStore.getState().activePage?.unlocked).toBe(false);
    expect(leakingStoreKeys(SECRET_MARKER)).toEqual([]);

    // 5. Correct password unlocks and restores exact Polish diacritics.
    const unlocked = await useAppStore.getState().unlockEncryptedNote(encrypted.pageId, PASSWORD);
    expect(unlocked.ok).toBe(true);
    expect(useAppStore.getState().activePage?.unlocked).toBe(true);
    expect(useAppStore.getState().activePage?.content).toContain(SECRET_MARKER);
    expect(useAppStore.getState().activePage?.content).toContain('ąćęłńóśźż');

    // 6. Permanently decrypt back to plaintext `.md`.
    const decrypted = await useAppStore.getState().decryptNotePermanently(encrypted.pageId, PASSWORD);
    expect(decrypted.ok).toBe(true);
    expect(decrypted.pageId).toBe('Sejf.md');
    expect(h.readVaultText(encrypted.pageId)).toBeNull();
    expect(h.readVaultText('Sejf.md')).toContain(SECRET_MARKER);

    // 7. Reset snapshot cleanly returns vault to original unencrypted state.
    h.resetSnapshot(INITIAL_SNAPSHOT, { utcMs: FIXED_UTC_MS, tzIana: FIXED_TZ });
    const files = h.listVaultFiles().map((f) => f.path);
    expect(files).toContain('Sejf.md');
    expect(files.some((f) => f.endsWith('.mdenc'))).toBe(false);
    // Real PBKDF2-SHA512 (220,000 rounds) × 4 calls takes longer in unoptimized `--dev` WASM.
  }, 120_000);
});
