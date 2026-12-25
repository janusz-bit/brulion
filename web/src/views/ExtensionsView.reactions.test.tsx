import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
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
});
