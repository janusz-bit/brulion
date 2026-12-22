import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { normalizeWebViewerUrl, WebViewerView } from './WebViewerView';

async function bootWebViewer(language: UiLanguage, initialUrl?: string) {
  const client = new BrulionClient(createMockTransport({ language }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().navigate({
      destination: 'webViewer',
      ...(initialUrl ? { url: initialUrl } : {}),
    });
  });
}

describe('WebViewerView — refused addresses stay refused and explain why', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    cleanup();
  });

  it('continues to refuse non-http(s) schemes in normalizeWebViewerUrl', () => {
    expect(normalizeWebViewerUrl('file:///etc/passwd')).toBe('');
    expect(normalizeWebViewerUrl('javascript:alert(1)')).toBe('');
    expect(normalizeWebViewerUrl('data:text/html,<h1>x</h1>')).toBe('');
    expect(normalizeWebViewerUrl('https://example.com/zażółć')).toBe(
      'https://example.com/za%C5%BC%C3%B3%C5%82%C4%87',
    );
  });

  it.each<[UiLanguage, string, string]>([
    ['en', 'file:///etc/passwd', 'Only http:// and https:// addresses can be opened here.'],
    ['pl', 'javascript:alert(1)', 'Tutaj można otworzyć tylko adresy http:// i https://.'],
    ['de', 'file:///etc/hosts', 'Hier können nur Adressen mit http:// und https:// geöffnet werden.'],
  ])(
    'refuses %s submission of %s with an alert and renders no iframe',
    async (language, refusedUrl, expectedText) => {
      await bootWebViewer(language);
      const { container } = render(<WebViewerView />);

      const input = screen.getByPlaceholderText('https://obsidian.md');
      fireEvent.change(input, { target: { value: refusedUrl } });
      fireEvent.submit(container.querySelector('form')!);

      const alert = screen.getByTestId('web-viewer-error');
      expect(alert).toHaveAttribute('role', 'alert');
      expect(alert).toHaveTextContent(expectedText);
      expect(container.querySelector('iframe')).toBeNull();
    },
  );

  it('keeps an already-loaded page intact when a refused scheme is entered, then clears the error on valid input', async () => {
    await bootWebViewer('en', 'https://example.com/start');
    const { container } = render(<WebViewerView />);

    const iframeBefore = container.querySelector('iframe');
    expect(iframeBefore).toHaveAttribute('src', 'https://example.com/start');

    const input = screen.getByPlaceholderText('https://obsidian.md');
    fireEvent.change(input, { target: { value: 'javascript:alert(1)' } });
    fireEvent.submit(container.querySelector('form')!);

    expect(screen.getByTestId('web-viewer-error')).toHaveAttribute('role', 'alert');
    expect(container.querySelector('iframe')).toHaveAttribute('src', 'https://example.com/start');

    // Editing clears the error; submitting a valid URL navigates cleanly.
    fireEvent.change(input, { target: { value: 'https://example.com/next' } });
    expect(screen.queryByTestId('web-viewer-error')).toBeNull();
    fireEvent.submit(container.querySelector('form')!);
    expect(container.querySelector('iframe')).toHaveAttribute('src', 'https://example.com/next');
  });

  it('explains why an initial tab URL with a refused scheme was not opened', async () => {
    await bootWebViewer('pl', 'file:///etc/passwd');
    const { container } = render(<WebViewerView />);

    expect(screen.getByTestId('web-viewer-error')).toHaveTextContent(
      'Tutaj można otworzyć tylko adresy http:// i https://.',
    );
    expect(container.querySelector('iframe')).toBeNull();
  });
});
