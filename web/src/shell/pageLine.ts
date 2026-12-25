import { sentIsSaved } from './androidRetire';

/**
 * What is asked of the shell for one page, one thing after another: a job begins once the one asked
 * for before it is done. So the note takes the changes in the order they were made, no late answer
 * shows older blocks over newer ones, and a job finds the page as the one before left it.
 *
 * A job may send several commands (a step with all the keys that waited for it). It waits for their
 * answers and for nothing else but jobs asked for before it: never for one behind it, so no two can
 * wait for each other. Another page has a line of its own.
 */
export class PageLine {
  private last: Promise<void> | null = null;
  private waiting = 0;

  /** Whether everything asked for is done. */
  get isIdle(): boolean {
    return this.last === null;
  }

  /** Whether a job waits for the one that has its turn. */
  get hasWaiting(): boolean {
    return this.waiting > 0;
  }

  /** Carries `job` out in its turn; at once when nothing is before it. */
  ask<T>(job: () => Promise<T>): Promise<T> {
    const inTurn = () => {
      this.waiting -= 1;
      return job();
    };
    this.waiting += 1;
    const done = this.last ? this.last.then(inTurn) : inTurn();
    // (A page that Android retired gets no answers any more: what is left is sent at once.)
    const over = sentIsSaved(() => done.then(() => undefined, () => undefined))();
    this.last = over;
    void over.then(() => {
      if (this.last === over) this.last = null;
    });
    return done;
  }
}
