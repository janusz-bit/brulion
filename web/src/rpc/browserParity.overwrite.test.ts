import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  browserImportTextFiles,
  browserSendAiMessage,
  getBrowserAiConfig,
  saveBrowserAiConfig,
} from './browserParity';
import { BrulionClient } from './client';
import type { SaveAiConfigPayload } from './nativeBridge';
import { createCaseTwinTransport } from './testCaseTwins';

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('browser import never writes over a note already there', () => {
  it.each([
    ['Zakupy', 'zakupy'],
    ['Żółć', 'żółć'],
    ['Zakupy', 'Zakupy'],
  ])('keeps %s when the imported file is %s.md', async (existing, imported) => {
    const client = new BrulionClient(createCaseTwinTransport());
    const made = await client.call('page.create', { title: existing });
    await client.call('page.write', { pageId: made.id, content: '- jabłka\n' });

    const res = await browserImportTextFiles(
      [{ name: `${imported}.md`, content: '- z importu\n' }],
      client,
    );

    expect((await client.call('page.read', { pageId: made.id })).content).toBe('- jabłka\n');
    expect(res.importedPages).toBe(1);
    expect(res.samplePaths).toEqual([`${imported} 2.md`]);
    const tree = await client.call('tree.list', {});
    const added = tree.folders.flatMap((f) => f.pages).find((p) => p.title === `${imported} 2`);
    expect((await client.call('page.read', { pageId: added!.id })).content).toBe('- z importu\n');
  });
});

describe('browser AI: the stored API key stays with its provider and server', () => {
  const anthropic: SaveAiConfigPayload = {
    provider: 'anthropic',
    baseUrl: '',
    model: 'claude-sonnet-4-5',
    apiKey: 'sk-ant-secret',
    systemPrompt: '',
  };

  /** The key headers of the requests sent by one message. */
  async function sentKeys(override?: SaveAiConfigPayload): Promise<string> {
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockImplementation(async () => new Response('{}', { status: 200 }));
    await browserSendAiMessage({ messages: [{ role: 'user', text: 'Zażółć' }] }, override);
    const headers = JSON.stringify(fetchSpy.mock.calls.map(([, init]) => init?.headers));
    fetchSpy.mockRestore();
    return headers;
  }

  it.each(['', 'https://api.anthropic.com', 'https://API.anthropic.com:443/v1'])(
    'keeps it when only the model, prompt or path change (%s)',
    async (baseUrl) => {
      saveBrowserAiConfig(anthropic);
      const next = saveBrowserAiConfig({
        ...anthropic,
        baseUrl,
        model: 'inny-model',
        systemPrompt: 'Po polsku.',
        apiKey: null,
      });
      expect(next.hasApiKey).toBe(true);
      expect(await sentKeys()).toContain('sk-ant-secret');
    },
  );

  const moves: [SaveAiConfigPayload['provider'], string][] = [
    ['openai', ''],
    ['openai', 'http://localhost:11434/v1'],
    ['none', ''],
    ['anthropic', 'http://api.anthropic.com'],
    ['anthropic', 'https://api.anthropic.com:8443'],
    ['anthropic', 'https://api.anthropic.com.żółć.pl'],
    ['anthropic', 'nie adres'],
  ];

  it.each(moves)('drops it on a change to %s %s', async (provider, baseUrl) => {
    for (const apiKey of [null, '  ']) {
      saveBrowserAiConfig(anthropic);
      const next = saveBrowserAiConfig({ ...anthropic, provider, baseUrl, apiKey });
      expect(next.hasApiKey).toBe(false);
      expect(getBrowserAiConfig().hasApiKey).toBe(false);
      expect(await sentKeys()).not.toContain('sk-ant-secret');
    }
    // Going back does not bring it back.
    expect(saveBrowserAiConfig({ ...anthropic, apiKey: null }).hasApiKey).toBe(false);
  });

  it('takes a new key given with the new server', async () => {
    saveBrowserAiConfig(anthropic);
    const next = saveBrowserAiConfig({
      ...anthropic,
      provider: 'openai',
      baseUrl: 'http://localhost:11434/v1',
      apiKey: ' sk-nowy ',
    });
    expect(next.hasApiKey).toBe(true);
    expect(await sentKeys()).toContain('Bearer sk-nowy"');
  });

  it('does not send it to the server of an unsaved config under test', async () => {
    saveBrowserAiConfig(anthropic);
    const unsaved: SaveAiConfigPayload = {
      ...anthropic,
      provider: 'openai',
      baseUrl: 'http://zly.example/v1',
      apiKey: null,
    };
    expect(await sentKeys(unsaved)).not.toContain('sk-ant-secret');
    expect(await sentKeys({ ...anthropic, apiKey: null })).toContain('sk-ant-secret');
  });

  it('does not send it after another tab moved the config to another server', async () => {
    saveBrowserAiConfig(anthropic);
    // The config is shared by all tabs, the key is this tab's session.
    localStorage.setItem(
      'brulion:browser-ai-cfg',
      JSON.stringify({ provider: 'openai', baseUrl: 'http://inny.example/v1', model: 'm' }),
    );
    expect(getBrowserAiConfig().hasApiKey).toBe(false);
    expect(await sentKeys()).not.toContain('sk-ant-secret');
  });
});
