import { act } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  focusFindingsSince,
  focusTrackerTimings,
  focusTrackingStats,
  lastFocusSeq,
  startFocusTracking,
  stopFocusTracking,
} from './focusReturnTracker';
import { collectFocusFindings, collectLayoutHealth, FINDING_RULES } from './layoutProbe';

// A button "Otwórz menu żółć" opens a dialog. The tracker is told nothing: it watches the page.
// jsdom keeps no layout, so overlays are shown by being in the document and not hidden.

const SETTLE = focusTrackerTimings.settle + focusTrackerTimings.coalesce + 10;

function openerButton(): HTMLButtonElement {
  const button = document.createElement('button');
  button.dataset.testid = 'open-btn';
  button.textContent = 'Otwórz menu żółć';
  document.body.append(button);
  return button;
}

function dialog(role = 'dialog', testid = 'settings-dialog'): HTMLElement {
  const el = document.createElement('div');
  el.setAttribute('role', role);
  el.dataset.testid = testid;
  const inner = document.createElement('button');
  inner.textContent = 'Zamknij';
  el.append(inner);
  return el;
}

async function settle(): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(SETTLE);
  });
}

async function open(el: HTMLElement): Promise<void> {
  document.body.append(el);
  (el.querySelector('button') as HTMLButtonElement).focus();
  await settle();
}

beforeEach(() => {
  vi.useFakeTimers();
  document.body.innerHTML = '';
});

afterEach(() => {
  stopFocusTracking();
  vi.useRealTimers();
  document.body.innerHTML = '';
});

