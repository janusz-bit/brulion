import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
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
    expect(rail.querySelectorAll('.shell-rail__divider')).toHaveLength(3);

    fireEvent.pointerEnter(rail);
    expect(rail).toHaveClass('shell-rail--hovered');
    expect(structure()).toEqual(collapsed);
    expect(rail.querySelectorAll('.shell-rail__divider')).toHaveLength(3);
    fireEvent.pointerLeave(rail);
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
