import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import type { TreeFolder, TreePageRef } from '@/rpc';
import {
  buildFolderTree,
  collectFolderIds,
  findAncestorFolderIds,
  isFolderNodeExpanded,
  normalizeFolderPath,
  toggleFolderExpanded,
  type FolderTreeNode,
} from './folderTree';
import {
  parseFileLinkHref,
  parseMarkdownLinkToken,
  resolveProjectFileLink,
  resolveVaultFileLink,
  safePercentDecode,
} from './markdownLinks';

const NUM_RUNS = Number(process.env.BRULION_FC_RUNS ?? 60);
const SEED = Number(process.env.BRULION_FC_SEED ?? 0x4252554c);
const FC_PARAMS = { numRuns: NUM_RUNS, seed: SEED } as const;

const POLISH_CHARS = 'ąćęłńóśźżĄĆĘŁŃÓŚŹŻ';

const segmentArb = fc.oneof(
  fc.string({
    unit: fc.constantFrom(...`abcdef012345_- ${POLISH_CHARS}`.split('')),
    minLength: 1,
    maxLength: 10,
  }).map((s) => s.trim() || 'katalog'),
  fc.constantFrom('__proto__', 'constructor', 'toString', 'Projekty', 'Żółć'),
);

const cleanSegmentArb = fc.string({
  unit: fc.constantFrom(...`abcdef012345_-${POLISH_CHARS}`.split('')),
  minLength: 1,
  maxLength: 10,
});

const rawFolderPathArb = fc
  .array(
    fc.oneof(segmentArb, fc.constant(''), fc.constant('   ')),
    { minLength: 1, maxLength: 5 },
  )
  .chain((parts) =>
    fc.constantFrom('/', '\\').map((sep) => parts.join(sep)),
  );

function verifyTreeInvariants(nodes: readonly FolderTreeNode[], expectedDepth = 0): void {
  for (const node of nodes) {
    expect(node.depth).toBe(expectedDepth);
    expect(node.folder.pageCount).toBe(node.pages.length);
    const childSum = node.children.reduce((acc, child) => acc + child.totalPageCount, 0);
    expect(node.totalPageCount).toBe(node.pages.length + childSum);
    verifyTreeInvariants(node.children, expectedDepth + 1);
  }
}

