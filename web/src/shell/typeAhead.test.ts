import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  armTypeAhead,
  deliverTypeAhead,
  disarmTypeAhead,
  TYPE_AHEAD_TTL_MS,
  typeAheadArmed,
} from './typeAhead';

const inSection = (el: Element) => el.closest('[data-section]') !== null;

function key(init: KeyboardEventInit & { key: string }): { event: KeyboardEvent; prevented: boolean } {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init });
  document.body.dispatchEvent(event);
  return { event, prevented: event.defaultPrevented };
}

afterEach(() => {
  disarmTypeAhead();
  document.body.innerHTML = '';
  vi.useRealTimers();
});

describe('type-ahead', () => {
  it('holds back what is typed and puts it into the field that takes the focus, Polish letters first', async () => {
    document.body.innerHTML = '<section data-section><textarea id="f"></textarea></section>';
    const field = document.getElementById('f') as HTMLTextAreaElement;
    const seen: string[] = [];
    field.addEventListener('input', () => seen.push(field.value));
    const landed = vi.fn();
    expect(armTypeAhead(inSection, landed)).toBe(true);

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
    // Afterwards the field's own typing is untouched.
    expect(key({ key: 'x' }).prevented).toBe(false);
  });

  it('inserts at the caret of a field that already has text', () => {
    document.body.innerHTML = '<section data-section><textarea id="f">abcd</textarea></section>';
    const field = document.getElementById('f') as HTMLTextAreaElement;
    armTypeAhead(inSection);
    key({ key: 'ę' });
    field.focus();
    field.setSelectionRange(2, 2);
    deliverTypeAhead(field);
    expect(field.value).toBe('abęcd');
  });

  it('lets Backspace take back what was held', () => {
    document.body.innerHTML = '<section data-section><textarea id="f"></textarea></section>';
    const field = document.getElementById('f') as HTMLTextAreaElement;
    armTypeAhead(inSection);
    key({ key: 'a' });
    key({ key: 'ł' });
    expect(key({ key: 'Backspace' }).prevented).toBe(true);
    deliverTypeAhead(field);
    expect(field.value).toBe('a');
  });

  it('gives chords, Enter, Escape and arrows back to the page, and stops holding keys after them', () => {
    document.body.innerHTML = '<section data-section><textarea id="f"></textarea></section>';
    const field = document.getElementById('f') as HTMLTextAreaElement;
    armTypeAhead(inSection);
    key({ key: 'a' });
    expect(key({ key: 'k', ctrlKey: true }).prevented).toBe(false);
    // The wait for more is over: later letters go to the page.
    expect(key({ key: 'b' }).prevented).toBe(false);
    deliverTypeAhead(field);
    expect(field.value).toBe('a');
  });

  it('treats AltGr letters as text (Windows reports Ctrl+Alt)', () => {
    document.body.innerHTML = '<section data-section><textarea id="f"></textarea></section>';
    const field = document.getElementById('f') as HTMLTextAreaElement;
    armTypeAhead(inSection);
    const event = new KeyboardEvent('keydown', {
      key: 'ą',
      ctrlKey: true,
      altKey: true,
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(event, 'getModifierState', { value: (m: string) => m === 'AltGraph' });
    document.body.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    deliverTypeAhead(field);
    expect(field.value).toBe('ą');
  });

  it('does not arm when a field of the destination already has the focus', () => {
    document.body.innerHTML = '<section data-section><textarea id="f"></textarea></section>';
    (document.getElementById('f') as HTMLTextAreaElement).focus();
    expect(armTypeAhead(inSection)).toBe(false);
    expect(typeAheadArmed()).toBe(false);
    expect(key({ key: 'a' }).prevented).toBe(false);
  });

  it('ignores a field outside the destination, and a click ends the wait', () => {
    document.body.innerHTML = '<input id="o"><section data-section><textarea id="f"></textarea></section>';
    armTypeAhead(inSection);
    key({ key: 'a' });
    (document.getElementById('o') as HTMLInputElement).focus();
    expect((document.getElementById('o') as HTMLInputElement).value).toBe('');
    expect(typeAheadArmed()).toBe(true);
    window.dispatchEvent(new Event('pointerdown'));
    expect(typeAheadArmed()).toBe(false);
  });

  it('keeps what was typed when asked again, and gives up after its time', () => {
    vi.useFakeTimers();
    document.body.innerHTML = '<section data-section><textarea id="f"></textarea></section>';
    const field = document.getElementById('f') as HTMLTextAreaElement;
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
