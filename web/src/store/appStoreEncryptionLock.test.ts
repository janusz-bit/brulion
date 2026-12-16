import { beforeEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  type EncryptionStatusResult,
  type PageDetail,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from './appStore';

/**
 * Locking encrypted notes (one note, "Lock all notes", or the whole vault) must leave no decrypted
 * text anywhere in the store: not in the split pane, the sidebar stack, or the active page's
 * derived state (outline, rich blocks, backlinks, comments, history, QR).
 */

const SECRET = 'Tajne: zażółć gęślą jaźń ąćęłńóśźż';
const NEEDLE = 'zażółć';

function unlockedPage(id: string, title: string): PageDetail {
  return {
    id,
    title,
    content: `# ${SECRET}\n\n- ${SECRET}\n`,
    blocks: [{ id: `${id}-b1`, text: SECRET } as unknown as PageDetail['blocks'][number]],
    encrypted: true,
    unlocked: true,
    favorite: false,
    folderId: 'root',
    folderName: 'Notatki',
    mode: 'document' as PageDetail['mode'],
    properties: [{ key: 'sekret', value: SECRET } as unknown as PageDetail['properties'][number]],
    tags: [NEEDLE],
    updatedAt: '2026-12-16T10:00:00Z',
  };
}

function lockedPage(id: string, title: string): PageDetail {
  return {
    ...unlockedPage(id, title),
    content: '',
    blocks: [],
    properties: [],
    tags: [],
    unlocked: false,
    encryptionHint: 'podpowiedź',
  };
}

function encStatus(pageId: string, isUnlocked: boolean): EncryptionStatusResult {
  return {
    pageId,
    path: pageId,
    hint: 'podpowiedź',
    isEncryptedNote: true,
    isUnlocked,
    keyringCount: isUnlocked ? 2 : 0,
    inlineSpans: [],
  };
}

interface FakeOptions {
  pageReadFails?: boolean;
}

function fakeTransport(options: FakeOptions = {}): RpcTransport {
  const titles: Record<string, string> = { 'a.mdenc': 'Sejf A', 'b.mdenc': 'Sejf B' };
  return {
    kind: 'mock',
    call: (async (method: string, params: Record<string, unknown>) => {
      switch (method) {
        case 'encryption.lockNote':
          return { ok: true, keyringCount: 0 };
        case 'lock.lock':
          return { locked: true };
        case 'page.read': {
          if (options.pageReadFails) throw new Error('page.read failed');
          const id = String(params.pageId);
          return lockedPage(id, titles[id] ?? id);
        }
        case 'encryption.status':
          return encStatus(String(params.pageId), false);
        default:
          throw new Error(`unexpected ${method}`);
      }
    }) as RpcTransport['call'],
    subscribe: () => () => {},
    dispose: () => {},
  } as unknown as RpcTransport;
}

function seedUnlockedState(options: FakeOptions = {}, active = 'a.mdenc') {
  const a = unlockedPage('a.mdenc', 'Sejf A');
  const b = unlockedPage('b.mdenc', 'Sejf B');
  const activePage = active === 'a.mdenc' ? a : b;
  useAppStore.setState({
    client: new BrulionClient(fakeTransport(options)),
    activeDestination: 'page',
    activePageId: activePage.id,
    activePage,
    activePageOutline: [{ id: 'h1', level: 1, text: SECRET }],
    activePageRichBlocks: {
      pageId: activePage.id,
      calcBlocks: [],
      charts: [],
      dataviews: [],
      diagrams: [],
      inlineCalcs: [],
      footnotes: [{ label: '1', text: SECRET }],
    } as unknown as NonNullable<ReturnType<typeof useAppStore.getState>['activePageRichBlocks']>,
    activePageBacklinks: {
      linked: [],
      unlinked: [],
      outgoing: [
        {
          blockId: 'x',
          pageId: 'inna.md',
          pageTitle: 'Inna',
          snippet: SECRET,
          updatedAt: '2026-12-16T10:00:00Z',
        },
      ],
      outgoingUnlinked: [],
    },
    activePageEncryption: {
      ...encStatus(activePage.id, true),
      inlineSpans: [
        { decryptedText: SECRET } as unknown as EncryptionStatusResult['inlineSpans'][number],
      ],
    },
    activePageStats: { words: 5, preview: SECRET } as unknown as ReturnType<
      typeof useAppStore.getState
    >['activePageStats'],
    activePageComments: {
      pageId: activePage.id,
      openCount: 1,
      threads: [{ quote: SECRET } as unknown as never],
    },
    activeHistoryRead: { content: SECRET, currentContent: SECRET, diffLines: [], snapshotId: 's1' },
    pageQr: {
      pageId: activePage.id,
      parts: [{ text: SECRET } as unknown as never],
      title: 'Sejf',
      truncated: false,
    },
    splitPageId: b.id,
    splitPage: b,
    stackedPages: [
      {
        id: a.id,
        title: a.title,
        content: a.content,
        tags: a.tags,
        collapsed: false,
        encrypted: true,
      },
      {
        id: b.id,
        title: b.title,
        content: b.content,
        tags: b.tags,
        collapsed: false,
        encrypted: true,
      },
    ],
  });
}

/** Store fields (data only, no functions or the client) whose JSON still holds the secret. */
function leakingFields(): string[] {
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
    if (json?.includes(NEEDLE)) leaks.push(key);
  }
  return leaks;
}

