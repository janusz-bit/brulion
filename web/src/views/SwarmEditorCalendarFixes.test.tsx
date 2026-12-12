import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { DateChipMenu, isValidRecurrenceRule } from '@/shell/DateChipMenu';
import {
  buildAutocompleteOptions,
  detectAutocompleteTrigger,
  localDateTimePlusHour,
} from '@/shell/EditorAutocomplete';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { isFlashcardDeckTags, markdownToPreviewText } from '@/shell/plainText';
import { useAppStore } from '@/store/appStore';
import { AllPagesView } from './AllPagesView';
import { SettingsCalDavCard } from './SettingsCalDavCard';

type Intercept = (
  method: RpcMethodName,
  params: unknown,
  next: () => Promise<unknown>,
) => Promise<unknown> | undefined;

/** The mock shell, with some calls answered (or held, or failed) by the test. */
function wrapTransport(intercept: Intercept, platform: 'web' | 'linux' = 'web'): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const next = () => base.call(method, params);
      const answered = intercept(method, params, next);
      if (answered) return (await answered) as RpcResult<M>;
      return next();
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function setViewport(width: number, height = 900) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', {
    writable: true,
    configurable: true,
    value: height,
  });
  window.dispatchEvent(new Event('resize'));
}

async function bootApp(transport: RpcTransport) {
  setViewport(1280);
  const client = new BrulionClient(transport);
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return client;
}

async function openPage(pageId: string) {
  await act(async () => {
    await useAppStore.getState().openPage(pageId);
  });
  return screen.findByTestId('page-view');
}

function focusBlock(container: HTMLElement, blockId: string): HTMLTextAreaElement {
  const row = container.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`);
  if (!row) throw new Error(`Block row not found: ${blockId}`);
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  const input = row.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`);
  if (!input) throw new Error(`Block input not found: ${blockId}`);
  return input;
}

function typeInto(input: HTMLTextAreaElement, value: string, caret = value.length) {
  fireEvent.change(input, { target: { value, selectionStart: caret, selectionEnd: caret } });
  input.setSelectionRange(caret, caret);
  fireEvent.select(input);
}

const blockText = (blockId: string) =>
  useAppStore.getState().activePage?.blocks.find((b) => b.id === blockId)?.text;

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  delete (window as unknown as Record<string, unknown>).__BRULION_WASM__;
});

