import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { installNativeAppFeel } from '@/shell/nativeFeel';
import { useAppStore } from '@/store/appStore';

const stylesDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'styles');

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

interface CssRule {
  file: string;
  selector: string;
  declarations: Array<{ property: string; value: string }>;
}

/** Flat list of `selector { declarations }` rules; enough for our hand-written, un-nested CSS. */
function parseRules(file: string, css: string): CssRule[] {
  const rules: CssRule[] = [];
  const withoutComments = css.replace(/\/\*[\s\S]*?\*\//g, '');
  for (const match of withoutComments.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selector = (match[1] ?? '').trim().replace(/\s+/g, ' ');
    const declarations = (match[2] ?? '')
      .split(';')
      .map((decl) => decl.trim())
      .filter((decl) => decl.includes(':'))
      .map((decl) => {
        const colon = decl.indexOf(':');
        return {
          property: decl.slice(0, colon).trim().toLowerCase(),
          value: decl.slice(colon + 1).trim(),
        };
      });
    rules.push({ file, selector, declarations });
  }
  return rules;
}

/** Properties that may move a rail button up or down when they differ between two states. */
const VERTICAL_PROPERTY =
  /^(display|position|inset|inset-block.*|top|bottom|padding|padding-top|padding-bottom|padding-block.*|margin|margin-top|margin-bottom|margin-block.*|gap|row-gap|height|min-height|max-height|block-size|border|border-width|border-style|border-top|border-bottom|border-top-width|border-bottom-width|border-top-style|border-bottom-style|border-block.*|flex|flex-basis|flex-direction|flex-grow|flex-shrink|line-height|font-size|font|transform|translate|align-self|order)$/;

describe('Desktop Rail hover geometry (M2)', () => {
  const rules = readdirSync(stylesDir)
    .filter((name) => name.endsWith('.css'))
    .flatMap((name) => parseRules(name, readFileSync(join(stylesDir, name), 'utf8')));

  it('finds the hovered rail rules it is guarding', () => {
    const hovered = rules.filter((rule) => rule.selector.includes('.shell-rail--hovered'));
    expect(hovered.length).toBeGreaterThanOrEqual(4);
    expect(parseRules('x.css', '/* c */ .a .b { gap: 1px; color: red }')).toEqual([
      {
        file: 'x.css',
        selector: '.a .b',
        declarations: [
          { property: 'gap', value: '1px' },
          { property: 'color', value: 'red' },
        ],
      },
    ]);
  });

  it('changes no vertical metric of the rail, its groups, dividers, items or footer on hover', () => {
    const offending = rules
      .filter((rule) => rule.selector.includes('.shell-rail--hovered'))
      .flatMap((rule) =>
        rule.declarations
          .filter((decl) => VERTICAL_PROPERTY.test(decl.property))
          .map((decl) => `${rule.file}: ${rule.selector} { ${decl.property}: ${decl.value} }`),
      );
    expect(offending).toEqual([]);
  });

  it('keeps the dividers in the layout and only widens the rail when hovered', () => {
    const hoveredDivider = rules.filter(
      (rule) =>
        rule.selector.includes('.shell-rail--hovered') &&
        rule.selector.includes('.shell-rail__divider'),
    );
    for (const rule of hoveredDivider) {
      expect(rule.declarations.map((decl) => decl.property)).not.toContain('display');
    }
    const hoveredRoot = rules
      .filter((rule) => rule.selector === '.shell-rail--hovered')
      .flatMap((rule) => rule.declarations.map((decl) => decl.property));
    expect(hoveredRoot).toContain('width');
  });

  it('renders the same rail structure collapsed and hovered', async () => {
    setViewportWidth(1280);
    render(<App client={new BrulionClient(createMockTransport())} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    const structure = () =>
      Array.from(rail.querySelectorAll('.shell-rail__nav > *, .shell-rail__group > *')).map(
        (el) => `${el.className}|${el.getAttribute('data-destination') ?? ''}`,
      );
    const collapsed = structure();
    expect(rail.querySelectorAll('.shell-rail__nav .shell-rail__divider')).toHaveLength(3);
    expect(rail.querySelectorAll('.shell-rail__divider')).toHaveLength(4);

    fireEvent.pointerEnter(rail);
    expect(rail).toHaveClass('shell-rail--hovered');
    expect(structure()).toEqual(collapsed);
    expect(rail.querySelectorAll('.shell-rail__nav .shell-rail__divider')).toHaveLength(3);
    expect(rail.querySelectorAll('.shell-rail__divider')).toHaveLength(4);
    fireEvent.pointerLeave(rail);
  });
});

describe('Desktop Rail focus tooltip, footer divider & extension slot regressions', () => {
  const rules = readdirSync(stylesDir)
    .filter((name) => name.endsWith('.css'))
    .flatMap((name) => parseRules(name, readFileSync(join(stylesDir, name), 'utf8')));

  let cleanupNativeFeel: (() => void) | null = null;

  afterEach(() => {
    cleanupNativeFeel?.();
    cleanupNativeFeel = null;
    delete document.documentElement.dataset.inputModality;
    delete document.documentElement.dataset.nativeApp;
  });

  it('guards CSS against truncated focus-tip, curved footer border, and empty extension title gap', () => {
    // The rail's tip is the shared tooltip (`TooltipBubble`, `.b-tooltip` in components.css).
    const focusTipDecls = rules
      .filter((rule) => rule.selector === '.b-tooltip')
      .flatMap((rule) => rule.declarations);
    expect(focusTipDecls.find((d) => d.property === 'position')?.value).toBe('fixed');
    expect(focusTipDecls.some((d) => d.property === 'right')).toBe(false);
    expect(focusTipDecls.some((d) => d.property === 'text-overflow')).toBe(false);

    // `.shell-rail__footer` inherits rounded corners from `.shell-rail__group`, so a `border-top`
    // draws a curved arch above the footer icons; the separator must be a dedicated straight divider.
    const footerBorderTops = rules
      .filter((rule) => rule.selector.endsWith('.shell-rail__footer'))
      .flatMap((rule) => rule.declarations)
      .filter((d) => d.property === 'border-top');
    expect(footerBorderTops).toEqual([]);
    expect(rules.some((rule) => rule.selector === '.shell-rail__footer-divider')).toBe(true);

    // Extension contributions in the rail must not reserve an empty pseudo-element gap for a hidden title.
    const emptyTitleSpacer = rules.filter((rule) =>
      rule.selector.includes('m9b-contrib-section:not(:has(.m9b-contrib-section__title))::before'),
    );
    expect(emptyTitleSpacer).toEqual([]);
  });

  it('never shows a focus tooltip after a pointer click and pointer leave', async () => {
    setViewportWidth(1280);
    cleanupNativeFeel = installNativeAppFeel({ nativeApp: true });
    render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    const habitsBtn = within(rail).getByRole('button', { name: 'Nawyki' });

    fireEvent.pointerEnter(rail);
    fireEvent.pointerDown(habitsBtn);
    fireEvent.mouseDown(habitsBtn);
    habitsBtn.focus();
    fireEvent.pointerUp(habitsBtn);
    fireEvent.mouseUp(habitsBtn);
    fireEvent.click(habitsBtn);
    await screen.findByTestId('habits-view');
    fireEvent.pointerLeave(rail);

    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('renders keyboard focus tooltips in a full-text portal outside overflow:hidden rail and dismisses on Escape or pointer click', async () => {
    setViewportWidth(1280);
    cleanupNativeFeel = installNativeAppFeel({ nativeApp: true });
    render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    const habitsBtn = within(rail).getByRole('button', { name: 'Nawyki' });

    // Switch to keyboard modality (Tab) and focus Nawyki on the collapsed rail.
    fireEvent.keyDown(window, { key: 'Tab' });
    act(() => {
      habitsBtn.focus();
    });

    const tip = screen.getByRole('tooltip');
    expect(tip).toHaveTextContent('Nawyki');
    expect(rail.contains(tip)).toBe(false);
    expect(habitsBtn).toHaveAttribute('aria-describedby', tip.id);
    // Under its icon, inside the rail's column (DESIGN.md "Layout"), not beside it over the tree.
    expect(tip).toHaveClass('b-tooltip');
    expect(tip).toHaveAttribute('data-side', 'bottom');

    // Escape dismisses the keyboard tooltip.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('tooltip')).toBeNull();

    // Bottom footer item (Ustawienia) also renders cleanly outside the clipped rail.
    const settingsBtn = within(rail).getByRole('button', { name: 'Ustawienia' });
    fireEvent.keyDown(window, { key: 'Tab' });
    act(() => {
      settingsBtn.focus();
    });
    const settingsTip = screen.getByRole('tooltip');
    expect(settingsTip).toHaveTextContent('Ustawienia');
    expect(rail.contains(settingsTip)).toBe(false);

    // Pointer interaction anywhere clears the keyboard tooltip immediately.
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('renders the sidebar extension slot and footer divider with unified rail structure (deduplicating built-in silownia)', async () => {
    setViewportWidth(1280);
    render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    expect(rail.querySelector('.shell-rail__footer-divider')).not.toBeNull();

    // Native gym rail item is shown, so built-in silownia sidebar contribution is deduplicated.
    expect(rail.querySelector('[data-destination="gym"]')).not.toBeNull();
    expect(screen.queryByTestId('ext-contrib-sidebar-quick-log-set')).toBeNull();

    // Non-duplicate sidebar contribution from another enabled built-in extension renders cleanly in the rail.
    act(() => {
      const prev = useAppStore.getState().extensionContributions;
      useAppStore.setState({
        extensionContributions: [
          ...prev,
          {
            extension: 'asystent',
            extensionTitle: 'Asystent',
            id: 'quick-assistant',
            slot: 'sidebar',
            label: 'Szybki asystent',
            icon: 'sparkles',
            title: 'Asystent',
          },
        ],
      });
    });

    const contribSection = await screen.findByTestId('ext-contrib-sidebar');
    expect(contribSection).toHaveClass('m9b-contrib-section--rail');
    expect(contribSection.querySelector('.m9b-contrib-section__title')).toBeNull();
    expect(contribSection.querySelector('.m9b-contrib-section__divider')).not.toBeNull();
    const contribBtn = screen.getByTestId('ext-contrib-sidebar-quick-assistant');
    expect(contribBtn).toHaveClass('shell-rail__item');
    expect(contribBtn.querySelector('.shell-rail__icon')).not.toBeNull();
    expect(contribBtn.querySelector('.shell-rail__label')).not.toBeNull();
  });

  it('shows hover tooltip without sticking on click when railExpands is disabled', async () => {
    setViewportWidth(1280);
    cleanupNativeFeel = installNativeAppFeel({ nativeApp: true });
    render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
    await screen.findByTestId('journal-view');

    act(() => {
      const current = useAppStore.getState().uiLayout;
      useAppStore.setState({
        uiLayout: current ? { ...current, railExpands: false } : null,
      });
    });

    const rail = screen.getByTestId('desktop-rail');
    const habitsBtn = within(rail).getByRole('button', { name: 'Nawyki' });

    fireEvent.pointerEnter(rail);
    expect(rail).not.toHaveClass('shell-rail--hovered');
    fireEvent.pointerEnter(habitsBtn);
    expect(screen.getByRole('tooltip')).toHaveTextContent('Nawyki');

    fireEvent.pointerDown(habitsBtn);
    fireEvent.mouseDown(habitsBtn);
    habitsBtn.focus();
    fireEvent.pointerUp(habitsBtn);
    fireEvent.mouseUp(habitsBtn);
    fireEvent.click(habitsBtn);
    await screen.findByTestId('habits-view');
    fireEvent.pointerLeave(habitsBtn);
    fireEvent.pointerLeave(rail);

    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('repositions the rail tooltip as .shell-rail__nav scrolls', async () => {
    setViewportWidth(1280);
    cleanupNativeFeel = installNativeAppFeel({ nativeApp: true });
    render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    const navEl = screen.getByTestId('desktop-rail-nav');
    const habitsBtn = within(rail).getByRole('button', { name: 'Nawyki' });

    let itemTop = 200;
    navEl.getBoundingClientRect = () =>
      ({ top: 48, bottom: 500, left: 0, right: 56, width: 56, height: 452, x: 0, y: 48, toJSON: () => {} }) as DOMRect;
    habitsBtn.getBoundingClientRect = () =>
      ({
        top: itemTop,
        bottom: itemTop + 36,
        left: 8,
        right: 48,
        width: 40,
        height: 36,
        x: 8,
        y: itemTop,
        toJSON: () => {},
      }) as DOMRect;

    fireEvent.keyDown(window, { key: 'Tab' });
    act(() => {
      habitsBtn.focus();
    });

    const tip = screen.getByRole('tooltip');
    expect(tip.style.top).toBe('240px');

    itemTop = 140;
    fireEvent.scroll(navEl);
    expect(screen.getByRole('tooltip').style.top).toBe('180px');
  });
});

describe('Phone navigation drawer: Bases (M14)', () => {
  it.each([
    ['en', 'Bases'],
    ['pl', 'Bazy'],
    ['de', 'Bases'],
  ] as const)('lists Bases in the drawer and navigates to it (%s)', async (language, label) => {
    setViewportWidth(390);
    render(<App client={new BrulionClient(createMockTransport({ language }))} />);
    await screen.findByTestId('journal-view');

    useAppStore.getState().setMobileDrawerOpen(true);
    const drawer = await screen.findByTestId('mobile-drawer');
    const basesBtn = await within(drawer).findByRole('button', { name: label });
    expect(basesBtn).toHaveAttribute('data-destination', 'bases');
    expect(basesBtn).not.toHaveClass('mobile-drawer__place--active');
    // Same group as the other views of the notebook (Canvas), as on the desktop rail.
    expect(basesBtn.parentElement?.querySelector('[data-destination="canvas"]')).not.toBeNull();

    fireEvent.click(basesBtn);
    expect(await screen.findByTestId('bases-view')).toBeInTheDocument();
    expect(useAppStore.getState().activeDestination).toBe('bases');
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-drawer')).not.toBeInTheDocument();
    });

    useAppStore.getState().setMobileDrawerOpen(true);
    const reopened = await screen.findByTestId('mobile-drawer');
    expect(within(reopened).getByRole('button', { name: label })).toHaveClass(
      'mobile-drawer__place--active',
    );
  });
});
