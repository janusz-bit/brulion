import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  armTypeAhead,
  deliverTypeAhead,
  disarmTypeAhead,
  heldTypeAhead,
  TYPE_AHEAD_TTL_MS,
  typeAheadArmed,
} from './typeAhead';

const inSection = (el: Element) => el.closest('[data-section]') !== null;

const POLISH = ['ą', 'ć', 'ę', 'ł', 'ń', 'ó', 'ś', 'ź', 'ż'];

/** One keydown on the page's body, as a layout and a system send it. */
function key(init: KeyboardEventInit & { key: string }): { event: KeyboardEvent; prevented: boolean } {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init });
  if (init.altGraph) {
    Object.defineProperty(event, 'getModifierState', { value: (m: string) => m === 'AltGraph' });
  }
  document.body.dispatchEvent(event);
  return { event, prevented: event.defaultPrevented };
}

declare global {
  interface KeyboardEventInit {
    altGraph?: boolean;
  }
}

function section(html = '<textarea id="f"></textarea>') {
  document.body.innerHTML = `<section data-section>${html}</section>`;
  return document.getElementById('f') as HTMLTextAreaElement;
}

afterEach(() => {
  disarmTypeAhead();
  document.body.innerHTML = '';
  vi.useRealTimers();
});

describe('type-ahead: holding and handing over', () => {
  it('holds back what is typed and puts it into the field that takes the focus', async () => {
    const field = section();
    const seen: string[] = [];
    field.addEventListener('input', () => seen.push(field.value));
    const landed = vi.fn();
    expect(armTypeAhead(inSection, { onLanded: landed })).toBe(true);

    for (const ch of ['Z', 'a', 'ż', 'ó', 'ł', 'ć', ' ', 'g']) {
      expect(key({ key: ch }).prevented).toBe(true);
    }
    expect(field.value).toBe('');
    field.focus();
    await Promise.resolve();

    expect(field.value).toBe('Zażółć g');
    expect(seen).toEqual(['Zażółć g']);
    expect(field.selectionStart).toBe(8);
    expect(landed).toHaveBeenCalledOnce();
    expect(typeAheadArmed()).toBe(false);
    expect(key({ key: 'x' }).prevented).toBe(false);
  });

  it('inserts at the caret of a field that already has text, and lets Backspace take back a key', () => {
    const field = section('<textarea id="f">abcd</textarea>');
    armTypeAhead(inSection);
    key({ key: 'ę' });
    key({ key: 'x' });
    expect(key({ key: 'Backspace' }).prevented).toBe(true);
    field.focus();
    field.setSelectionRange(2, 2);
    deliverTypeAhead(field);
    expect(field.value).toBe('abęcd');
  });

  it('does not arm when a field of the destination already has the focus', () => {
    section().focus();
    expect(armTypeAhead(inSection)).toBe(false);
    expect(typeAheadArmed()).toBe(false);
    expect(key({ key: 'a' }).prevented).toBe(false);
  });

  it('keeps what was typed when asked again, and gives up after its time', () => {
    vi.useFakeTimers();
    const field = section();
    armTypeAhead(inSection);
    key({ key: 'a' });
    armTypeAhead(inSection);
    key({ key: 'b' });
    deliverTypeAhead(field);
    expect(field.value).toBe('ab');

    armTypeAhead(inSection);
    vi.advanceTimersByTime(TYPE_AHEAD_TTL_MS + 1);
    expect(typeAheadArmed()).toBe(false);
    expect(key({ key: 'c' }).prevented).toBe(false);
  });
});

describe('type-ahead: letters through every system’s way to type them (N2)', () => {
  it.each(POLISH)('Linux: AltGr+letter gives %s (AltGraph, then the character)', (ch) => {
    const field = section();
    armTypeAhead(inSection);
    expect(key({ key: 'AltGraph' }).prevented).toBe(false);
    expect(key({ key: ch, altGraph: true }).prevented).toBe(true);
    deliverTypeAhead(field);
    expect(field.value).toBe(ch);
  });

  it.each(POLISH)('Windows: AltGr sends Control, Alt, then %s with both down', (ch) => {
    const field = section();
    armTypeAhead(inSection);
    expect(key({ key: 'Control', ctrlKey: true }).prevented).toBe(false);
    expect(key({ key: 'Alt', ctrlKey: true, altKey: true }).prevented).toBe(false);
    expect(key({ key: ch, ctrlKey: true, altKey: true }).prevented).toBe(true);
    // The wait goes on: the next letters are kept too.
    expect(key({ key: 'a' }).prevented).toBe(true);
    deliverTypeAhead(field);
    expect(field.value).toBe(`${ch}a`);
  });

  it.each(POLISH)('macOS: Option sends Alt, then %s with Alt down', (ch) => {
    const field = section();
    armTypeAhead(inSection);
    expect(key({ key: 'Alt', altKey: true }).prevented).toBe(false);
    expect(key({ key: ch, altKey: true }).prevented).toBe(true);
    expect(key({ key: 'b' }).prevented).toBe(true);
    deliverTypeAhead(field);
    expect(field.value).toBe(`${ch}b`);
  });

  it('keeps Shift, Meta and CapsLock out of the text and the wait going', () => {
    const field = section();
    armTypeAhead(inSection);
    for (const k of ['Shift', 'CapsLock', 'Meta', 'Control']) {
      expect(key({ key: k }).prevented).toBe(false);
    }
    expect(key({ key: 'Ż', shiftKey: true }).prevented).toBe(true);
    deliverTypeAhead(field);
    expect(field.value).toBe('Ż');
  });

  it('a dead key is no text itself; the character it makes is, whether it comes as a key or as a composition', () => {
    const field = section();
    armTypeAhead(inSection);
    expect(key({ key: 'Dead' }).prevented).toBe(false);
    expect(key({ key: 'á' }).prevented).toBe(true);
    // An IME: its keys are `Process`, the result comes with `compositionend`.
    expect(key({ key: 'Process' }).prevented).toBe(false);
    document.body.dispatchEvent(
      new CompositionEvent('compositionend', { data: 'ñ', bubbles: true }),
    );
    expect(heldTypeAhead()).toBe('áñ');
    deliverTypeAhead(field);
    expect(field.value).toBe('áñ');
  });

  it('Control or Alt with a plain ASCII character is a shortcut: it ends the wait and drops what was held', async () => {
    const field = section();
    armTypeAhead(inSection);
    key({ key: 'a' });
    expect(key({ key: 'k', ctrlKey: true }).prevented).toBe(false);
    await new Promise((resolve) => setTimeout(resolve, 5));
    expect(typeAheadArmed()).toBe(false);
    deliverTypeAhead(field);
    expect(field.value).toBe('');
  });
});

