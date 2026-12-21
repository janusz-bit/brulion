import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { normalizePolishCountdown, translate, translatePlural } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type CanvasDocument,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import {
  browserRunWebdavSync,
  browserSendAiMessage,
  browserTestGithubConnection,
  browserTestSyncConnection,
  getBrowserAiConfig,
  getBrowserGithubConfig,
  getBrowserSyncConfig,
  registerActiveBrowserClient,
  saveBrowserSyncConfig,
} from '@/rpc/browserParity';
import { buildAutocompleteOptions } from '@/shell/EditorAutocomplete';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { MediaEmbedTile } from '@/shell/MediaEmbedTiles';
import { slugifyHeading } from '@/shell/OfmBlocks';
import { ShortcutsModal } from '@/shell/ShortcutsModal';
import { SlidesModal } from '@/shell/SlidesModal';
import { mergeTemplateIntoContent } from '@/shell/TemplatePickerModal';
import { validateSimpleYaml } from '@/shell/TypedPropertyRow';
import { parseBrulionDeepLinkUrl } from '@/shell/useNativeAppEvents';
import { useAppStore } from '@/store/appStore';
import { AllPagesView, formatAllPagesTimestamp } from './AllPagesView';
import { appendBaseYamlFilter } from './BasesView';
import { CalendarView } from './CalendarView';
import { CanvasView } from './CanvasView';
import { sanitizeSvgMarkup } from './ChatRichCards';
import { ExtensionsView } from './ExtensionsView';
import { JournalView } from './JournalView';
import { extractHighlightTerms, highlightText } from './SearchView';
import { SettingsSecurityPrivacy } from './SettingsSecurityPrivacy';
import { TagsView } from './TagsView';

