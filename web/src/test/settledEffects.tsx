import type { getConfig } from '@testing-library/react';
import { useEffect } from 'react';
import { createRoot, type Root } from 'react-dom/client';

type AsyncWrapper = ReturnType<typeof getConfig>['asyncWrapper'];

function Probe({ onEffect }: { onEffect: () => void }) {
  useEffect(onEffect, [onEffect]);
  return null;
}

let probeRoot: Root | null = null;

/**
 * Resolves once the effects of everything React has committed so far have run: React runs the
 * effects of one commit before it begins the next, so the probe's effect comes after them all.
 */
function effectsHaveRun(): Promise<void> {
  const root = (probeRoot ??= createRoot(document.createElement('div')));
  return new Promise((resolve) => root.render(<Probe onEffect={resolve} />));
}

/**
 * Testing Library's `asyncWrapper`, waiting also for the effects of what a query has found.
 *
 * `findBy…` and `waitFor` answer as soon as the DOM changes. A view whose chunk loads late (each
 * `lazyWithPreload` one) is committed outside `act()`, so its `useEffect`s — the store
 * subscription, the `keydown` listeners — run in a later task: on a busy runner after the test's
 * next line, whose click then changed the store but not the screen, and whose key was lost.
 */
export function waitingForEffects(libraryWrapper: AsyncWrapper): AsyncWrapper {
  return (cb) =>
    libraryWrapper(async () => {
      const result: unknown = await cb();
      await effectsHaveRun();
      return result;
    });
}