describe('P1-6: `::` is a flashcard only in a deck note', () => {
  it('draws `key::value` as text outside a deck, as a card inside one', () => {
    const { rerender } = render(<InlineMarkdown text="Stolica Peru::Lima" />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();
    expect(document.body.textContent).toContain('Stolica Peru::Lima');

    rerender(<InlineMarkdown text="Stolica Peru::Lima" flashcardDeck />);
    expect(screen.getByTestId('inline-flashcard')).toBeInTheDocument();

    rerender(<InlineMarkdown text="dom::house" flashcardDeck />);
    expect(screen.getByTestId('inline-flashcard')).toBeInTheDocument();
  });

  it('never makes a card of a property line, an Anki cloze or a code path, even in a deck', () => {
    const { rerender } = render(<InlineMarkdown text="Stolica:: Warszawa" flashcardDeck />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();

    rerender(<InlineMarkdown text="id:: 64a1" flashcardDeck />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();

    rerender(<InlineMarkdown text="Żółw to {{c1::żółw::zwierzę}} w skorupie" flashcardDeck />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();

    rerender(<InlineMarkdown text="Use std::vector for this" flashcardDeck />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();

    rerender(<InlineMarkdown text="Call Vec::new() first" flashcardDeck />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();

    rerender(<InlineMarkdown text="a::b::c path" flashcardDeck />);
    expect(screen.queryByTestId('inline-flashcard')).toBeNull();
  });

  it('reads deck tags as §15 says (sub-tags, any case, Logseq card)', () => {
    expect(isFlashcardDeckTags(['#Fiszki'])).toBe(true);
    expect(isFlashcardDeckTags(['flashcards/hiszpański'])).toBe(true);
    expect(isFlashcardDeckTags(['card'])).toBe(true);
    expect(isFlashcardDeckTags(['notatki', 'cardio'])).toBe(false);
    expect(isFlashcardDeckTags([])).toBe(false);
  });

  it('draws a block of an ordinary page with `::` as plain text in the outliner', async () => {
    await bootApp(createMockTransport({ language: 'en' }));
    const pageView = await openPage('page-nocny2');
    const input = focusBlock(pageView, 'p-n2-3');
    fireEvent.change(input, { target: { value: 'Czas::pieniądz' } });
    fireEvent.blur(input);
    await waitFor(() => {
      expect(pageView.querySelector('[data-block-id="p-n2-3"]')?.textContent).toContain(
        'Czas::pieniądz',
      );
    });
    expect(within(pageView).queryByTestId('inline-flashcard')).toBeNull();
  });
});

describe('P1-6: local dates and block ids in previews', () => {
  const realTz = process.env.TZ;
  afterEach(() => {
    process.env.TZ = realTz;
  });

  it('expands {{date}} to the local day, not the UTC one', () => {
    // UTC+14: at 09:00 local on the 12th it is still the 11th in UTC.
    process.env.TZ = 'Pacific/Kiritimati';
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 11, 12, 9, 0));
    expect(new Date().toISOString().slice(0, 10)).toBe('2026-12-11');
    useAppStore.setState({
      userMacros: [
        {
          id: 'm-dzis',
          name: 'dzis',
          trigger: 'dzis',
          body: 'Dziś: {{date}}',
          builtIn: false,
          description: '',
          updatedAtMs: 0,
        },
      ],
    });
    render(<InlineMarkdown text="{{dzis}}" />);
    expect(screen.getByTestId('macro-chip')).toHaveTextContent('Dziś: 2026-12-12');
  });

  it('drops a trailing ^block-id from preview text', () => {
    expect(markdownToPreviewText('Zażółć gęślą jaźń ^abc123')).toBe('Zażółć gęślą jaźń');
    expect(markdownToPreviewText('**Ważne** zadanie ^task-1  ')).toBe('Ważne zadanie');
    // Not an anchor: a caret inside a word, or math.
    expect(markdownToPreviewText('x^2 + y^2')).toBe('x^2 + y^2');
  });
});

describe('P1-7 / P2-6: date autocomplete', () => {
  const t = (key: string) => key;

  it('closes the date trigger once a whole date (and a reminder’s time) is typed', () => {
    expect(detectAutocompleteTrigger('Opłacić czynsz 📅 2026-12-20', 30)?.kind).not.toBe('date');
    expect(detectAutocompleteTrigger('Spotkanie ⏰ 2026-12-20 16:00', 99)?.kind).not.toBe('date');
    // A reminder with only its date still offers times.
    expect(detectAutocompleteTrigger('Spotkanie ⏰ 2026-12-20', 99)?.kind).toBe('date');
    expect(detectAutocompleteTrigger('Opłacić 📅 jutro', 99)?.kind).toBe('date');
  });

  it('keeps the time a phrase gave in the reminder it inserts', () => {
    const trigger = detectAutocompleteTrigger('Spotkanie ⏰ jutro o 16', 99)!;
    const options = buildAutocompleteOptions({
      trigger,
      pages: [],
      tags: [],
      extensions: [],
      todayDate: '2026-12-07',
      t,
      parsedDateIso: '2026-12-08',
      parsedDateTime: '16:00',
    });
    expect(options[0]?.insertText).toBe('⏰ 2026-12-08 16:00 ');
  });

  it('"In 1 hour" at 23:30 is tomorrow 00:30', () => {
    const late = new Date(2026, 11, 12, 23, 30).getTime();
    expect(localDateTimePlusHour(late)).toEqual({ date: '2026-12-13', time: '00:30' });
    const trigger = detectAutocompleteTrigger('Zadzwonić ⏰ ', 99)!;
    const options = buildAutocompleteOptions({
      trigger,
      pages: [],
      tags: [],
      extensions: [],
      todayDate: '2026-12-12',
      t,
      nowMs: late,
    });
    expect(options.find((o) => o.id === 'date-in-hour')?.insertText).toBe(
      '⏰ 2026-12-13 00:30 ',
    );
  });

  it('Enter after a whole typed date splits the block instead of rewriting the date', async () => {
    await bootApp(createMockTransport({ language: 'en' }));
    const pageView = await openPage('page-nocny2');
    const before = useAppStore.getState().activePage!.blocks.length;
    const input = focusBlock(pageView, 'p-n2-3');
    typeInto(input, 'Opłacić czynsz 📅 2026-12-20');
    // Let `dates.parse` answer: a still-open date menu would now offer its parsed date.
    await act(async () => {
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(within(pageView).queryByTestId('editor-autocomplete')).toBeNull();
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(useAppStore.getState().activePage!.blocks.length).toBe(before + 1);
    });
    expect(blockText('p-n2-3')).toBe('Opłacić czynsz 📅 2026-12-20');
  });

  it('a reminder phrase’s time reaches the parsed option, and a stale answer never shows', async () => {
    await bootApp(createMockTransport({ language: 'en' }));
    const pageView = await openPage('page-nocny2');
    const input = focusBlock(pageView, 'p-n2-3');

    typeInto(input, 'Spotkanie ⏰ jutro o 16');
    await within(pageView).findByTestId('editor-autocomplete-option-date-parsed-2026-12-08 16:00');

    typeInto(input, 'Opłacić 📅 za 3 dni');
    await within(pageView).findByTestId('editor-autocomplete-option-date-parsed-2026-12-10');

    // The next query is not a date: the earlier answer is not shown for it, not even until the
    // new answer comes.
    typeInto(input, 'Opłacić 📅 za 3 dniq');
    expect(
      within(pageView).queryByTestId('editor-autocomplete-option-date-parsed-2026-12-10'),
    ).toBeNull();
  });
});

describe('P2-7: typing in a block', () => {
  it('steps over a closing character instead of doubling it, and never pairs a quote after a digit', async () => {
    await bootApp(createMockTransport({ language: 'en' }));
    const pageView = await openPage('page-nocny2');
    const input = focusBlock(pageView, 'p-n2-3');

    typeInto(input, 'Uwaga (ważne)', 12);
    const notPrevented = fireEvent.keyDown(input, { key: ')' });
    expect(notPrevented).toBe(false);
    expect(input.value).toBe('Uwaga (ważne)');
    expect(input.selectionStart).toBe(13);

    typeInto(input, 'Ekran 12');
    expect(fireEvent.keyDown(input, { key: '"' })).toBe(true);
    expect(input.value).toBe('Ekran 12');
  });

  it('leaves Enter to an IME composition', async () => {
    await bootApp(createMockTransport({ language: 'en' }));
    const pageView = await openPage('page-nocny2');
    const before = useAppStore.getState().activePage?.blocks.length;
    const input = focusBlock(pageView, 'p-n2-3');
    typeInto(input, 'Zażółć');
    expect(fireEvent.keyDown(input, { key: 'Enter', isComposing: true })).toBe(true);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(useAppStore.getState().activePage?.blocks.length).toBe(before);
    expect(input.value).toBe('Zażółć');
  });

  it('Backspace after a collapsed sibling never merges into its hidden child', async () => {
    await bootApp(createMockTransport({ language: 'en' }));
    const pageView = await openPage('journal-2026-12-06');
    await act(async () => {
      await useAppStore
        .getState()
        .runEditorCommand('journal-2026-12-06', {
          type: 'appendBlock',
          indent: 0,
          text: 'Po zwiniętym',
        });
    });
    const appended = useAppStore
      .getState()
      .activePage!.blocks.find((b) => b.text === 'Po zwiniętym')!;
    await waitFor(() => {
      expect(pageView.querySelector(`[data-block-id="${appended.id}"]`)).not.toBeNull();
    });
    expect(pageView.querySelector('[data-block-id="j-yest-2b"]')).toBeNull();

    const input = focusBlock(pageView, appended.id);
    input.setSelectionRange(0, 0);
    fireEvent.keyDown(input, { key: 'Backspace' });

    await waitFor(() => {
      expect(
        pageView.querySelector<HTMLTextAreaElement>('textarea[data-block-input="j-yest-2"]'),
      ).not.toBeNull();
    });
    expect(blockText('j-yest-2b')).toBe('Kopie zapasowe, import/eksport i widok rozszerzeń');
    expect(blockText(appended.id)).toBe('Po zwiniętym');
  });
});

describe('P1-8 / P2-9: the date chip menu', () => {
  const baseProps = {
    open: true,
    anchor: { x: 100, y: 500 },
    todayIso: '2026-12-09',
    onRemove: () => {},
    onClose: () => {},
  };

  it('accepts every recurrence form of SYNTAX §7 in three languages, rejects gibberish', () => {
    for (const rule of [
      'every day',
      'every 3 days',
      'every weekday',
      'every week on Monday, Friday',
      'every month on the 15th',
      'every month on the last',
      'every 2 weeks when done',
      'codziennie',
      'co 3 dni',
      'w dni robocze',
      'co tydzień w poniedziałek, piątek',
      'co miesiąc 15.',
      'co miesiąc ostatniego',
      'co rok po wykonaniu',
      'jede Woche am Montag',
      'alle 2 Wochen',
      'montags',
      'monatlich am 15.',
      'werktags nach Erledigung',
    ]) {
      expect(isValidRecurrenceRule(rule), rule).toBe(true);
    }
    expect(isValidRecurrenceRule('invalid gibberish rule')).toBe(false);
    expect(isValidRecurrenceRule('everyday<script>')).toBe(false);
  });

  it('an existing rule never blocks changing the date', () => {
    const onChange = vi.fn();
    render(
      <DateChipMenu
        {...baseProps}
        kind="due"
        value={{ date: '2026-12-09', time: '', alarm: false, recurrence: 'every week on Monday, Friday' }}
        onChange={onChange}
      />,
    );
    fireEvent.click(screen.getByTestId('date-chip-tomorrow'));
    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({ date: '2026-12-10', recurrence: 'every week on Monday, Friday' }),
    );
  });

  it('writes a typed date when it is whole and the field is left, not per keystroke', () => {
    const onChange = vi.fn();
    render(
      <DateChipMenu
        {...baseProps}
        kind="due"
        value={{ date: '2026-12-09', time: '', alarm: false, recurrence: '' }}
        onChange={onChange}
      />,
    );
    const field = screen.getByTestId('date-chip-date');
    fireEvent.change(field, { target: { value: '0002-12-20' } });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.blur(field);
    expect(onChange).not.toHaveBeenCalled();

    fireEvent.change(field, { target: { value: '2026-12-20' } });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ date: '2026-12-20' }));
  });

  it('stays inside the window, measured by its real height', () => {
    setViewport(1280, 800);
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement,
    ) {
      const tall = this.dataset.testid === 'date-chip-menu';
      return {
        x: 0,
        y: 0,
        left: 0,
        top: 0,
        right: tall ? 292 : 0,
        bottom: tall ? 600 : 0,
        width: tall ? 292 : 0,
        height: tall ? 600 : 0,
        toJSON: () => ({}),
      } as DOMRect;
    });
    render(
      <DateChipMenu
        {...baseProps}
        kind="reminder"
        value={{ date: '2026-12-09', time: '09:00', alarm: false, recurrence: '' }}
        onChange={() => {}}
      />,
    );
    const menu = screen.getByTestId('date-chip-menu');
    const top = Number.parseFloat(menu.style.top);
    expect(top + 600).toBeLessThanOrEqual(800 - 8);
    expect(top).toBeGreaterThanOrEqual(8);
  });
});

