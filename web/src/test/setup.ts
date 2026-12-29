import '@testing-library/jest-dom/vitest';
import { cleanup, configure, getConfig } from '@testing-library/react';
import { afterEach } from 'vitest';
import { registerDictionary } from '@/i18n';
import { de } from '@/i18n/de';
import { en } from '@/i18n/en';
import { pl } from '@/i18n/pl';
import { stopFocusTracking } from '@/shell/focusReturnTracker';
import { useAppStore } from '@/store/appStore';
import { waitingForEffects } from './settledEffects';

// The app loads one dictionary at a time (`loadLanguage`); tests render in every language
// without waiting, so all three are there from the start (src/i18n/lazyLocale.test.ts tests the
// loading itself on a fresh module).
registerDictionary('pl', pl);
registerDictionary('en', en);
registerDictionary('de', de);

// Allow lazily loaded view chunks enough headroom on slower 2-vCPU CI runners. A slower machine
// still (a Raspberry Pi transforms a lazy view's chunk for longer than that) raises it for a run:
// BRULION_TEST_ASYNC_TIMEOUT=20000 npx vitest run … --testTimeout=120000
const asyncUtilTimeout = Number(process.env.BRULION_TEST_ASYNC_TIMEOUT);
configure({
  asyncUtilTimeout: Number.isFinite(asyncUtilTimeout) && asyncUtilTimeout > 0 ? asyncUtilTimeout : 5000,
  asyncWrapper: waitingForEffects(getConfig().asyncWrapper),
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  document.documentElement.removeAttribute('style');
  document.documentElement.dataset.theme = 'dark';
  document.documentElement.removeAttribute('data-outline-style');
  document.documentElement.removeAttribute('data-reduce-motion');
  document.documentElement.removeAttribute('data-flow-no-motion');
  stopFocusTracking();
});
