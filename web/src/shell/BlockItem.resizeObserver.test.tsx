import { act, cleanup, fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem } from './BlockItem';

let charsPerLine = 30;
let observeCalls = 0;
let disconnectCalls = 0;
let resizeObserverCallbacks: Array<() => void> = [];
let mockWrapWidth = 300;

function wrappedHeight(el: HTMLTextAreaElement): number {
  const lines = el.value
    .split('\n')
    .reduce((sum, line) => sum + Math.max(1, Math.ceil(line.length / charsPerLine)), 0);
  return lines * 24;
}

describe('BlockItem ResizeObserver stability on typing', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    charsPerLine = 30;
    observeCalls = 0;
    disconnectCalls = 0;
    resizeObserverCallbacks = [];
    mockWrapWidth = 300;

    vi.spyOn(HTMLTextAreaElement.prototype, 'scrollHeight', 'get').mockImplementation(function (
      this: HTMLTextAreaElement,
    ) {
      return wrappedHeight(this);
    });
    vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => mockWrapWidth);

    vi.stubGlobal(
      'ResizeObserver',
      class {
        private readonly cb: () => void;
        constructor(cb: () => void) {
          this.cb = cb;
        }
        observe() {
          observeCalls += 1;
          resizeObserverCallbacks.push(this.cb);
        }
        unobserve() {}
        disconnect() {
          disconnectCalls += 1;
        }
      },
    );
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('registers ResizeObserver and window resize listener ONCE on entering edit mode, not per keystroke', () => {
    const addResizeSpy = vi.spyOn(window, 'addEventListener');
    const removeResizeSpy = vi.spyOn(window, 'removeEventListener');

    const block: EditorBlock = {
      id: 'blk-1',
      indent: 0,
      text: 'Start',
      hasChildren: false,
    };

    const { container } = render(<BlockItem block={block} editable isFocused />);
    const textarea = container.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    expect(textarea).not.toBeNull();
    expect(observeCalls).toBe(1);
    expect(disconnectCalls).toBe(0);

    const resizeAddCountBefore = addResizeSpy.mock.calls.filter(([ev]) => ev === 'resize').length;
    const resizeRemoveCountBefore = removeResizeSpy.mock.calls.filter(
      ([ev]) => ev === 'resize',
    ).length;

    // Type 5 characters one by one.
    const steps = ['Start1', 'Start12', 'Start123', 'Start1234', 'Start12345'];
    for (const nextValue of steps) {
      fireEvent.change(textarea, { target: { value: nextValue } });
    }

    // Observer and resize listener must NOT have been torn down and recreated per keystroke!
    expect(observeCalls).toBe(1);
    expect(disconnectCalls).toBe(0);
    expect(addResizeSpy.mock.calls.filter(([ev]) => ev === 'resize').length).toBe(
      resizeAddCountBefore,
    );
    expect(removeResizeSpy.mock.calls.filter(([ev]) => ev === 'resize').length).toBe(
      resizeRemoveCountBefore,
    );

    // Growing across wrapped lines updates height accurately.
    const longLine = 'Zażółć gęślą jaźń — '.repeat(4);
    fireEvent.change(textarea, { target: { value: longLine } });
    expect(textarea.style.height).toBe(`${wrappedHeight(textarea)}px`);

    // Deleting back to short text shrinks height accurately.
    fireEvent.change(textarea, { target: { value: 'Hi' } });
    expect(textarea.style.height).toBe('24px');

    // Container width change triggers refit via the single ResizeObserver.
    fireEvent.change(textarea, { target: { value: '1234567890123456789012345' } });
    expect(textarea.style.height).toBe('24px');
    charsPerLine = 10;
    mockWrapWidth = 150;
    act(() => {
      for (const cb of resizeObserverCallbacks) cb();
    });
    expect(textarea.style.height).toBe('72px');
  });
});
