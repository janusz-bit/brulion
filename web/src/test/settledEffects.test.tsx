import { fireEvent, screen } from '@testing-library/react';
import { useEffect, useLayoutEffect, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';

let root: Root | null = null;

function setActEnvironment(on: boolean) {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = on;
}

/** Listens for keys from an effect, as the calendar and the command palette do. */
function LateView() {
  const [keys, setKeys] = useState('');
  useLayoutEffect(() => {
    // A commit longer than React's slice of 5 ms, as on a busy runner: React lets the page have
    // its turn before it runs the effects.
    const until = performance.now() + 20;
    while (performance.now() < until);
  }, []);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => setKeys((before) => before + event.key);
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);
  return <p data-testid="late-view">{keys}</p>;
}

afterEach(() => {
  vi.restoreAllMocks();
  setActEnvironment(false);
  root?.unmount();
  root = null;
  document.body.replaceChildren();
  setActEnvironment(true);
});

it('a query that waits answers only when what it has found listens', async () => {
  // The library itself waits for one timer after a query. Whether React's task or that timer
  // comes first is chance; here the timer always does.
  const realSetTimeout = globalThis.setTimeout;
  vi.spyOn(globalThis, 'setTimeout').mockImplementation(((run: () => void, ms?: number) => {
    if (ms !== 0) return realSetTimeout(run, ms);
    queueMicrotask(run);
    return 0;
  }) as unknown as typeof setTimeout);

  // Outside act(), as React commits a view whose chunk has just loaded.
  setActEnvironment(false);
  root = createRoot(document.body.appendChild(document.createElement('div')));
  root.render(<LateView />);
  setActEnvironment(true);

  const view = await screen.findByTestId('late-view');
  fireEvent.keyDown(window, { key: 'ż' });

  expect(view).toHaveTextContent('ż');
});