describe('folderTree invariants (fast-check)', () => {
  it('normalizeFolderPath is idempotent and removes backslashes, empty segments, and edge slashes', async () => {
    await fc.assert(
      fc.property(rawFolderPathArb, (raw) => {
        const once = normalizeFolderPath(raw);
        expect(normalizeFolderPath(once)).toBe(once);
        expect(once).not.toContain('\\');
        if (once.length > 0) {
          expect(once.startsWith('/')).toBe(false);
          expect(once.endsWith('/')).toBe(false);
          for (const seg of once.split('/')) {
            expect(seg.length).toBeGreaterThan(0);
            expect(seg).toBe(seg.trim());
          }
        }
      }),
      FC_PARAMS,
    );
  });

  it('buildFolderTree conserves page counts, depths, IDs, ancestor lookups, and prototype-key safety', async () => {
    await fc.assert(
      fc.property(
        fc.array(
          fc.record({
            segments: fc.array(segmentArb, { minLength: 1, maxLength: 4 }),
            pageCount: fc.integer({ min: 0, max: 3 }),
            systemKind: fc.constantFrom(undefined, 'journals' as const, 'pages' as const, 'templates' as const),
          }),
          { minLength: 0, maxLength: 8 },
        ),
        fc.constantFrom('name-asc' as const, 'name-desc' as const, 'modified-desc' as const),
        (specs, sortMode) => {
          let seq = 0;
          const folders: TreeFolder[] = specs.map((spec, idx) => {
            const path = spec.segments.join('/');
            const pages: TreePageRef[] = Array.from({ length: spec.pageCount }, (_, pIdx) => {
              seq += 1;
              return {
                id: `${path}/p-${idx}-${pIdx}-${seq}.md`,
                title: `Notatka ${seq} ${POLISH_CHARS.slice(0, (seq % 5) + 1)}`,
                folderId: spec.systemKind ? `sys-${spec.systemKind}-${idx}` : path,
                folderName: spec.systemKind ? spec.systemKind : path,
                updatedAt: `2026-12-${String((seq % 28) + 1).padStart(2, '0')}T10:00:00Z`,
                favorite: false,
                openTasks: 0,
                overdueTasks: 0,
              };
            });
            return {
              id: spec.systemKind ? `sys-${spec.systemKind}-${idx}` : path,
              name: spec.systemKind ? spec.systemKind : path,
              systemKind: spec.systemKind,
              pageCount: pages.length,
              pages,
            };
          });

          const totalInputPages = folders.reduce((sum, f) => sum + f.pages.length, 0);
          const tree = buildFolderTree(folders, {
            localizeFolder: (f) => f.name,
            sortMode,
            sortLocale: 'pl',
          });

          verifyTreeInvariants(tree, 0);
          const totalOutputPages = tree.reduce((sum, root) => sum + root.totalPageCount, 0);
          expect(totalOutputPages).toBe(totalInputPages);

          const allIds = collectFolderIds(tree);
          expect(new Set(allIds).size).toBe(allIds.length);

          // Every input page is reachable via findAncestorFolderIds.
          for (const folder of folders) {
            for (const page of folder.pages) {
              const ancestors = findAncestorFolderIds(tree, page.id);
              expect(ancestors.size).toBeGreaterThanOrEqual(1);
            }
          }
          expect(findAncestorFolderIds(tree, null).size).toBe(0);
          expect(findAncestorFolderIds(tree, undefined).size).toBe(0);
        },
      ),
      FC_PARAMS,
    );
  });

  it('toggleFolderExpanded always flips the effective expanded state even from undefined', async () => {
    await fc.assert(
      fc.property(
        cleanSegmentArb,
        fc.boolean(),
        fc.boolean(),
        fc.boolean(),
        (folderId, defaultExpand, isAncestor, hasExplicit) => {
          const node: FolderTreeNode = {
            id: folderId,
            leafName: folderId,
            fullPath: folderId,
            depth: 0,
            folder: { id: folderId, name: folderId, pageCount: 0, pages: [] },
            isSynthetic: false,
            children: [],
            pages: [],
            totalPageCount: 0,
          };
          const overrides: Record<string, boolean> = hasExplicit ? { [folderId]: !defaultExpand } : {};
          const ancestors = isAncestor ? new Set([folderId]) : new Set<string>();
          const defaults = {
            defaultExpandSystemPages: defaultExpand,
            defaultExpandTopLevelUserFolders: defaultExpand,
          };
          const before = isFolderNodeExpanded(node, overrides, ancestors, defaults);
          const nextOverrides = toggleFolderExpanded(overrides, folderId, before);
          const after = isFolderNodeExpanded(node, nextOverrides, ancestors, defaults);
          expect(after).toBe(!before);
        },
      ),
      FC_PARAMS,
    );
  });
});