describe('focus return tracking', () => {
  it('stays silent until it is started', async () => {
    const opener = openerButton();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    await settle();
    expect(focusFindingsSince(0)).toEqual([]);
    expect(focusTrackingStats()).toEqual({ tracking: false, closes: 0, unjudged: 0 });
  });

  it('is idempotent to start', () => {
    startFocusTracking();
    startFocusTracking();
    expect(focusTrackingStats().tracking).toBe(true);
  });

  it('records nothing when the overlay hands the focus back to its opener', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    opener.focus();
    await settle();
    expect(focusFindingsSince(0)).toEqual([]);
    expect(focusTrackingStats()).toEqual({ tracking: true, closes: 1, unjudged: 0 });
  });

  it('sees an overlay that was still transparent when it appeared, once it has faded in', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    // Outside `body`, like a running animation: no attribute of the page changes.
    const style = document.createElement('style');
    style.textContent = '[role="menu"] { opacity: 0; }';
    document.head.append(style);
    const el = dialog('menu', 'block-menu');
    await open(el);
    style.remove();
    el.dispatchEvent(new Event('animationend', { bubbles: true }));
    await settle();
    el.remove();
    await settle();
    expect(focusFindingsSince(0)).toMatchObject([{ kind: 'focus-lost', overlay: 'block-menu' }]);
  });

  it('records a focus-lost when the overlay closes with the focus on the body', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    await settle();
    expect(focusFindingsSince(0)).toEqual([
      {
        kind: 'focus-lost',
        seq: 1,
        overlay: 'settings-dialog',
        opener: 'open-btn',
        openerConnected: true,
      },
    ]);
  });

  it('waits for the framework: a focus restored after the close is not a loss', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(focusTrackerTimings.coalesce + 20);
    });
    opener.focus();
    await settle();
    expect(focusFindingsSince(0)).toEqual([]);
  });

  it('records an overlay that is hidden instead of removed', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog('menu', 'block-menu');
    await open(el);
    el.hidden = true;
    (document.activeElement as HTMLElement).blur();
    await settle();
    expect(focusFindingsSince(0).map((e) => [e.overlay, e.opener])).toEqual([['block-menu', 'open-btn']]);
  });

  it('does not judge a nested menu that closes inside a dialog that stays open', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const outer = dialog();
    await open(outer);
    const menu = dialog('menu', 'nested-menu');
    outer.append(menu);
    menu.querySelector('button')!.focus();
    await settle();
    menu.remove();
    (outer.querySelector('button') as HTMLButtonElement).focus();
    await settle();
    expect(focusFindingsSince(0)).toEqual([]);
    expect(focusTrackingStats().closes).toBe(0);
    outer.remove();
    opener.focus();
    await settle();
    expect(focusTrackingStats().closes).toBe(1);
    expect(focusFindingsSince(0)).toEqual([]);
  });

  it('says when the opener went away with the action', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    opener.remove();
    el.remove();
    await settle();
    expect(focusFindingsSince(0).map((e) => e.openerConnected)).toEqual([false]);
  });

  it('counts, and does not judge, an overlay opened with no focused control before it', async () => {
    startFocusTracking();
    const el = dialog();
    await open(el);
    el.remove();
    await settle();
    expect(focusFindingsSince(0)).toEqual([]);
    expect(focusTrackingStats()).toEqual({ tracking: true, closes: 1, unjudged: 1 });
  });

  it('does not judge an overlay dismissed by a press outside it: the focus goes where the user pressed', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    el.remove();
    (document.activeElement as HTMLElement).blur();
    await settle();
    expect(focusFindingsSince(0)).toEqual([]);
    expect(focusTrackingStats().unjudged).toBe(1);
  });

  it('judges an overlay closed by a press on its own close button', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.querySelector('button')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    el.remove();
    await settle();
    expect(focusFindingsSince(0)).toHaveLength(1);
  });

  it('is not fooled by the press that opened the overlay', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    await settle();
    expect(focusFindingsSince(0)).toHaveLength(1);
  });

  it('does not take an item of an overlay that is still fading in for the opener', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    el.style.opacity = '0';
    document.body.append(el);
    el.querySelector('button')!.focus();
    await settle();
    el.style.opacity = '1';
    await settle();
    el.remove();
    (document.activeElement as HTMLElement).blur();
    await settle();
    expect(focusFindingsSince(0).map((e) => e.opener)).toEqual(['open-btn']);
  });

  it('serves the findings after a sequence number', async () => {
    const opener = openerButton();
    startFocusTracking();
    for (let i = 0; i < 3; i += 1) {
      opener.focus();
      const el = dialog('dialog', `dialog-${i}`);
      await open(el);
      el.remove();
      await settle();
    }
    expect(focusFindingsSince(0).map((e) => e.seq)).toEqual([1, 2, 3]);
    expect(focusFindingsSince(1).map((e) => e.overlay)).toEqual(['dialog-1', 'dialog-2']);
    expect(focusFindingsSince(3)).toEqual([]);
    expect(lastFocusSeq()).toBe(3);
  });

  it('keeps the newest 50 findings', async () => {
    const opener = openerButton();
    startFocusTracking();
    for (let i = 0; i < 55; i += 1) {
      opener.focus();
      const el = dialog('dialog', `dialog-${i}`);
      await open(el);
      el.remove();
      await settle();
    }
    const kept = focusFindingsSince(0);
    expect(kept).toHaveLength(50);
    expect(kept[0]!.seq).toBe(6);
    expect(kept.at(-1)!.seq).toBe(55);
  });

  it('forgets everything when stopped', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    await settle();
    stopFocusTracking();
    expect(focusFindingsSince(0)).toEqual([]);
    expect(focusTrackingStats()).toEqual({ tracking: false, closes: 0, unjudged: 0 });
  });

  it('reaches the layout probe as a focus-lost finding that names DESIGN.md’s rule', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    await settle();
    const health = collectLayoutHealth();
    expect(health.findings.filter((f) => f.kind === 'focus-lost')).toMatchObject([
      {
        rule: FINDING_RULES['focus-lost'],
        objectName: 'open-btn',
        seq: 1,
        detail: { overlay: 'settings-dialog', opener: 'open-btn', openerConnected: true },
      },
    ]);
    expect(health.checks.focusReturn).toEqual({ tracking: true, closes: 1, unjudged: 0 });
    expect(collectFocusFindings(0)).toHaveLength(1);
    expect(collectFocusFindings(1)).toEqual([]);
  });

  it('stops cleanly without throwing when a pending scan timer fires after document teardown', async () => {
    startFocusTracking();
    document.body.append(dialog());
    // Flush the MutationObserver microtask so scheduleScan() queues the coalesced scan timer.
    await Promise.resolve();
    vi.stubGlobal('document', undefined);
    try {
      await vi.advanceTimersByTimeAsync(focusTrackerTimings.coalesce + 10);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(focusTrackingStats().tracking).toBe(false);
  });

  it('stops cleanly without throwing when a pending judge timer fires after document teardown', async () => {
    const opener = openerButton();
    startFocusTracking();
    opener.focus();
    const el = dialog();
    await open(el);
    el.remove();
    // Advance past coalesce so scan() queues the settle judge timer.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(focusTrackerTimings.coalesce + 5);
    });
    vi.stubGlobal('document', undefined);
    try {
      await vi.advanceTimersByTimeAsync(focusTrackerTimings.settle + 10);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(focusTrackingStats().tracking).toBe(false);
  });
});
