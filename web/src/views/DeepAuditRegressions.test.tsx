import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type CalDavConfigDto,
  type ExternalCalendarEventDto,
  type FlashcardItem,
  type GymSummaryResult,
  type RichBaseBlock,
  type TagEntry,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer } from './BasesView';
import { CalendarWeekGrid } from './CalendarWeekGrid';
import { sanitizeSvgMarkup } from './ChatRichCards';
import { buildHunkPatch } from './CodeView';
import { FlashcardsView } from './FlashcardsView';
import { formatGymExerciseLine, formatGymSetsSpec, GymView } from './GymView';
import { matchesGlobPattern } from './m10a/code/CodeModals';
import { accountsFromConfig, buildCalDavSavePayload } from './SettingsCalDavCard';
import { TagsView } from './TagsView';
import { normalizeWebViewerUrl } from './WebViewerView';

describe('Deep Audit Regressions', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState(initialState, true);
  });

  afterEach(() => {
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  describe('1. ChatRichCards SVG XSS sanitizer', () => {
    it('strips scripts, foreignObject, use, animate, event handlers, and dangerous hrefs while preserving safe SVG geometry', () => {
      const malicious = [
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80" onload="alert(1)">',
        '  <script>alert("xss")</script>',
        '  <iframe src="https://evil.example"></iframe>',
        '  <foreignObject width="100" height="50"><body xmlns="http://www.w3.org/1999/xhtml"><img src="x" onerror="alert(2)"/></body></foreignObject>',
        '  <use href="https://evil.example/sprite.svg#x" />',
        '  <animate attributeName="x" from="0" to="10" />',
        '  <set attributeName="fill" to="red" />',
        '  <handler>alert(3)</handler>',
        '  <g onclick="alert(4)">',
        '    <rect x="4" y="4" width="40" height="20" fill="currentColor" onmouseover="alert(5)" />',
        '    <path d="M0 0 L10 10" stroke="currentColor" />',
        '    <text x="10" y="40">Safe diagram</text>',
        '    <a href="javascript:alert(6)"><rect width="5" height="5" /></a>',
        '  </g>',
        '</svg>',
      ].join('\n');

      const cleaned = sanitizeSvgMarkup(malicious);
      expect(cleaned).toContain('<svg');
      expect(cleaned).toContain('<rect');
      expect(cleaned).toContain('<path');
      expect(cleaned).toContain('Safe diagram');
      expect(cleaned.toLowerCase()).not.toContain('<script');
      expect(cleaned.toLowerCase()).not.toContain('<iframe');
      expect(cleaned.toLowerCase()).not.toContain('foreignobject');
      expect(cleaned.toLowerCase()).not.toContain('<use');
      expect(cleaned.toLowerCase()).not.toContain('<animate');
      expect(cleaned.toLowerCase()).not.toContain('<set');
      expect(cleaned.toLowerCase()).not.toContain('<handler');
      expect(cleaned.toLowerCase()).not.toContain('onload');
      expect(cleaned.toLowerCase()).not.toContain('onclick');
      expect(cleaned.toLowerCase()).not.toContain('onmouseover');
      expect(cleaned.toLowerCase()).not.toContain('onerror');
      expect(cleaned.toLowerCase()).not.toContain('javascript:');
    });

    it('rejects non-SVG roots and malformed XML', () => {
      expect(sanitizeSvgMarkup('<div><script>alert(1)</script></div>')).toBe('');
      expect(sanitizeSvgMarkup('<svg><unclosed>')).toBe('');
    });
  });

  describe('2. CodeView partial unstage patch builder & CodeModals glob & WebViewer URL', () => {
    const hunkHeader = '@@ -10,4 +10,4 @@';
    const mixedLines = [
      { kind: 'ctx', prefix: ' ', text: 'const a = 1;' },
      { kind: 'del', prefix: '-', text: 'const old1 = 1;' },
      { kind: 'del', prefix: '-', text: 'const old2 = 2;' },
      { kind: 'add', prefix: '+', text: 'const new1 = 10;' },
      { kind: 'add', prefix: '+', text: 'const new2 = 20;' },
      { kind: 'ctx', prefix: ' ', text: 'return a;' },
    ];

    it('builds valid reverse patch when partially unstaging an added line in a mixed hunk', () => {
      // Unstage only index 3 (+new1): unselected +new2 becomes context (' '), unselected -old1/-old2 are omitted.
      const patch = buildHunkPatch('src/app.ts', hunkHeader, mixedLines, new Set([3]), true);
      expect(patch).toContain('@@ -10,3 +10,4 @@');
      expect(patch).toContain(' const a = 1;');
      expect(patch).toContain('+const new1 = 10;');
      expect(patch).toContain(' const new2 = 20;');
      expect(patch).toContain(' return a;');
      expect(patch).not.toContain('const old1');
      expect(patch).not.toContain('const old2');
    });

    it('builds valid reverse patch when partially unstaging a deleted line in a mixed hunk', () => {
      // Unstage only index 1 (-old1): unselected -old2 omitted, unselected +new1/+new2 become context (' ').
      const patch = buildHunkPatch('src/app.ts', hunkHeader, mixedLines, new Set([1]), true);
      expect(patch).toContain('@@ -10,5 +10,4 @@');
      expect(patch).toContain('-const old1 = 1;');
      expect(patch).toContain(' const new1 = 10;');
      expect(patch).toContain(' const new2 = 20;');
      expect(patch).not.toContain('const old2');
    });

    it('builds valid forward patch when partially staging an added line in a mixed hunk', () => {
      const patch = buildHunkPatch('src/app.ts', hunkHeader, mixedLines, new Set([3]), false);
      expect(patch).toContain('@@ -10,4 +10,5 @@');
      expect(patch).toContain(' const old1 = 1;');
      expect(patch).toContain(' const old2 = 2;');
      expect(patch).toContain('+const new1 = 10;');
      expect(patch).not.toContain('const new2');
    });

    it('matches glob wildcards properly in CodeSearchPanel', () => {
      expect(matchesGlobPattern('web/src/views/CodeView.tsx', '*.tsx')).toBe(true);
      expect(matchesGlobPattern('web/src/views/CodeView.ts', '*.tsx')).toBe(false);
      expect(matchesGlobPattern('web/src/views/CodeView.tsx', 'web/**/*.tsx')).toBe(true);
      expect(matchesGlobPattern('rust/src/main.rs', '*.ts, *.rs')).toBe(true);
    });

    it('blocks javascript: and data: protocols in WebViewerView URL normalizer', () => {
      expect(normalizeWebViewerUrl('javascript:alert(1)')).toBe('');
      expect(normalizeWebViewerUrl('data:text/html,<script>alert(1)</script>')).toBe('');
      expect(normalizeWebViewerUrl('example.com/docs')).toBe('https://example.com/docs');
      expect(normalizeWebViewerUrl('https://brulion.app/help')).toBe('https://brulion.app/help');
    });
  });

  describe('3. GymView edited set weights & reps persistence', () => {
    it('formats edited sets and markdown lines with Rust gym.rs compatible syntax', () => {
      const spec = formatGymSetsSpec(
        [
          { weight: 82.5, reps: 8, done: true },
          { weight: 82.5, reps: 8, done: true },
          { weight: 85, reps: 6, done: false },
        ],
        'kg',
      );
      expect(spec).toBe('82.5 kg 2×8; 85 kg × 6');
      expect(
        formatGymExerciseLine(
          '- [ ] [[Bench Press]] 80 kg 2×8 — felt strong',
          'Bench Press',
          [
            { weight: 82.5, reps: 8, done: true },
            { weight: 85, reps: 6, done: true },
          ],
          'kg',
          true,
        ),
      ).toBe('- [x] [[Bench Press]] 82.5 kg × 8; 85 kg × 6 — felt strong');
    });

    it('persists edited set weights to the journal note when finishing a workout', async () => {
      const transport = createMockTransport();
      const client = new BrulionClient(transport);
      const originalMarkdown = [
        '# 2026-12-12',
        '## Siłownia',
        '- [ ] [[Bench Press]] 80 kg 2×8',
      ].join('\n');

      const originalCall = client.call.bind(client);
      vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
        if (method === 'page.read') {
          return {
            id: 'journal-2026-12-12',
            title: '2026-12-12',
            path: 'journals/2026-12-12.md',
            content: originalMarkdown,
            blocks: [],
          };
        }
        return originalCall(method as never, params as never);
      }) as typeof client.call);

      const savePageContent = vi.fn().mockResolvedValue(undefined);
      const loadGymSummary = vi.fn().mockResolvedValue(undefined);

      const gymSummary = {
        today: '2026-12-12',
        unit: 'kg',
        todayWorkouts: [
          {
            date: '2026-12-12',
            pageId: 'journal-2026-12-12',
            planName: 'Push Day',
            exercises: [
              {
                id: 'ex-bench',
                name: 'Bench Press',
                pageId: 'journal-2026-12-12',
                line: 2,
                done: false,
                sets: [
                  { weight: 80, reps: 8, done: false },
                  { weight: 80, reps: 8, done: false },
                ],
                volume: 1280,
                topWeight: 80,
                est1Rm: 101.3,
              },
            ],
            totalVolume: 1280,
            totalSets: 2,
            completedSets: 0,
          },
        ],
        recentWorkouts: [],
        plans: [],
        personalRecords: [],
        progress: [],
        weeklyVolume: [],
        bodyWeights: [],
      } as unknown as GymSummaryResult;

      useAppStore.setState({
        client,
        language: 'en',
        extensions: [
          {
            id: 'ext-gym',
            name: 'Gym',
            description: 'Workout log',
            enabled: true,
            builtIn: true,
            trusted: true,
            commands: [],
          },
        ],
        gymSummary,
        savePageContent,
        loadGymSummary,
      });

      render(<GymView />);

      // First incomplete exercise is auto-expanded; increment Set 1 weight (+2.5 kg -> 82.5 kg)
      const incBtn = await screen.findByTestId('gym-set-weight-inc-ex-bench-1');
      fireEvent.click(incBtn);

      // Finish workout -> must flush edited 82.5 kg to journal note via savePageContent!
      fireEvent.click(screen.getByTestId('gym-finish-workout-btn'));

      await waitFor(() => {
        expect(savePageContent).toHaveBeenCalled();
      });
      const lastCall = savePageContent.mock.calls.at(-1)!;
      expect(lastCall[0]).toBe('journal-2026-12-12');
      expect(lastCall[1]).toContain('- [x] [[Bench Press]] 82.5 kg × 8; 80 kg × 8');
    });
  });

  describe('4. SettingsCalDavCard primary deletion & label preservation', () => {
    const baseCfg: CalDavConfigDto = {
      enabled: true,
      serverUrl: 'https://primary.example/dav',
      username: 'primary-user',
      hasPassword: true,
      emailAddresses: ['primary@example.com'],
      calendarUrl: 'https://primary.example/dav/cal/',
      taskListUrl: '',
      icsFeedUrls: [],
      syncTasksBidirectional: false,
      alarmsEnabled: true,
      lastSyncedAt: '',
      extraAccounts: [
        {
          id: 'acct-work',
          label: 'Work Nextcloud',
          enabled: true,
          serverUrl: 'https://work.example/dav',
          username: 'jan@work.example',
          hasPassword: true,
          calendarUrl: 'https://work.example/dav/cal/',
          calendarName: 'Work',
          taskListUrl: '',
          syncTasksBidirectional: false,
          alarmsEnabled: true,
          emailAddresses: ['jan@work.example'],
        },
      ],
    };

    it('preserves surviving extra account id, password reference, and label when primary account is removed', () => {
      const accounts = accountsFromConfig(baseCfg);
      expect(accounts).toHaveLength(2);
      const surviving = accounts.filter((a) => a.id !== 'a-primary');
      const payload = buildCalDavSavePayload(surviving, '');

      // Orphaned primary slot is cleared (so deleted primary password cannot leak onto work account)
      expect(payload.serverUrl).toBe('');
      expect(payload.username).toBe('');
      expect(payload.clearPassword).toBe(true);
      expect(payload.enabled).toBe(true);

      // Surviving work account remains in extraAccounts with its id and label intact, and password untouched
      expect(payload.extraAccounts).toHaveLength(1);
      expect(payload.extraAccounts![0]).toMatchObject({
        id: 'acct-work',
        label: 'Work Nextcloud',
        serverUrl: 'https://work.example/dav',
        password: null,
        clearPassword: false,
      });
    });

    it('includes primary label in buildCalDavSavePayload when primary is kept', () => {
      const accounts = accountsFromConfig(baseCfg);
      accounts[0]!.label = 'Personal iCloud';
      const payload = buildCalDavSavePayload(accounts, '');
      expect(payload.label).toBe('Personal iCloud');
      expect(payload.clearPassword).toBe(false);
    });
  });

  describe('5. BasesView mobile overflow & Polish i18n', () => {
    it('keeps view-type tabs horizontally scrollable in views-polish.css', () => {
      const css = readFileSync(
        resolve(__dirname, '../styles/views-polish.css'),
        'utf-8',
      );
      expect(css).toMatch(/\.base-card__tabs\s*\{[^}]*overflow-x:\s*auto/s);
      expect(css).toMatch(/\.base-card__tabs\s*\{[^}]*max-width:\s*100%/s);
    });

    it('localizes default All Notes title, column headers, and calendar weekdays in Polish', () => {
      useAppStore.setState({ language: 'pl' });

      const sampleBlock: RichBaseBlock = {
        index: 0,
        startLine: 0,
        title: 'All Notes',
        kind: 'table',
        activeView: 0,
        limited: false,
        total: 1,
        views: [
          { index: 0, name: 'All Notes', kind: 'table' },
          { index: 1, name: 'Kalendarz', kind: 'calendar' },
        ],
        columns: [
          { id: 'file.name', property: 'file.name', label: 'Name', typeName: 'text', editable: false },
          { id: 'file.folder', property: 'file.folder', label: 'Folder', typeName: 'text', editable: false },
          { id: 'file.tags', property: 'file.tags', label: 'Tags', typeName: 'tags', editable: false },
        ],
        groups: [],
        rows: [
          {
            path: 'Notatki/Plan.md',
            title: 'Plan',
            date: '2026-12-12',
            cells: [
              { text: 'Plan', markdown: 'Plan', empty: false, error: false },
              { text: 'Notatki', markdown: 'Notatki', empty: false, error: false },
              { text: '#work', markdown: '#work', empty: false, error: false },
            ],
          },
        ],
      };

      const { rerender } = render(
        <BaseBlockRenderer
          block={sampleBlock}
          onSelectView={() => {}}
          onOpenPage={() => {}}
        />,
      );

      // Default base title & column headers are localized to Polish
      expect(screen.getAllByText('Wszystkie notatki').length).toBeGreaterThanOrEqual(1);
      expect(screen.queryByText('All Notes')).toBeNull();
      const table = screen.getByTestId('base-table-view');
      expect(within(table).getByText('Nazwa')).toBeInTheDocument();
      expect(within(table).getByText('Tagi')).toBeInTheDocument();

      // Switch to Calendar view and verify Polish weekday headers (Pn, Wt) instead of M, T, W
      rerender(
        <BaseBlockRenderer
          block={{ ...sampleBlock, kind: 'calendar', activeView: 1 }}
          onSelectView={() => {}}
          onOpenPage={() => {}}
        />,
      );
      const cal = screen.getByTestId('base-calendar-view');
      expect(within(cal).getByText('Pn')).toBeInTheDocument();
      expect(within(cal).getByText('Wt')).toBeInTheDocument();
    });
  });

  describe('6. CalendarWeekGrid midnight 00:00 timed event handling', () => {
    it('renders a 00:00 event in the timed grid instead of the all-day bar', () => {
      const weekDays = [
        '2026-12-14',
        '2026-12-15',
        '2026-12-16',
        '2026-12-17',
        '2026-12-18',
        '2026-12-19',
        '2026-12-20',
      ];
      const midnightEvent: ExternalCalendarEventDto = {
        id: 'ev-midnight',
        uid: 'uid-midnight',
        title: 'Midnight Deployment',
        date: '2026-12-14',
        endDate: '2026-12-14',
        startTime: '00:00',
        endTime: '01:00',
        allDay: false,
        calendarName: 'Ops',
        location: '',
        description: '',
        readOnly: false,
      };

      render(
        <CalendarWeekGrid
          weekDays={weekDays}
          today="2026-12-14"
          selectedDate="2026-12-14"
          items={[]}
          externalEvents={[midnightEvent]}
          weekdayShortLabels={['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']}
          isMobileShell={false}
          activeEventId={null}
          onSelectDate={() => {}}
          onOpenDayView={() => {}}
          onOpenPage={() => {}}
          onSelectEvent={() => {}}
          onCreateAtSlot={() => {}}
          onSwipePeriod={() => {}}
        />,
      );

      // Must appear as a timed event block (calendar-event-block), NOT an all-day pill (calendar-external-event)
      expect(screen.getAllByTestId('calendar-event-block')).toHaveLength(1);
      expect(screen.getByTestId('calendar-event-block')).toHaveTextContent('Midnight Deployment');
      expect(screen.queryByTestId('calendar-external-event')).toBeNull();
    });
  });

  describe('7. TagsView collapse all & renameNested forwarding', () => {
    const sampleTags: TagEntry[] = [
      { name: 'rust', count: 2, pageIds: ['p1'] },
      { name: 'rust/wasm', count: 3, parent: 'rust', pageIds: ['p1'] },
      { name: 'brulion/ui', count: 1, parent: 'brulion', pageIds: ['p2'] },
    ];

    it('stays collapsed when clicking Collapse all instead of immediately re-expanding', async () => {
      const client = new BrulionClient(createMockTransport());
      useAppStore.setState({
        client,
        language: 'en',
        tags: sampleTags,
      });

      render(<TagsView />);

      // Auto-expanded on initial load
      expect(await screen.findByTestId('tags-node-rust__wasm')).toBeInTheDocument();

      // Click Collapse all -> child must disappear and stay collapsed
      fireEvent.click(screen.getByTestId('tags-collapse-all'));
      await waitFor(() => {
        expect(screen.queryByTestId('tags-node-rust__wasm')).toBeNull();
      });
    });

    it('passes renameNested boolean to renameTag when renaming a parent tag', async () => {
      const client = new BrulionClient(createMockTransport());
      const renameTag = vi.fn().mockResolvedValue(undefined);
      useAppStore.setState({
        client,
        language: 'en',
        tags: sampleTags,
        renameTag,
      });

      render(<TagsView />);

      // Select 'rust' tag and click its rename button
      fireEvent.click(await screen.findByTestId('tags-node-rust'));
      fireEvent.click(await screen.findByTestId('tags-rename-btn'));

      const dialog = await screen.findByTestId('tags-rename-dialog');
      const input = within(dialog).getByTestId('tags-rename-input');
      fireEvent.change(input, { target: { value: 'systems' } });

      // Nested checkbox defaults to checked for parent tags with children
      const nestedCheck = within(dialog).getByTestId('tags-rename-nested-check') as HTMLInputElement;
      expect(nestedCheck.checked).toBe(true);

      fireEvent.click(within(dialog).getByTestId('tags-rename-confirm'));
      await waitFor(() => {
        expect(renameTag).toHaveBeenCalledWith('rust', 'systems', true);
      });
    });
  });

  describe('8. FlashcardsView rating reset on Again', () => {
    it('clears flipped state when rating Again so the same card is not stuck showing the answer', async () => {
      const client = new BrulionClient(createMockTransport());
      const dueCard: FlashcardItem = {
        id: 'card-1',
        deck: 'General',
        front: 'What is 2 + 2?',
        back: '4',
        pageId: 'p1',
        intervalDays: 0,
        intervalPreviews: [1, 2, 4, 7],
        reps: 0,
        state: 'new',
      };

      const reviewFlashcard = vi.fn().mockResolvedValue(undefined);
      useAppStore.setState({
        client,
        language: 'en',
        extensions: [
          {
            id: 'ext-flashcards',
            name: 'Flashcards',
            description: 'SRS',
            enabled: true,
            builtIn: true,
            trusted: true,
            commands: [],
          },
        ],
        flashcards: [dueCard],
        flashcardsDecks: [
          { id: 'General', name: 'General', depth: 0, totalCount: 1, dueCount: 1, newCount: 1 },
        ],
        flashcardsDueCount: 1,
        flashcardsReviewedToday: 0,
        loadFlashcards: vi.fn().mockResolvedValue(undefined),
        loadFlashcardsStats: vi.fn().mockResolvedValue(undefined),
        loadFlashcardsSettings: vi.fn().mockResolvedValue(undefined),
        reviewFlashcard,
      });

      render(<FlashcardsView />);

      // Card starts front-only
      expect(await screen.findByTestId('flashcard-front')).toHaveTextContent('What is 2 + 2?');
      expect(screen.queryByTestId('flashcard-back')).toBeNull();

      // Reveal answer using Show answer button
      fireEvent.click(screen.getByRole('button', { name: /Show answer/i }));
      expect(await screen.findByTestId('flashcard-back')).toHaveTextContent('4');

      // Rate "Again" (rating = 1); the same card stays at index 0 in dueCards -> must flip back!
      fireEvent.click(screen.getByTestId('flashcard-rate-1'));

      await waitFor(() => {
        expect(reviewFlashcard).toHaveBeenCalledWith('card-1', 1);
        expect(screen.queryByTestId('flashcard-back')).toBeNull();
      });
    });
  });
});
