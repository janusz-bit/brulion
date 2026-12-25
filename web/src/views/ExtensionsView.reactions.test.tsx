import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import { BrulionClient } from '@/rpc/client';
import type { ExtensionSummary } from '@/rpc/protocol';
import { createMockTransport } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { ExtensionsView } from './ExtensionsView';

const plugin = (name: string, reactions?: string[]): ExtensionSummary => ({
  id: `wasm:Wtyczki/${name}.md`,
  name,
  description: '',
  enabled: true,
  builtIn: false,
  trusted: true,
  commands: [],
  reactions,
});

describe('a plugin that reacts to events, on the Extensions page', () => {
  beforeEach(() => localStorage.clear());
  afterEach(cleanup);

  async function show() {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({
        extensions: [plugin('Żółty słuchacz', ['task']), plugin('Zwykła wtyczka')],
      });
    });
    await act(async () => {
      render(<ExtensionsView />);
    });
  }

  it('says in the browser that its reactions do not run there', async () => {
    await show();
    expect(screen.getByTestId('ext-no-reactions-wasm:Wtyczki/Żółty słuchacz.md').textContent).toBe(
      translate('pl', 'extReactionsNotInBrowser'),
    );
    expect(screen.queryByTestId('ext-no-reactions-wasm:Wtyczki/Zwykła wtyczka.md')).toBeNull();
  });

  it('says why the reactions of an extension were stopped on this device', async () => {
    const runs = (id: string, reactionsStopped?: string) => ({
      id,
      name: id,
      description: '',
      builtin: false,
      enabled: true,
      permissions: [],
      commands: [],
      views: [],
      errors: [],
      reactionsStopped,
    });
    const listed = [
      runs('page:Żółw.md', 'writes'),
      runs('page:Gęś.md', 'model'),
      runs('page:Łoś.md', 'answers'),
      runs('page:Kot.md'),
    ];
    let callback = 1;
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (cmd: string) => {
        if (cmd === 'plugin:event|listen') return callback++;
        return cmd === 'ext_vm_list'
          ? { available: true, vmVersion: 'Luau', activeVaultPath: '/n', extensions: listed }
          : undefined;
      }),
      convertFileSrc: vi.fn((file: string) => file),
      transformCallback: vi.fn(() => callback++),
      unregisterCallback: vi.fn(),
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
    try {
      await show();
      const said = (id: string) => screen.queryByTestId(`ext-reactions-stopped-${id}`)?.textContent;
      await waitFor(() =>
        expect(said('page:Żółw.md')).toBe(translate('pl', 'extReactionsStoppedWrites')),
      );
      expect(said('page:Gęś.md')).toBe(translate('pl', 'extReactionsStoppedModel'));
      expect(said('page:Łoś.md')).toBe(translate('pl', 'extReactionsStoppedAnswers'));
      expect(said('page:Kot.md')).toBeUndefined();
    } finally {
      cleanup();
      delete (window as Partial<Window>).__TAURI_INTERNALS__;
      delete (window as Partial<Window>).__TAURI_EVENT_PLUGIN_INTERNALS__;
    }
  });
});
