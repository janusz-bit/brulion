import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BrulionClient } from './client';
import { registerActiveBrowserClient } from './browserClient';
import { browserWritingRun, saveBrowserAiConfig } from './browserParity';

/** The shell's two writing methods, answered as Rust does (the prompt is built there). */
function shell(overrides: { problem?: string; result?: string } = {}) {
  const call = vi.fn(async (method: string, params: Record<string, unknown>) => {
    if (method === 'writing.request') {
      return {
        problem: overrides.problem ?? '',
        system: 'SYSTEM FROM RUST',
        message: `RUST PROMPT for ${String(params.preset)} / ${String(params.targetLanguage)} / ${String(params.instruction)}`,
        maxTokens: 1234,
        effort: 'low',
      };
    }
    return {
      result: overrides.result ?? 'Übersetzt: Zażółć gęślą jaźń.',
      diff: [{ kind: 'added', text: overrides.result ?? 'Übersetzt: Zażółć gęślą jaźń.' }],
    };
  });
  registerActiveBrowserClient({ call } as unknown as BrulionClient);
  return call;
}

const ARGS = {
  action: 'rewrite' as const,
  text: 'Zażółć gęślą jaźń.',
  preset: 'translate',
  targetLanguage: 'German',
  instruction: 'oficjalnie',
};

describe('browserWritingRun (the writing help of the browser edition)', () => {
  beforeEach(() => {
    localStorage.clear();
    saveBrowserAiConfig({
      provider: 'openai',
      baseUrl: 'http://localhost:11434/v1',
      model: 'qwen2.5:7b',
      apiKey: '',
      systemPrompt: 'The chat persona, not for the writing help.',
    });
  });
  afterEach(() => {
    registerActiveBrowserClient(null);
    vi.restoreAllMocks();
  });

  it('sends the prompt Rust built to the provider and returns what Rust cleaned and diffed', async () => {
    const call = shell();
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          model: 'qwen2.5:7b',
          choices: [{ message: { content: '„Übersetzt: Zażółć gęślą jaźń.”' } }],
          usage: { prompt_tokens: 5, completion_tokens: 5 },
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      ),
    );

    const res = await browserWritingRun(ARGS);

    expect(call).toHaveBeenNthCalledWith(
      1,
      'writing.request',
      expect.objectContaining({
        preset: 'translate',
        targetLanguage: 'German',
        instruction: 'oficjalnie',
        text: 'Zażółć gęślą jaźń.',
      }),
    );
    const body = JSON.parse(String(fetchSpy.mock.calls[0]![1]!.body)) as {
      messages: Array<{ role: string; content: string }>;
      max_tokens: number;
    };
    expect(body.messages).toEqual([
      { role: 'system', content: 'SYSTEM FROM RUST' },
      { role: 'user', content: 'RUST PROMPT for translate / German / oficjalnie' },
    ]);
    expect(body.max_tokens).toBe(1234);
    // The provider's raw answer goes to `writing.finish`, which cleans it.
    expect(call).toHaveBeenNthCalledWith(
      2,
      'writing.finish',
      expect.objectContaining({ answer: '„Übersetzt: Zażółć gęślą jaźń.”' }),
    );
    expect(res).toMatchObject({
      ok: true,
      configured: true,
      result: 'Übersetzt: Zażółć gęślą jaźń.',
      model: 'qwen2.5:7b',
    });
    expect(res.diff).toEqual([{ kind: 'added', text: 'Übersetzt: Zażółć gęślą jaźń.' }]);
  });

  it('answers a problem of the request without asking the provider', async () => {
    shell({ problem: 'say how to rewrite it' });
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    const res = await browserWritingRun({ action: 'rewrite', text: 'x' });
    expect(res).toMatchObject({ ok: false, error: 'say how to rewrite it' });
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('returns a provider error as an error, with no result made up', async () => {
    shell();
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response('quota', { status: 429 }),
    );
    const res = await browserWritingRun(ARGS);
    expect(res.ok).toBe(false);
    expect(res.result).toBe('');
    expect(res.error).toMatch(/429/);
  });

  it('returns a network failure as an error', async () => {
    shell();
    vi.spyOn(globalThis, 'fetch').mockRejectedValue(new TypeError('Failed to fetch'));
    const res = await browserWritingRun(ARGS);
    expect(res.ok).toBe(false);
    expect(res.result).toBe('');
    expect(res.error).toBeTruthy();
  });

  it('returns an empty answer as an error', async () => {
    shell({ result: '   ' });
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ choices: [{ message: { content: '' } }] }), { status: 200 }),
    );
    const res = await browserWritingRun(ARGS);
    expect(res).toMatchObject({ ok: false, result: '' });
    expect(res.error).toMatch(/empty/i);
  });

  it('says it is not configured when no provider is chosen, and does not ask anything', async () => {
    saveBrowserAiConfig({ provider: 'none', baseUrl: '', model: '', apiKey: '', systemPrompt: '' });
    const call = shell();
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    const res = await browserWritingRun(ARGS);
    expect(res).toMatchObject({ ok: false, configured: false, error: 'not_configured' });
    expect(call).not.toHaveBeenCalled();
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('is an error while the notebook is not open', async () => {
    registerActiveBrowserClient(null);
    const res = await browserWritingRun(ARGS);
    expect(res.ok).toBe(false);
    expect(res.result).toBe('');
  });
});
