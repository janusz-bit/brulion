import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import * as shared from '@/components';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { executeUiPaletteAction, resolveUiCommandId } from '@/shell/uiPaletteActions';
import { useAppStore } from '@/store/appStore';
import { ComponentGallery } from './ComponentGallery';

/** The React components `web/src/components` exports: PascalCase functions and forwardRef objects. */
function exportedComponents(): string[] {
  return Object.entries(shared)
    .filter(([name, value]) => {
      if (!/^[A-Z][a-z]/.test(name)) return false;
      if (typeof value === 'function') return true;
      return typeof value === 'object' && value !== null && '$$typeof' in value;
    })
    .map(([name]) => name)
    .sort();
}

function renderOpen(language: 'pl' | 'en' | 'de' = 'pl') {
  act(() => {
    useAppStore.setState({ componentGalleryOpen: true, language });
  });
  return render(<ComponentGallery />);
}

describe('ComponentGallery', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
    Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: 800 });
  });

  it('has a section for every component web/src/components exports', () => {
    renderOpen();
    const gallery = screen.getByTestId('component-gallery');
    const shown = new Set(
      Array.from(gallery.querySelectorAll<HTMLElement>('[data-gallery-section]')).flatMap((el) =>
        (el.dataset.gallerySection ?? '').split(' '),
      ),
    );
    const components = exportedComponents();
    expect(components).toEqual(
      expect.arrayContaining(['Button', 'Field', 'Menu', 'Modal', 'Popover', 'Switch', 'Tooltip']),
    );
    expect(components.filter((name) => !shown.has(name))).toEqual([]);
  });

  it('draws the overlays open in place and a working switch, in Polish with diacritics', () => {
    renderOpen('pl');
    const dialog = screen.getByRole('dialog', { name: 'Galeria komponentów' });
    expect(within(dialog).getAllByRole('menu').length).toBeGreaterThanOrEqual(3);
    expect(within(dialog).getAllByRole('tooltip')).toHaveLength(1);
    expect(within(dialog).getAllByText(/Zażółć gęślą jaźń/).length).toBeGreaterThan(3);
    const switches = within(dialog).getAllByRole('switch', { name: 'Pokazuj liczbę słów' });
    const off = switches.find((el) => el.getAttribute('aria-checked') === 'false' && !el.hasAttribute('disabled'))!;
    fireEvent.click(off);
    expect(off).toHaveAttribute('aria-checked', 'true');
  });

  it('opens a real menu from its trigger and closes it on Escape, leaving the gallery open', () => {
    renderOpen('en');
    const trigger = screen.getByTestId('component-gallery-menu-trigger');
    trigger.focus();
    fireEvent.click(trigger);
    const menu = screen.getByTestId('component-gallery-menu');
    expect(menu).toHaveAttribute('role', 'menu');
    expect(screen.getByTestId('component-gallery-menu-rename')).toHaveFocus();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('component-gallery-menu')).toBeNull();
    expect(trigger).toHaveFocus();
    expect(screen.getByTestId('component-gallery')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().componentGalleryOpen).toBe(false);
  });

  it('is opened by the UI-only command component-gallery-open (palette and remote control)', () => {
    expect(resolveUiCommandId('component-gallery-open')).toBe('component-gallery-open');
    act(() => {
      useAppStore.setState({ paletteOpen: true });
    });
    act(() => {
      expect(executeUiPaletteAction('component-gallery-open')).toBe(true);
    });
    expect(useAppStore.getState().componentGalleryOpen).toBe(true);
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });
});
