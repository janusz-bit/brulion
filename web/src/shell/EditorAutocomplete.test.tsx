import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { detectAutocompleteTrigger } from './EditorAutocomplete';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function openEditableBlock() {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  await screen.findByTestId('journal-view');

  const tabStrip = screen.getByTestId('tab-strip');
  fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
  const pageView = await screen.findByTestId('page-view');

  const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  const input = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;
  return { pageView, row, input };
}

describe('EditorAutocomplete ([[ wikilinks, # tags, / slash commands)', () => {
  it('detects [[, #, and / triggers accurately while ignoring headings and URLs', () => {
    expect(detectAutocompleteTrigger('See [[Tau', 9)).toEqual({
      kind: 'wikilink',
      query: 'Tau',
      start: 4,
      end: 9,
    });
    expect(detectAutocompleteTrigger('Note #rus', 9)).toEqual({
      kind: 'tag',
      query: 'rus',
      start: 5,
      end: 9,
    });
    expect(detectAutocompleteTrigger('/head', 5)).toEqual({
      kind: 'slash',
      query: 'head',
      start: 0,
      end: 5,
    });
    expect(detectAutocompleteTrigger('Hello /tod', 10)).toEqual({
      kind: 'slash',
      query: 'tod',
      start: 6,
      end: 10,
    });
    expect(detectAutocompleteTrigger('## Heading', 2)).toBeNull();
    expect(detectAutocompleteTrigger('https://example.com/path', 24)).toBeNull();
  });

  it('opens page-link autocomplete on [[ and inserts selected wikilink via ArrowDown + Enter', async () => {
    const { input } = await openEditableBlock();

    const value = 'Zobacz [[Arch';
    fireEvent.change(input, { target: { value, selectionStart: value.length } });

    const popup = await screen.findByTestId('editor-autocomplete');
    expect(popup).toHaveAttribute('data-kind', 'wikilink');
    expect(within(popup).getByRole('option', { name: /Architektura Tauri/ })).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      expect(input.value).toBe('Zobacz [[Architektura Tauri]]');
    });
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();
  });

  it('opens tag autocomplete on # and inserts chosen tag via Enter', async () => {
    const { input } = await openEditableBlock();

    const value = 'Notatka #tau';
    fireEvent.change(input, { target: { value, selectionStart: value.length } });

    const popup = await screen.findByTestId('editor-autocomplete');
    expect(popup).toHaveAttribute('data-kind', 'tag');
    expect(within(popup).getByRole('option', { name: /#tauri/ })).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      expect(input.value).toBe('Notatka #tauri ');
    });
  });

  it('opens slash menu on / and inserts Heading, Callout, and Today’s date', async () => {
    const { input } = await openEditableBlock();

    fireEvent.change(input, { target: { value: '/nag', selectionStart: 4 } });
    const popup = await screen.findByTestId('editor-autocomplete');
    expect(popup).toHaveAttribute('data-kind', 'slash');
    expect(within(popup).getByRole('option', { name: /Nagłówek ##/ })).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('## ');
    });

    // Now insert today's date via /dzis
    const withSlash = '## /dzis';
    fireEvent.change(input, { target: { value: withSlash, selectionStart: withSlash.length } });
    const todayPopup = await screen.findByTestId('editor-autocomplete');
    expect(within(todayPopup).getByRole('option', { name: /Dzisiejsza data/ })).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('## 2026-12-07');
    });
  });

  it('converts block to a TODO task via /todo slash command', async () => {
    const { row, input } = await openEditableBlock();

    fireEvent.change(input, { target: { value: '/todo', selectionStart: 5 } });
    const popup = await screen.findByTestId('editor-autocomplete');
    expect(within(popup).getByRole('option', { name: /Zadanie TODO/ })).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      expect(within(row).getByRole('checkbox')).toBeInTheDocument();
    });
  });

  it('runs an extension command from / slash menu with toast feedback and closes on Escape', async () => {
    const { input } = await openEditableBlock();

    // First verify Escape dismisses the popup without blurring
    fireEvent.change(input, { target: { value: '/', selectionStart: 1 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByTestId('editor-autocomplete')).toBeNull();

    // Trigger extension command via /silownia
    const q = '/silownia';
    fireEvent.change(input, { target: { value: q, selectionStart: q.length } });
    const popup = await screen.findByTestId('editor-autocomplete');
    expect(
      within(popup).getByRole('option', { name: /Siłownia: zacznij trening/ }),
    ).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByText(/Siłownia: wykonano/);
  });

  it('lists all categorized Brulion note capabilities under / without 14-item truncation', async () => {
    const { input } = await openEditableBlock();

    fireEvent.change(input, { target: { value: '/', selectionStart: 1 } });
    const popup = await screen.findByTestId('editor-autocomplete');

    // Previously truncated commands (`today`, `separator`, extensions) and new capabilities are all present
    const expectedIds = [
      'slash-todo',
      'slash-callout-tip',
      'slash-callout-warning',
      'slash-callout-fold',
      'slash-quote',
      'slash-x-embed',
      'slash-youtube-embed',
      'slash-media-embed',
      'slash-social-embed',
      'slash-embed-note',
      'slash-block-ref',
      'slash-table',
      'slash-inline-calc',
      'slash-query',
      'slash-board',
      'slash-base',
      'slash-math',
      'slash-due-date',
      'slash-reminder',
      'slash-alarm',
      'slash-habit',
      'slash-workout',
      'slash-flashcard',
      'slash-cloze',
      'slash-highlight',
      'slash-footnote',
      'slash-comment',
      'slash-property',
      'slash-macro',
      'slash-encrypt',
      'slash-template',
      'slash-today',
      'slash-separator',
    ];
    for (const id of expectedIds) {
      expect(within(popup).getByTestId(`slash-option-${id}`), id).toBeInTheDocument();
    }
    expect(within(popup).getByTestId('slash-group-basics')).toBeInTheDocument();
    expect(within(popup).getByTestId('slash-group-media')).toBeInTheDocument();
    expect(within(popup).getByTestId('slash-group-blocks')).toBeInTheDocument();
    expect(within(popup).getByTestId('slash-group-dates')).toBeInTheDocument();
    expect(within(popup).getByTestId('slash-group-notes')).toBeInTheDocument();
    expect(within(popup).getByTestId('slash-group-extensions')).toBeInTheDocument();
  });

  it('inserts X post and YouTube video embeds through /x and /youtube inline pickers', async () => {
    const { input } = await openEditableBlock();

    // 1. /x → open inline X picker → insert X post Markdown
    fireEvent.change(input, { target: { value: '/x', selectionStart: 2 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });

    const xPicker = await screen.findByTestId('slash-x-picker');
    fireEvent.change(within(xPicker).getByTestId('slash-x-input'), {
      target: { value: 'https://x.com/januszbit/status/1842180754984915022' },
    });
    fireEvent.change(within(xPicker).getByTestId('slash-x-caption'), {
      target: { value: 'Post o Brulionie' },
    });
    fireEvent.click(within(xPicker).getByTestId('slash-x-insert'));

    await waitFor(() => {
      expect(input.value).toBe('![Post o Brulionie](https://x.com/januszbit/status/1842180754984915022)');
    });

    // 2. /youtube → open inline YouTube picker → insert canonical YouTube embed with timestamp
    fireEvent.change(input, { target: { value: '/yt', selectionStart: 3 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });

    const ytPicker = await screen.findByTestId('slash-youtube-picker');
    fireEvent.change(within(ytPicker).getByTestId('slash-youtube-input'), {
      target: { value: 'https://youtu.be/dQw4w9WgXcQ?t=1m23s' },
    });
    fireEvent.click(within(ytPicker).getByTestId('slash-youtube-insert'));

    await waitFor(() => {
      expect(input.value).toBe('![](https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s)');
    });
  });

  it('inserts special note syntax (/tabela, /kanban, /luka, /zakreslenie, /nawyk, /trening) with proper caret placement', async () => {
    const { input } = await openEditableBlock();

    // Formula table
    fireEvent.change(input, { target: { value: '/tabela', selectionStart: 7 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toContain('=sum(above)');
    });

    // Kanban board query
    fireEvent.change(input, { target: { value: '/kanban', selectionStart: 7 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('```query\ntype:tasks view:board\n```');
    });

    // Cloze deletion places caret inside {{c1::|}}
    fireEvent.change(input, { target: { value: '/cloze', selectionStart: 6 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('{{c1::}}');
      expect(input.selectionStart).toBe(6);
      expect(input.selectionEnd).toBe(6);
    });

    // Highlight places caret inside ==|==
    fireEvent.change(input, { target: { value: '/zakreslenie', selectionStart: 12 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('====');
      expect(input.selectionStart).toBe(2);
    });

    // Habit inserts Polish schedule with schedule selected
    fireEvent.change(input, { target: { value: '/nawyk', selectionStart: 6 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('habit:: codziennie');
      expect(input.selectionStart).toBe(8);
      expect(input.selectionEnd).toBe('habit:: codziennie'.length);
    });

    // Workout inserts #trening tag
    fireEvent.change(input, { target: { value: '/trening', selectionStart: 8 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(input.value).toBe('#trening ');
    });
  });

  it('supports /youtube picker in the BlockOutliner append composer row as well', async () => {
    const { pageView } = await openEditableBlock();

    fireEvent.click(within(pageView).getByTestId('outliner-append-trigger'));
    const appendInput = within(pageView).getByTestId('outliner-append-input') as HTMLTextAreaElement;

    fireEvent.change(appendInput, { target: { value: '/youtube', selectionStart: 8 } });
    await screen.findByTestId('editor-autocomplete');
    fireEvent.keyDown(appendInput, { key: 'Enter' });

    const ytPicker = await screen.findByTestId('slash-youtube-picker');
    fireEvent.change(within(ytPicker).getByTestId('slash-youtube-input'), {
      target: { value: 'https://www.youtube.com/shorts/9bZkp7q19f0' },
    });
    fireEvent.click(within(ytPicker).getByTestId('slash-youtube-insert'));

    await waitFor(() => {
      expect(appendInput.value).toBe('![](https://www.youtube.com/shorts/9bZkp7q19f0)');
    });
  });
});
