import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { AllPagesView } from './AllPagesView';

async function mountAllPages(language: 'en' | 'pl' | 'de') {
  const client = new BrulionClient(createMockTransport({ language }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
  render(<AllPagesView />);
  await waitFor(() => expect(screen.getByTestId('allpages-search-input')).toBeInTheDocument());
}

beforeEach(() => {
  window.localStorage.clear();
  document.documentElement.setAttribute('data-mobile-shell', 'true');
});

afterEach(() => {
  cleanup();
  document.documentElement.removeAttribute('data-mobile-shell');
  useAppStore.getState().dispose();
});

describe('AllPagesView bulk selection without hover (BUG-M3)', () => {
  it('offers a Select toggle that turns the row checkboxes on and ends the selection (en)', async () => {
    await mountAllPages('en');
    const list = screen.getByRole('listbox');
    const toggle = screen.getByTestId('allpages-select-toggle');
    expect(toggle).toHaveTextContent('Select');
    expect(toggle).toHaveAttribute('aria-pressed', 'false');
    expect(list).toHaveAttribute('data-selecting', 'false');

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-pressed', 'true');
    expect(toggle).toHaveTextContent('Done');
    expect(list).toHaveAttribute('data-selecting', 'true');

    fireEvent.click(screen.getAllByRole('checkbox')[0]!);
    expect(screen.getByTestId('allpages-bulk-bar')).toBeInTheDocument();

    // Done leaves the mode and drops the selection with it.
    fireEvent.click(toggle);
    expect(screen.queryByTestId('allpages-bulk-bar')).toBeNull();
    expect(list).toHaveAttribute('data-selecting', 'false');
    expect(toggle).toHaveAttribute('aria-pressed', 'false');
  });

  it('keeps the mode when the selection is cleared from the bulk bar', async () => {
    await mountAllPages('en');
    const toggle = screen.getByTestId('allpages-select-toggle');
    fireEvent.click(toggle);
    fireEvent.click(screen.getAllByRole('checkbox')[0]!);
    fireEvent.click(screen.getByTestId('allpages-bulk-clear'));
    expect(screen.getByRole('listbox')).toHaveAttribute('data-selecting', 'true');
    expect(toggle).toHaveAttribute('aria-pressed', 'true');
  });

  it('ends the mode on Escape', async () => {
    await mountAllPages('en');
    fireEvent.click(screen.getByTestId('allpages-select-toggle'));
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByRole('listbox')).toHaveAttribute('data-selecting', 'false');
  });

  it('is labelled in Polish and German', async () => {
    await mountAllPages('pl');
    expect(screen.getByTestId('allpages-select-toggle')).toHaveTextContent('Zaznacz');
    fireEvent.click(screen.getByTestId('allpages-select-toggle'));
    expect(screen.getByTestId('allpages-select-toggle')).toHaveTextContent('Gotowe');
    cleanup();
    await mountAllPages('de');
    expect(screen.getByTestId('allpages-select-toggle')).toHaveTextContent('Auswählen');
    fireEvent.click(screen.getByTestId('allpages-select-toggle'));
    expect(screen.getByTestId('allpages-select-toggle')).toHaveTextContent('Fertig');
  });

  it('shows the checkbox on touch only when the mode is on, with a 44px target', () => {
    const css = readStylesheet('rich-blocks-views.css');
    const tokens = readStylesheet('tokens.css');
    expect(tokens).toMatch(/--brulion-touch-target:\s*44px/);
    expect(css).toMatch(
      /\.ap-list\[data-selecting='true'\] \.ap-row__check[\s\S]*?\{[^}]*opacity:\s*1/,
    );
    const touch = css.match(
      /:root\[data-mobile-shell='true'\] \.ap-row__check-wrap\s*\{([^}]*)\}/,
    );
    expect(touch?.[1]).toMatch(/inline-size:\s*(?:44px|var\(--brulion-touch-target\))/);
    expect(touch?.[1]).toMatch(/block-size:\s*(?:44px|var\(--brulion-touch-target\))/);
  });

  it('positions the mobile bulk action bar above the floating bottom pill so taps do not hit the pill', () => {
    const css = readStylesheet('rich-blocks-views.css');
    const tokens = readStylesheet('tokens.css');
    const mobileBulk = css.match(/:root\[data-mobile-shell='true'\] \.ap-bulk\s*\{([^}]*)\}/);
    expect(mobileBulk?.[1]).toBeTruthy();
    // Must clear the floating bottom pill (--mobile-pill-clearance + safe area) and stack above it.
    expect(mobileBulk?.[1]).toMatch(/bottom:\s*calc\([^)]*--mobile-pill-clearance/);
    expect(mobileBulk?.[1]).toMatch(/z-index:\s*var\(--brulion-z-popover\)/);
    expect(tokens).toMatch(/--brulion-z-popover:\s*60/);
  });
});
