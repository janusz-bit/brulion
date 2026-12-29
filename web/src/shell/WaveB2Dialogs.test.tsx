import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { useState } from 'react';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import { handleAndroidBack } from '@/shell/androidBack';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { AndroidShareSheet } from './AndroidShareSheet';
import { ChatSidePane } from './ChatSidePane';
import { MediaFullscreen } from './MediaFullscreen';
import { NotificationCenterPopover } from './NotificationCenterPopover';
import { ImageLightbox } from './OfmBlocks';
import { SlashMenu } from './SlashMenu';
import { SlidesModal } from './SlidesModal';
import { VaultSwitcherModal } from './VaultSwitcherModal';

const WAVE_B2_FILES = [
  'shell/AndroidShareSheet.tsx',
  'shell/AppShell.tsx',
  'shell/ChatSidePane.tsx',
  'shell/LockScreenOverlay.tsx',
  'shell/MediaFullscreen.tsx',
  'shell/MobileChrome.tsx',
  'shell/NotificationCenterPopover.tsx',
  'shell/OfmBlocks.tsx',
  'shell/QuickCaptureWindow.tsx',
  'shell/SlashMenu.tsx',
  'shell/SlidesModal.tsx',
  'shell/VaultSwitcherModal.tsx',
  'views/AgentsView.tsx',
] as const;

