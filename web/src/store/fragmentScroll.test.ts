import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * A page opened at a heading looks for it a few times, 80 ms apart, until it is drawn. The search
 * ends when another one starts and when the store goes: it went on after a test's window was gone
 * ("window is not defined", a red run of a pull request that had nothing to do with it).
 */
describe('the search for the heading a page is opened at', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  async function openAt(heading: string) {
    await useAppStore.getState().openPage('page-nocny2', { heading });
  }

  /** The headings looked for in the next `ms`. */
  async function lookedForWithin(ms: number) {
    const looked = vi.spyOn(document, 'getElementById');
    await new Promise((resolve) => setTimeout(resolve, ms));
    const ids = looked.mock.calls.map(([id]) => id).filter((id) => id.startsWith('heading-'));
    looked.mockRestore();
    return new Set(ids);
  }

  it('gives way to the next one and ends with the store', async () => {
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport({ language: 'pl' })));

    await openAt('Plan zniknął');
    expect(await lookedForWithin(120)).toEqual(new Set(['heading-plan-zniknal']));

    await openAt('Cel żółwia');
    expect(await lookedForWithin(120)).toEqual(new Set(['heading-cel-zolwia']));

    useAppStore.getState().dispose();
    expect(await lookedForWithin(200)).toEqual(new Set());
  });
});
