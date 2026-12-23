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

  const exactPath = attachments.find((a) => normalizeAssetTarget(a.path) === clean);
  if (exactPath) return exactPath;

  const lower = clean.toLowerCase();
  const ciPath = attachments.find((a) => normalizeAssetTarget(a.path).toLowerCase() === lower);
  if (ciPath) return ciPath;

  const suffix = `/${clean}`;
  const exactSuffixOrName = attachments.find((a) => {
    const p = normalizeAssetTarget(a.path);
    return p.endsWith(suffix) || (!clean.includes('/') && a.name === clean);
  });
  if (exactSuffixOrName) return exactSuffixOrName;

  const suffixLower = `/${lower}`;
  return (
    attachments.find((a) => {
      const pLower = normalizeAssetTarget(a.path).toLowerCase();
      return pLower.endsWith(suffixLower) || (!clean.includes('/') && a.name.toLowerCase() === lower);
    }) ?? null
  );
}

/**
 * Resolves a Markdown/wiki embed target (`photo.png`, `./assets/zdjęcie.jpg`,
 * `Za%C5%82%C4%85czniki/a.png`) to its normalized vault-relative path (`assets/photo.png`),
 * or `null` for external/scheme URLs (`https:`, `data:`, `blob:`, `asset:`).
 */
export function resolveNoteAssetPath(
  target: string,
  attachments: AttachmentItem[],
): string | null {
  const trimmed = target.trim();
  if (!trimmed || /^(?:https?:|data:|blob:|asset:|mailto:|javascript:)/i.test(trimmed)) {
    return null;
  }
  const hit = findVaultAttachment(trimmed, attachments);
  if (hit) {
    return normalizeAssetTarget(hit.path) || null;
  }
  const normalized = normalizeAssetTarget(trimmed);
  if (!normalized) return null;
  if (normalized.includes('%')) {
    try {
      const decoded = normalizeAssetTarget(decodeURIComponent(normalized));
      if (decoded && decoded !== normalized) {
        const decodedHit = findVaultAttachment(decoded, attachments);
        return decodedHit ? normalizeAssetTarget(decodedHit.path) || decoded : decoded;
      }
    } catch {
      // Keep original normalized path if percent sequence is malformed.
    }
  }
  return normalized;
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

/**
 * A file of the notebook as an absolute path of this system; `null` for a path that leads out of
 * the notebook or is not relative to it (a note's link can say anything).
 */
export function joinVaultPath(vaultPath: string, relPath: string): string | null {
  const vault = vaultPath.trim().replace(/[\\/]+$/, '');
  const rel = relPath.trim().replace(/^(?:\.[\\/])+/, '');
  if (!rel || /^[\\/]|^[a-z]:|\0/i.test(rel) || rel.split(/[\\/]/).includes('..')) return null;
  if (!vault) return rel;
  const sep = vault.includes('\\') && !vault.includes('/') ? '\\' : '/';
  return `${vault}${sep}${sep === '\\' ? rel.replaceAll('/', '\\') : rel}`;
}
