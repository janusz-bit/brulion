import { useEffect, useRef, useState } from 'react';
import { useAppStore } from '@/store/appStore';

interface Pointer {
  pointerId: number;
  pointerType?: string;
  clientX?: number;
  clientY?: number;
}

/** A finger that has gone no further than this many pixels only rests. */
const AT_REST = 4;

/**
 * The one pointer a gesture on a canvas belongs to. A palm put down beside the pen neither draws nor
 * ends the stroke, also when the system takes that palm back (`pointercancel`).
 */
export class GesturePointer {
  private current: (Pointer & { isAtRest: boolean }) | null = null;

  get isOn(): boolean {
    return this.current !== null;
  }

  get isTouch(): boolean {
    return this.current?.pointerType === 'touch';
  }

  /**
   * `pointer` begins a gesture. Answers false, and changes nothing, while another one is at it. A
   * touch gives way to a pen, and to any other pointer as long as it only rests (the thumb that holds
   * the phone): `abandon` undoes what it did. (So does a pointer whose end was not heard: it is down
   * again.)
   */
  begin({ pointerId, pointerType, clientX, clientY }: Pointer, abandon: () => void): boolean {
    const givesWay = this.isTouch && (pointerType === 'pen' || this.current!.isAtRest);
    if (this.isOther({ pointerId }) && !givesWay) return false;
    if (this.isOn) abandon();
    this.current = { pointerId, pointerType, clientX, clientY, isAtRest: true };
    return true;
  }

  /** The gesture's pointer is at another place. */
  moved({ clientX = 0, clientY = 0 }: Pointer): void {
    const from = this.current;
    if (from && Math.hypot(clientX - (from.clientX ?? 0), clientY - (from.clientY ?? 0)) > AT_REST) {
      from.isAtRest = false;
    }
  }

  isOther({ pointerId }: Pointer): boolean {
    return this.current !== null && this.current.pointerId !== pointerId;
  }

  /** Lets go of the pointer, whichever it is. Answers whether there was a gesture. */
  drop(): boolean {
    const wasOn = this.isOn;
    this.current = null;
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
