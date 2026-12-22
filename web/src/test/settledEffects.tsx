import type { getConfig } from '@testing-library/react';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';

type AsyncWrapper = ReturnType<typeof getConfig>['asyncWrapper'];

// The real timers: tests put fakes in their place later.
const { setTimeout: realSetTimeout, clearTimeout: realClearTimeout } = globalThis;

/** Inside an `act()` that is still open React runs nothing until it ends: then the wait gives up. */
const GIVE_UP_MS = 1_000;

function Probe({ onEffect }: { onEffect: () => void }) {
  useEffect(onEffect, [onEffect]);
  return null;
}

/**
 * Resolves once the effects of everything React has committed so far have run: React runs the
 * effects of one commit before it makes the next, so those of a new root come after them all.
 */
async function effectsHaveRun(): Promise<void> {
  const scope = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
  const before = scope.IS_REACT_ACT_ENVIRONMENT;
  // As Testing Library does while a query waits: no warnings about updates outside act().
  scope.IS_REACT_ACT_ENVIRONMENT = false;
  try {
    await new Promise<void>((resolve) => {
      const giveUp = realSetTimeout(resolve, GIVE_UP_MS);
      const onEffect = () => {
        realClearTimeout(giveUp);
        resolve();
      };
      createRoot(document.createElement('div')).render(<Probe onEffect={onEffect} />);
    });
  } finally {
    scope.IS_REACT_ACT_ENVIRONMENT = before;
  }
}

/**
 * Testing Library's `asyncWrapper`, waiting also for the effects of what a query has found.
 *
 * `findBy…` and `waitFor` answer as soon as the DOM changes. A view whose chunk loads late (each
 * `lazyWithPreload` one) is committed outside `act()`, so its `useEffect`s run in a later task: on
 * a busy runner after the test's next line. A click then changed the store, but the view had not
 * subscribed to it yet and showed the change only a moment later.
 *
 * The price: a key sent right after `findBy…` no longer finds a `keydown` listener that an effect
 * adds too late, which in the app loses the key for good. A test of the first moment of a view
 * therefore acts from a `MutationObserver` (as `src/shell/typedAsItOpens.test.tsx`).
 */
export function waitingForEffects(libraryWrapper: AsyncWrapper): AsyncWrapper {
  return async (cb) => {
    const result: unknown = await libraryWrapper(cb);
    await effectsHaveRun();
    return result;
  };
}