describe('markdownLinks parsing and security invariants (fast-check)', () => {
  it('safePercentDecode round-trips Polish UTF-8 without throwing or double-decoding', async () => {
    await fc.assert(
      fc.property(
        fc.string({
          unit: fc.constantFrom(...`abc %0123456789ABCDEFabcdef/-_${POLISH_CHARS}`.split('')),
          minLength: 0,
          maxLength: 30,
        }),
        (raw) => {
          expect(() => safePercentDecode(raw)).not.toThrow();
          const encoded = encodeURIComponent(raw);
          expect(safePercentDecode(encoded)).toBe(raw);
        },
      ),
      FC_PARAMS,
    );

    await fc.assert(
      fc.property(cleanSegmentArb, (word) => {
        // Single-pass decode: %2520 becomes %20, never a literal space.
        expect(safePercentDecode(`${word}%2520${word}`)).toBe(`${word}%20${word}`);
      }),
      FC_PARAMS,
    );
  });

  it('parseMarkdownLinkToken parses valid inline/ref links with Polish text, code labels, and balanced parens', async () => {
    await fc.assert(
      fc.property(
        cleanSegmentArb,
        cleanSegmentArb,
        fc.option(cleanSegmentArb, { nil: undefined }),
        fc.boolean(),
        (labelWord, pathWord, title, wrapAngles) => {
          const label = `\`${labelWord}]\` ${labelWord}`;
          const dest = wrapAngles ? `<${pathWord} (1).md>` : `${pathWord}_(lang).md`;
          const titleSuffix = title !== undefined ? ` "${title}"` : '';
          const token = `[${label}](${dest}${titleSuffix})`;
          const parsed = parseMarkdownLinkToken(token);
          expect(parsed).not.toBeNull();
          expect(parsed?.kind).toBe('inline');
          expect(parsed?.label).toBe(label);
          expect(parsed?.title).toBe(title);
          expect(parsed?.target).toBe(wrapAngles ? `${pathWord} (1).md` : `${pathWord}_(lang).md`);
        },
      ),
      FC_PARAMS,
    );

    await fc.assert(
      fc.property(
        fc.string({
          unit: fc.constantFrom(...`a[]\\\`()<>"' \t${POLISH_CHARS}`.split('')),
          minLength: 0,
          maxLength: 32,
        }),
        (hostile) => {
          expect(() => parseMarkdownLinkToken(hostile)).not.toThrow();
        },
      ),
      FC_PARAMS,
    );
  });

  it('parseFileLinkHref rejects control chars and remote hosts and flags encoded/raw traversal', async () => {
    await fc.assert(
      fc.property(
        fc.integer({ min: 0, max: 0x1f }),
        cleanSegmentArb,
        (ctrlCode, seg) => {
          const ctrl = String.fromCharCode(ctrlCode);
          expect(parseFileLinkHref(`file:///vault/${seg}${ctrl}.md`)).toBeNull();
          expect(parseFileLinkHref(`file://evil.example/${seg}.md`)).toBeNull();
        },
      ),
      FC_PARAMS,
    );

    await fc.assert(
      fc.property(
        cleanSegmentArb,
        fc.constantFrom('..', '%2e%2e', '%2E%2e', '..\\..'),
        (seg, trav) => {
          const parsed = parseFileLinkHref(`file:///vault/${trav}/${seg}.md`);
          expect(parsed?.hasTraversal).toBe(true);
          expect(
            resolveVaultFileLink(parsed!, '/vault', [{ id: `${seg}.md`, title: seg }]),
          ).toBeNull();
          expect(
            resolveProjectFileLink(parsed!, [{ id: 'p1', rootPath: '/vault' }]),
          ).toBeNull();
        },
      ),
      FC_PARAMS,
    );
  });

  it('resolveVaultFileLink and resolveProjectFileLink enforce strict containment and block hidden dirs', async () => {
    await fc.assert(
      fc.property(
        cleanSegmentArb,
        fc.constantFrom('.brulion', '.git', '.trash', '.BRULION', '.GIT'),
        cleanSegmentArb,
        (folder, hiddenDir, fileStem) => {
          const hiddenHref = `file:///vault/${encodeURIComponent(hiddenDir)}/${encodeURIComponent(fileStem)}.md`;
          const parsedHidden = parseFileLinkHref(hiddenHref);
          if (parsedHidden) {
            expect(resolveVaultFileLink(parsedHidden, '/vault', [])).toBeNull();
            if (hiddenDir.toLowerCase() === '.git') {
              expect(
                resolveProjectFileLink(parsedHidden, [{ id: 'p1', rootPath: '/vault' }]),
              ).toBeNull();
            }
          }

          // Valid Polish note strictly inside vault resolves safely.
          const validHref = `file:///vault/${encodeURIComponent(folder)}/${encodeURIComponent(fileStem)}.md#L12-L20`;
          const parsedValid = parseFileLinkHref(validHref);
          expect(parsedValid).not.toBeNull();
          expect(parsedValid?.hasTraversal).toBe(false);
          expect(parsedValid?.line).toBe(12);
          expect(parsedValid?.endLine).toBe(20);
          const resolvedVault = resolveVaultFileLink(parsedValid!, '/vault', []);
          expect(resolvedVault?.kind).toBe('note');
          expect(resolvedVault?.relPath).toBe(`${folder}/${fileStem}.md`);
          expect(resolvedVault?.relPath.startsWith('/')).toBe(false);
          expect(resolvedVault?.relPath.split('/')).not.toContain('..');

          // Same file outside vault root must NOT resolve to vault.
          const outsideHref = `file:///other/${encodeURIComponent(folder)}/${encodeURIComponent(fileStem)}.md`;
          const parsedOutside = parseFileLinkHref(outsideHref);
          expect(resolveVaultFileLink(parsedOutside!, '/vault', [])).toBeNull();
          expect(
            resolveProjectFileLink(parsedOutside!, [{ id: 'p1', rootPath: '/vault' }]),
          ).toBeNull();
        },
      ),
      FC_PARAMS,
    );
  });
});
