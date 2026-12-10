import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import type { PageDetail, PageStatsDto } from '@/rpc/protocol';
import { useAppStore } from '@/store/appStore';
import { countFallbackMarkdownStats, StatusBar } from './StatusBar';

function makePage(id: string, content: string): PageDetail {
  return {
    id,
    title: 'Untitled',
    folderId: 'root',
    folderName: 'Notatki',
    mode: 'document',
    favorite: false,
    updatedAt: '12:00',
    tags: [],
    properties: [],
    blocks: [],
    content,
  };
}

function makeStats(pageId: string, words: number, characters: number): PageStatsDto {
  return {
    pageId,
    title: 'Untitled',
    words,
    characters,
    charactersNoSpaces: Math.max(0, characters - Math.max(0, words - 1)),
    readingMinutes: words > 0 ? 1 : 0,
    lines: 1,
    openTasks: 0,
    doneTasks: 0,
    outgoingLinks: 0,
    backlinks: 0,
  };
}

describe('StatusBar word & character counts', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('uses activePageStats from the store when pageId matches activePage', () => {
    useAppStore.setState({
      activeDestination: 'page',
      activePageId: 'Notes/Guide.md',
      activePage: makePage(
        'Notes/Guide.md',
        '---\ntitle: Guide\ntags: [a, b]\n---\n# Heading\n- [ ] raw content that would differ\n',
      ),
      activePageStats: makeStats('Notes/Guide.md', 82, 514),
    });

    render(<StatusBar />);

    expect(screen.getByTestId('statusbar-word-count')).toHaveTextContent('82w · 514c');
  });

  it('ignores stale activePageStats for another page and falls back cleanly', () => {
    useAppStore.setState({
      activeDestination: 'page',
      activePageId: 'Notes/Empty.md',
      activePage: makePage('Notes/Empty.md', '---\ntitle: Untitled\n---\n'),
      activePageStats: makeStats('Notes/Other.md', 99, 600),
    });

    render(<StatusBar />);

    expect(screen.getByTestId('statusbar-word-count')).toHaveTextContent('0w · 0c');
  });

  it('shows 0w · 0c on an empty page with only YAML frontmatter', () => {
    useAppStore.setState({
      activeDestination: 'page',
      activePageId: 'Notes/Untitled.md',
      activePage: makePage('Notes/Untitled.md', '---\ntitle: Untitled\n---\n'),
      activePageStats: null,
    });

    render(<StatusBar />);

    expect(screen.getByTestId('statusbar-word-count')).toHaveTextContent('0w · 0c');
  });

  it('counts Polish diacritics accurately and ignores frontmatter, markdown syntax, and code fences', () => {
    const content = [
      '---',
      'title: Polski test',
      'tasks: ignore',
      '---',
      '# Zażółć gęślą jaźń',
      '',
      '```ts',
      'const ignored = 123;',
      '```',
    ].join('\n');

    useAppStore.setState({
      activeDestination: 'page',
      activePageId: 'Polski.md',
      activePage: makePage('Polski.md', content),
      activePageStats: null,
    });

    render(<StatusBar />);

    // "Zażółć gęślą jaźń" -> 3 words, 17 characters
    expect(screen.getByTestId('statusbar-word-count')).toHaveTextContent('3w · 17c');
    expect(countFallbackMarkdownStats('- [ ] Zażółć **gęślą** [[Cel|jaźń]]')).toEqual({
      words: 3,
      chars: 17,
    });
  });

  it('keeps activePageStats synced in appStore across openPage, savePageContent, and destination switch', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);

    const firstPage = useAppStore.getState().tree?.folders[0]?.pages[0];
    expect(firstPage).toBeTruthy();

    await useAppStore.getState().openPage(firstPage!.id);
    const loadedStats = useAppStore.getState().activePageStats;
    expect(loadedStats).not.toBeNull();
    expect(loadedStats?.pageId).toBe(firstPage!.id);

    render(<StatusBar />);
    expect(screen.getByTestId('statusbar-word-count')).toHaveTextContent(
      `${loadedStats!.words}w · ${loadedStats!.characters}c`,
    );

    await useAppStore
      .getState()
      .savePageContent(firstPage!.id, '---\ntitle: Updated\n---\nZażółć gęślą jaźń\n');
    const savedStats = useAppStore.getState().activePageStats;
    expect(savedStats?.pageId).toBe(firstPage!.id);
    expect(savedStats?.words).toBeGreaterThan(0);

    await useAppStore.getState().navigate({ destination: 'journal' });
    expect(useAppStore.getState().activePageStats).toBeNull();
  });
});
