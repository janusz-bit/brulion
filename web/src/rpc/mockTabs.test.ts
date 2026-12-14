import { describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type NavigateTarget, type UiLanguage } from './index';

// The mock transport's tabs follow brulion-app-shell's `tabs_open` / `tabs_close` / `same_target`
// (rust/crates/brulion-app-shell/src/shell.rs).

async function openAll(client: BrulionClient, targets: NavigateTarget[]) {
  for (const target of targets) {
    await client.call('tabs.open', { target, activate: true });
  }
  return client.call('tabs.state', {});
}

describe('mock transport tabs.open target identity (Rust same_target)', () => {
  it.each<[string, NavigateTarget, NavigateTarget]>([
    [
      'extension views of different extensions',
      { destination: 'extension', extensionId: 'nawyki', viewId: 'główny' },
      { destination: 'extension', extensionId: 'siłownia', viewId: 'główny' },
    ],
    [
      'extension views of one extension',
      { destination: 'extension', extensionId: 'nawyki', viewId: 'tydzień' },
      { destination: 'extension', extensionId: 'nawyki', viewId: 'miesiąc' },
    ],
    [
      'PDF files',
      { destination: 'pdf', filePath: 'Załączniki/umowa-źródłowa.pdf' },
      { destination: 'pdf', filePath: 'Załączniki/żółć.pdf' },
    ],
    [
      'canvases',
      { destination: 'canvas', canvasId: 'Tablice/Plan ćwiczeń.canvas' },
      { destination: 'canvas', canvasId: 'Tablice/Łąka.canvas' },
    ],
    [
      'bases',
      { destination: 'bases', baseId: 'Bazy/Książki.base' },
      { destination: 'bases', baseId: 'Bazy/Gęsi.base' },
    ],
    [
      'web pages',
      { destination: 'webViewer', url: 'https://example.org/zażółć' },
      { destination: 'webViewer', url: 'https://example.org/gęślą' },
    ],
    [
      'tags',
      { destination: 'tags', tag: 'książki' },
      { destination: 'tags', tag: 'ćwiczenia' },
    ],
    [
      'journal days',
      { destination: 'journal', date: '2026-12-13' },
      { destination: 'journal', date: '2026-12-14' },
    ],
    [
      'agent threads',
      { destination: 'agents', project: 'brulion', threadId: 'wątek-1' },
      { destination: 'agents', project: 'brulion', threadId: 'wątek-2' },
    ],
    [
      'code projects',
      { destination: 'projects', project: 'brulion' },
      { destination: 'projects', project: 'źródła' },
    ],
  ])('opens two tabs for distinct %s', async (_label, first, second) => {
    const client = new BrulionClient(createMockTransport());
    const before = (await client.call('tabs.state', {})).tabs.length;

    const state = await openAll(client, [first, second]);

    expect(state.tabs).toHaveLength(before + 2);
    expect(state.tabs.at(-2)?.target).toEqual(first);
    expect(state.tabs.at(-1)?.target).toEqual(second);
    expect(state.activeTabId).toBe(state.tabs.at(-1)?.id);
  });

  it('reuses the tab of an identical target and activates it', async () => {
    const client = new BrulionClient(createMockTransport());
    const pdf: NavigateTarget = { destination: 'pdf', filePath: 'Załączniki/umowa-źródłowa.pdf' };
    const other: NavigateTarget = { destination: 'pdf', filePath: 'Załączniki/żółć.pdf' };

    const state = await openAll(client, [pdf, other, { ...pdf }]);

    const pdfTabs = state.tabs.filter((t) => t.target.filePath === pdf.filePath);
    expect(pdfTabs).toHaveLength(1);
    expect(state.activeTabId).toBe(pdfTabs[0]!.id);
  });

  it('treats a block of an open page as the same target (Rust ignores blockId)', async () => {
    const client = new BrulionClient(createMockTransport());
    const before = (await client.call('tabs.state', {})).tabs.length;

    const state = await openAll(client, [
      { destination: 'page', pageId: 'page-nocny2', blockId: 'blok-ą' },
    ]);

    expect(state.tabs).toHaveLength(before);
    expect(state.activeTabId).toBe('tab-nocny2');
  });
});

describe('mock transport tabs.close (Rust tabs_close)', () => {
  it('refuses to close a pinned tab and returns the unchanged state', async () => {
    const client = new BrulionClient(createMockTransport());
    await client.call('tabs.select', { tabId: 'tab-nocny2' });
    const pinned = await client.call('tabs.pin', { tabId: 'tab-nocny2', pinned: true });

    const closed = await client.call('tabs.close', { tabId: 'tab-nocny2' });

    expect(closed).toEqual(pinned);
    expect(closed.tabs.find((t) => t.id === 'tab-nocny2')?.pinned).toBe(true);
    expect(closed.activeTabId).toBe('tab-nocny2');
  });

  it('closes the tab again once it is unpinned', async () => {
    const client = new BrulionClient(createMockTransport());
    await client.call('tabs.pin', { tabId: 'tab-nocny2', pinned: true });
    await client.call('tabs.pin', { tabId: 'tab-nocny2', pinned: false });

    const closed = await client.call('tabs.close', { tabId: 'tab-nocny2' });

    expect(closed.tabs.some((t) => t.id === 'tab-nocny2')).toBe(false);
  });

  it.each<[UiLanguage, string]>([
    ['en', 'Journal'],
    ['pl', 'Dziennik'],
    ['de', 'Tagebuch'],
  ])('localizes the fallback journal tab after the last close (%s)', async (language, title) => {
    const client = new BrulionClient(createMockTransport({ language }));

    let state = await client.call('tabs.state', {});
    for (const tab of state.tabs) {
      state = await client.call('tabs.close', { tabId: tab.id });
    }

    expect(state.tabs).toEqual([
      { id: 'tab-journal', title, target: { destination: 'journal' } },
    ]);
    expect(state.activeTabId).toBe('tab-journal');
  });

  it('follows a language changed in the settings for the fallback journal tab', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await client.call('settings.set', { patch: { language: 'de' } });

    let state = await client.call('tabs.state', {});
    for (const tab of state.tabs) {
      state = await client.call('tabs.close', { tabId: tab.id });
    }

    expect(state.tabs.map((t) => t.title)).toEqual(['Tagebuch']);
  });
});
