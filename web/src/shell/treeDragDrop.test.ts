import { describe, expect, it } from 'vitest';
import {
  arrayBufferToBase64,
  isFolderDropCycle,
  isSameDropParent,
  parseTreeDragPayload,
  type TreeDragPayload,
} from './treeDragDrop';

describe('treeDragDrop helpers', () => {
  it('detects self and descendant folder drop cycles case-insensitively', () => {
    expect(isFolderDropCycle('Projekty/Żółw', 'Projekty/Żółw')).toBe(true);
    expect(isFolderDropCycle('Projekty/Żółw', 'Projekty/Żółw/Pod')).toBe(true);
    expect(isFolderDropCycle('projekty\\żółw', 'PROJEKTY/ŻÓŁW/A/B')).toBe(true);
    expect(isFolderDropCycle('Projekty/Żółw', 'Projekty/Żółwik')).toBe(false);
    expect(isFolderDropCycle('Projekty/Żółw', 'Projekty')).toBe(false);
    expect(isFolderDropCycle('Projekty/Żółw', '')).toBe(false);
  });

  it('detects no-op same-parent drops for both pages and folders', () => {
    const page: TreeDragPayload = {
      kind: 'page',
      id: 'Projekty/Plan.md',
      folderId: 'Projekty',
      title: 'Plan',
    };
    expect(isSameDropParent(page, 'Projekty', 'Projekty')).toBe(true);
    expect(isSameDropParent(page, 'Archiwum', 'Archiwum')).toBe(false);

    const folder: TreeDragPayload = {
      kind: 'folder',
      id: 'Projekty/Żółw',
      path: 'Projekty/Żółw',
      name: 'Żółw',
    };
    expect(isSameDropParent(folder, 'Projekty', 'Projekty')).toBe(true);
    expect(isSameDropParent(folder, 'Archiwum', 'Archiwum')).toBe(false);

    const topFolder: TreeDragPayload = {
      kind: 'folder',
      id: 'Projekty',
      path: 'Projekty',
      name: 'Projekty',
    };
    expect(isSameDropParent(topFolder, 'folder-pages', '')).toBe(true);
    expect(isSameDropParent(topFolder, 'Archiwum', 'Archiwum')).toBe(false);
  });

  it('parses valid drag payloads and rejects malformed input', () => {
    const pagePayload: TreeDragPayload = {
      kind: 'page',
      id: 'Notatki/Test.md',
      folderId: 'Notatki',
      title: 'Test',
    };
    expect(parseTreeDragPayload(JSON.stringify(pagePayload))).toEqual(pagePayload);

    const folderPayload: TreeDragPayload = {
      kind: 'folder',
      id: 'Projekty/Żółw',
      path: 'Projekty/Żółw',
      name: 'Żółw',
    };
    expect(parseTreeDragPayload(JSON.stringify(folderPayload))).toEqual(folderPayload);

    expect(parseTreeDragPayload('')).toBeNull();
    expect(parseTreeDragPayload('not-json')).toBeNull();
    expect(parseTreeDragPayload(JSON.stringify({ kind: 'page', id: '' }))).toBeNull();
    expect(parseTreeDragPayload(JSON.stringify({ kind: 'folder', id: 'a' }))).toBeNull();
  });

  it('encodes binary ArrayBuffers to base64 accurately', () => {
    const bytes = new TextEncoder().encode('Zażółć gęślą');
    const encoded = arrayBufferToBase64(bytes.buffer);
    expect(Buffer.from(encoded, 'base64').toString('utf8')).toBe('Zażółć gęślą');
  });
});
