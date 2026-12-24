import { useState } from 'react';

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

  /** `pointer` was let go or taken back. Answers whether the gesture ends with it. */
  end(pointer: Pointer): boolean {
    if (this.isOther(pointer)) return false;
    this.current = null;
    return true;
  }
}

export function useGesturePointer(): GesturePointer {
  return useState(() => new GesturePointer())[0];
}