describe('P1-10 / P2-8: the calendar', () => {
  it('asks for the calendar once per step and keeps the newest range when answers cross', async () => {
    const ranges: Array<{ start: string; end: string }> = [];
    const held: Array<() => void> = [];
    let holdNext = false;
    await bootApp(
      wrapTransport((method, params, next) => {
        if (method !== 'calendar.range') return undefined;
        const p = params as { start: string; end: string };
        ranges.push({ start: p.start, end: p.end });
        if (!holdNext) return next();
        holdNext = false;
        return new Promise((resolve) => {
          held.push(() => void next().then(resolve));
        });
      }),
    );
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Calendar' }),
    );
    const view = await screen.findByTestId('calendar-view');
    await waitFor(() => expect(ranges.length).toBeGreaterThan(0));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 30));
    });

    const before = ranges.length;
    holdNext = true; // the next month's answer comes late
    fireEvent.click(within(view).getByTestId('calendar-next'));
    await waitFor(() => expect(ranges.length).toBe(before + 1));
    const nextRange = ranges[ranges.length - 1]!;

    fireEvent.click(within(view).getByTestId('calendar-next'));
    await waitFor(() => expect(ranges.length).toBe(before + 2));
    const newestRange = ranges[ranges.length - 1]!;
    expect(newestRange.start > nextRange.start).toBe(true);
    await waitFor(() =>
      expect(useAppStore.getState().calendarRange?.start).toBe(newestRange.start),
    );

    // The older answer lands last: the shown range is asked again and wins.
    await act(async () => {
      held.shift()?.();
      await new Promise((r) => setTimeout(r, 50));
    });
    await waitFor(() =>
      expect(useAppStore.getState().calendarRange?.start).toBe(newestRange.start),
    );
  });

  it('keeps a date in a month cell’s pill on one line', async () => {
    await bootApp(
      wrapTransport((method, _params, next) => {
        if (method !== 'calendar.range') return undefined;
        return next().then((res) => {
          const r = res as RpcResult<'calendar.range'>;
          return {
            ...r,
            items: [
              {
                id: 'cal-date-pill',
                date: r.today,
                kind: 'task' as const,
                title: 'Opłacić czynsz 📅 2026-12-12',
              },
            ],
          };
        });
      }),
    );
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Calendar' }),
    );
    const view = await screen.findByTestId('calendar-view');
    const dateSpan = await within(view).findByTestId('calendar-pill-date');
    expect(dateSpan).toHaveTextContent('2026-12-12');
    expect(dateSpan.style.whiteSpace).toBe('nowrap');
  });
});

