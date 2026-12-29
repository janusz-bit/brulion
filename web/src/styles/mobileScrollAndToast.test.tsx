import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ToastStack } from '@/components';
import { parseStylesheet } from '@/test/cssRules';
import { readStylesheet } from '@/test/stylesheets';

function declMap(
  sheet: ReturnType<typeof parseStylesheet>,
  selector: string,
  mediaPrelude?: string,
): Map<string, string> | null {
  const match = sheet.rules.find(
    (r) =>
      r.selector === selector &&
      (mediaPrelude === undefined
        ? r.atRules.length === 0
        : r.atRules.includes(`@media ${mediaPrelude}`)),
  );
  if (!match) return null;
  return new Map(match.declarations.map((d) => [d.property, d.value.trim()]));
}

function ruleIndex(
  sheet: ReturnType<typeof parseStylesheet>,
  selector: string,
): number {
  return sheet.rules.findIndex((r) => r.selector === selector);
}

describe('Mobile .shell-sheet scroll-padding-bottom (Tasks #1059)', () => {
  const mobile = parseStylesheet(readStylesheet('android-mobile.css'));
  const tokens = parseStylesheet(readStylesheet('tokens.css'));

  it('keeps portrait clearance above the pill, reduces it on landscape phones, and drops pill room when the keyboard is open', () => {
    const portraitSheet = declMap(mobile, ":root[data-mobile-shell='true'] .shell-sheet");
    expect(portraitSheet?.get('scroll-padding-bottom')).toBe(
      'calc(116px + max(env(safe-area-inset-bottom, 0px), var(--brulion-safe-bottom)))',
    );

    const landscapePill = declMap(mobile, ":root[data-landscape-phone='true']")?.get(
      '--mobile-pill-clearance',
    );
    expect(landscapePill).toBe('52px');

    const space2 = declMap(tokens, ":root, :root[data-theme='dark']")?.get('--brulion-space-2');
    expect(space2).toBe('8px');

    const landscapeSel =
      ":root[data-mobile-shell='true'][data-landscape-phone='true'] .shell-sheet:not(:has(.ap-bulk))";
    const keyboardSel =
      ":root[data-mobile-shell='true'].mobile-keyboard-open .shell-sheet:not(:has(.ap-bulk))";

    const landscapeSheet = declMap(mobile, landscapeSel);
    expect(landscapeSheet, `missing rule for ${landscapeSel}`).not.toBeNull();
    const landscapePad = landscapeSheet!.get('scroll-padding-bottom') ?? '';
    expect(landscapePad).toContain('var(--mobile-pill-clearance)');
    expect(landscapePad).toContain('var(--brulion-space-2)');
    expect(landscapePad).not.toContain('116px');
    expect(Number.parseInt(landscapePill!, 10) + Number.parseInt(space2!, 10)).toBeLessThan(116);

    const keyboardSheet = declMap(mobile, keyboardSel);
    expect(keyboardSheet, `missing rule for ${keyboardSel}`).not.toBeNull();
    expect(keyboardSheet!.get('scroll-padding-bottom')).toBe('var(--brulion-space-2)');

    // When both landscape and keyboard-open apply, keyboard-open must win (no pill visible).
    expect(ruleIndex(mobile, keyboardSel)).toBeGreaterThan(ruleIndex(mobile, landscapeSel));
  });
});

describe('Mobile .b-toast card layout below 600 px (Messages #1067)', () => {
  const app = parseStylesheet(readStylesheet('app.css'));
  const phoneBand = '(max-width: 599px)';

  afterEach(() => {
    cleanup();
  });

  it('keeps the desktop capsule layout above 599 px', () => {
    const base = declMap(app, '.b-toast');
    expect(base?.get('display')).toBe('inline-flex');
    expect(base?.get('border-radius')).toBe('var(--brulion-radius-full)');
  });

  it('uses card corners, full-width message row, and a 44 px action button underneath below 600 px', () => {
    const toast = declMap(app, '.b-toast', phoneBand);
    expect(toast, `missing .b-toast under @media ${phoneBand}`).not.toBeNull();
    expect(toast!.get('border-radius')).toBe('var(--brulion-radius-lg)');
    expect(toast!.get('display')).toBe('grid');
    expect(toast!.get('grid-template-columns')).toBe('auto minmax(0, 1fr) auto');

    const msg = declMap(app, '.b-toast > span', phoneBand);
    expect(msg?.get('grid-column')).toBe('1 / 3');
    expect(msg?.get('grid-row')).toBe('1');

    const msgAfterMark = declMap(app, '.b-toast > .b-toast__mark + span', phoneBand);
    expect(msgAfterMark?.get('grid-column')).toBe('2');

    const closeBtn = declMap(app, '.b-toast > .b-btn--icon', phoneBand);
    expect(closeBtn?.get('grid-column')).toBe('3');
    expect(closeBtn?.get('grid-row')).toBe('1');
    expect(closeBtn?.get('min-width')).toBe('var(--brulion-touch-target)');
    expect(closeBtn?.get('min-height')).toBe('var(--brulion-touch-target)');

    const actionBtn = declMap(app, '.b-toast > .b-btn:not(.b-btn--icon)', phoneBand);
    expect(actionBtn?.get('grid-column')).toBe('1 / -1');
    expect(actionBtn?.get('grid-row')).toBe('2');
    expect(actionBtn?.get('min-height')).toBe('var(--brulion-touch-target)');
  });

  it('matches the rendered ToastStack DOM for both long action toasts (Polish) and short plain toasts', () => {
    const onAction = vi.fn();
    render(
      <ToastStack
        closeLabel="Zamknij"
        onDismiss={() => undefined}
        toasts={[
          {
            id: 'long-action',
            tone: 'danger',
            message:
              'Zażółć gęślą jaźń — nie udało się zapisać notatki na dysku, ponieważ inna aplikacja zmieniła plik w trakcie edycji.',
            actionLabel: 'Otwórz różnice',
            onAction,
          },
          {
            id: 'short-plain',
            message: 'Zapisano',
          },
        ]}
      />,
    );

    const [longToast, shortToast] = screen.getAllByRole('status');
    expect(longToast!.querySelector(':scope > .b-toast__mark')).not.toBeNull();
    expect(longToast!.querySelector(':scope > .b-toast__mark + span')).not.toBeNull();
    expect(longToast!.querySelector(':scope > .b-btn:not(.b-btn--icon)')?.textContent).toBe(
      'Otwórz różnice',
    );
    expect(longToast!.querySelector(':scope > .b-btn--icon')).not.toBeNull();

    expect(shortToast!.querySelector(':scope > .b-toast__mark')).toBeNull();
    expect(shortToast!.querySelector(':scope > span')?.textContent).toBe('Zapisano');
    expect(shortToast!.querySelector(':scope > .b-btn:not(.b-btn--icon)')).toBeNull();
    expect(shortToast!.querySelector(':scope > .b-btn--icon')).not.toBeNull();
  });
});
