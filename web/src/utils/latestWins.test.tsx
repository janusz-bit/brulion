import { act, render, screen } from '@testing-library/react';
import { StrictMode, useEffect, useState } from 'react';
import { describe, expect, it } from 'vitest';
import {
  createAnswerOrder,
  createLatestWins,
  type LatestTicket,
  type LatestWins,
  useLatestWins,
} from './latestWins';

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

describe('createLatestWins', () => {
  it('keeps only the newer ticket current when two requests resolve out of order', async () => {
    const guard = createLatestWins();
    const first = deferred<string>();
    const second = deferred<string>();
    const results: string[] = [];

    const t1 = guard.begin();
    const p1 = first.promise.then((val) => {
      if (t1.isCurrent()) results.push(val);
    });

    const t2 = guard.begin();
    const p2 = second.promise.then((val) => {
      if (t2.isCurrent()) results.push(val);
    });

    second.resolve('gęś');
    await p2;
    first.resolve('żółw');
    await p1;

    expect(t1.isCurrent()).toBe(false);
    expect(t2.isCurrent()).toBe(true);
    expect(results).toEqual(['gęś']);
  });

  it('always keeps only the third request current across all six resolution orders', async () => {
    const permutations: Array<[number, number, number]> = [
      [0, 1, 2],
      [0, 2, 1],
      [1, 0, 2],
      [1, 2, 0],
      [2, 0, 1],
      [2, 1, 0],
    ];

    for (const order of permutations) {
      const guard = createLatestWins();
      const defs = [deferred<string>(), deferred<string>(), deferred<string>()];
      const labels = ['pierwszy-żółw', 'drugi-łąka', 'trzeci-źdźbło'];
      const kept: string[] = [];

      const promises = defs.map((d) => {
        const ticket = guard.begin();
        return d.promise.then((val) => {
          if (ticket.isCurrent()) kept.push(val);
        });
      });

      for (const idx of order) {
        defs[idx]!.resolve(labels[idx]!);
        await promises[idx];
      }

      expect(kept, `order ${order.join(',')}`).toEqual(['trzeci-źdźbło']);
    }
  });

  it('stales tickets on invalidate() and allows reuse via subsequent begin()', () => {
    const guard = createLatestWins();
    const t1 = guard.begin();
    expect(t1.isCurrent()).toBe(true);

    guard.invalidate();
    expect(t1.isCurrent()).toBe(false);

    const t2 = guard.begin();
    expect(t1.isCurrent()).toBe(false);
    expect(t2.isCurrent()).toBe(true);
  });

  it('supports watch() without bumping and stales watched tickets on next begin() or invalidate()', () => {
    const guard = createLatestWins();
    const w1 = guard.watch();
    const w2 = guard.watch();
    expect(w1.isCurrent()).toBe(true);
    expect(w2.isCurrent()).toBe(true);

    const t1 = guard.begin();
    expect(w1.isCurrent()).toBe(false);
    expect(w2.isCurrent()).toBe(false);
    expect(t1.isCurrent()).toBe(true);

    const w3 = guard.watch();
    expect(t1.isCurrent()).toBe(true);
    expect(w3.isCurrent()).toBe(true);

    guard.invalidate();
    expect(t1.isCurrent()).toBe(false);
    expect(w3.isCurrent()).toBe(false);
  });

  it('keeps independent guards completely isolated', () => {
    const a = createLatestWins();
    const b = createLatestWins();

    const ta = a.begin();
    const tb = b.begin();

    a.invalidate();
    expect(ta.isCurrent()).toBe(false);
    expect(tb.isCurrent()).toBe(true);

    b.begin();
    expect(tb.isCurrent()).toBe(false);
  });
});

