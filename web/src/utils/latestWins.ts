import { useEffect, useRef } from 'react';

/** One request's place in the order. */
export interface LatestTicket {
  /** False once its guard began a newer request or was invalidated. */
  isCurrent(): boolean;
}

export interface LatestWins {
  /** Starts a request: every ticket taken before stops being current. */
  begin(): LatestTicket;
  /**
   * A ticket for whatever is in flight now, starting nothing: stale with the next
   * `begin()` or `invalidate()`.
   */
  watch(): LatestTicket;
  /** Makes every ticket stale without starting a request. */
  invalidate(): void;
}

export function createLatestWins(): LatestWins {
  let token = 0;

  const makeTicket = (captured: number): LatestTicket => ({
    isCurrent: () => captured === token,
  });

  return {
    begin(): LatestTicket {
      token += 1;
      return makeTicket(token);
    },
    watch(): LatestTicket {
      return makeTicket(token);
    },
    invalidate(): void {
      token += 1;
    },
  };
}

/** One reading's place among the readings of the same thing. */
export interface AnswerTicket {
  /**
   * Asked right before the answer is shown: false when that of a reading begun later is shown
   * already. Unlike with `LatestTicket.isCurrent()` an answer is not lost because a newer one is
   * only on its way, or fails.
   */
  take(): boolean;
}

export interface AnswerOrder {
  begin(): AnswerTicket;
}

/** Keeps the answers of several readings of one thing from going back in time. */
export function createAnswerOrder(): AnswerOrder {
  let begun = 0;
  let shown = 0;
  return {
    begin() {
      begun += 1;
      const own = begun;
      return {
        take() {
          if (own < shown) return false;
          shown = own;
          return true;
        },
      };
    },
  };
}

/**
 * The guard of a component: the same object on every render, invalidated when the component
 * unmounts — unless the answer of a request must still be reported after that.
 */
export function useLatestWins(options?: { keepAfterUnmount?: boolean }): LatestWins {
  const guardRef = useRef<LatestWins | null>(null);
  if (!guardRef.current) {
    guardRef.current = createLatestWins();
  }
  const keepRef = useRef(options?.keepAfterUnmount === true);
  keepRef.current = options?.keepAfterUnmount === true;

  useEffect(() => {
    const guard = guardRef.current!;
    return () => {
      if (!keepRef.current) {
        guard.invalidate();
      }
    };
  }, []);

  return guardRef.current;
}
