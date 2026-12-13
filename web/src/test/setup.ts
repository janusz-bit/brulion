import '@testing-library/jest-dom/vitest';
import { cleanup, configure } from '@testing-library/react';
import { afterEach } from 'vitest';
import { useAppStore } from '@/store/appStore';

// Allow lazily loaded view chunks enough headroom on slower 2-vCPU CI runners. A slower machine
// still (a Raspberry Pi transforms a lazy view's chunk for longer than that) raises it for a run:
// BRULION_TEST_ASYNC_TIMEOUT=20000 npx vitest run … --testTimeout=120000
const asyncUtilTimeout = Number(process.env.BRULION_TEST_ASYNC_TIMEOUT);
configure({
  asyncUtilTimeout: Number.isFinite(asyncUtilTimeout) && asyncUtilTimeout > 0 ? asyncUtilTimeout : 5000,
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  document.documentElement.removeAttribute('style');
  document.documentElement.dataset.theme = 'dark';
  document.documentElement.removeAttribute('data-outline-style');
  document.documentElement.removeAttribute('data-reduce-motion');
});