describe('useLatestWins', () => {
  it('returns the same guard identity across renders and distinct guards per instance', () => {
    const seenA: LatestWins[] = [];
    const seenB: LatestWins[] = [];

    function Probe({ bucket }: { bucket: LatestWins[]; tick: number }) {
      const guard = useLatestWins();
      bucket.push(guard);
      return null;
    }

    const { rerender } = render(
      <>
        <Probe bucket={seenA} tick={1} />
        <Probe bucket={seenB} tick={1} />
      </>,
    );
    rerender(
      <>
        <Probe bucket={seenA} tick={2} />
        <Probe bucket={seenB} tick={2} />
      </>,
    );

    expect(seenA[0]).toBe(seenA[1]);
    expect(seenB[0]).toBe(seenB[1]);
    expect(seenA[0]).not.toBe(seenB[0]);
  });

  it('invalidates active tickets on unmount by default, and keeps them with keepAfterUnmount', () => {
    let defaultTicket!: LatestTicket;
    let keptTicket!: LatestTicket;

    function DefaultComp() {
      const guard = useLatestWins();
      useEffect(() => {
        defaultTicket = guard.begin();
      }, [guard]);
      return null;
    }

    function KeptComp() {
      const guard = useLatestWins({ keepAfterUnmount: true });
      useEffect(() => {
        keptTicket = guard.begin();
      }, [guard]);
      return null;
    }

    const { unmount } = render(
      <>
        <DefaultComp />
        <KeptComp />
      </>,
    );

    expect(defaultTicket.isCurrent()).toBe(true);
    expect(keptTicket.isCurrent()).toBe(true);

    unmount();

    expect(defaultTicket.isCurrent()).toBe(false);
    expect(keptTicket.isCurrent()).toBe(true);
  });

  it('stales the first StrictMode pass ticket and works cleanly after remount', () => {
    const tickets: LatestTicket[] = [];

    function StrictComp() {
      const guard = useLatestWins();
      useEffect(() => {
        tickets.push(guard.begin());
      }, [guard]);
      return null;
    }

    const { unmount } = render(
      <StrictMode>
        <StrictComp />
      </StrictMode>,
    );

    expect(tickets.length).toBe(2);
    expect(tickets[0]!.isCurrent()).toBe(false);
    expect(tickets[1]!.isCurrent()).toBe(true);

    unmount();
    expect(tickets[1]!.isCurrent()).toBe(false);
  });

  it('drops stale prop-driven responses and post-unmount responses in a live component', async () => {
    const loaders = new Map<string, ReturnType<typeof deferred<string>>>();
    const writes: string[] = [];

    function Loader({ query }: { query: string }) {
      const guard = useLatestWins();
      const [shown, setShown] = useState('empty');

      useEffect(() => {
        const ticket = guard.begin();
        const d = deferred<string>();
        loaders.set(query, d);
        void d.promise.then((value) => {
          if (!ticket.isCurrent()) return;
          writes.push(value);
          setShown(value);
        });
      }, [guard, query]);

      return <div data-testid="shown">{shown}</div>;
    }

    const { rerender, unmount } = render(<Loader query="a" />);
    rerender(<Loader query="b" />);

    await act(async () => {
      loaders.get('b')!.resolve('odpowiedź-b-żółw');
      await Promise.resolve();
    });
    expect(screen.getByTestId('shown').textContent).toBe('odpowiedź-b-żółw');

    await act(async () => {
      loaders.get('a')!.resolve('stara-a');
      await Promise.resolve();
    });
    expect(screen.getByTestId('shown').textContent).toBe('odpowiedź-b-żółw');
    expect(writes).toEqual(['odpowiedź-b-żółw']);

    rerender(<Loader query="c" />);
    unmount();
    await act(async () => {
      loaders.get('c')!.resolve('po-odmontowaniu');
      await Promise.resolve();
    });
    expect(writes).toEqual(['odpowiedź-b-żółw']);
  });
});

describe('createAnswerOrder', () => {
  it('shows answers in the order their readings began, never an older one after a newer one', () => {
    const order = createAnswerOrder();
    const [first, second, third] = [order.begin(), order.begin(), order.begin()];
    expect(first.take()).toBe(true);
    expect(third.take()).toBe(true);
    expect(second.take()).toBe(false);
    expect(order.begin().take()).toBe(true);
  });

  it('does not lose an answer because a newer reading is on its way or has failed', () => {
    const order = createAnswerOrder();
    const first = order.begin();
    order.begin();
    expect(first.take()).toBe(true);
  });
});