describe('locking encrypted notes scrubs every decrypted copy', () => {
  beforeEach(() => {
    useAppStore.setState({ client: null });
  });

  it('seeds the secret in every slot (sanity)', () => {
    seedUnlockedState();
    expect(leakingFields()).toEqual(
      expect.arrayContaining([
        'activePage',
        'activePageOutline',
        'activePageRichBlocks',
        'activePageBacklinks',
        'splitPage',
        'stackedPages',
      ]),
    );
  });

  it('lockEncryptedNote() with no page ("Lock all notes") leaves no plaintext', async () => {
    seedUnlockedState();
    await useAppStore.getState().lockEncryptedNote();
    expect(leakingFields()).toEqual([]);
    expect(useAppStore.getState().activePage?.unlocked).toBe(false);
    expect(useAppStore.getState().splitPage?.unlocked).toBe(false);
  });

  it('lockEncryptedNote(pageId) of a page open only in the split pane and the stack scrubs it', async () => {
    seedUnlockedState({}, 'a.mdenc');
    await useAppStore.getState().lockEncryptedNote('b.mdenc');
    const state = useAppStore.getState();
    expect(JSON.stringify(state.splitPage)).not.toContain(NEEDLE);
    expect(state.splitPage?.unlocked).toBe(false);
    const cardB = state.stackedPages.find((card) => card.id === 'b.mdenc');
    expect(cardB?.content ?? '').not.toContain(NEEDLE);
    // The other note stays unlocked: its card and the active page keep their text.
    expect(state.activePage?.content).toContain(NEEDLE);
    expect(state.stackedPages.find((card) => card.id === 'a.mdenc')?.content).toContain(NEEDLE);
  });

  it('lockEncryptedNote(pageId) of the active page scrubs the page and its derived state', async () => {
    seedUnlockedState({}, 'a.mdenc');
    await useAppStore.getState().lockEncryptedNote('a.mdenc');
    const leaks = leakingFields();
    for (const key of [
      'activePage',
      'activePageOutline',
      'activePageRichBlocks',
      'activePageBacklinks',
      'activePageEncryption',
      'activePageStats',
      'activePageComments',
      'activeHistoryRead',
      'pageQr',
    ]) {
      expect(leaks).not.toContain(key);
    }
    expect(
      useAppStore.getState().stackedPages.find((c) => c.id === 'a.mdenc')?.content,
    ).not.toContain(NEEDLE);
  });

  it('lockEncryptedNote() blanks pages when page.read fails instead of keeping the old text', async () => {
    seedUnlockedState({ pageReadFails: true });
    await useAppStore.getState().lockEncryptedNote();
    expect(leakingFields()).toEqual([]);
    expect(useAppStore.getState().activePage?.content).toBe('');
    expect(useAppStore.getState().splitPage?.content).toBe('');
  });

  it('lockVault() leaves no plaintext in any store field', async () => {
    seedUnlockedState();
    await useAppStore.getState().lockVault();
    expect(leakingFields()).toEqual([]);
    expect(useAppStore.getState().activePage?.unlocked).toBe(false);
    expect(useAppStore.getState().splitPage?.unlocked).toBe(false);
  });
});
