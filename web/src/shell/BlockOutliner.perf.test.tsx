import { act, cleanup, render } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type EditorBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcTransport,
  type SpellCheckBatchResult,
  type TreeListResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import type { InlineMarkdownProps } from './InlineMarkdown';

const inlineRenderCounts = new Map<string, number>();

vi.mock('./InlineMarkdown', async (importOriginal) => {
  const mod = await importOriginal<typeof import('./InlineMarkdown')>();
  const Real = mod.InlineMarkdown;
  const CountingInlineMarkdown = (props: InlineMarkdownProps) => {
    inlineRenderCounts.set(props.text, (inlineRenderCounts.get(props.text) ?? 0) + 1);
    return <Real {...props} />;
  };
  return { ...mod, InlineMarkdown: CountingInlineMarkdown };
});

import { BlockOutliner } from './BlockOutliner';

const TREE: TreeListResult = {
  favorites: [],
  recent: [],
  openTasks: 0,
  overdueTasks: 0,
  totalPages: 2,
  folders: [
    {
      id: 'Strony',
      name: 'Strony',
      pageCount: 2,
      pages: [
        {
          id: 'Żółw i gęś.md',
          title: 'Żółw i gęś',
          folderId: 'Strony',
          folderName: 'Strony',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: '2026-12-29',
        },
        {
          id: 'Notatka.md',
          title: 'Notatka',
          folderId: 'Strony',
          folderName: 'Strony',
          openTasks: 0,
          overdueTasks: 0,
          updatedAt: '2026-12-29',
        },
      ],
    },
  ],
};

function makeBlocks(count: number): EditorBlock[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `blk-${i}`,
    indent: 0,
    text: i === 0 ? 'Pierwszy akapit o żółwiu' : `Wiersz numer ${i} z linkiem [[Żółw i gęś]]`,
    hasChildren: false,
  }));
}

function makeSpellCheckBatchSpy() {
  return vi.fn(async (texts: string[]): Promise<SpellCheckBatchResult> => {
    return {
      enabled: true,
      languages: ['pl'],
      dictionaryWords: [],
      results: texts.map((text) => {
        const idx = text.indexOf('bląd');
        return idx >= 0 ? [{ from: idx, to: idx + 4, word: 'bląd' }] : [];
      }),
    };
  });
}

