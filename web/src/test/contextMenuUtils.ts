import { act, fireEvent } from '@testing-library/react';
import { vi } from 'vitest';
import { LONG_PRESS_MS } from '@/components';

/** jsdom has no PointerEvent: a MouseEvent carrying the pointer's id and type, as the browser sends. */
export function firePointer(
  type: 'pointerdown' | 'pointermove' | 'pointerup',
  target: Element,
  init: { pointerId: number; pointerType: string; clientX?: number; clientY?: number },
): void {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    clientX: init.clientX ?? 0,
    clientY: init.clientY ?? 0,
  });
  Object.defineProperty(event, 'pointerId', { value: init.pointerId });
  Object.defineProperty(event, 'pointerType', { value: init.pointerType });
  fireEvent(target, event);
}

export function setViewport(width: number, height = 900): void {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  fireEvent(window, new Event('resize'));
}

/** A right-click: the `contextmenu` event, returned so a test can read `defaultPrevented`. */
export function rightClick(target: Element, x = 120, y = 140): MouseEvent {
  const event = new MouseEvent('contextmenu', {
    bubbles: true,
    cancelable: true,
    clientX: x,
    clientY: y,
  });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
}

/** A finger held on `target` for the long-press time (needs `vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })`). */
export function longPress(target: Element, x = 50, y = 60): void {
  firePointer('pointerdown', target, { pointerType: 'touch', pointerId: 7, clientX: x, clientY: y });
  act(() => {
    vi.advanceTimersByTime(LONG_PRESS_MS);
  });
  firePointer('pointerup', target, { pointerType: 'touch', pointerId: 7 });
}

/** Only the timers a long press needs are faked, so `waitFor` keeps working. */
export function useLongPressTimers(): void {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
}