describe('Worker 4 regressions — i18n, Antigravity, Views, Editor, Parity & Hotkeys', () => {
  beforeEach(() => {
    localStorage.clear();
    sessionStorage.clear();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    localStorage.clear();
    sessionStorage.clear();
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    delete (window as unknown as Record<string, unknown>).__BRULION_WASM__;
  });

  it('includes Antigravity in EN/PL/DE ACP subtitles and fixes Polish pluralization & countdown grammar', () => {
    expect(translate('en', 'acpLocalAgentsSubtitle')).toContain('Antigravity');
    expect(translate('pl', 'acpLocalAgentsSubtitle')).toContain('Antigravity');
    expect(translate('de', 'acpLocalAgentsSubtitle')).toContain('Antigravity');

    expect(translate('pl', 'searchNotesMatchesCount', {
        notes: translatePlural('pl', 'countNotes', 1),
        matches: translatePlural('pl', 'countMatches', 1),
      })).toBe(
      '1 notatka · 1 dopasowanie',
    );
    expect(translate('pl', 'searchNotesMatchesCount', {
        notes: translatePlural('pl', 'countNotes', 3),
        matches: translatePlural('pl', 'countMatches', 3),
      })).toBe(
      '3 notatki · 3 dopasowania',
    );
    expect(translate('pl', 'searchNotesMatchesCount', {
        notes: translatePlural('pl', 'countNotes', 5),
        matches: translatePlural('pl', 'countMatches', 12),
      })).toBe(
      '5 notatek · 12 dopasowań',
    );
    expect(translate('pl', 'searchNotesMatchesCount', {
        notes: translatePlural('pl', 'countNotes', 22),
        matches: translatePlural('pl', 'countMatches', 24),
      })).toBe(
      '22 notatki · 24 dopasowania',
    );

    expect(normalizePolishCountdown('za 1 dni')).toBe('za 1 dzień');
    expect(normalizePolishCountdown('Przypomnienie za 1 dni o 09:00')).toBe(
      'Przypomnienie za 1 dzień o 09:00',
    );
    expect(normalizePolishCountdown('za 2 dni')).toBe('za 2 dni');
  });

  it('auto-loads the first canvas in CanvasView and allows negative coordinates without clamping', async () => {
    const baseTransport = createMockTransport({ language: 'pl' });
    const mapaDoc: CanvasDocument = {
      id: 'Mapa.canvas',
      title: 'Mapa',
      nodes: [
        {
          id: 'n-neg',
          kind: 'text',
          x: -120,
          y: -80,
          width: 240,
          height: 120,
          text: 'Węzeł ujemny',
        },
      ],
      edges: [],
    };
    const wrapped: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'canvas.list') {
          return {
            canvases: [
              { id: 'Mapa.canvas', name: 'Mapa', path: 'Mapa.canvas', nodeCount: 1, edgeCount: 0 },
            ],
          } as unknown as RpcResult<M>;
        }
        if (method === 'canvas.read') {
          return mapaDoc as unknown as RpcResult<M>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: (l) => baseTransport.subscribe(l),
      dispose: () => baseTransport.dispose?.(),
    };
    const client = new BrulionClient(wrapped);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({ activeCanvas: null });
    });

    render(<CanvasView />);
    const node = await screen.findByTestId('canvas-node-n-neg');
    expect(node).toHaveTextContent('Węzeł ujemny');

    // Select node and nudge left with Shift+ArrowLeft — x must stay negative (-130), never clamped to 0
    fireEvent.pointerDown(node);
    const board = screen.getByTestId('canvas-board');
    fireEvent.keyDown(board, { key: 'ArrowLeft', shiftKey: true });
    await waitFor(() => {
      expect(node.style.left).toBe('-130px');
    });
  });

  it('switches cleanly away from activeTag in TagsView without snapping back', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      const allTags = useAppStore.getState().tags;
      expect(allTags.length).toBeGreaterThanOrEqual(2);
      useAppStore.setState({ activeTag: allTags[0]!.name });
    });
    const [firstTag, secondTag] = useAppStore.getState().tags;
    render(<TagsView />);

    const firstRow = await screen.findByTestId(`tags-node-${firstTag!.name}`);
    const secondRow = await screen.findByTestId(`tags-node-${secondTag!.name}`);
    expect(firstRow).toHaveAttribute('aria-selected', 'true');

    const secondClickable = secondRow.querySelector<HTMLElement>('.tg-node__row') ?? secondRow;
    fireEvent.click(secondClickable);
    await waitFor(() => {
      expect(secondRow).toHaveAttribute('aria-selected', 'true');
      expect(firstRow).toHaveAttribute('aria-selected', 'false');
    });
    expect(useAppStore.getState().activeTag).toBe(secondTag!.name);
  });

  it('folds Polish diacritics/ł in SearchView highlightText and strips Obsidian search operators', () => {
    const terms = extractHighlightTerms('tag:praca path:notatki/ -wyklucz zolc');
    expect(terms).toEqual(['zolc']);

    const { container } = render(<div>{highlightText('To jest żółć i Żółć w tekście', terms)}</div>);
    const marks = Array.from(container.querySelectorAll('mark')).map((m) => m.textContent);
    expect(marks).toEqual(['żółć', 'Żółć']);
  });

  it('handles Logseq ((block-id)), !((block-id)), strict ~~strike~~, brulion:// & .md links, Łódź slug, and /chart table', () => {
    expect(slugifyHeading('Łódź i Źródła')).toBe('lodz-i-zrodla');

    const opened: string[] = [];
    const { container } = render(
      <div>
        <InlineMarkdown
          text="Ref ((blk-123)) embed !((blk-456)) approx ~5 min ~10 min real ~~old~~ link [Note](./other.md) deep [Open](brulion://note?title=Test)"
          onOpenLink={(t) => opened.push(t)}
        />
      </div>,
    );

    // Block ref & embed
    const refBtn = screen.getByTestId('inline-block-ref');
    fireEvent.click(refBtn);
    expect(opened).toContain('#^blk-123');
    expect(screen.getByTestId('ofm-embed-block')).toBeInTheDocument();

    // Only double-tilde renders <del>
    const dels = Array.from(container.querySelectorAll('del')).map((d) => d.textContent);
    expect(dels).toEqual(['old']);

    // Relative .md and brulion:// links render as clickable links
    const mdLink = screen.getByTestId('inline-md-link');
    fireEvent.click(mdLink);
    expect(opened).toContain('other');
    expect(screen.getByTestId('inline-deep-link')).toBeInTheDocument();

    // /chart slash command inserts a valid table + x:/y: chart block
    const opts = buildAutocompleteOptions({
      trigger: { kind: 'slash', start: 0, end: 6, query: 'chart' },
      pages: [],
      tags: [],
      extensions: [],
      todayDate: '2026-12-13',
      t: (k) => translate('en', k),
    });
    const chartOpt = opts.find((o) => o.id === 'slash-chart');
    expect(chartOpt).toBeDefined();
    expect(chartOpt!.insertText).toContain('x: Label');
    expect(chartOpt!.insertText).toContain('y: Value');
    expect(chartOpt!.insertText).not.toContain('labels:');
  });

  it('sanitizes external/javascript SVG hrefs while keeping fragment #id refs and parses brulion://pair deep links', () => {
    const dirty =
      '<svg><defs><linearGradient id="g1"/><linearGradient id="g2" href="#g1"/></defs><a href="https://evil.test"><rect fill="url(#g1)"/></a><linearGradient id="g3" href="javascript:alert(1)"/></svg>';
    const clean = sanitizeSvgMarkup(dirty);
    expect(clean).not.toContain('evil.test');
    expect(clean).not.toContain('javascript:');
    expect(clean).toContain('href="#g1"');

    const parsed = parseBrulionDeepLinkUrl('brulion://pair?host=100.64.0.9&code=987654');
    expect(parsed?.kind).toBe('pair');
    expect(parsed?.host).toBe('100.64.0.9');
    expect(parsed?.code).toBe('987654');
  });

  it('enforces restrictedMode on untrusted extension double-click and hides biometric switch on desktop', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en', platform: 'linux' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.getState().setRestrictedMode(true);
      useAppStore.setState({
        extensions: [
          {
            id: 'untrusted-ext',
            name: 'Untrusted Helper',
            description: 'Third-party plugin',
            enabled: false,
            builtIn: false,
            trusted: false,
            commands: [],
          },
        ],
      });
    });

    // restrictedMode persisted to localStorage
    expect(localStorage.getItem('brulion.restrictedMode')).toBe('true');

    // Double-clicking toggle in ExtensionsView opens approval modal and does NOT enable
    const { container } = render(<ExtensionsView />);
    const row = container.querySelector<HTMLElement>('[data-extension-id="untrusted-ext"]');
    expect(row).not.toBeNull();
    const toggle = within(row!).getByRole('switch');
    fireEvent.click(toggle);
    fireEvent.click(toggle);
    expect(useAppStore.getState().extensionApprovalTarget?.extensionId).toBe('untrusted-ext');
    expect(useAppStore.getState().extensions.find((e) => e.id === 'untrusted-ext')?.enabled).toBe(
      false,
    );
    cleanup();

    // Non-Android platform hides biometricUnlock toggle
    render(<SettingsSecurityPrivacy />);
    expect(screen.queryByTestId('settings-security-biometric')).toBeNull();
  });

  it('fixes browserParity WebDAV PUT error detection, folder URL encoding, non-persisting test calls & GitLab/Forgejo endpoints', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    registerActiveBrowserClient(client);

    // 1. Test connection encodes remoteFolder segments and does NOT persist config
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => {
      return new Response('', { status: 207 });
    });
    const testRes = await browserTestSyncConnection({
      provider: 'webdav',
      serverUrl: 'https://dav.example.com',
      remoteFolder: 'Moje Notatki/2026',
      username: 'jan',
      password: 'pw',
      localFolder: '',
      e2eEnabled: false,
      syncIntervalMinutes: 10,
    });
    expect(testRes.ok).toBe(true);
    expect(testRes.resolvedUrl).toBe('https://dav.example.com/Moje%20Notatki/2026');
    expect(getBrowserSyncConfig().serverUrl).toBe('');

    // 2. Failed WebDAV PUT must NEVER return ok: true
    saveBrowserSyncConfig({
      provider: 'webdav',
      serverUrl: 'https://dav.example.com',
      remoteFolder: 'Vault',
      username: 'jan',
      password: 'pw',
      localFolder: '',
      e2eEnabled: false,
      syncIntervalMinutes: 0,
    });
    fetchSpy.mockImplementation(async (_input, init) => {
      if (init?.method === 'PROPFIND') {
        return new Response('<d:multistatus></d:multistatus>', { status: 207 });
      }
      if (init?.method === 'PUT') {
        return new Response('Forbidden', { status: 403 });
      }
      return new Response('', { status: 200 });
    });
    const failedSync = await browserRunWebdavSync(client);
    expect(failedSync.ok).toBe(false);
    expect(failedSync.error).toMatch(/403/);

    // 3. GitLab and Forgejo hit their proper API paths and do NOT persist config
    const requestedUrls: string[] = [];
    fetchSpy.mockImplementation(async (input) => {
      requestedUrls.push(String(input));
      return new Response(
        JSON.stringify({ path_with_namespace: 'grp/notes', default_branch: 'main' }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    });
    const gl = await browserTestGithubConnection({
      hostKind: 'gitlab',
      apiBaseUrl: 'https://gitlab.example.org',
      owner: 'grp',
      repo: 'notes',
      branch: 'main',
      subdir: '',
    });
    expect(gl.ok).toBe(true);
    expect(requestedUrls[0]).toBe('https://gitlab.example.org/api/v4/projects/grp%2Fnotes');
    expect(getBrowserGithubConfig().owner).toBe('');

    const fj = await browserTestGithubConnection({
      hostKind: 'forgejo',
      apiBaseUrl: 'https://codeberg.org',
      owner: 'jan',
      repo: 'notes',
      branch: 'main',
      subdir: '',
    });
    expect(fj.ok).toBe(true);
    expect(requestedUrls[1]).toBe('https://codeberg.org/api/v1/repos/jan/notes');

    // 4. browserSendAiMessage respects args.model override without persisting override config
    let sentModel = '';
    fetchSpy.mockImplementation(async (_input, init) => {
      const parsed = JSON.parse(String(init?.body ?? '{}')) as { model?: string };
      sentModel = parsed.model ?? '';
      return new Response(
        JSON.stringify({ choices: [{ message: { content: 'OK' } }], model: sentModel }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    });
    const aiRes = await browserSendAiMessage(
      { messages: [{ role: 'user', text: 'Hi' }], model: 'override-model-1' },
      {
        provider: 'openai',
        baseUrl: 'https://api.openai.com/v1',
        model: 'base-model',
        apiKey: 'sk-test',
        systemPrompt: '',
      },
    );
    expect(aiRes.ok).toBe(true);
    expect(sentModel).toBe('override-model-1');
    expect(getBrowserAiConfig().provider).toBe('none');
  });

  it('fixes Bases YAML filter, Unicode YAML keys, Template frontmatter merge, and Slides rich blocks', () => {
    // Bases Add filter appends valid .base YAML instead of Dataview WHERE
    const firstFilter = appendBaseYamlFilter('');
    expect(firstFilter).toBe('filters:\n  and:\n    - status != "done"');
    const secondFilter = appendBaseYamlFilter(firstFilter, 'priority == "high"');
    expect(secondFilter).toContain('    - status != "done"\n    - priority == "high"');
    expect(secondFilter).not.toContain('WHERE');

    // TypedPropertyRow validateSimpleYaml allows Polish/Unicode & quoted keys
    expect(
      validateSimpleYaml('tytuł: Wpis\nźródło: https://example.com\n"klucz: specjalny": 1'),
    ).toEqual({
      valid: true,
    });
    expect(validateSimpleYaml('not a valid yaml line').valid).toBe(false);

    // TemplatePickerModal merges frontmatter cleanly instead of dumping --- mid-note
    const merged = mergeTemplateIntoContent(
      '---\ntitle: Istniejąca\n---\n\nTreść strony',
      '---\ntitle: Szablon\nstatus: draft\n---\n\n## Sekcja',
    );
    expect(merged.startsWith('---\n')).toBe(true);
    expect(merged).toContain('title: Istniejąca');
    expect(merged).toContain('status: draft');
    expect(merged).toContain('Treść strony\n\n## Sekcja');
    expect(merged.match(/^---$/gm)?.length).toBe(2);

    // SlidesModal renders code, table, callout, blockquote, math, and ordered list
    const slideMd = [
      '# Slide 1',
      '```ts',
      'const x = 42;',
      '```',
      '| Kolumna | Wartość |',
      '| --- | --- |',
      '| A | 1 |',
      '> [!tip] Wskazówka',
      '> Treść wskazówki',
      '',
      '> Zwykły cytat',
      '$$E = mc^2$$',
      '1. Pierwszy',
      '2. Drugi',
    ].join('\n');
    render(<SlidesModal open title="Prezentacja" markdown={slideMd} onClose={() => {}} />);
    expect(screen.getByTestId('slides-code-block')).toHaveTextContent('const x = 42;');
    expect(screen.getByTestId('slides-table')).toHaveTextContent('Kolumna');
    expect(screen.getByTestId('slides-callout')).toHaveTextContent('Wskazówka');
    expect(screen.getByTestId('slides-blockquote')).toHaveTextContent('Zwykły cytat');
    expect(screen.getByTestId('slides-math-block')).toBeInTheDocument();
    expect(screen.getByTestId('slides-ol')).toHaveTextContent('Pierwszy');
  });

  it('wires JournalView missed-reminder Snooze to reminders.snooze RPC', async () => {
    const rpcCalls: Array<{ method: string; params: unknown }> = [];
    const baseTransport = createMockTransport({ language: 'pl' });
    const spyTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push({ method: String(method), params });
        return baseTransport.call(method, params);
      },
      subscribe: (l) => baseTransport.subscribe(l),
      dispose: () => baseTransport.dispose?.(),
    };
    const client = new BrulionClient(spyTransport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<JournalView />);
    const reviewBtn = await screen.findByTestId('journal-missed-review');
    fireEvent.click(reviewBtn);
    const snoozeBtn = await screen.findByTestId('journal-missed-snooze-missed-1');
    fireEvent.click(snoozeBtn);
    await waitFor(() => {
      expect(rpcCalls.some((c) => c.method === 'reminders.snooze')).toBe(true);
    });
  });

  it('formats AllPages locally with natural Polish sort and scopes brulion:media-seek to target src', async () => {
    const sampleDate = new Date(2026, 4, 15, 14, 5);
    expect(formatAllPagesTimestamp(sampleDate.getTime(), '')).toBe('2026-05-15 14:05');

    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({
        tree: {
          favorites: [],
          openTasks: 0,
          overdueTasks: 0,
          recent: [],
          totalPages: 2,
          folders: [
            {
              id: 'pages',
              name: 'Strony',
              pageCount: 2,
              pages: [
                {
                  id: 'p10',
                  title: 'Notatka 10',
                  folderId: 'pages',
                  folderName: 'Strony',
                  updatedAt: '',
                  openTasks: 0,
                  overdueTasks: 0,
                },
                {
                  id: 'p2',
                  title: 'Notatka 2',
                  folderId: 'pages',
                  folderName: 'Strony',
                  updatedAt: '',
                  openTasks: 0,
                  overdueTasks: 0,
                },
              ],
            },
          ],
        },
        pagesMeta: [],
      });
    });

    render(<AllPagesView />);
    const listbox = await screen.findByRole('listbox');
    const rowEls = within(listbox).getAllByRole('option');
    expect(rowEls[0]).toHaveTextContent('Notatka 2');
    expect(rowEls[1]).toHaveTextContent('Notatka 10');
    cleanup();

    render(
      <div>
        <MediaEmbedTile index={0} kind="audio" src="/a.mp3" name="a.mp3" />
        <MediaEmbedTile index={1} kind="audio" src="/b.mp3" name="b.mp3" />
      </div>,
    );
    const playerA = screen.getByTestId('media-embed-player-0') as HTMLAudioElement;
    const playerB = screen.getByTestId('media-embed-player-1') as HTMLAudioElement;
    playerA.play = vi.fn(() => Promise.resolve());
    playerB.play = vi.fn(() => Promise.resolve());
    act(() => {
      window.dispatchEvent(
        new CustomEvent('brulion:media-seek', { detail: { seconds: 45, src: '/b.mp3' } }),
      );
    });
    expect(playerA.currentTime).toBe(0);
    expect(playerB.currentTime).toBe(45);
  });

  it('opens monthly/weekly notes from CalendarView header & week numbers and resolves kebab-case hotkeys in ShortcutsModal', async () => {
    const rpcCalls: Array<{ method: string; params: unknown }> = [];
    const baseTransport = createMockTransport({ language: 'pl' });
    const spyTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push({ method: String(method), params });
        return baseTransport.call(method, params);
      },
      subscribe: (l) => baseTransport.subscribe(l),
      dispose: () => baseTransport.dispose?.(),
    };
    const client = new BrulionClient(spyTransport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<CalendarView />);
    const monthBtn = await screen.findByTestId('calendar-month-note-btn');
    fireEvent.click(monthBtn);
    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'periodic.open' &&
            (c.params as { period?: string })?.period === 'monthly',
        ),
      ).toBe(true);
    });
    const weekBtn = document.querySelector<HTMLButtonElement>('.calendar-weeknum');
    expect(weekBtn).not.toBeNull();
    fireEvent.click(weekBtn!);
    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'periodic.open' && (c.params as { period?: string })?.period === 'weekly',
        ),
      ).toBe(true);
    });
    cleanup();

    await act(async () => {
      useAppStore.setState({
        shortcutsOpen: true,
        hotkeys: [{ commandId: 'open-docs', keys: 'Ctrl+Alt+D' }],
      });
    });
    render(<ShortcutsModal />);
    const modal = await screen.findByTestId('shortcuts-modal');
    expect(within(modal).getByText('D')).toBeInTheDocument();
    expect(within(modal).getByText('W')).toBeInTheDocument();
    expect(within(modal).getByText('M')).toBeInTheDocument();
  });
});
