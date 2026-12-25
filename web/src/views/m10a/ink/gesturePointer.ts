import { useEffect, useRef, useState } from 'react';
import { useAppStore } from '@/store/appStore';

interface Pointer {
  pointerId: number;
  pointerType?: string;
}

/**
 * The one pointer a gesture on a canvas belongs to. A palm put down beside the pen neither draws nor
 * ends the stroke, also when the system takes that palm back (`pointercancel`).
 */
export class GesturePointer {
  private current: Pointer | null = null;

  get isOn(): boolean {
    return this.current !== null;
  }

  /**
   * `pointer` begins a gesture. Answers false, and changes nothing, while another one is at it. A pen
   * takes the place of a touch, the palm that was down before it: `abandon` undoes what that one did.
   * (So does a pointer whose end was not heard: it is down again.)
   */
  begin({ pointerId, pointerType }: Pointer, abandon: () => void): boolean {
    const isPenAfterPalm = pointerType === 'pen' && this.current?.pointerType === 'touch';
    if (this.isOther({ pointerId }) && !isPenAfterPalm) return false;
    if (this.isOn) abandon();
    this.current = { pointerId, pointerType };
    return true;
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
): {
  lifted: (pointer: Pointer) => void;
  lost: (pointer: Pointer) => void;
  /** Ends the gesture, whichever pointer it has. Answers whether there was one. */
  end: () => boolean;
} {
  const finishNow = useRef(finish);
  finishNow.current = finish;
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
      end: () => end(),
    };
  });

  useEffect(() => {
    if (isLocked) ends.end();
    window.addEventListener('blur', ends.end);
    window.addEventListener('pointerup', ends.lifted);
    window.addEventListener('pointercancel', ends.lost);
    return () => {
      window.removeEventListener('blur', ends.end);
      window.removeEventListener('pointerup', ends.lifted);
      window.removeEventListener('pointercancel', ends.lost);
    };
  }, [ends, isLocked]);

  return ends;
}
