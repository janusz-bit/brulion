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

describe('embed auto-load settings are off by default', () => {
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

  it('mock backend defaults autoLoadXEmbeds, autoLoadYouTubeEmbeds, autoLoadMediaEmbeds, autoLoadSocialEmbeds, and autoLoadLinkPreviews to false and persists toggles', async () => {
    const defaults = mockAppSettings();
    expect(defaults.autoLoadXEmbeds).toBe(false);
    expect(defaults.autoLoadYouTubeEmbeds).toBe(false);
    expect(defaults.autoLoadMediaEmbeds).toBe(false);
    expect(defaults.autoLoadSocialEmbeds).toBe(false);
    expect(defaults.autoLoadLinkPreviews).toBe(false);
    expect(defaults.autoSaveLinksOffline).toBe(false);

    const client = new BrulionClient(createMockTransport());
    const initial = await client.call('settings.get', {});
    expect(initial.autoLoadXEmbeds).toBe(false);
    expect(initial.autoLoadYouTubeEmbeds).toBe(false);
    expect(initial.autoLoadMediaEmbeds).toBe(false);
    expect(initial.autoLoadSocialEmbeds).toBe(false);
    expect(initial.autoLoadLinkPreviews).toBe(false);
    expect(initial.autoSaveLinksOffline).toBe(false);

    const updated = await client.call('settings.set', {
      patch: {
        autoLoadXEmbeds: true,
        autoLoadYouTubeEmbeds: true,
        autoLoadMediaEmbeds: true,
        autoLoadSocialEmbeds: true,
        autoLoadLinkPreviews: true,
        autoSaveLinksOffline: true,
      },
    });
    expect(updated.autoLoadXEmbeds).toBe(true);
    expect(updated.autoLoadYouTubeEmbeds).toBe(true);
    expect(updated.autoLoadMediaEmbeds).toBe(true);
    expect(updated.autoLoadSocialEmbeds).toBe(true);
    expect(updated.autoLoadLinkPreviews).toBe(true);
    expect(updated.autoSaveLinksOffline).toBe(true);

    const cleared = await client.call('settings.set', {
      patch: {
        autoLoadXEmbeds: false,
        autoLoadMediaEmbeds: false,
        autoLoadSocialEmbeds: false,
        autoLoadLinkPreviews: false,
        autoSaveLinksOffline: false,
      },
    });
    expect(cleared.autoLoadXEmbeds).toBe(false);
    expect(cleared.autoLoadYouTubeEmbeds).toBe(true);
    expect(cleared.autoLoadMediaEmbeds).toBe(false);
    expect(cleared.autoLoadSocialEmbeds).toBe(false);
    expect(cleared.autoLoadLinkPreviews).toBe(false);
    expect(cleared.autoSaveLinksOffline).toBe(false);
  });

  it('Settings › Editor renders all embed auto-load switches off by default and on when enabled', async () => {
    useAppStore.setState({ settings: mockAppSettings({ language: 'en' }) });
    await act(async () => {
      render(<SettingsEditorSection />);
    });
    expect(screen.getByTestId('settings-editor-autoLoadXEmbeds')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByTestId('settings-editor-autoLoadYouTubeEmbeds')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByTestId('settings-editor-autoLoadMediaEmbeds')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByTestId('settings-editor-autoLoadSocialEmbeds')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByTestId('settings-editor-autoLoadLinkPreviews')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByTestId('settings-editor-autoSaveLinksOffline')).toHaveAttribute(
      'aria-checked',
      'false',
    );

    cleanup();
    useAppStore.setState({
      settings: mockAppSettings({
        language: 'pl',
        autoLoadXEmbeds: true,
        autoLoadYouTubeEmbeds: true,
        autoLoadMediaEmbeds: true,
        autoLoadSocialEmbeds: true,
        autoLoadLinkPreviews: true,
        autoSaveLinksOffline: true,
      }),
      language: 'pl',
    });
    await act(async () => {
      render(<SettingsEditorSection />);
    });
    expect(screen.getByTestId('settings-editor-autoLoadXEmbeds')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(screen.getByTestId('settings-editor-autoLoadYouTubeEmbeds')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(screen.getByTestId('settings-editor-autoLoadMediaEmbeds')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(screen.getByTestId('settings-editor-autoLoadSocialEmbeds')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(screen.getByTestId('settings-editor-autoLoadLinkPreviews')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(screen.getByTestId('settings-editor-autoSaveLinksOffline')).toHaveAttribute(
      'aria-checked',
      'true',
    );
  });
});
