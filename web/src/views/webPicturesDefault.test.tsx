import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, type AppSettingsSnapshot } from '@/rpc';
import { createMockTransport, mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { SettingsEditorSection } from './SettingsEditorSection';

/**
 * Remote web pictures are off until the user turns them on (docs/SYNTAX.md §2): a fresh profile,
 * the mock backend and settings that have not loaded yet never let a note's `https://` pictures
 * contact a server without consent.
 */
describe('web pictures are off by default', () => {
  it('the mock backend starts a fresh profile with web pictures off', async () => {
    expect(mockAppSettings().webPicturesShown).toBe(false);
    const client = new BrulionClient(createMockTransport());
    const settings = await client.call('settings.get', {});
    expect(settings.webPicturesShown).toBe(false);
    const on = await client.call('settings.set', { patch: { webPicturesShown: true } });
    expect(on.webPicturesShown).toBe(true);
    expect((await client.call('settings.get', {})).webPicturesShown).toBe(true);
  });
});

describe('Settings › Editor: the "Show pictures from the web" switch', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    const client = {
      call: vi.fn(() => Promise.resolve({ enabled: false, languages: [], dictionaryWords: [] })),
      on: vi.fn(() => () => {}),
      dispose: vi.fn(),
    } as unknown as BrulionClient;
    useAppStore.setState({ language: 'en', client });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
  });

  async function switchFor(settings: AppSettingsSnapshot | null) {
    useAppStore.setState({ settings });
    await act(async () => {
      render(<SettingsEditorSection />);
    });
    return screen.getByTestId('settings-editor-webPicturesShown');
  }

  it('is off while settings have not loaded', async () => {
    expect(await switchFor(null)).toHaveAttribute('aria-checked', 'false');
  });

  it('is off for the default settings of a fresh profile', async () => {
    expect(await switchFor(mockAppSettings({ language: 'en' }))).toHaveAttribute(
      'aria-checked',
      'false',
    );
  });

  it('is on once the user turned web pictures on', async () => {
    expect(
      await switchFor(mockAppSettings({ language: 'en', webPicturesShown: true })),
    ).toHaveAttribute('aria-checked', 'true');
  });
});
