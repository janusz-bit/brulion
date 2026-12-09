import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { ConflictResolverModal } from '@/shell/ConflictResolverModal';
import { StatusBar } from '@/shell/StatusBar';
import { SyncDeletionGuardModal } from '@/shell/SyncDeletionGuardModal';
import { useAppStore } from '@/store/appStore';
import { BackupRestoreDialog } from './BackupRestoreDialog';
import { BackupsView } from './BackupsView';
import { GitHubCommitDialog } from './GitHubCommitDialog';
import { GitHubOpenDialog } from './GitHubOpenDialog';
import {
  CredentialStorageBadge,
  SyncGuardBanner,
  SyncHistoryList,
  SyncLiveProgress,
} from './SyncPanels';

describe('Milestone 4A — Sync, 3-Way Merge, Git Wizards & Backups UI', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.useRealTimers();
  });

  describe('Sync live progress, keychain badge, deletion guard & history', () => {
    it('renders SyncLiveProgress with determinate bar, path, bytes, and cancel action', () => {
      const onCancel = vi.fn();
      render(
        <SyncLiveProgress
          progress={{
            running: true,
            phase: 'syncing',
            done: 12,
            total: 48,
            path: 'Dziennik/2026-12-09.md',
            bytesDone: 1_250_000,
            changes: 5,
            errors: 0,
            elapsedMs: 14_000,
          }}
          cancelling={false}
          onCancel={onCancel}
        />,
      );

      expect(screen.getByTestId('sync-live-progress')).toBeInTheDocument();
      expect(screen.getByTestId('sync-progress-count')).toHaveTextContent('12 / 48');
      expect(screen.getByTestId('sync-progress-path')).toHaveTextContent('Dziennik/2026-12-09.md');
      expect(screen.getByTestId('sync-progress-elapsed')).toHaveTextContent('0:14');

      fireEvent.click(screen.getByTestId('sync-cancel-btn'));
      expect(onCancel).toHaveBeenCalledTimes(1);
    });

    it('renders CredentialStorageBadge across keychain, keystore, file-0600, and none states', () => {
      const onMigrate = vi.fn();
      const { rerender } = render(
        <CredentialStorageBadge
          keychain={{ backend: 'secret-service', available: true, storedKeys: 2 }}
          hasSecret
        />,
      );
      expect(screen.getByTestId('sync-keychain-badge')).toHaveAttribute('data-storage', 'keychain');

      rerender(
        <CredentialStorageBadge
          keychain={{ backend: 'android-keystore', available: true, storedKeys: 1 }}
          hasSecret
        />,
      );
      expect(screen.getByTestId('sync-keychain-badge')).toHaveAttribute('data-storage', 'keystore');

      rerender(
        <CredentialStorageBadge
          keychain={{ backend: 'file-0600', available: true, storedKeys: 0 }}
          hasSecret
          onMigrate={onMigrate}
        />,
      );
      expect(screen.getByTestId('sync-keychain-badge')).toHaveAttribute('data-storage', 'file');
      fireEvent.click(screen.getByTestId('sync-keychain-migrate-btn'));
      expect(onMigrate).toHaveBeenCalledTimes(1);

      rerender(
        <CredentialStorageBadge
          keychain={{ backend: 'secret-service', available: true, storedKeys: 0 }}
          hasSecret={false}
        />,
      );
      expect(screen.getByTestId('sync-keychain-badge')).toHaveAttribute('data-storage', 'none');
    });

    it('filters pending deletions in SyncDeletionGuardModal and arms destructive confirm after 1.5s', async () => {
      vi.useFakeTimers();
      useAppStore.setState({
        syncPendingDeletions: [
          { path: 'Projekty/plan.md', direction: 'local' },
          { path: 'Dziennik/2026-11-02.md', direction: 'remote' },
        ],
        syncDeletionGuardOpen: true,
      });

      render(<SyncDeletionGuardModal />);
      const modal = screen.getByTestId('sync-deletion-guard-modal');
      expect(within(modal).getByTestId('sync-guard-count-local')).toHaveTextContent('1');
      expect(within(modal).getByTestId('sync-guard-count-remote')).toHaveTextContent('1');

      // Filter by text
      fireEvent.change(within(modal).getByTestId('sync-guard-filter-input'), {
        target: { value: 'plan' },
      });
      expect(within(modal).getByTestId('sync-guard-file-list')).toHaveTextContent(
        'Projekty/plan.md',
      );
      expect(within(modal).getByTestId('sync-guard-file-list')).not.toHaveTextContent(
        'Dziennik/2026-11-02.md',
      );

      // Step 2 arming delay on destructive delete confirmation
      fireEvent.click(within(modal).getByTestId('sync-guard-allow-btn'));
      const confirmBtn = within(modal).getByTestId('sync-guard-allow-confirm-btn');
      expect(confirmBtn).toBeDisabled();
      expect(confirmBtn).toHaveAttribute('data-armed', 'false');

      act(() => {
        vi.advanceTimersByTime(1600);
      });
      expect(confirmBtn).not.toBeDisabled();
      expect(confirmBtn).toHaveAttribute('data-armed', 'true');
    });

    it('renders SyncGuardBanner, StatusBar live progress & guard button, and expandable SyncHistoryList', async () => {
      const onReview = vi.fn();
      const onOpenConflicts = vi.fn();
      const onClear = vi.fn();

      useAppStore.setState({
        syncStatus: { state: 'syncing', provider: 'Nextcloud', lastSyncedAt: '14:20', conflictCount: 0 },
        syncProgress: {
          running: true,
          phase: 'syncing',
          done: 4,
          total: 10,
          path: 'Notes/test.md',
          bytesDone: 4096,
          changes: 2,
          errors: 0,
          elapsedMs: 3000,
        },
        syncPendingDeletions: [{ path: 'A.md', direction: 'local' }],
      });

      render(
        <>
          <StatusBar />
          <SyncGuardBanner count={2} onReview={onReview} />
          <SyncHistoryList
            runs={[
              {
                runNumber: 7,
                startedAt: '2026-12-09 14:20:05',
                finishedAt: '2026-12-09 14:20:13',
                durationMs: 8000,
                trigger: 'manual',
                outcome: 'conflicts',
                uploaded: 3,
                downloaded: 2,
                deletedLocal: 0,
                deletedRemote: 0,
                merged: 1,
                conflicts: 1,
                fileErrors: 1,
                pendingDeletions: 0,
                repeats: 1,
                errorMessage: '',
                conflictPaths: ['Projekty/plan.md'],
                errors: [{ path: 'big.pdf', message: '507 Insufficient Storage', code: 'quota', status: 507 }],
                changes: [{ action: 'merge', path: 'Projekty/plan.md' }],
              },
            ]}
            onClear={onClear}
            onOpenConflicts={onOpenConflicts}
            onOpenGuard={onReview}
          />
        </>,
      );

      expect(screen.getByTestId('statusbar-sync-progress')).toHaveTextContent('4/10');
      expect(screen.getByTestId('statusbar-sync-guard-btn')).toBeInTheDocument();

      fireEvent.click(screen.getByTestId('sync-guard-review-btn'));
      expect(onReview).toHaveBeenCalledTimes(1);

      fireEvent.click(screen.getByTestId('sync-history-row-7'));
      const details = screen.getByTestId('sync-run-details-7');
      expect(details).toHaveTextContent('507 Insufficient Storage');
      expect(details).toHaveTextContent('Projekty/plan.md');

      fireEvent.click(screen.getByTestId('sync-run-open-conflicts-7'));
      expect(onOpenConflicts).toHaveBeenCalledTimes(1);
    });
  });

  describe('3-way Conflict Merge (ConflictResolverModal + BMergeView)', () => {
    it('switches to 3-way merge, edits a hunk, previews, and saves merged content', async () => {
      const client = useAppStore.getState().client!;
      const callSpy = vi.spyOn(client, 'call');

      useAppStore.setState({ conflictModalOpen: true });
      render(<ConflictResolverModal />);

      await screen.findByTestId('conflict-diff-view');
      expect(screen.getByTestId('conflict-diff-view')).toHaveAttribute('data-mode', 'side');

      // Switch to 3-way merge mode
      fireEvent.click(screen.getByTestId('conflict-mode-merge'));
      expect(screen.getByTestId('conflict-diff-view')).toHaveAttribute('data-mode', 'merge');
      expect(screen.getByTestId('conflict-merge-view')).toBeInTheDocument();

      // Toggle live preview
      fireEvent.click(screen.getByTestId('conflict-merge-preview-toggle'));
      expect(screen.getByTestId('conflict-merge-preview')).toBeInTheDocument();

      // Resolve hunk 0 as local
      fireEvent.click(screen.getByTestId('conflict-hunk-0-local'));
      // Resolve hunk 1 via custom inline edit
      fireEvent.click(screen.getByTestId('conflict-hunk-1-edit'));
      const editor = screen.getByTestId('conflict-hunk-1-editor');
      fireEvent.change(editor, { target: { value: '- [x] Merged custom line' } });
      fireEvent.click(screen.getByTestId('conflict-hunk-1-edit-apply'));
      // Resolve remaining unresolved hunk(s) as remote
      fireEvent.click(screen.getByTestId('conflict-merge-all-remote-btn'));

      // Save merged file
      fireEvent.click(screen.getByTestId('conflict-save-merged-btn'));

      await waitFor(() => {
        expect(callSpy).toHaveBeenCalledWith(
          'conflicts.resolve',
          expect.objectContaining({
            conflictId: 'conf-1',
            choice: 'merged',
            mergedContent: expect.stringContaining('- [x] Merged custom line'),
          }),
        );
      });
    });
  });

  describe('GitHub / GitLab / Forgejo Wizards', () => {
    it('updates default API URL on host change and parses pasted repository URL in GitHubOpenDialog', () => {
      const onClose = vi.fn();
      render(<GitHubOpenDialog open onClose={onClose} />);

      const dialog = screen.getByTestId('github-open-dialog');
      expect(within(dialog).getByTestId('github-open-api-base-input')).toHaveValue(
        'https://api.github.com',
      );

      // Switch to GitLab -> API base updates automatically
      fireEvent.click(within(dialog).getByRole('tab', { name: 'GitLab' }));
      expect(within(dialog).getByTestId('github-open-api-base-input')).toHaveValue(
        'https://gitlab.com/api/v4',
      );

      // Paste full GitHub repository URL into owner field -> auto-splits owner, repo, and name
      fireEvent.change(within(dialog).getByTestId('github-open-owner-input'), {
        target: { value: 'https://github.com/janusz-bit/notatki.git' },
      });
      expect(within(dialog).getByTestId('github-open-owner-input')).toHaveValue('janusz-bit');
      expect(within(dialog).getByTestId('github-open-repo-input')).toHaveValue('notatki');
      expect(within(dialog).getByTestId('github-open-name-input')).toHaveValue('notatki');
    });

    it('shows diff preview, file selection toggles, and PR/MR proposal fields in GitHubCommitDialog', () => {
      const onClose = vi.fn();
      render(
        <GitHubCommitDialog
          open
          onClose={onClose}
          config={{
            hostKind: 'gitlab',
            apiBaseUrl: 'https://gitlab.com/api/v4',
            owner: 'janusz-bit',
            repo: 'notatki',
            branch: 'main',
            subdir: '',
            hasToken: true,
            autoPullOnOpen: false,
            commitAuthorName: '',
            commitAuthorEmail: '',
            lastSyncedAt: '',
            lastCommitSha: '',
          }}
          initialChanges={[
            {
              path: 'Dziennik/2026-12-09.md',
              kind: 'modified',
              proposed: false,
              diffPreview: '--- a/Dziennik/2026-12-09.md\n+++ b/Dziennik/2026-12-09.md\n-old\n+new',
            },
            {
              path: 'Projekty/nowy.md',
              kind: 'added',
              proposed: false,
              diffPreview: '--- /dev/null\n+++ b/Projekty/nowy.md\n+hello',
            },
          ]}
        />,
      );

      const dialog = screen.getByTestId('github-commit-dialog');
      expect(within(dialog).getByTestId('github-commit-target')).toHaveTextContent(
        'janusz-bit/notatki · main',
      );
      expect(within(dialog).getByTestId('github-commit-diff')).toHaveTextContent('new');

      // Select none -> selected count updates
      fireEvent.click(within(dialog).getByTestId('github-commit-select-none-btn'));
      expect(within(dialog).getByTestId('github-commit-selected-count')).toHaveTextContent('0');

      fireEvent.click(within(dialog).getByTestId('github-commit-select-all-btn'));
      expect(within(dialog).getByTestId('github-commit-selected-count')).toHaveTextContent('2');

      // Enter message & toggle Propose (Merge Request for GitLab)
      fireEvent.change(within(dialog).getByTestId('github-commit-message-input'), {
        target: { value: 'Daily notes update' },
      });
      fireEvent.click(
        within(within(dialog).getByTestId('github-commit-mode-toggle')).getAllByRole('tab')[1]!,
      );
      expect(within(dialog).getByTestId('github-commit-proposal-fields')).toBeInTheDocument();
      expect(within(dialog).getByTestId('github-commit-pr-title-input')).toHaveValue(
        'Daily notes update',
      );
    });
  });

  describe('Backups schedule, retention, 2-step delete & BackupRestoreDialog', () => {
    it('configures schedule/retention, deletes backup via 2-step confirmation, and restores via dialog', async () => {
      render(<BackupsView initialTab="backups" />);

      const schedulePanel = await screen.findByTestId('backups-schedule-panel');
      expect(schedulePanel).toBeInTheDocument();

      // Increase retention via stepper
      const keepInput = screen.getByTestId('backups-keep-input') as HTMLInputElement;
      const beforeKeep = Number(keepInput.value);
      fireEvent.click(screen.getByTestId('backups-keep-inc-btn'));
      await waitFor(() => {
        expect(Number((screen.getByTestId('backups-keep-input') as HTMLInputElement).value)).toBe(
          beforeKeep + 1,
        );
      });

      // Open restore dialog for first backup
      const backups = useAppStore.getState().backupsInfo?.backups ?? [];
      expect(backups.length).toBeGreaterThan(0);
      const firstName = backups[0]!.name;

      fireEvent.click(screen.getByTestId(`backup-restore-${firstName}`));
      const restoreDialog = await screen.findByTestId('backup-restore-dialog');
      expect(within(restoreDialog).getByTestId('backup-restore-archive-name')).toHaveTextContent(
        firstName,
      );
      expect(await within(restoreDialog).findByTestId('backup-restore-safety-note')).toBeInTheDocument();

      fireEvent.click(within(restoreDialog).getByTestId('backup-restore-confirm-btn'));
      await waitFor(() => {
        expect(screen.queryByTestId('backup-restore-dialog')).not.toBeInTheDocument();
      });

      // 2-step inline delete
      fireEvent.click(screen.getByTestId(`backup-delete-${firstName}`));
      expect(screen.getByTestId(`backup-delete-confirm-row-${firstName}`)).toBeInTheDocument();
      fireEvent.click(screen.getByTestId(`backup-delete-confirm-${firstName}`));
      await waitFor(() => {
        expect(screen.queryByTestId(`backup-delete-${firstName}`)).not.toBeInTheDocument();
      });
    });

    it('blocks restore of a foreign-vault archive until acknowledged', async () => {
      const onClose = vi.fn();
      render(
        <BackupRestoreDialog
          target={{ kind: 'file', filePath: '/tmp/foreign-vault-backup.zip' }}
          onClose={onClose}
        />,
      );

      const dialog = await screen.findByTestId('backup-restore-dialog');
      expect(
        await within(dialog).findByTestId('backup-restore-foreign-warning'),
      ).toBeInTheDocument();
      const confirmBtn = within(dialog).getByTestId('backup-restore-confirm-btn');
      expect(confirmBtn).toHaveAttribute('aria-disabled', 'true');

      fireEvent.click(within(dialog).getByTestId('backup-restore-foreign-ack'));
      expect(confirmBtn).not.toHaveAttribute('aria-disabled', 'true');
    });
  });
});
