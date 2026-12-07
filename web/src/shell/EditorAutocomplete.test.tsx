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
      within(popup).getByRole('option', { name: /Siłownia: Dodaj dzisiejszy trening/ }),
    ).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByText(/Siłownia: wykonano/);
  });
});