describe('P2-10: renaming a page and leaving Source', () => {
  it('Enter and the blur after it rename once; a failed rename puts the title back', async () => {
    let renames = 0;
    await bootApp(
      wrapTransport((method) => {
        if (method !== 'page.rename') return undefined;
        renames += 1;
        return Promise.reject(new Error('Nazwa zajęta'));
      }),
    );
    const pageView = await openPage('page-nocny2');
    const title = within(pageView).getByLabelText('Page title') as HTMLInputElement;
    const original = title.value;
    fireEvent.change(title, { target: { value: 'Nowa nazwa ąę' } });
    fireEvent.keyDown(title, { key: 'Enter' });
    fireEvent.blur(title);
    await waitFor(() => expect(title.value).toBe(original));
    expect(renames).toBe(1);
    expect(
      useAppStore.getState().toasts.some((toast) => toast.message.includes('Nazwa zajęta')),
    ).toBe(true);
  });

  it('a Source save that fails keeps Source open with the edits and says so', async () => {
    await bootApp(
      wrapTransport((method) =>
        method === 'page.write' ? Promise.reject(new Error('Dysk pełny')) : undefined,
      ),
    );
    const pageView = await openPage('page-nocny2');
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: '- Zażółć gęślą jaźń' } });
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Outline' }));
    await waitFor(() =>
      expect(
        useAppStore.getState().toasts.some((toast) => toast.message.includes('Dysk pełny')),
      ).toBe(true),
    );
    expect(within(pageView).getByLabelText('Page Markdown source')).toHaveValue(
      '- Zażółć gęślą jaźń',
    );
  });
});

