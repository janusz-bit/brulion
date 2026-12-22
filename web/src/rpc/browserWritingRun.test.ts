import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BrulionClient } from './client';
import { registerActiveBrowserClient } from './browserClient';
import { browserWritingRun, saveBrowserAiConfig } from './browserParity';

/** The shell's two writing methods, answered as Rust does (the prompt is built there). */
function shell(overrides: { problem?: string; result?: string; finishProblem?: string } = {}) {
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
      problem: overrides.finishProblem ?? '',
      replacement: overrides.result ?? 'Übersetzt: Zażółć gęślą jaźń.',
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

  it('returns an answer that is empty after cleaning as it is: the window words it', async () => {
    shell({ result: '' });
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ choices: [{ message: { content: '   ' } }] }), { status: 200 }),
    );
    expect(await browserWritingRun(ARGS)).toMatchObject({ ok: true, result: '', replacement: '' });
  });

  it('hands on what Rust worked out for "Replace"', async () => {
    const call = shell();
    call.mockImplementation(async (method: string) =>
      method === 'writing.request'
        ? { problem: '', system: 'S', message: 'M', maxTokens: 1000, effort: 'low' }
        : { problem: '', result: ', który śpi.', replacement: 'Ala ma kota, który śpi.', diff: [] },
    );
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ choices: [{ message: { content: ', który śpi.' } }] }), { status: 200 }),
    );
    const res = await browserWritingRun({ action: 'continue', text: 'Ala ma kota' });
    expect(res).toMatchObject({ result: ', który śpi.', replacement: 'Ala ma kota, który śpi.' });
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
    expect(res).toMatchObject({ ok: false, result: '', error: 'notebook_not_open' });
  });

  it('refuses nothing it cannot answer: a problem Rust finds in the answer is an error', async () => {
    shell({ finishProblem: 'the answer or the text is too long (at most 100000 characters)' });
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ choices: [{ message: { content: 'x' } }] }), { status: 200 }),
    );
    const res = await browserWritingRun(ARGS);
    expect(res).toMatchObject({ ok: false, result: '' });
    expect(res.error).toMatch(/too long/);
  });

  describe('what the provider says about how it stopped', () => {
    const answer = (body: unknown) =>
      vi.spyOn(globalThis, 'fetch').mockResolvedValue(
        new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } }),
      );

    it.each([
      ['an OpenAI-compatible refusal', { choices: [{ message: { content: '', refusal: 'Nie mogę.' }, finish_reason: 'stop' }] }],
      ['a content filter', { choices: [{ message: { content: 'urwane' }, finish_reason: 'content_filter' }] }],
    ])('takes %s as an error, not as an answer', async (_name, body) => {
      const call = shell();
      answer(body);
      const res = await browserWritingRun(ARGS);
      expect(res).toMatchObject({ ok: false, result: '', error: 'refused' });
      // Nothing is cleaned or diffed for it.
      expect(call).not.toHaveBeenCalledWith('writing.finish', expect.anything());
    });

    it('takes an Anthropic refusal as an error too', async () => {
      saveBrowserAiConfig({
        provider: 'anthropic',
        baseUrl: 'https://api.anthropic.com',
        model: 'claude-sonnet-4-5',
        apiKey: 'sk-ant-test',
        systemPrompt: '',
      });
      shell();
      answer({ content: [{ text: '' }], stop_reason: 'refusal', model: 'claude-sonnet-4-5' });
      expect(await browserWritingRun(ARGS)).toMatchObject({ ok: false, error: 'refused' });
    });

    it.each([
      ['an OpenAI-compatible length', { choices: [{ message: { content: 'Początek odpowie' }, finish_reason: 'length' }] }],
    ])('shows %s as an answer that was cut off', async (_name, body) => {
      shell({ result: 'Początek odpowie' });
      answer(body);
      const res = await browserWritingRun(ARGS);
      expect(res).toMatchObject({ ok: true, result: 'Początek odpowie', cutOff: true });
    });

    it('shows Anthropic max_tokens as cut off, and a whole answer without the note', async () => {
      saveBrowserAiConfig({
        provider: 'anthropic',
        baseUrl: 'https://api.anthropic.com',
        model: 'claude-sonnet-4-5',
        apiKey: 'sk-ant-test',
        systemPrompt: '',
      });
      shell();
      answer({ content: [{ text: 'Urwane' }], stop_reason: 'max_tokens' });
      expect(await browserWritingRun(ARGS)).toMatchObject({ ok: true, cutOff: true });
      answer({ content: [{ text: 'Całe' }], stop_reason: 'end_turn' });
      const whole = await browserWritingRun(ARGS);
      expect(whole.ok).toBe(true);
      expect(whole.cutOff).toBeUndefined();
    });
  });

  describe('stopping and the time limit', () => {
    it('hands the stop to the request: an aborted fetch is the code "aborted"', async () => {
      shell();
      const controller = new AbortController();
      const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(
        (_url, init) =>
          new Promise((_resolve, reject) => {
            init?.signal?.addEventListener('abort', () =>
              reject(new DOMException('The operation was aborted.', 'AbortError')),
            );
          }),
      );
      const pending = browserWritingRun(ARGS, controller.signal);
      await vi.waitFor(() => expect(fetchSpy).toHaveBeenCalledTimes(1));
      expect((fetchSpy.mock.calls[0]![1] as RequestInit).signal?.aborted).toBe(false);
      controller.abort();
      expect(await pending).toMatchObject({ ok: false, result: '', error: 'aborted' });
      expect((fetchSpy.mock.calls[0]![1] as RequestInit).signal?.aborted).toBe(true);
    });

    it('a stop before the request starts ends it at once', async () => {
      shell();
      const controller = new AbortController();
      controller.abort();
      vi.spyOn(globalThis, 'fetch').mockImplementation(
        (_url, init) =>
          init?.signal?.aborted
            ? Promise.reject(new DOMException('aborted', 'AbortError'))
            : Promise.resolve(new Response('{}')),
      );
      expect(await browserWritingRun(ARGS, controller.signal)).toMatchObject({ error: 'aborted' });
    });

    it('gives up after the time limit with the code "timeout", not "aborted"', async () => {
      vi.useFakeTimers();
      try {
        shell();
        vi.spyOn(globalThis, 'fetch').mockImplementation(
          (_url, init) =>
            new Promise((_resolve, reject) => {
              init?.signal?.addEventListener('abort', () =>
                reject(new DOMException('The operation was aborted.', 'AbortError')),
              );
            }),
        );
        const pending = browserWritingRun(ARGS);
        await vi.advanceTimersByTimeAsync(299_000);
        let settled = false;
        void pending.then(() => {
          settled = true;
        });
        await vi.advanceTimersByTimeAsync(0);
        expect(settled).toBe(false);
        await vi.advanceTimersByTimeAsync(2_000);
        expect(await pending).toMatchObject({ ok: false, error: 'timeout' });
      } finally {
        vi.useRealTimers();
      }
    });

    it('a stop that comes between the steps ends the run before the next one', async () => {
      // After `writing.request`: the provider is not asked.
      const controller = new AbortController();
      const call = shell();
      call.mockImplementation(async (method: string) => {
        if (method === 'writing.request') controller.abort();
        return { problem: '', system: 'S', message: 'M', maxTokens: 1000, effort: 'low' };
      });
      const fetchSpy = vi.spyOn(globalThis, 'fetch');
      expect(await browserWritingRun(ARGS, controller.signal)).toMatchObject({ ok: false, error: 'aborted' });
      expect(fetchSpy).not.toHaveBeenCalled();
      expect(call).toHaveBeenCalledTimes(1);

      // Before the first step: nothing at all is asked.
      const already = new AbortController();
      already.abort();
      call.mockClear();
      expect(await browserWritingRun(ARGS, already.signal)).toMatchObject({ error: 'aborted' });
      expect(call).not.toHaveBeenCalled();
    });

    it('a stop after the provider answered does not go on to clean the answer', async () => {
      const controller = new AbortController();
      const call = shell();
      vi.spyOn(globalThis, 'fetch').mockImplementation(async () => {
        controller.abort();
        return new Response(JSON.stringify({ choices: [{ message: { content: 'x' } }] }), { status: 200 });
      });
      expect(await browserWritingRun(ARGS, controller.signal)).toMatchObject({ ok: false, error: 'aborted', result: '' });
      expect(call).not.toHaveBeenCalledWith('writing.finish', expect.anything());
    });

    it('a stop clears the time limit at once, and nothing fires later', async () => {
      vi.useFakeTimers();
      try {
        shell();
        const controller = new AbortController();
        vi.spyOn(globalThis, 'fetch').mockImplementation(
          (_url, init) =>
            new Promise((_resolve, reject) => {
              init?.signal?.addEventListener('abort', () =>
                reject(new DOMException('The operation was aborted.', 'AbortError')),
              );
            }),
        );
        const pending = browserWritingRun(ARGS, controller.signal);
        await vi.advanceTimersByTimeAsync(10);
        expect(vi.getTimerCount()).toBe(1);
        controller.abort();
        expect(await pending).toMatchObject({ error: 'aborted' });
        expect(vi.getTimerCount()).toBe(0);
      } finally {
        vi.useRealTimers();
      }
    });
  });
});
