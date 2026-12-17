import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { de } from '@/i18n/de';
import { en } from '@/i18n/en';
import { pl } from '@/i18n/pl';
import { BrulionClient, createMockTransport, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { IntroView } from './IntroView';

const ACCENT_KEYS = [
  ['coral', 'accentCoral'],
  ['red', 'accentRed'],
  ['blue', 'accentBlue'],
  ['green', 'accentGreen'],
  ['teal', 'accentTeal'],
  ['violet', 'accentViolet'],
  ['graphite', 'accentGraphite'],
] as const;

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('IntroView accessibility', () => {
  beforeEach(() => {
    localStorage.clear();
    setViewportWidth(1280);
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    localStorage.clear();
  });

  it.each<{ lang: UiLanguage; dict: typeof en }>([
    { lang: 'en', dict: en },
    { lang: 'pl', dict: pl },
    { lang: 'de', dict: de },
  ])('labels all 7 accent swatches with aria-label, aria-pressed, and hidden dots in $lang', async ({
    lang,
    dict,
  }) => {
    const client = new BrulionClient(createMockTransport({ language: lang }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.getState().setIntroOpen(true, true);
    });

    render(<IntroView />);

    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(dialog).toHaveAttribute('aria-labelledby', 'intro-title');

    // Advance to step 2 ("look") where accent swatches are rendered
    fireEvent.click(screen.getByTestId('intro-next-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('intro-view')).toHaveAttribute('data-step', 'look');
    });

    for (const [accentId, key] of ACCENT_KEYS) {
      const btn = screen.getByTestId(`intro-accent-${accentId}`);
      const expectedLabel = dict[key];
      expect(expectedLabel.trim().length).toBeGreaterThan(0);
      expect(btn).toHaveAttribute('aria-label', expectedLabel);
      expect(btn).toHaveAttribute('aria-pressed', accentId === 'coral' ? 'true' : 'false');
      expect(btn).toHaveAccessibleName(expectedLabel);
      const dot = btn.querySelector('.intro-accent-btn__dot');
      expect(dot).not.toBeNull();
      expect(dot).toHaveAttribute('aria-hidden', 'true');
    }

    fireEvent.click(screen.getByTestId('intro-accent-teal'));
    await waitFor(() => {
      expect(screen.getByTestId('intro-accent-teal')).toHaveAttribute('aria-pressed', 'true');
    });
    expect(screen.getByTestId('intro-accent-coral')).toHaveAttribute('aria-pressed', 'false');
  });

  it('hides background mobile shell navigation (aria-hidden and inert) while IntroView is open on Android', async () => {
    setViewportWidth(390);
    const base = createMockTransport({ language: 'pl' });
    const client = new BrulionClient({
      ...base,
      async call(method, params) {
        const res = await base.call(method, params);
        if (method === 'app.bootstrap') {
          return { ...(res as Awaited<ReturnType<typeof base.call<'app.bootstrap'>>>), platform: 'android' };
        }
        return res;
      },
    });

    render(<App client={client} />);
    await screen.findByTestId('app-shell');
    await screen.findByTestId('mobile-appbar');

    // Before IntroView opens, mobile shell nav controls are accessible
    expect(screen.getByRole('button', { name: 'Otwórz menu nawigacji' })).toBeInTheDocument();
    const bottomNav = screen.getByTestId('mobile-pill');
    expect(within(bottomNav).getAllByRole('button').length).toBeGreaterThan(0);

    // Open IntroView wizard
    act(() => {
      useAppStore.getState().setIntroOpen(true, true);
    });

    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveAttribute('aria-modal', 'true');

    // Underlying mobile appbar & bottom nav must be hidden from the accessibility tree and inert
    const avatarBtn = screen.getByTestId('mobile-avatar-btn');
    expect(avatarBtn.closest('[aria-hidden="true"]')).not.toBeNull();
    expect(avatarBtn.closest('[inert]')).not.toBeNull();
    expect(bottomNav.closest('[aria-hidden="true"]')).not.toBeNull();
    expect(bottomNav.closest('[inert]')).not.toBeNull();
    expect(screen.queryByRole('button', { name: 'Otwórz menu nawigacji' })).toBeNull();

    // Closing IntroView restores background accessibility
    act(() => {
      useAppStore.getState().setIntroOpen(false);
    });
    await waitFor(() => {
      expect(screen.queryByTestId('intro-view')).not.toBeInTheDocument();
    });
    expect(screen.getByRole('button', { name: 'Otwórz menu nawigacji' })).toBeInTheDocument();
  });

  it('hides background desktop rail and workspace (aria-hidden and inert) while IntroView is open', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    render(<App client={client} />);
    await screen.findByTestId('desktop-rail');

    expect(screen.getByRole('button', { name: 'Ustawienia' })).toBeInTheDocument();

    act(() => {
      useAppStore.getState().setIntroOpen(true, true);
    });

    await screen.findByRole('dialog');
    const rail = screen.getByTestId('desktop-rail');
    expect(rail.closest('[aria-hidden="true"]')).not.toBeNull();
    expect(rail.closest('[inert]')).not.toBeNull();
    expect(screen.queryByRole('button', { name: 'Ustawienia' })).toBeNull();
  });
});
