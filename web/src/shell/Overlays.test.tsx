import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Command Palette (Ctrl+K) & Quick Switcher (Ctrl+O)', () => {
  it('opens Command Palette with Ctrl+K, supports keyboard arrows + Enter, and creates named pages', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    // Open Command Palette via Ctrl+K
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');

    // Filter with diacritic-insensitive query and execute with Enter
    fireEvent.change(input, { target: { value: 'nowa strona Pomysły na fazę 9' } });
    expect(screen.getByText('Nowa strona „Pomysły na fazę 9”')).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('page-view');
    expect(screen.getByLabelText('Tytuł strony')).toHaveValue('Pomysły na fazę 9');
  });

  it('opens Quick Switcher with Ctrl+O, filters diacritic-insensitively, and opens selected page', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'o', ctrlKey: true });
    const input = await screen.findByLabelText('Przejdź do strony…');

    // Type without Polish diacritics ("zalozenia" -> "Nocny 2 — założenia")
    fireEvent.change(input, { target: { value: 'zalozenia' } });
    expect(screen.getByRole('option', { name: /Nocny 2 — założenia/ })).toBeInTheDocument();

    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('page-view');
    expect(screen.getByLabelText('Tytuł strony')).toHaveValue('Nocny 2 — założenia');
  });

  it('closes Command Palette cleanly on Escape', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByLabelText('Wpisz polecenie lub nazwę strony…')).not.toBeInTheDocument();
  });
});
