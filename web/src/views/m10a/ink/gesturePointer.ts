import { useEffect, useRef, useState } from 'react';
import { useAppStore } from '@/store/appStore';

interface Pointer {
  pointerId: number;
  pointerType?: string;
}

interface PointerAt extends Pointer {
  clientX: number;
  clientY: number;
}

interface Press {
  at: PointerAt;
  /** Begins the gesture of this press anew. */
  again: () => void;
}

/** A touch that has gone less than this many pixels rests, though it trembles. */
const TOUCH_SLOP = 8;
const hasGone = (from: PointerAt, to: PointerAt) =>
  Math.hypot(to.clientX - from.clientX, to.clientY - from.clientY) >= TOUCH_SLOP;

/**
 * The one pointer a gesture on a canvas belongs to. A palm put down beside the pen neither draws nor
 * ends the stroke, also when the system takes that palm back (`pointercancel`).
 */
export class GesturePointer {
  private current: Press | null = null;
  private isAtRest = true;
  /** The touch that gave way to the one at the canvas. */
  private gaveWay: Press | null = null;

  get isOn(): boolean {
    return this.current !== null;
  }

  get isTouch(): boolean {
    return this.current?.at.pointerType === 'touch';
  }

  /**
   * `at` begins a gesture. Answers false, and changes nothing, while another one is at it. A touch
   * gives way to a pen, and to another touch as long as it rests: the thumb that holds the phone, or
   * a palm. Of two that rest the first to go somewhere has the gesture (`again`). `abandon` undoes
   * what the one before did, also of a pointer whose end was not heard: it is down again.
   */
  begin(at: PointerAt, abandon: () => void, again: () => void): boolean {
    const isAnother = this.isOther(at);
    const givesWay = this.isTouch && (at.pointerType === 'pen' || this.isAtRest);
    if (isAnother && !givesWay) return false;
    if (this.isOn) abandon();
    this.gaveWay = isAnother && at.pointerType === 'touch' ? this.current : null;
    this.current = { at, again };
    this.isAtRest = true;
    return true;
  }

  /** `pointer` has moved. Answers false when the gesture is another one's. */
  follow(pointer: PointerAt): boolean {
    const { gaveWay } = this;
    const isItsMove = gaveWay && gaveWay.at.pointerId === pointer.pointerId;
    if (isItsMove && this.isAtRest && hasGone(gaveWay.at, pointer)) gaveWay.again();
    if (this.isOther(pointer)) return false;
    if (this.current && hasGone(this.current.at, pointer)) this.isAtRest = false;
    return true;
  }

  isOther({ pointerId }: Pointer): boolean {
    return this.current !== null && this.current.at.pointerId !== pointerId;
  }

  /** Lets go of the pointer, whichever it is. Answers whether there was a gesture. */
  drop(): boolean {
    const wasOn = this.isOn;
    this.current = null;
    this.gaveWay = null;
    return wasOn;
  }
}

export function useGesturePointer(): GesturePointer {
  return useState(() => new GesturePointer())[0];
}

/** How a gesture ended: its pointer was lifted, or lost before that. */
export type GestureEnd = 'lifted' | 'lost';

/**
 * The gesture of a canvas, which `finish` ends as it stands. It ends with its own pointer, and when
 * that one is lost without a word: the window loses the focus, or the app is locked. (A pointer that
 * comes back is another one, and would be kept out for good.) One that the canvas could not capture,
 * as that of the remote control, is lifted wherever that is in the window.
 */
export function useGesture(
  pointer: GesturePointer,
  finish: (end: GestureEnd) => void,
  abandon: () => void,
): {
  lifted: (pointer: Pointer) => void;
  lost: (pointer: Pointer) => void;
  /** The system took the pointer back: a touch was a palm, or a swipe from the edge, and drew nothing. */
  cancelled: (pointer: Pointer) => void;
  /** Ends the gesture, whichever pointer it has. Answers whether there was one. */
  end: () => boolean;
} {
  const finishNow = useRef(finish);
  finishNow.current = finish;
  const abandonNow = useRef(abandon);
  abandonNow.current = abandon;
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const [ends] = useState(() => {
    const end = (how: GestureEnd = 'lost') => {
      const wasOn = pointer.drop();
      if (wasOn) finishNow.current(how);
      return wasOn;
    };
    return {
      lifted: (gone: Pointer) => void (pointer.isOther(gone) || end('lifted')),
      lost: (gone: Pointer) => void (pointer.isOther(gone) || end()),
      cancelled: (gone: Pointer) => {
        if (pointer.isOther(gone)) return;
        const { isTouch } = pointer;
        if (!isTouch) end();
        else if (pointer.drop()) abandonNow.current();
      },
      end: () => end(),
    };
  });

  useEffect(() => {
    if (isLocked) ends.end();
    window.addEventListener('blur', ends.end);
    window.addEventListener('pointerup', ends.lifted);
    window.addEventListener('pointercancel', ends.cancelled);
    return () => {
      window.removeEventListener('blur', ends.end);
      window.removeEventListener('pointerup', ends.lifted);
      window.removeEventListener('pointercancel', ends.cancelled);
    };
  }, [ends, isLocked]);

  return ends;
}
