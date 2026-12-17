import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient } from '@/rpc';
import { createCaseTwinTransport } from '@/rpc/testCaseTwins';
import { translate } from '@/i18n';
import { useAppStore } from '@/store/appStore';
import { WebViewerView } from './WebViewerView';

const OLD_CLIP = '---\nsource: "stary"\n---\n# źródło.pl\n\nMoje notatki: zażółć gęślą jaźń\n';

describe('Web viewer: "Save to vault" never writes over a note already there', () => {
  let client: BrulionClient;

  beforeEach(async () => {
    client = new BrulionClient(createCaseTwinTransport());
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().navigate({ destination: 'webViewer' });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  async function pageTitled(title: string) {
    const tree = await client.call('tree.list', {});
    const found = tree.folders.flatMap((f) => f.pages).find((p) => p.title === title);
    return found ? client.call('page.read', { pageId: found.id }) : null;
  }

  async function saveClip(url: string) {
    const { container } = render(<WebViewerView />);
    fireEvent.change(screen.getByPlaceholderText('https://obsidian.md'), { target: { value: url } });
    fireEvent.submit(container.querySelector('form')!);
    fireEvent.click(
      screen.getByRole('button', {
        name: translate(useAppStore.getState().language, 'webViewerSaveVault'),
      }),
    );
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('page'));
  }

  it.each([
    ['Clip — źródło.pl', 'https://zrodlo.pl/wpis', 'Źródło.pl'],
    ['Clip — Example.com', 'https://www.example.com/wpis', null],
  ])('keeps "%s" and numbers the new clipping', async (existing, url, shownHost) => {
    // `new URL()` answers with the punycode of a Polish host; the title is what is tested here.
    if (shownHost) vi.spyOn(URL.prototype, 'hostname', 'get').mockReturnValue(shownHost);
    const host = shownHost ?? 'example.com';
    const made = await client.call('page.create', { title: existing });
    await client.call('page.write', { pageId: made.id, content: OLD_CLIP });
    const before = await client.call('page.read', { pageId: made.id });

    await saveClip(url);

    expect(await client.call('page.read', { pageId: made.id })).toEqual(before);
    const clip = await pageTitled(`Clip — ${host} 2`);
    expect(clip?.content).toContain(`source: "${url}"`);
    expect(useAppStore.getState().activePage?.id).toBe(clip?.id);
  });

  it('keeps the plain name when no note has it', async () => {
    await saveClip('https://example.com/wpis');
    const clip = await pageTitled('Clip — example.com');
    expect(clip?.content).toContain('# example.com\n');
    expect(await pageTitled('Clip — example.com 2')).toBeNull();
  });
});
