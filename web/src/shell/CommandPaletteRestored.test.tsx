import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

async function openApp(language: 'en' | 'pl' = 'pl') {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
  const client = new BrulionClient(createMockTransport({ language }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return client;
}

async function searchPalette(query: string) {
  act(() => useAppStore.getState().setPaletteOpen(true));
  const input = await screen.findByRole('textbox', { name: /polecenie|command/i });
  fireEvent.change(input, { target: { value: query } });
  return screen.getByRole('listbox', { name: /paleta poleceń|command palette|command results/i });
}

describe('Command palette: commands restored from the pre-Rust app', () => {
  it('finds yesterday’s journal and back by their Polish names', async () => {
    await openApp('pl');
    let list = await searchPalette('wczoraj');
    expect(within(list).getByText('Wczorajszy dziennik')).toBeInTheDocument();
    list = await searchPalette('wstecz');
    expect(within(list).getByText('Wstecz')).toBeInTheDocument();
  });

  it('offers page commands only while a page is open and switches the note mode', async () => {
    const client = await openApp('pl');
    let list = await searchPalette('zmień nazwę');
    expect(within(list).queryByText('Zmień nazwę strony…')).toBeNull();

    await act(async () => {
      await useAppStore.getState().openPage('page-books');
    });
    await screen.findByTestId('page-view');
    const call = vi.spyOn(client, 'call');
    list = await searchPalette('zmień nazwę');
    expect(within(list).getByText('Zmień nazwę strony…')).toBeInTheDocument();

    list = await searchPalette('przełącz tryb');
    fireEvent.click(within(list).getByText('Przełącz tryb notatki (dokument ↔ konspekt)'));
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith(
        'editor.command',
        expect.objectContaining({ command: { type: 'setMode', mode: 'outline' } }),
      );
    });
  });
});