const DIALOG_ROLE_RE =
  /(?<![[\w-])role=(?:"(?:alert)?dialog"|'(?:alert)?dialog'|\{[^{}]*['"](?:alert)?dialog['"][^{}]*\})/g;

function ownerTag(source: string, pos: number): string | null {
  let depth = 0;
  for (let i = pos - 1; i >= 0; i -= 1) {
    const ch = source[i]!;
    if (ch === '}') {
      depth += 1;
    } else if (ch === '{') {
      if (depth === 0) return null;
      depth -= 1;
    } else if (ch === '<' && depth === 0) {
      const match = /^<([A-Za-z][\w.]*)/.exec(source.slice(i));
      if (match) return match[1]!;
    } else if (ch === '>' && depth === 0 && source[i - 1] !== '=') {
      return null;
    }
  }
  return null;
}

function makeVisibleInJsdom(container: HTMLElement): HTMLElement[] {
  const focusables = Array.from(
    container.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  );
  for (const el of focusables) {
    Object.defineProperty(el, 'offsetParent', { configurable: true, get: () => document.body });
  }
  return focusables;
}

beforeEach(async () => {
  await loadLanguage('pl');
  useAppStore.setState({ language: 'pl' });
  resetOverlayStackForTests();
});

afterEach(() => {
  cleanup();
  resetOverlayStackForTests();
  vi.restoreAllMocks();
});

describe('Wave B2 dialogs — Modal/Popover/semantic region contract (16 -> 0)', () => {
  it('NotificationCenterPopover uses Modal: traps Tab, handles Escape via overlay stack, and returns focus to trigger', () => {
    const trigger = document.createElement('button');
    trigger.type = 'button';
    trigger.textContent = 'Powiadomienia ąćęłńóśźż';
    document.body.appendChild(trigger);
    trigger.focus();

    useAppStore.setState({
      notificationsOpen: true,
      notifications: [
        {
          id: 'n-pl',
          kind: 'system',
          title: 'Zażółć gęślą jaźń',
          body: 'Treść z polskimi znakami ąćęłńóśźż',
          timestamp: '14:00',
          read: false,
        },
      ],
      notificationsUnreadCount: 1,
      loadNotifications: vi.fn(async () => {}),
    });

    const { unmount } = render(<NotificationCenterPopover />);
    const dialog = screen.getByTestId('notification-center-popover');
    expect(dialog).toHaveAttribute('role', 'dialog');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    // Portalled to document.body via Modal.
    expect(dialog.parentElement?.parentElement).toBe(document.body);

    const focusables = makeVisibleInJsdom(dialog);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusables[0]!);

    // Android Back closes NotificationCenterPopover.
    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(useAppStore.getState().notificationsOpen).toBe(false);
    unmount();
    trigger.remove();
  });

  it('SlidesModal uses Modal: traps Tab, handles Escape via overlay stack, and returns focus to trigger', () => {
    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" data-testid="slides-trigger" onClick={() => setOpen(true)}>
            Slajdy ąćęłńóśźż
          </button>
          <SlidesModal
            open={open}
            title="Prezentacja żółwia"
            markdown={'# Slajd pierwszy\n---\n# Slajd drugi ąćęłńóśźż'}
            onClose={() => setOpen(false)}
          />
        </>
      );
    }

    render(<Harness />);
    const trigger = screen.getByTestId('slides-trigger');
    trigger.focus();
    fireEvent.click(trigger);

    const dialog = screen.getByTestId('slides-modal');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    // Portalled directly to document.body via Modal (bare).
    expect(dialog.parentElement).toBe(document.body);

    const focusables = makeVisibleInJsdom(dialog);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusables[0]!);

    // Escape closes via overlay stack and returns focus to trigger.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('slides-modal')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('MediaFullscreen uses Modal: traps Tab, handles Escape via overlay stack, and preserves lock guard', () => {
    const trigger = document.createElement('button');
    trigger.type = 'button';
    trigger.textContent = 'Otwórz wideo ąćęłńóśźż';
    document.body.appendChild(trigger);
    trigger.focus();

    useAppStore.setState({
      lockStatus: { ...useAppStore.getState().lockStatus, locked: false },
      mediaPlayer: {
        id: 'media-1',
        kind: 'video',
        path: 'media/film.mp4',
        src: 'blob:demo',
        title: 'Wykład żółwia ąćęłńóśźż',
        fullscreenOpen: true,
        transcript: [],
      },
    });

    const { unmount } = render(<MediaFullscreen />);
    const dialog = screen.getByTestId('media-fs');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    // Portalled to document.body via Modal.
    expect(dialog.parentElement).toBe(document.body);

    const focusables = makeVisibleInJsdom(dialog);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusables[0]!);

    // Locked state blocks Escape from closing fullscreen media.
    useAppStore.setState({
      lockStatus: { ...useAppStore.getState().lockStatus, locked: true },
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().mediaPlayer?.fullscreenOpen).toBe(true);

    // Unlocked: Escape closes fullscreen media.
    useAppStore.setState({
      lockStatus: { ...useAppStore.getState().lockStatus, locked: false },
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().mediaPlayer?.fullscreenOpen).toBe(false);

    unmount();
    trigger.remove();
  });

  it('ImageLightbox uses Modal: traps Tab via overlay stack and returns focus to trigger', () => {
    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" data-testid="lb-trigger" onClick={() => setOpen(true)}>
            Otwórz obraz ąćęłńóśźż
          </button>
          {open ? (
            <ImageLightbox
              images={[{ src: 'https://example.org/zolw.png', alt: 'Żółw i gęś' }]}
              initialIndex={0}
              onClose={() => setOpen(false)}
            />
          ) : null}
        </>
      );
    }

    render(<Harness />);
    const trigger = screen.getByTestId('lb-trigger');
    trigger.focus();
    fireEvent.click(trigger);

    const dialog = screen.getByTestId('ofm-image-lightbox');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    const focusables = makeVisibleInJsdom(dialog);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    // Tab wraps back to the first focusable button inside the lightbox.
    fireEvent.keyDown(last, { key: 'Tab' });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusables[0]!);

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('ofm-image-lightbox')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('AndroidShareSheet uses Modal: traps Tab via overlay stack and closes on Escape / Android Back', () => {
    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" data-testid="share-trigger" onClick={() => setOpen(true)}>
            Udostępnij ąćęłńóśźż
          </button>
          {open ? (
            <AndroidShareSheet
              mode="review"
              payload={{ text: 'Zażółć gęślą jaźń', files: [] }}
              todayLabel="Wtorek, 29 grudnia"
              onSave={vi.fn()}
              onClose={() => setOpen(false)}
            />
          ) : null}
        </>
      );
    }

    render(<Harness />);
    const trigger = screen.getByTestId('share-trigger');
    trigger.focus();
    fireEvent.click(trigger);

    const dialog = screen.getByTestId('android-share-sheet');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(screen.getByTestId('android-share-scrim')).toBeInTheDocument();

    const focusables = makeVisibleInJsdom(dialog);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    // Window-level Tab trap from Modal keeps focus inside the sheet.
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusables[0]!);

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('android-share-sheet')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('ChatSidePane uses Modal on compact screens (traps Tab & closes on Android Back) and complementary aside on desktop', () => {
    useAppStore.setState({ chatSidePaneOpen: true, agentThreads: [] });
    const { rerender } = render(<ChatSidePane compact />);

    const mobilePane = screen.getByTestId('chat-pane');
    expect(mobilePane).toHaveAttribute('role', 'dialog');
    expect(mobilePane).toHaveAttribute('aria-modal', 'true');

    const focusables = makeVisibleInJsdom(mobilePane);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(mobilePane.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusables[0]!);

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(useAppStore.getState().chatSidePaneOpen).toBe(false);

    useAppStore.setState({ chatSidePaneOpen: true });
    rerender(<ChatSidePane compact={false} />);
    const desktopPane = screen.getByTestId('chat-pane');
    expect(screen.getByRole('complementary')).toBe(desktopPane);
    expect(desktopPane).not.toHaveAttribute('aria-modal');
  });

  it('SlashMenu sub-pickers use region semantics and close on Android Back', () => {
    const onCloseSubPicker = vi.fn();
    render(
      <SlashMenu
        trigger={{ kind: 'slash', query: '', start: 0, end: 1 }}
        options={[]}
        selectedIndex={0}
        datePickerOpen={false}
        subPicker="date"
        onHighlight={vi.fn()}
        onSelect={vi.fn()}
        onOpenDatePicker={vi.fn()}
        onCloseDatePicker={onCloseSubPicker}
        onCloseSubPicker={onCloseSubPicker}
        onInsertDateToken={vi.fn()}
      />,
    );

    const picker = screen.getByTestId('slash-date-picker');
    expect(picker).toHaveAttribute('role', 'region');
    expect(picker).not.toHaveAttribute('role', 'dialog');

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(onCloseSubPicker).toHaveBeenCalledTimes(1);
  });

  it('VaultSwitcherModal inline delete confirmation uses group semantics and Escape cancels only confirmation', () => {
    useAppStore.setState({
      vaultSwitcherOpen: true,
      vaultPath: '~/Brulion',
      recentVaults: [
        {
          path: '~/Brulion',
          name: 'Brulion żółwia ąćęłńóśźż',
          lastOpened: 'dziś',
          syncLabel: 'local',
        },
      ],
    });

    render(<VaultSwitcherModal />);
    const deleteBtn = screen.getByTestId('vault-delete-btn-~/Brulion');
    deleteBtn.focus();
    fireEvent.click(deleteBtn);

    const confirm = screen.getByTestId('vault-delete-confirm');
    expect(confirm).toHaveAttribute('role', 'group');
    expect(confirm).not.toHaveAttribute('role', 'alertdialog');
    // Safe Cancel button receives initial focus.
    const cancelBtn = within(confirm).getByTestId('vault-delete-cancel-btn');
    expect(document.activeElement).toBe(cancelBtn);

    // Escape closes inline confirmation only — outer modal stays open.
    fireEvent.keyDown(confirm, { key: 'Escape' });
    expect(screen.queryByTestId('vault-delete-confirm')).toBeNull();
    expect(screen.getByTestId('vault-switcher-modal')).toBeInTheDocument();
  });

  it('reports zero hand-written dialog roles across all 13 Wave B2 files and zero total dialogs in usageRatchet.baseline.json', () => {
    const srcRoot = resolve(__dirname, '..');
    const nonzero: Record<string, number> = {};
    for (const rel of WAVE_B2_FILES) {
      const content = readFileSync(resolve(srcRoot, rel), 'utf8');
      let count = 0;
      for (const match of content.matchAll(DIALOG_ROLE_RE)) {
        if (ownerTag(content, match.index ?? 0) !== 'Modal') count += 1;
      }
      if (count > 0) nonzero[rel] = count;
    }
    expect(nonzero).toEqual({});

    const baselinePath = resolve(srcRoot, 'components/usageRatchet.baseline.json');
    const baseline = JSON.parse(readFileSync(baselinePath, 'utf8')) as {
      files: Record<string, { dialogs: number }>;
    };
    const totalDialogs = Object.values(baseline.files).reduce((sum, entry) => sum + entry.dialogs, 0);
    expect(totalDialogs).toBe(0);
  });
});
