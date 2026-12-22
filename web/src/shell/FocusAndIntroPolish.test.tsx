import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { StrictMode, useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { Modal } from '@/components/Modal';
import { BrulionClient, createMockTransport } from '@/rpc';
import { pushOverlay, resetOverlayStackForTests } from '@/shell/overlayStack';
import { requestJournalTodayFocus } from '@/views/JournalView';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { BlockMenu } from './BlockMenu';
import { ShellExtensionQuestion } from './ShellExtensionQuestion';

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

function srgbToLinear(channel: number): number {
  const c = channel / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function relativeLuminance([r, g, b]: [number, number, number]): number {
  return 0.2126 * srgbToLinear(r) + 0.7152 * srgbToLinear(g) + 0.0722 * srgbToLinear(b);
}

function contrastRatio(a: [number, number, number], b: [number, number, number]): number {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function parseHexColor(hex: string): [number, number, number] {
  const clean = hex.trim().replace(/^#/, '');
  return [
    Number.parseInt(clean.slice(0, 2), 16),
    Number.parseInt(clean.slice(2, 4), 16),
    Number.parseInt(clean.slice(4, 6), 16),
  ];
}

function parseTokensForTheme(tokensCss: string, theme: 'dark' | 'light'): Record<string, string> {
  const plain = stripComments(tokensCss);
  const blockRegex =
    theme === 'light'
      ? /:root\[data-theme='light'\]\s*\{([^}]*)\}/
      : /:root,\s*:root\[data-theme='dark'\]\s*\{([^}]*)\}/;
  const match = blockRegex.exec(plain);
  const map: Record<string, string> = {};
  if (!match?.[1]) return map;
  for (const decl of match[1].matchAll(/(--brulion-[\w-]+)\s*:\s*([^;]+);/g)) {
    map[decl[1]!] = decl[2]!.trim();
  }
  return map;
}

describe('Focus management & Intro polish regressions', () => {
  beforeEach(() => {
    window.localStorage.clear();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
    window.localStorage.clear();
  });

  it('1. useFocusReturn restores focus to opener when closing a Modal containing an autoFocus input (including StrictMode)', () => {
    const autoFocusProps = { autoFocus: true } as const;
    function AutoFocusModalHarness() {
      const [open, setOpen] = useState(false);
      const [conditionalOpen, setConditionalOpen] = useState(false);
      return (
        <StrictMode>
          <div>
            <button
              type="button"
              data-testid="rename-opener"
              onClick={() => setOpen(true)}
            >
              Zmień nazwę tagu #notatki/żółw
            </button>
            <button
              type="button"
              data-testid="conditional-opener"
              onClick={() => setConditionalOpen(true)}
            >
              Przejdź do dnia
            </button>

            <Modal
              open={open}
              onClose={() => setOpen(false)}
              ariaLabel="Zmień nazwę tagu"
            >
              <input
                type="text"
                {...autoFocusProps}
                defaultValue="notatki/żółw"
                data-testid="autofocus-input"
              />
              <button
                type="button"
                data-testid="modal-cancel"
                onClick={() => setOpen(false)}
              >
                Anuluj
              </button>
            </Modal>

            {conditionalOpen ? (
              <Modal
                open
                onClose={() => setConditionalOpen(false)}
                ariaLabel="Skocz do daty"
              >
                <input
                  type="text"
                  {...autoFocusProps}
                  defaultValue="2026-12-21"
                  data-testid="conditional-autofocus-input"
                />
              </Modal>
            ) : null}
          </div>
        </StrictMode>
      );
    }

    render(<AutoFocusModalHarness />);

    // Case A: persistent <Modal open={open}> transitioning false -> true -> false
    const opener = screen.getByTestId('rename-opener');
    opener.focus();
    expect(document.activeElement).toBe(opener);

    fireEvent.click(opener);
    expect(screen.getByTestId('autofocus-input')).toHaveFocus();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('autofocus-input')).toBeNull();
    expect(opener).toHaveFocus();

    // Case B: conditionally mounted {open ? <Modal open> : null} under StrictMode
    const conditionalOpener = screen.getByTestId('conditional-opener');
    conditionalOpener.focus();
    expect(document.activeElement).toBe(conditionalOpener);

    fireEvent.click(conditionalOpener);
    expect(screen.getByTestId('conditional-autofocus-input')).toHaveFocus();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('conditional-autofocus-input')).toBeNull();
    expect(conditionalOpener).toHaveFocus();
  });

  it('2. gives .tg-rename__pages enough left padding / inside markers so list bullets are never clipped', () => {
    const richCss = stripComments(readStylesheet('rich-blocks-views.css'));
    const matches = [
      ...richCss.matchAll(/(?:^|\}|\{)\s*\.tg-rename__pages\s*\{([^}]*)\}/g),
    ];
    expect(matches.length).toBeGreaterThan(0);
    const declarations = matches.map((m) => m[1]!).join('\n');

    // `padding-left: var(--brulion-space-3)` (12px) clips outside disc bullets (~14-16px left of <li>).
    const usesInsidePosition = /list-style-position\s*:\s*inside/.test(declarations);
    const usesRoomyPaddingToken =
      /padding(?:-left|-inline-start)\s*:\s*var\(--brulion-space-(?:5|6|8|10|12)\)/.test(
        declarations,
      );
    expect(usesInsidePosition || usesRoomyPaddingToken).toBe(true);
    expect(declarations).not.toMatch(
      /padding(?:-left|-inline-start)\s*:\s*var\(--brulion-space-[123]\)\b/,
    );
  });

  it('3. focuses brulion.choose immediately on open so 1-9, ArrowUp/ArrowDown, Enter, and Escape work without prior Tab and restore focus on close', async () => {
    const originalAnswer = useAppStore.getState().answerExtensionQuestion;
    const answerSpy = vi.fn(async (payload: Parameters<typeof originalAnswer>[0]) => {
      await originalAnswer(payload);
    });
    useAppStore.setState({ answerExtensionQuestion: answerSpy });

    render(
      <div>
        <button type="button" data-testid="ext-opener">
          Uruchom rozszerzenie
        </button>
        <ShellExtensionQuestion />
      </div>,
    );

    const opener = screen.getByTestId('ext-opener');
    opener.focus();
    expect(opener).toHaveFocus();

    const openChoose = (serial: number) => {
      act(() => {
        useAppStore.getState().openExtensionQuestion({
          serial,
          extensionId: 'nawyki',
          extensionTitle: 'Nawyki',
          kind: 'choose',
          title: 'Wybierz ćwiczenie na dziś',
          details: '',
          placeholder: '',
          options: ['Zażółć gęślą jaźń', 'Ćwiczenie siłowe', 'Powtórka fiszek'],
          fields: [],
        });
      });
    };

    openChoose(1);

    // Focus must already be inside the choose options / dialog container without pressing Tab
    const firstOption = screen.getByTestId('ext-question-option-0');
    const secondOption = screen.getByTestId('ext-question-option-1');
    expect(screen.getByTestId('ext-question').contains(document.activeElement)).toBe(true);
    expect(firstOption).toHaveFocus();
    expect(firstOption).toHaveAttribute('aria-selected', 'true');

    // Immediate ArrowDown / ArrowUp + Enter on document.activeElement without Tab
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
    expect(secondOption).toHaveAttribute('aria-selected', 'true');
    expect(secondOption).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowUp' });
    expect(firstOption).toHaveAttribute('aria-selected', 'true');
    expect(firstOption).toHaveFocus();

    fireEvent.keyDown(document.activeElement!, { key: 'Enter' });
    await waitFor(() => {
      expect(useAppStore.getState().extensionQuestion).toBeNull();
    });
    expect(answerSpy).toHaveBeenLastCalledWith({ choice: 'Zażółć gęślą jaźń' });
    expect(opener).toHaveFocus();

    // Immediate digit shortcut '2' right after open without Tab
    opener.focus();
    openChoose(2);
    expect(screen.getByTestId('ext-question').contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(document.activeElement!, { key: '2' });
    await waitFor(() => {
      expect(useAppStore.getState().extensionQuestion).toBeNull();
    });
    expect(answerSpy).toHaveBeenLastCalledWith({ choice: 'Ćwiczenie siłowe' });
    expect(opener).toHaveFocus();

    // Moving focus via Tab (or focus()) to option 2 syncs aria-selected and submits option 2 on Enter
    // even if pointer hover moved to another option
    opener.focus();
    openChoose(3);
    const opt0 = screen.getByTestId('ext-question-option-0');
    const opt1 = screen.getByTestId('ext-question-option-1');
    const opt2 = screen.getByTestId('ext-question-option-2');
    expect(opt0).toHaveFocus();
    act(() => {
      opt1.focus();
    });
    expect(opt1).toHaveFocus();
    expect(opt1).toHaveAttribute('aria-selected', 'true');
    // Hovering option 3 without moving keyboard focus must not hijack Enter on focused option 2
    fireEvent.mouseEnter(opt2);
    fireEvent.keyDown(opt1, { key: 'Enter' });
    await waitFor(() => {
      expect(useAppStore.getState().extensionQuestion).toBeNull();
    });
    expect(answerSpy).toHaveBeenLastCalledWith({ choice: 'Ćwiczenie siłowe' });
    expect(opener).toHaveFocus();

    // Escape closes and restores focus to opener
    opener.focus();
    openChoose(4);
    expect(screen.getByTestId('ext-question-option-0')).toHaveFocus();
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(useAppStore.getState().extensionQuestion).toBeNull();
    });
    expect(opener).toHaveFocus();
  });

  it('4. BlockMenu returns focus to its opener (or explicit returnFocusTo) on Escape', () => {
    function BlockMenuHarness() {
      const [open, setOpen] = useState(false);
      const [ctxOpen, setCtxOpen] = useState(false);
      const rowRef = useRef<HTMLButtonElement | null>(null);
      return (
        <div>
          <button
            type="button"
            data-testid="block-actions-b1"
            onClick={() => setOpen(true)}
          >
            Więcej akcji bloku
          </button>
          <button
            type="button"
            ref={rowRef}
            data-testid="block-row-target"
            onContextMenu={() => setCtxOpen(true)}
          >
            Zażółć gęślą jaźń
          </button>
          <BlockMenu
            open={open}
            anchor={{ x: 120, y: 140 }}
            blockPreview="Zażółć gęślą jaźń"
            hasExplicitId={false}
            isHeading={false}
            selectedCount={1}
            canMoveUp
            canMoveDown
            canIndent
            canOutdent={false}
            onAction={() => {}}
            onClose={() => setOpen(false)}
          />
          <BlockMenu
            open={ctxOpen}
            anchor={{ x: 160, y: 180 }}
            returnFocusTo={rowRef.current}
            blockPreview="Zażółć gęślą jaźń"
            hasExplicitId={false}
            isHeading={false}
            selectedCount={1}
            canMoveUp={false}
            canMoveDown
            canIndent={false}
            canOutdent={false}
            onAction={() => {}}
            onClose={() => setCtxOpen(false)}
          />
        </div>
      );
    }

    render(<BlockMenuHarness />);

    const opener = screen.getByTestId('block-actions-b1');
    opener.focus();
    fireEvent.click(opener);

    const menu = screen.getByTestId('block-menu');
    const firstItem = within(menu).getByTestId('block-menu-copy-ref');
    firstItem.focus();
    expect(menu.contains(document.activeElement)).toBe(true);

    fireEvent.keyDown(firstItem, { key: 'Escape' });
    expect(screen.queryByTestId('block-menu')).toBeNull();
    expect(opener).toHaveFocus();

    // Context-menu invocation with explicit returnFocusTo
    const row = screen.getByTestId('block-row-target');
    document.body.focus();
    fireEvent.contextMenu(row);
    expect(screen.getByTestId('block-menu').contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('block-menu')).toBeNull();
    expect(row).toHaveFocus();
  });

  it('5a. Ctrl+J navigates to journal and puts the caret in a field of today, keeping every key typed at once', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('app-shell');
    await screen.findByTestId('journal-day-today');

    // Navigate away to Tasks with blank focus, then press Ctrl+J
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await screen.findByTestId('tasks-view');
    (document.activeElement as HTMLElement | null)?.blur?.();
    expect(document.activeElement).toBe(document.body);

    fireEvent.keyDown(window, { key: 'j', ctrlKey: true });
    // Typed before the journal is there: not a key is lost (the add-a-block button takes none).
    const typed = 'Wpis od razu po Ctrl+J ąćę';
    for (const ch of typed) {
      fireEvent.keyDown(document.body, { key: ch });
    }

    const todayAfterShortcut = await screen.findByTestId('journal-day-today');
    await waitFor(() => {
      const active = document.activeElement as HTMLElement | null;
      // A field with a caret — the add-a-block row's text area, not its button.
      expect(active?.tagName).toBe('TEXTAREA');
      expect(todayAfterShortcut.contains(active)).toBe(true);
    });
    const field = document.activeElement as HTMLTextAreaElement;
    expect(field).toHaveAttribute('data-testid', 'outliner-append-input');
    await waitFor(() => expect(field.value).toBe(typed));

    // When a blocking overlay (e.g. CommandPalette / modal) is active, pending journal focus must not steal focus
    // When a blocking overlay (e.g. CommandPalette / modal) is active, pending journal focus must not steal focus
    const modalBtn = document.createElement('button');
    document.body.appendChild(modalBtn);
    modalBtn.focus();
    const popOverlay = pushOverlay({ id: 'test-blocking-modal', blocking: true });
    try {
      act(() => {
        requestJournalTodayFocus();
      });
      expect(document.activeElement).toBe(modalBtn);
    } finally {
      popOverlay();
      modalBtn.remove();
    }
  });

  it('5b. Intro "Start writing" on desktop navigates to journal and focuses today’s journal entry control', async () => {
    let onboardingCompleted = false;
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (...args: unknown[]) => {
        const cmd = args[0];
        if (cmd === 'desktop_get_settings') {
          return { onboardingCompleted, closeToTray: true, startAtLogin: false };
        }
        if (cmd === 'desktop_save_settings') {
          onboardingCompleted = true;
          return { onboardingCompleted: true, closeToTray: true, startAtLogin: false };
        }
        return undefined;
      }),
      transformCallback: vi.fn(() => 0),
    };

    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    act(() => {
      useAppStore.setState({
        platform: 'linux',
        defaultVaultPath: '/home/demo/Brulion',
      });
      useAppStore.getState().setIntroOpen(true, false);
    });

    await screen.findByTestId('intro-view');
    // Advance across all 4 steps (language -> look -> permissions -> notes -> Start writing)
    for (let step = 0; step < 4; step += 1) {
      fireEvent.click(screen.getByTestId('intro-next-btn'));
      if (step < 3) {
        const expectedStep = ['look', 'permissions', 'notes'][step];
        await waitFor(() => {
          expect(screen.getByTestId('intro-view')).toHaveAttribute('data-step', expectedStep);
        });
      }
    }

    await waitFor(() => {
      expect(screen.queryByTestId('intro-view')).toBeNull();
    });
    const todayAfterIntro = await screen.findByTestId('journal-day-today');
    await waitFor(() => {
      expect(document.activeElement).not.toBe(document.body);
      expect(todayAfterIntro.contains(document.activeElement)).toBe(true);
    });
  });

  it('5c. After the intro the caret is in a field of today and what is typed at once is kept; on a phone the button gets the focus, no soft keyboard comes up', async () => {
    for (const phone of [false, true]) {
      cleanup();
      useAppStore.getState().dispose();
      // A touch screen: its pointer is coarse (the phone's shell attribute is the app's to set).
      Object.defineProperty(window, 'matchMedia', {
        configurable: true,
        writable: true,
        value: (query: string) => ({
          matches: phone && query.includes('coarse'),
          media: query,
          addEventListener: () => {},
          removeEventListener: () => {},
          addListener: () => {},
          removeListener: () => {},
          dispatchEvent: () => false,
          onchange: null,
        }),
      });
      let onboardingCompleted = false;
      window.__TAURI_INTERNALS__ = {
        invoke: vi.fn(async (...args: unknown[]) => {
          const cmd = args[0];
          if (cmd === 'desktop_get_settings') {
            return { onboardingCompleted, closeToTray: true, startAtLogin: false };
          }
          if (cmd === 'desktop_save_settings') {
            onboardingCompleted = true;
            return { onboardingCompleted: true, closeToTray: true, startAtLogin: false };
          }
          return undefined;
        }),
        transformCallback: vi.fn(() => 0),
      };
      try {
        const client = new BrulionClient(createMockTransport());
        render(<App client={client} />);
        await screen.findByTestId('app-shell');
        act(() => {
          useAppStore.setState({ platform: 'linux', defaultVaultPath: '/home/demo/Brulion' });
          useAppStore.getState().setIntroOpen(true, false);
        });
        await screen.findByTestId('intro-view');
        for (let step = 0; step < 4; step += 1) {
          fireEvent.click(screen.getByTestId('intro-next-btn'));
          if (step < 3) {
            const expectedStep = ['look', 'permissions', 'notes'][step];
            await waitFor(() => {
              expect(screen.getByTestId('intro-view')).toHaveAttribute('data-step', expectedStep);
            });
          }
        }
        // "Start writing" was pressed: the next keys are the first words of the journal.
        const typed = 'Zażółć gęślą jaźń — pierwszy wpis po intro';
        for (const ch of typed) {
          fireEvent.keyDown(document.body, { key: ch });
        }
        const today = await screen.findByTestId('journal-day-today');
        if (phone) {
          await waitFor(() => {
            expect(today.contains(document.activeElement)).toBe(true);
            expect((document.activeElement as HTMLElement).tagName).toBe('BUTTON');
          });
        } else {
          await waitFor(() => {
            expect((document.activeElement as HTMLElement | null)?.tagName).toBe('TEXTAREA');
            expect(today.contains(document.activeElement)).toBe(true);
          });
          await waitFor(() =>
            expect((document.activeElement as HTMLTextAreaElement).value).toBe(typed),
          );
        }
      } finally {
        Reflect.deleteProperty(window, 'matchMedia');
      }
    }
  });

  it('6. gives .intro-primary-kbd higher specificity than light-theme .b-kbd and >= 4.5:1 WCAG AA contrast in both dark and light themes', () => {
    const tokensCss = readStylesheet('tokens.css');
    const appCss = stripComments(readStylesheet('app.css'));
    const desktopCss = stripComments(readStylesheet('desktop-platform.css'));

    expect(appCss).toContain(":root[data-theme='light'] .b-kbd");

    // Must explicitly beat `:root[data-theme='light'] .b-kbd` (specificity 0,3,0) in light theme
    const lightKbdRuleMatch =
      /:root\[data-theme='light'\][^{]*\.intro-primary-kbd\s*\{([^}]*)\}/.exec(desktopCss);
    expect(
      lightKbdRuleMatch,
      'expected light-theme override for .intro-primary-kbd beating :root[data-theme="light"] .b-kbd',
    ).not.toBeNull();

    const resolveEffectiveColors = (
      declarations: string,
      tokens: Record<string, string>,
    ): { fg: [number, number, number]; bg: [number, number, number] } => {
      const buttonBg = parseHexColor(tokens['--brulion-accent-solid']!);
      const accentOn = parseHexColor(tokens['--brulion-accent-on']!);

      const colorMatch = /(?:^|;)\s*color\s*:\s*([^;]+)/.exec(declarations);
      expect(colorMatch?.[1]?.trim()).toBe('var(--brulion-accent-on)');

      const bgMatch = /(?:^|;)\s*background(?:-color)?\s*:\s*([^;]+)/.exec(declarations);
      expect(bgMatch, 'expected explicit background on .intro-primary-kbd').not.toBeNull();
      const rawBg = bgMatch![1]!.trim();

      if (rawBg === 'transparent' || rawBg === 'var(--brulion-accent-solid)') {
        return { fg: accentOn, bg: buttonBg };
      }

      const mixMatch =
        /^color-mix\(\s*in\s+srgb\s*,\s*var\((--brulion-[\w-]+)\)\s+(\d+(?:\.\d+)?)%\s*,\s*transparent\s*\)$/.exec(
          rawBg,
        );
      expect(mixMatch, `unexpected background expression: ${rawBg}`).not.toBeNull();
      const mixColor = parseHexColor(tokens[mixMatch![1]!]!);
      const alpha = Number.parseFloat(mixMatch![2]!) / 100;
      const composited: [number, number, number] = [
        mixColor[0] * alpha + buttonBg[0] * (1 - alpha),
        mixColor[1] * alpha + buttonBg[1] * (1 - alpha),
        mixColor[2] * alpha + buttonBg[2] * (1 - alpha),
      ];
      return { fg: accentOn, bg: composited };
    };

    const darkTokens = parseTokensForTheme(tokensCss, 'dark');
    const lightTokens = parseTokensForTheme(tokensCss, 'light');

    const darkRuleMatch =
      /(?:^|\}|\{)\s*(?:\.b-btn--primary\s+)?(?:\.b-kbd)?\.intro-primary-kbd[^{]*\{([^}]*)\}/.exec(
        desktopCss,
      );
    expect(darkRuleMatch).not.toBeNull();

    const darkColors = resolveEffectiveColors(darkRuleMatch![1]!, darkTokens);
    const lightColors = resolveEffectiveColors(lightKbdRuleMatch![1]!, lightTokens);

    expect(contrastRatio(darkColors.fg, darkColors.bg)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(lightColors.fg, lightColors.bg)).toBeGreaterThanOrEqual(4.5);
  });
});
