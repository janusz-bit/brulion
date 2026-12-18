import {
  isTauriRuntime,
  resolveVaultAssetUrl,
  resolveWasmVaultAssetUrl,
  type AttachmentItem,
} from '@/rpc';

function normalizeAssetTarget(raw: string): string {
  return raw
    .trim()
    .replace(/\\/g, '/')
    .replace(/^\.\//, '')
    .replace(/^\/+/, '');
}

/**
 * Matches a wiki/markdown embed target (bare filename like `IMG-20261120-WA0001.jpg`,
 * vault-relative `assets/stack1.png`, or nested `assets/Trilium/.../file.pdf`) against
 * the indexed vault attachment list.
 */
export function findVaultAttachment(
  target: string,
  attachments: AttachmentItem[],
): AttachmentItem | null {
  const clean = normalizeAssetTarget(target);
  if (!clean) return null;

  const exact = attachments.find(
    (a) => a.path === clean || a.name === clean || a.path.endsWith(`/${clean}`),
  );
  if (exact) return exact;

  const lower = clean.toLowerCase();
  const suffixLower = `/${lower}`;
  return (
    attachments.find(
      (a) =>
        a.path.toLowerCase() === lower ||
        a.name.toLowerCase() === lower ||
        a.path.toLowerCase().endsWith(suffixLower),
    ) ?? null
  );
}

/**
 * Resolves a note's image/media target (`![[photo.png]]`, `![[assets/a.jpg]]`, `![](assets/b.png)`)
 * into a displayable URL across Tauri desktop/Android (`asset://localhost/...` via `convertFileSrc`),
 * browser WASM (`previewUrl` blob/data URLs, or one made from the file's bytes for a path the list
 * does not have yet — a picture just pasted; `null` when the notebook has no such file, never a
 * guess on the web server, which has none of the notebook's files), and mock/web origins.
 */
export function resolveNoteAssetUrl(
  target: string,
  vaultPath: string | null | undefined,
  attachments: AttachmentItem[],
  options?: {
    /**
     * Whether `attachments.list` has answered since the notebook was opened (default `true`).
     * Before it has, a target the index would have to place (a bare file name, or anything in
     * the browser, whose pictures come from `previewUrl`) resolves to `null` — the embed's
     * placeholder — rather than to a guessed address that fails and shows a load error.
     */
    attachmentsHydrated?: boolean;
  },
): string | null {
  const trimmed = target.trim();
  if (!trimmed) return null;
  if (/^(?:https?:|data:|blob:|asset:)/i.test(trimmed)) return trimmed;

  const hit = findVaultAttachment(trimmed, attachments);
  const relPath = hit ? normalizeAssetTarget(hit.path) : normalizeAssetTarget(trimmed);
  if (!relPath) return null;

  if (!hit && options?.attachmentsHydrated === false) {
    if (!isTauriRuntime() || !relPath.includes('/')) return null;
  }

  if (hit?.previewUrl && /^(?:https?:|data:|blob:|asset:)/i.test(hit.previewUrl.trim())) {
    return hit.previewUrl.trim();
  }

  if (isTauriRuntime() && vaultPath?.trim()) {
    const tauriUrl = resolveVaultAssetUrl(vaultPath, relPath, hit?.previewUrl);
    if (tauriUrl) return tauriUrl;
  }

  if (!isTauriRuntime()) {
    const wasmUrl = resolveWasmVaultAssetUrl(relPath);
    if (wasmUrl !== undefined) return wasmUrl;
  }

  return `/${relPath}`;
}
