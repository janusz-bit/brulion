import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/react';
import { afterEach } from 'vitest';
import { useAppStore } from '@/store/appStore';

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  document.documentElement.removeAttribute('style');
  document.documentElement.dataset.theme = 'dark';
  document.documentElement.removeAttribute('data-outline-style');
  document.documentElement.removeAttribute('data-reduce-motion');
});
