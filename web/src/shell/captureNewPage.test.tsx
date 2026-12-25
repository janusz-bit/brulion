import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { BrulionClient, createMockTransport, RpcCallError, type RpcTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  localStorage.clear();
});

it('a new page that was written is saved, also when what follows is refused', async () => {
  await loadLanguage('en');
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  let writes = 0;
  const call: RpcTransport['call'] = async (method, params) => {
    if (writes > 0 && ['page.backlinks', 'page.outline'].includes(method)) {
      throw new RpcCallError('The app is locked', 'locked');
    }
    if (method === 'page.write') writes += 1;
    return base.call(method, params);
  };
  render(<App client={new BrulionClient({ ...base, call })} />);
  await screen.findByTestId('app-shell');
  await waitFor(() => expect(useAppStore.getState().journalDays).not.toEqual([]));
  act(() => useAppStore.getState().openQuickCapture(''));
  fireEvent.click(await screen.findByTestId('capture-target-page'));
  fireEvent.change(screen.getByTestId('capture-textarea'), { target: { value: 'Żółta lista' } });
  fireEvent.click(screen.getByTestId('capture-save-btn'));
  await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull(), { timeout: 5000 });
  expect(writes).toBe(1);
  expect(useAppStore.getState().activePage?.content).toContain('Żółta lista');
}, 30_000);
