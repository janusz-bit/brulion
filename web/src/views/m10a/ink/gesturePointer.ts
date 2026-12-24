import { useEffect, useRef, useState } from 'react';
import { useAppStore } from '@/store/appStore';

interface Pointer {
  pointerId: number;
}

/**
 * The one pointer a gesture on a canvas belongs to. A palm put down beside the pen neither draws nor
 * ends the stroke, also when the system takes that palm back (`pointercancel`).
 */
class GesturePointer {
  private current: number | null = null;

  /** `pointer` begins a gesture. Answers false, and changes nothing, while another one is at it. */
  begin(pointer: Pointer): boolean {
    if (this.isOther(pointer)) return false;
    this.current = pointer.pointerId;
    return true;
  }

  isOther({ pointerId }: Pointer): boolean {
    return this.current !== null && this.current !== pointerId;
  }

  /** Lets go of the pointer, whichever it is. Answers whether there was a gesture. */
  drop(): boolean {
    const wasOn = this.current !== null;
    this.current = null;
    return wasOn;
  }
}

/**
 * The gesture of a canvas, which `finish` ends as it stands. It ends with its own pointer
 * (`endWith`), and when that one is lost without a word: the window loses the focus, or the app is
 * locked. (A pointer that comes back is another one, and would be kept out for good.)
 */
export function useGesture(finish: () => void): {
  pointer: GesturePointer;
  endWith: (pointer: Pointer) => void;
} {
  const [pointer] = useState(() => new GesturePointer());
  const finishNow = useRef(finish);
  finishNow.current = finish;
  const isLocked = useAppStore((s) => s.lockStatus.locked);

  useEffect(() => {
    const lost = () => {
      if (pointer.drop()) finishNow.current();
    };
    if (isLocked) lost();
    window.addEventListener('blur', lost);
    return () => window.removeEventListener('blur', lost);
  }, [pointer, isLocked]);

  return {
    pointer,
    endWith: (gone) => {
      if (!pointer.isOther(gone) && pointer.drop()) finish();
    },
  };
}
