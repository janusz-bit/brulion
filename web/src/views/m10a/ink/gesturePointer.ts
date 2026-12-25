import { useEffect, useRef, useState } from 'react';
import { useAppStore } from '@/store/appStore';

interface Pointer {
  pointerId: number;
  pointerType?: string;
}

interface PointerAt extends Pointer {
  clientX: number;
  clientY: number;
  timeStamp: number;
  /** Of what touches, in pixels, where the device says it. */
  width?: number;
  height?: number;
}

interface Press {
  at: PointerAt;
  /** Begins the gesture of this press anew. */
  again: () => void;
  /** It had only just begun when it gave way: it is taken for the finger, and what came after it for the palm. */
  isFirst?: boolean;
}

/** A touch that is so wide, in pixels, is no finger, not even a flat thumb. */
const PALM_WIDTH = 50;

/** Whether `a` is a palm beside the finger `b`, as far as the device says how large they are. */
function isPalmBeside(a: PointerAt, b: PointerAt): boolean {
  const [palm, finger] = [a, b].map(({ width = 0, height = 0 }) => Math.max(width, height));
  return palm! >= PALM_WIDTH && finger! > 0 && palm! > 1.5 * finger!;
}

/** Within this many milliseconds a finger and the palm of its hand are put down. */
const SAME_HAND_MS = 300;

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
  /** The touches that gave way to the one at the canvas, and are still down. */
  private resting: Press[] = [];

  get isOn(): boolean {
    return this.current !== null;
  }

  get isTouch(): boolean {
    return this.current?.at.pointerType === 'touch';
  }

  /**
   * `at` begins a gesture. Answers false, and changes nothing, while another one is at it. A touch
   * gives way to a pen, and to another touch as long as it rests: the thumb that holds the phone, or
   * a palm. Of those that rest the first to go somewhere has the gesture (`again`). `abandon` undoes
   * what the one before did, also of a pointer whose end was not heard: it is down again. Of two
   * touches of the same hand that have not drawn yet, a palm by its size has no gesture at all.
   */
  begin(at: PointerAt, abandon: () => void, again: () => void): boolean {
    const isAnother = this.isOther(at);
    const givesWay = this.isTouch && (at.pointerType === 'pen' || this.isAtRest);
    if (isAnother && !givesWay) return false;
    const { current } = this;
    const isSameHand =
      isAnother &&
      current !== null &&
      at.pointerType === 'touch' &&
      // (The older one, when it draws after all.)
      Math.abs(at.timeStamp - current.at.timeStamp) < SAME_HAND_MS;
    if (isSameHand && isPalmBeside(at, current.at)) return false;
    if (this.isOn) abandon();
    if (!isAnother || at.pointerType !== 'touch') this.resting = [];
    else if (current && !(isSameHand && isPalmBeside(current.at, at))) {
      this.resting.push({ ...current, isFirst: isSameHand });
    }
    this.current = { at, again };
    this.isAtRest = true;
    return true;
  }

  /** `pointer` has moved. Answers false when the gesture is another one's. */
  follow(pointer: PointerAt): boolean {
    const rested = this.resting.find(({ at }) => at.pointerId === pointer.pointerId);
    if (rested && (!this.isOn || this.isAtRest) && hasGone(rested.at, pointer)) {
      const others = this.resting.filter((press) => press !== rested);
      if (this.current) others.push(this.current);
      rested.again();
      this.resting = others;
    }
    if (this.isOther(pointer)) return false;
    if (this.current && hasGone(this.current.at, pointer)) this.isAtRest = false;
    return true;
  }

  isOther({ pointerId }: Pointer): boolean {
    return this.current !== null && this.current.at.pointerId !== pointerId;
  }

  /**
   * `pointer` is up. Answers what that ends: the gesture, as its own pointer; or a `palm`, which rested
   * beside the finger that was put down right before it, and that one may still go somewhere. When it
   * is that finger (the `first`), which gave way and went nowhere, its press has the gesture again, and
   * ends it. The other one may be the finger all the same: it still rests, and draws once it goes
   * somewhere.
   */
  lift(pointer: Pointer): 'gesture' | 'first' | 'palm' | null {
    const isIts = this.isOn && !this.isOther(pointer);
    const first = this.resting.find((press) => press.isFirst);
    if (first && (!this.isOn || this.isAtRest)) {
      if (isIts) return 'palm';
      if (first.at.pointerId === pointer.pointerId) {
        const other = this.current;
        first.again();
        if (this.isOn && !this.isOther(pointer)) {
          this.resting = other ? [other] : [];
          return 'first';
        }
      }
    }
    if (isIts) return 'gesture';
    this.forget(pointer);
    return null;
  }

  /** A pointer that is not the gesture's is up, or was taken back. */
  forget({ pointerId }: Pointer): void {
    this.resting = this.resting.filter(({ at }) => at.pointerId !== pointerId);
  }

  /**
   * Lets go of the pointer, whichever it is. Answers whether there was a gesture. `othersRest`: the
   * touches that gave way to it, a palm perhaps, may still go somewhere.
   */
  drop(othersRest = false): boolean {
    const wasOn = this.isOn;
    this.current = null;
    if (!othersRest) this.resting = [];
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
    /** Whether `gone` is the gesture's; another one is forgotten. */
    const isIts = (gone: Pointer) => {
      const isIts = pointer.isOn && !pointer.isOther(gone);
      if (!isIts) pointer.forget(gone);
      return isIts;
    };
    return {
      lifted: (gone: Pointer) => {
        const what = pointer.lift(gone);
        if (what === 'gesture') end('lifted');
        else if (what === 'first' && pointer.drop(true)) finishNow.current('lifted');
        else if (what === 'palm' && pointer.drop(true)) abandonNow.current();
      },
      lost: (gone: Pointer) => void (isIts(gone) && end()),
      cancelled: (gone: Pointer) => {
        if (!isIts(gone)) return;
        if (!pointer.isTouch) end();
        else if (pointer.drop(true)) abandonNow.current();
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