describe('type-ahead: nothing is held while anything else has the keyboard (N1)', () => {
  it('drops what was held and ends the wait the moment isSafe does not hold, and the key goes on', () => {
    const field = section();
    let safe = true;
    armTypeAhead(inSection, { isSafe: () => safe });
    key({ key: 'a' });
    key({ key: 'b' });
    expect(heldTypeAhead()).toBe('ab');
    safe = false; // the lock screen came up, a dialog opened…
    const secret = key({ key: 's' });
    expect(secret.prevented).toBe(false);
    expect(typeAheadArmed()).toBe(false);
    // Nothing held reaches a field later.
    field.focus();
    deliverTypeAhead(field);
    expect(field.value).toBe('');
  });

  it('does not hand over what was held when isSafe fails right before', () => {
    const field = section();
    let safe = true;
    armTypeAhead(inSection, { isSafe: () => safe });
    key({ key: 'a' });
    safe = false;
    deliverTypeAhead(field);
    expect(field.value).toBe('');
  });

  it('does not arm at all when isSafe does not hold', () => {
    section();
    expect(armTypeAhead(inSection, { isSafe: () => false })).toBe(false);
    expect(key({ key: 'a' }).prevented).toBe(false);
  });

  it('a field outside the destination that takes the focus ends the wait: its keys are its own', () => {
    const field = section();
    document.body.insertAdjacentHTML('beforeend', '<input id="pw" type="password">');
    armTypeAhead(inSection);
    key({ key: 'a' });
    (document.getElementById('pw') as HTMLInputElement).focus();
    expect(typeAheadArmed()).toBe(false);
    expect(key({ key: 'p' }).prevented).toBe(false);
    field.focus();
    deliverTypeAhead(field);
    expect(field.value).toBe('');
  });

  it.each(['Enter', 'Escape', 'Tab', 'ArrowDown'])('%s drops what was held and ends the wait', async (k) => {
    const field = section();
    armTypeAhead(inSection);
    key({ key: 'a' });
    expect(key({ key: k }).prevented).toBe(false);
    await new Promise((r) => setTimeout(r, 5));
    expect(typeAheadArmed()).toBe(false);
    field.focus();
    deliverTypeAhead(field);
    expect(field.value).toBe('');
  });

  it('keepOnOtherKeys: such a key only stops the collecting, what was held is still handed over', async () => {
    const field = section();
    armTypeAhead(inSection, { keepOnOtherKeys: true });
    key({ key: 'a' });
    key({ key: 'Enter' });
    expect(key({ key: 'b' }).prevented).toBe(false);
    await new Promise((r) => setTimeout(r, 5));
    deliverTypeAhead(field);
    expect(field.value).toBe('a');
  });

  it('a click drops what was held', () => {
    section();
    armTypeAhead(inSection);
    key({ key: 'a' });
    window.dispatchEvent(new Event('pointerdown'));
    expect(typeAheadArmed()).toBe(false);
    expect(heldTypeAhead()).toBe('');
  });

  it('the caller’s watch ends the wait (the lock, a change of view or notebook)', () => {
    section();
    let end: () => void = () => {};
    const unwatch = vi.fn();
    armTypeAhead(inSection, {
      watch: (e) => {
        end = e;
        return unwatch;
      },
    });
    key({ key: 'a' });
    end();
    expect(typeAheadArmed()).toBe(false);
    expect(unwatch).toHaveBeenCalledOnce();
    expect(key({ key: 'b' }).prevented).toBe(false);
  });
});

describe('type-ahead: asked again within the key that seemed to end it (N7)', () => {
  it('a second Ctrl+J keeps what was typed after the first', async () => {
    const field = section();
    armTypeAhead(inSection);
    key({ key: 'a' });
    key({ key: 'b' });
    // The app's own handler for the shortcut runs after the capture listener and asks again.
    const again = () => armTypeAhead(inSection);
    window.addEventListener('keydown', again, { once: true });
    expect(key({ key: 'j', ctrlKey: true }).prevented).toBe(false);
    await new Promise((r) => setTimeout(r, 5));
    expect(typeAheadArmed()).toBe(true);
    key({ key: 'c' });
    deliverTypeAhead(field);
    expect(field.value).toBe('abc');
  });
});
