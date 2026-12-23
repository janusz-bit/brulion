import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import * as rpc from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { AndroidShareSheet } from '@/shell/AndroidShareSheet';
import { LockScreenOverlay } from '@/shell/LockScreenOverlay';
import { useAppStore } from '@/store/appStore';
import { SettingsAndroidSection } from './SettingsAndroidSection';

describe('Milestone 8: Android Platform Parity UI', () => {
  beforeEach(async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  describe('SettingsAndroidSection', () => {
    it('renders read-only 5-item preview outside Android without fake toggles or permission buttons', () => {
      render(
        <SettingsAndroidSection
          isAndroid={false}
          permissions={{
            allFiles: false,
            notifications: false,
            exactAlarms: false,
            fullScreenIntent: false,
          }}
          requestingPermission={null}
          onRequestPermission={vi.fn()}
        />,
      );

      expect(screen.getByTestId('settings-android-notice')).toBeInTheDocument();
      expect(screen.getByTestId('settings-android-preview')).toBeInTheDocument();
      for (const id of ['permissions', 'widgets', 'capture', 'background', 'helpers']) {
        expect(screen.getByTestId(`settings-android-preview-${id}`)).toBeInTheDocument();
      }
      expect(screen.queryByTestId('settings-android-permissions')).not.toBeInTheDocument();
      expect(screen.queryByTestId('settings-android-bgcheck-switch')).not.toBeInTheDocument();
      expect(screen.queryByTestId('settings-android-battery')).not.toBeInTheDocument();
    });

    it('renders all 5 Android cards, handles SAF unlink confirm, widgets refresh, copy feedback, background check, and ringtones', async () => {
      vi.spyOn(rpc, 'isAndroidPlayBuild').mockResolvedValue(false);
      vi.spyOn(rpc, 'getAndroidWidgetStatus').mockResolvedValue({
        tasksCount: 1,
        calendarCount: 0,
        notesCount: 1,
        pendingInbox: 2,
        lastPublishedAt: '2026-12-10T09:30:00Z',
      });
      const publishSpy = vi.spyOn(rpc, 'publishAndroidWidgetSnapshot').mockResolvedValue({
        updated: true,
        tasksWidgets: 1,
        calendarWidgets: 0,
        notesWidgets: 1,
      });
      const inboxSpy = vi.spyOn(rpc, 'takeAndroidWidgetInbox').mockResolvedValue({
        actionsJson: JSON.stringify([{ id: 'a1', kind: 'task', text: 'Buy milk' }]),
        doneItems: [],
        pendingCount: 1,
      });
      const bgRunSpy = vi.spyOn(rpc, 'runAndroidBackgroundCheckNow').mockResolvedValue({
        ok: true,
        ranAt: '2026-12-10T10:00:00Z',
        summary: 'ok',
      });
      vi.spyOn(rpc, 'isAndroidIgnoringBatteryOptimizations').mockResolvedValue(false);
      const batterySettingsSpy = vi
        .spyOn(rpc, 'openAndroidBatteryOptimizationSettings')
        .mockResolvedValue(true);
      const pickRingtoneSpy = vi.spyOn(rpc, 'pickAndroidRingtone').mockResolvedValue({
        mode: 'custom',
        uri: 'content://media/ring/42',
        title: 'Morning Bell',
        cancelled: false,
      });

      const writeText = vi.fn().mockResolvedValue(undefined);
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: { writeText },
      });

      await act(async () => {
        await useAppStore.getState().updateSettings({
          androidSafTreeUri: 'content://com.android.externalstorage.documents/tree/primary%3ABrulion',
          androidSafFolderName: 'Brulion',
        });
      });

      render(
        <SettingsAndroidSection
          isAndroid
          permissions={{
            allFiles: true,
            notifications: true,
            exactAlarms: false,
            fullScreenIntent: true,
          }}
          requestingPermission={null}
          onRequestPermission={vi.fn()}
        />,
      );

      for (const card of ['permissions', 'widgets', 'capture', 'background', 'helpers']) {
        expect(screen.getByTestId(`settings-android-card-${card}`)).toBeInTheDocument();
      }
      expect(screen.getByTestId('settings-android-perm-count')).toHaveTextContent(/3.*4/);
      expect(screen.getByTestId('settings-android-build-mode')).toBeInTheDocument();

      // SAF unlink opens InlineConfirm before clearing
      fireEvent.click(screen.getByTestId('settings-android-saf-unlink-btn'));
      expect(screen.getByTestId('settings-android-saf-unlink-confirm')).toBeInTheDocument();
      fireEvent.click(screen.getByTestId('settings-android-saf-unlink-confirm-yes'));
      await waitFor(() => {
        expect(useAppStore.getState().settings?.androidSafTreeUri).toBe('');
      });

      // Widgets refresh & inbox processing
      await waitFor(() => {
        expect(screen.getByTestId('settings-android-widgets-process-btn')).not.toBeDisabled();
      });
      fireEvent.click(screen.getByTestId('settings-android-widgets-refresh-btn'));
      await waitFor(() => {
        expect(publishSpy).toHaveBeenCalledTimes(1);
      });
      fireEvent.click(screen.getByTestId('settings-android-widgets-process-btn'));
      await waitFor(() => {
        expect(inboxSpy).toHaveBeenCalledTimes(1);
      });
      // Only the open notebook's entries: those of others wait for it to be opened.
      expect(useAppStore.getState().vaultPath).not.toBe('');
      expect(inboxSpy).toHaveBeenCalledWith(useAppStore.getState().vaultPath);

      // Deep link copy button marks copied
      const copyTodayBtn = screen.getByTestId('settings-android-copy-today');
      fireEvent.click(copyTodayBtn);
      await waitFor(() => {
        expect(writeText).toHaveBeenCalledWith('brulion://today');
        expect(copyTodayBtn).toHaveAttribute('data-copied', 'true');
      });

      // Background check Run now & Battery optimisation row
      fireEvent.click(screen.getByTestId('settings-android-bgcheck-run-btn'));
      await waitFor(() => {
        expect(bgRunSpy).toHaveBeenCalledTimes(1);
      });
      await waitFor(() => {
        expect(screen.getByTestId('settings-android-battery')).toHaveAttribute(
          'data-battery-state',
          'optimized',
        );
      });
      fireEvent.click(screen.getByTestId('settings-android-battery-btn'));
      await waitFor(() => {
        expect(batterySettingsSpy).toHaveBeenCalledTimes(1);
      });

      // Ringtone picker & Default reset
      fireEvent.click(screen.getByTestId('settings-android-ringtone-reminder-choose-btn'));
      await waitFor(() => {
        expect(pickRingtoneSpy).toHaveBeenCalledWith('reminder', undefined);
        expect(screen.getByTestId('settings-android-ringtone-reminder-title')).toHaveTextContent(
          'Morning Bell',
        );
      });
      fireEvent.click(screen.getByTestId('settings-android-ringtone-reminder-reset-btn'));
      await waitFor(() => {
        expect(useAppStore.getState().settings?.androidReminderRingtoneUri).toBe('');
      });
    });

    it('acknowledges what was saved, and drops a failed widget entry only when the user discards it', async () => {
      vi.spyOn(rpc, 'isAndroidPlayBuild').mockResolvedValue(false);
      const statusSpy = vi.spyOn(rpc, 'getAndroidWidgetStatus').mockResolvedValue({
        tasksCount: 1,
        calendarCount: 0,
        notesCount: 0,
        pendingInbox: 2,
      });
      vi.spyOn(rpc, 'takeAndroidWidgetInbox').mockResolvedValue({
        actionsJson: JSON.stringify([{ id: 'a1', kind: 'task', text: 'Kupić żółty ser ąę' }]),
        doneItems: [{ id: 'd1', path: 'Dom.md', line: 3, title: 'Zadzwonić do Łucji' }],
        pendingCount: 2,
      });
      const ackSpy = vi.spyOn(rpc, 'ackAndroidWidgetInbox').mockResolvedValue(1);
      const client = useAppStore.getState().client!;
      const call = client.call.bind(client);
      vi.spyOn(client, 'call').mockImplementation((async (method: never, params: never) =>
        method === 'widgets.applyInbox'
          ? {
              applied: 1,
              doneToggled: 0,
              failed: 1,
              message: '',
              modifiedPaths: [],
              appliedIds: ['a1'],
              failedIds: ['d1'],
            }
          : call(method, params)) as typeof client.call);

      render(
        <SettingsAndroidSection
          isAndroid
          permissions={{
            allFiles: true,
            notifications: true,
            exactAlarms: true,
            fullScreenIntent: true,
          }}
          requestingPermission={null}
          onRequestPermission={vi.fn()}
        />,
      );
      const process = screen.getByTestId('settings-android-widgets-process-btn');
      await waitFor(() => expect(process).not.toBeDisabled());
      expect(statusSpy).toHaveBeenLastCalledWith(useAppStore.getState().vaultPath);
      fireEvent.click(process);

      const failed = await screen.findByTestId('settings-android-widgets-inbox-failed');
      expect(failed).toHaveTextContent('Zadzwonić do Łucji');
      expect(ackSpy.mock.calls).toEqual([[['a1']]]);

      fireEvent.click(screen.getByTestId('settings-android-widgets-inbox-discard'));
      expect(ackSpy).toHaveBeenCalledTimes(1);
      fireEvent.click(screen.getByTestId('settings-android-widgets-inbox-discard-yes'));
      await waitFor(() => expect(ackSpy).toHaveBeenLastCalledWith(['d1']));
      await waitFor(() =>
        expect(
          screen.queryByTestId('settings-android-widgets-inbox-failed'),
        ).not.toBeInTheDocument(),
      );
    });
  });

  describe('LockScreenOverlay BiometricPrompt', () => {
    it('auto-prompts once without looping on cancel and unlocks when biometrics succeed', async () => {
      vi.spyOn(rpc, 'isAndroidDeviceSecure').mockResolvedValue(true);
      const authSpy = vi
        .spyOn(rpc, 'authenticateAndroidBiometric')
        .mockResolvedValueOnce({ ok: false, code: 'cancelled' })
        .mockResolvedValueOnce({ ok: true });

      await act(async () => {
        await useAppStore.getState().updateSettings({ biometricUnlock: true });
        await useAppStore.getState().configureAppLock({ newPassphrase: 'secret' });
        await useAppStore.getState().lockVault();
        useAppStore.setState({ platform: 'android' });
      });

      render(<LockScreenOverlay />);

      // Wait for single auto-prompt to run and settle into cancelled state.
      await waitFor(() => {
        expect(authSpy).toHaveBeenCalledTimes(1);
        expect(screen.getByTestId('lock-biometric-status')).toHaveAttribute(
          'data-state',
          'cancelled',
        );
      });
      // The person did without the fingerprint: the PIN is next, not the button again.
      await waitFor(() => expect(document.querySelector('.lock-form__input')).toHaveFocus());

      // Visibility changes must NOT re-trigger auto-prompt after cancel.
      fireEvent(document, new Event('visibilitychange'));
      await new Promise((r) => setTimeout(r, 30));
      expect(authSpy).toHaveBeenCalledTimes(1);
      expect(document.querySelector('.lock-form__input')).toHaveFocus();

      // Manual tap unlocks the vault via biometricVerified.
      fireEvent.click(screen.getByTestId('lock-biometric-btn'));
      await waitFor(() => {
        expect(authSpy).toHaveBeenCalledTimes(2);
        expect(useAppStore.getState().lockStatus.locked).toBe(false);
      });
    });

    it('disables biometric button on lockout and hides controls on unavailable', async () => {
      vi.spyOn(rpc, 'isAndroidDeviceSecure').mockResolvedValue(true);
      vi.spyOn(rpc, 'authenticateAndroidBiometric').mockResolvedValueOnce({
        ok: false,
        code: 'lockout',
      });

      await act(async () => {
        await useAppStore.getState().updateSettings({ biometricUnlock: true });
        await useAppStore.getState().configureAppLock({ newPassphrase: 'secret' });
        await useAppStore.getState().lockVault();
        useAppStore.setState({ platform: 'android' });
      });

      render(<LockScreenOverlay />);

      await waitFor(() => {
        expect(screen.getByTestId('lock-biometric-status')).toHaveAttribute(
          'data-state',
          'lockout',
        );
        expect(screen.getByTestId('lock-biometric-btn')).toBeDisabled();
      });
    });
  });

  describe('AndroidShareSheet', () => {
    it('supports target switching, attachment removal, dirty-edit discard confirm, and saving', async () => {
      const onSave = vi.fn();
      const onClose = vi.fn();

      render(
        <AndroidShareSheet
          mode="review"
          payload={{
            subject: 'Interesting article',
            text: 'Check https://example.com/post for details',
            sourceApp: 'Firefox',
            files: [{ path: '/tmp/doc.pdf', name: 'doc.pdf', mime: 'application/pdf', size: 1200 }],
          }}
          queueIndex={1}
          queueTotal={2}
          todayLabel="Thursday, Dec 10"
          currentPageTitle={null}
          onSave={onSave}
          onClose={onClose}
        />,
      );

      expect(screen.getByTestId('android-share-sheet')).toHaveAttribute('data-mode', 'review');
      expect(screen.getByTestId('android-share-queue')).toBeInTheDocument();
      expect(screen.getByTestId('android-share-link')).toHaveTextContent('example.com');
      expect(screen.getByTestId('android-share-target-currentPage')).toBeDisabled();
      expect(screen.queryByTestId('android-share-title-input')).not.toBeInTheDocument();

      // Switch to newPage -> title input appears prefilled
      fireEvent.click(screen.getByTestId('android-share-target-newPage'));
      expect(screen.getByTestId('android-share-title-input')).toHaveValue('Interesting article');

      // Remove attachment tile
      expect(screen.getByTestId('android-share-attachment-0')).toBeInTheDocument();
      fireEvent.click(screen.getByTestId('android-share-attachment-remove-0'));
      expect(screen.queryByTestId('android-share-attachment-0')).not.toBeInTheDocument();

      // Dirty edit -> Cancel shows discard confirmation instead of closing immediately
      fireEvent.click(screen.getByTestId('android-share-cancel'));
      expect(screen.getByTestId('android-share-discard-confirm')).toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();

      // Keep editing (cancel discard), then Save
      fireEvent.keyDown(screen.getByTestId('android-share-discard-confirm'), { key: 'Escape' });
      expect(screen.queryByTestId('android-share-discard-confirm')).not.toBeInTheDocument();
      fireEvent.click(screen.getByTestId('android-share-save'));
      expect(onSave).toHaveBeenCalledWith(
        expect.objectContaining({
          target: 'newPage',
          title: 'Interesting article',
          files: [],
        }),
      );
    });

    it('closes on Android system Back instead of letting the app exit', () => {
      const onClose = vi.fn();
      const { unmount } = render(
        <AndroidShareSheet
          mode="review"
          payload={{ text: 'Udostępniono: źdźbło i łódź' }}
          todayLabel="Piątek, 11 grudnia"
          onSave={vi.fn()}
          onClose={onClose}
        />,
      );
      expect(handleAndroidBack()).toBe(true);
      expect(onClose).toHaveBeenCalledTimes(1);
      unmount();
    });

    it('renders partial-failure inbox summary mode with retry button', () => {
      const onRetry = vi.fn();
      const onClose = vi.fn();

      render(
        <AndroidShareSheet
          mode="summary"
          todayLabel="Thursday, Dec 10"
          summaryItems={[
            { id: '1', kind: 'task', text: 'Buy milk', ok: true },
            { id: '2', kind: 'automation', text: 'Write to locked note', ok: false, error: 'locked' },
          ]}
          onSave={vi.fn()}
          onRetryFailed={onRetry}
          onClose={onClose}
        />,
      );

      expect(screen.getByTestId('android-share-sheet')).toHaveAttribute('data-mode', 'summary');
      expect(screen.getByTestId('android-share-inbox-item-0')).toHaveAttribute('data-status', 'ok');
      expect(screen.getByTestId('android-share-inbox-item-1')).toHaveAttribute(
        'data-status',
        'failed',
      );
      fireEvent.click(screen.getByTestId('android-share-inbox-retry'));
      expect(onRetry).toHaveBeenCalledTimes(1);
    });
  });
});
