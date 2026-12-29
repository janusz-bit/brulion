import { act, cleanup, render } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, SpellCheckResult, TreeListResult } from '@/rpc';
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

function makeSpellCheckSpy() {
  return vi.fn(async (text: string): Promise<SpellCheckResult> => {
    const idx = text.indexOf('bląd');
    return {
      enabled: true,
      languages: ['pl'],
      dictionaryWords: [],
      marks: idx >= 0 ? [{ from: idx, to: idx + 4, word: 'bląd' }] : [],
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

  it('caches spell.check results across single-block edits and clears cache on App Lock', async () => {
    const checkSpelling = makeSpellCheckSpy();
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
      checkSpelling,
    });

    let updateBlocks!: (next: EditorBlock[]) => void;
    function Harness() {
      const [blocks, setBlocks] = useState<EditorBlock[]>(blocks220);
      updateBlocks = setBlocks;
      return <BlockOutliner pageId="Notatka.md" pageTitle="Notatka" blocks={blocks} secret />;
    }

    render(<Harness />);

    // Initial pass runs after the 120ms debounce.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    const initialCalls = checkSpelling.mock.calls.length;
    expect(initialCalls).toBeGreaterThan(0);

    checkSpelling.mockClear();

    // Edit ONLY block 0: unchanged sibling blocks MUST NOT trigger spell.check IPC again!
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

    expect(checkSpelling).toHaveBeenCalledTimes(1);
    expect(checkSpelling).toHaveBeenCalledWith('Tajny bląd w notatce żółwia');

    // Trigger App Lock: spell cache MUST be cleared so encrypted words do not linger in cache.
    checkSpelling.mockClear();
    act(() => {
      useAppStore.setState({
        lockStatus: { ...useAppStore.getState().lockStatus, locked: true },
      });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    // Nothing should be spell-checked while locked.
    expect(checkSpelling).toHaveBeenCalledTimes(0);

    // Unlock again: because cache was cleared on lock, previously cached text must miss and re-check.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...useAppStore.getState().lockStatus, locked: false },
      });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpelling).toHaveBeenCalled();
    expect(checkSpelling).toHaveBeenCalledWith('Tajny bląd w notatce żółwia');
  });

  it('invalidates spell.check cache when dictionary revision, language, or vault changes', async () => {
    const checkSpelling = makeSpellCheckSpy();
    const blocks = makeBlocks(5);

    useAppStore.setState({
      tree: TREE,
      spellEnabled: true,
      spellLanguages: ['pl'],
      spellRevision: 1,
      spellDictionary: [],
      vaultPath: '/vault/a',
      checkSpelling,
    });

    render(<BlockOutliner pageId="Notatka.md" pageTitle="Notatka" blocks={blocks} />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpelling).toHaveBeenCalledTimes(5);

    // Dictionary word added -> spellRevision bumps -> cache invalidates and re-checks.
    checkSpelling.mockClear();
    act(() => {
      useAppStore.setState({ spellRevision: 2, spellDictionary: ['żółwiu'] });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpelling).toHaveBeenCalledTimes(5);

    // Spell language changed -> cache invalidates and re-checks.
    checkSpelling.mockClear();
    act(() => {
      useAppStore.setState({ spellLanguages: ['pl', 'en'] });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(checkSpelling).toHaveBeenCalledTimes(5);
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
});