describe('P2-12 / P2-8: All pages and CalDAV in the browser', () => {
  it('a search that hides a selected page takes it out of the selection', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<AllPagesView />);
    const check = await screen.findByTestId('allpages-row-check-page-nocny2');
    fireEvent.click(check);
    expect(screen.getByTestId('allpages-bulk-bar')).toBeInTheDocument();

    fireEvent.change(screen.getByTestId('allpages-search-input'), {
      target: { value: 'zzz-nic-takiego' },
    });
    await waitFor(() => expect(screen.queryByTestId('allpages-bulk-bar')).toBeNull());

    fireEvent.change(screen.getByTestId('allpages-search-input'), { target: { value: '' } });
    expect(screen.queryByTestId('allpages-bulk-bar')).toBeNull();
  });

  it('the browser build says CalDAV needs the app instead of trying to reach the server', async () => {
    (window as unknown as Record<string, unknown>).__BRULION_WASM__ = { dispatch: () => '{}' };
    render(<SettingsCalDavCard />);
    expect(await screen.findByTestId('caldav-browser-notice')).toBeInTheDocument();
    expect(screen.getByTestId('caldav-sync-btn')).toBeDisabled();
    await waitFor(() => expect(screen.getByTestId('caldav-discover-btn')).toBeDisabled());
  });
});