describe('BlockOutliner Wave A performance regressions', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    vi.useFakeTimers();
    inlineRenderCounts.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('does not re-render unaffected sibling BlockItems on a single-block edit in a 220-block note', () => {
    const blocks220 = makeBlocks(220);
    useAppStore.setState({
      tree: TREE,
      spellEnabled: false,
      vaultPath: '/vault/perf',
    });

    let updateBlocks!: (next: EditorBlock[]) => void;
    function Harness() {
      const [blocks, setBlocks] = useState<EditorBlock[]>(blocks220);
      updateBlocks = setBlocks;
      return (
        <BlockOutliner
          pageId="Notatka.md"
          pageTitle="Notatka"
          blocks={blocks}
          onOpenLink={() => {}}
          onClickTag={() => {}}
        />
      );
    }

    render(<Harness />);
    expect(inlineRenderCounts.get('Wiersz numer 50 z linkiem [[Żółw i gęś]]')).toBeGreaterThanOrEqual(1);
    expect(inlineRenderCounts.get('Wiersz numer 150 z linkiem [[Żółw i gęś]]')).toBeGreaterThanOrEqual(1);

    inlineRenderCounts.clear();

    // Simulate a backend `editor.command` response where every block is a freshly parsed object
    // and only block 0 changed its text.
    act(() => {
      updateBlocks(
        blocks220.map((b, idx) =>
          idx === 0 ? { ...b, text: 'Zmieniony pierwszy akapit o żółwiu' } : { ...b },
        ),
      );
    });

    expect(inlineRenderCounts.get('Zmieniony pierwszy akapit o żółwiu')).toBe(1);
    // Unaffected siblings MUST NOT re-render!
    let siblingRerenders = 0;
    for (let i = 1; i < blocks220.length; i += 1) {
      siblingRerenders += inlineRenderCounts.get(blocks220[i]!.text) ?? 0;
    }
    expect(siblingRerenders).toBe(0);
  });

  it('caches spell.checkBatch results across single-block edits and clears cache on App Lock', async () => {
    const checkSpellingBatch = makeSpellCheckBatchSpy();
    const blocks220 = makeBlocks(220);

    useAppStore.setState({
      tree: TREE,
      spellEnabled: true,
      spellLanguages: ['pl'],
      spellRevision: 1,
      spellDictionary: [],
      vaultPath: '/vault/perf',
      lockStatus: { ...initialState.lockStatus, locked: false },
      encryptionLockRevision: 0,
      checkSpellingBatch,
    });

    let updateBlocks!: (next: EditorBlock[]) => void;
    function Harness() {
      const [blocks, setBlocks] = useState<EditorBlock[]>(blocks220);
      updateBlocks = setBlocks;
      return <BlockOutliner pageId="Notatka.md" pageTitle="Notatka" blocks={blocks} secret />;
    }

    render(<Harness />);

    // Initial pass runs after the 120ms debounce in ONE batched IPC call.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpellingBatch).toHaveBeenCalledTimes(1);
    expect(checkSpellingBatch.mock.calls[0]![0]!.length).toBeGreaterThan(0);

    checkSpellingBatch.mockClear();

    // Edit ONLY block 0: unchanged sibling blocks MUST NOT trigger spellcheck IPC again!
    act(() => {
      updateBlocks(
        blocks220.map((b, idx) =>
          idx === 0 ? { ...b, text: 'Tajny bląd w notatce żółwia' } : { ...b },
        ),
      );
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });

    expect(checkSpellingBatch).toHaveBeenCalledTimes(1);
    expect(checkSpellingBatch).toHaveBeenCalledWith(['Tajny bląd w notatce żółwia']);

    // Trigger App Lock: spell cache MUST be cleared so encrypted words do not linger in cache.
    checkSpellingBatch.mockClear();
    act(() => {
      useAppStore.setState({
        lockStatus: { ...useAppStore.getState().lockStatus, locked: true },
      });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    // Nothing should be spell-checked while locked.
    expect(checkSpellingBatch).toHaveBeenCalledTimes(0);

    // Unlock again: because cache was cleared on lock, previously cached text must miss and re-check.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...useAppStore.getState().lockStatus, locked: false },
      });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpellingBatch).toHaveBeenCalledTimes(1);
    expect(checkSpellingBatch.mock.calls[0]![0]).toContain('Tajny bląd w notatce żółwia');
  });

  it('invalidates spell.checkBatch cache when dictionary revision, language, or vault changes', async () => {
    const checkSpellingBatch = makeSpellCheckBatchSpy();
    const blocks = makeBlocks(5);

    useAppStore.setState({
      tree: TREE,
      spellEnabled: true,
      spellLanguages: ['pl'],
      spellRevision: 1,
      spellDictionary: [],
      vaultPath: '/vault/a',
      checkSpellingBatch,
    });

    render(<BlockOutliner pageId="Notatka.md" pageTitle="Notatka" blocks={blocks} />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpellingBatch).toHaveBeenCalledTimes(1);
    expect(checkSpellingBatch.mock.calls[0]![0]).toHaveLength(5);

    // Dictionary word added -> spellRevision bumps -> cache invalidates and re-checks in 1 batch.
    checkSpellingBatch.mockClear();
    act(() => {
      useAppStore.setState({ spellRevision: 2, spellDictionary: ['żółwiu'] });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpellingBatch).toHaveBeenCalledTimes(1);
    expect(checkSpellingBatch.mock.calls[0]![0]).toHaveLength(5);

    // Spell language changed -> cache invalidates and re-checks in 1 batch.
    checkSpellingBatch.mockClear();
    act(() => {
      useAppStore.setState({ spellLanguages: ['pl', 'en'] });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpellingBatch).toHaveBeenCalledTimes(1);
    expect(checkSpellingBatch.mock.calls[0]![0]).toHaveLength(5);
  });

  it('refreshes only media-bearing blocks when attachments hydrate while keeping non-media siblings un-rerendered', () => {
    const blocks = makeBlocks(220);
    blocks[0] = {
      id: 'blk-0',
      indent: 0,
      text: 'Obrazek żółwia ![[zdjęcie-żółw.png]]',
      hasChildren: false,
    };
    useAppStore.setState({
      tree: TREE,
      spellEnabled: false,
      vaultPath: '/vault/perf',
      attachments: [],
      attachmentsHydrated: false,
    });

    render(
      <BlockOutliner
        pageId="Notatka.md"
        pageTitle="Notatka"
        blocks={blocks}
        resolveAssetUrl={(target) => {
          const { attachments, attachmentsHydrated } = useAppStore.getState();
          if (!attachmentsHydrated) return null;
          return attachments.find((a) => a.name === target)?.previewUrl ?? `/${target}`;
        }}
      />,
    );

    inlineRenderCounts.clear();

    act(() => {
      useAppStore.setState({
        attachmentsHydrated: true,
        attachments: [
          {
            id: 'att-1',
            path: 'assets/zdjęcie-żółw.png',
            name: 'zdjęcie-żółw.png',
            kind: 'image',
            sizeBytes: 1024,
            updatedAt: '2026-12-29',
            referencedBy: [],
            previewUrl: 'asset://localhost/%2Fvault%2Fassets%2Fzdj%C4%99cie-%C5%BC%C3%B3%C5%82w.png',
          },
        ],
      });
    });

    expect(inlineRenderCounts.get('Obrazek żółwia ![[zdjęcie-żółw.png]]')).toBe(1);
    let nonMediaRerenders = 0;
    for (let i = 1; i < blocks.length; i += 1) {
      nonMediaRerenders += inlineRenderCounts.get(blocks[i]!.text) ?? 0;
    }
    expect(nonMediaRerenders).toBe(0);
  });

  it('sends ONE batched spell.checkBatch RPC for N uncached visible blocks and 0 calls for unchanged siblings on single-block edit', async () => {
    const base = createMockTransport({ language: 'pl' });
    const recorded: Array<{ method: string; params: unknown }> = [];
    const transport: RpcTransport = {
      kind: base.kind,
      call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
        recorded.push({ method, params });
        return base.call(method, params);
      },
      subscribe: (listener) => base.subscribe(listener),
      dispose: () => base.dispose?.(),
    };
    const client = new BrulionClient(transport);
    const blocks = makeBlocks(12);

    useAppStore.setState({
      client,
      tree: TREE,
      spellEnabled: true,
      spellLanguages: ['pl'],
      spellRevision: 1,
      spellDictionary: [],
      vaultPath: '/vault/batch-perf',
      lockStatus: { ...initialState.lockStatus, locked: false },
      encryptionLockRevision: 0,
    });

    let updateBlocks!: (next: EditorBlock[]) => void;
    function Harness() {
      const [current, setCurrent] = useState<EditorBlock[]>(blocks);
      updateBlocks = setCurrent;
      return <BlockOutliner pageId="Notatka.md" pageTitle="Notatka" blocks={current} />;
    }

    render(<Harness />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });

    const batchCalls = recorded.filter((c) => c.method === 'spell.checkBatch');
    const singleCalls = recorded.filter((c) => c.method === 'spell.check');
    expect(batchCalls).toHaveLength(1);
    expect(singleCalls).toHaveLength(0);
    const sentTexts = (batchCalls[0]!.params as { texts: string[] }).texts;
    expect(sentTexts.length).toBe(12);

    // Edit ONLY block 0: only 1 text is checked in 1 batch, 0 unchanged siblings re-checked!
    recorded.length = 0;
    act(() => {
      updateBlocks(
        blocks.map((b, idx) =>
          idx === 0 ? { ...b, text: 'Zmieniony wiersz z bląd ąćęłńóśźż' } : { ...b },
        ),
      );
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });

    const editBatchCalls = recorded.filter((c) => c.method === 'spell.checkBatch');
    const editSingleCalls = recorded.filter((c) => c.method === 'spell.check');
    expect(editBatchCalls).toHaveLength(1);
    expect(editSingleCalls).toHaveLength(0);
    expect((editBatchCalls[0]!.params as { texts: string[] }).texts).toEqual([
      'Zmieniony wiersz z bląd ąćęłńóśźż',
    ]);
  });
});
