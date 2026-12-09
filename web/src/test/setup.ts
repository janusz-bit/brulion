import '@testing-library/jest-dom/vitest';
import { cleanup, configure } from '@testing-library/react';
import { afterEach } from 'vitest';
import { useAppStore } from '@/store/appStore';

// Allow lazily loaded view chunks enough headroom on slower 2-vCPU CI runners.
configure({ asyncUtilTimeout: 3000 });

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  document.documentElement.removeAttribute('style');
  document.documentElement.dataset.theme = 'dark';
  document.documentElement.removeAttribute('data-outline-style');
  document.documentElement.removeAttribute('data-reduce-motion');
});
