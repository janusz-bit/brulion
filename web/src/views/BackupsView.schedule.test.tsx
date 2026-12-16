import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BackupsListResult, BackupsSaveConfigParams } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BackupsView } from './BackupsView';

const pickVaultDirectory = vi.fn<() => Promise<string | null>>();

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: () => true,
    pickVaultDirectory: () => pickVaultDirectory(),
  };
});

interface Deferred {
  patch: BackupsSaveConfigParams;
  resolve: () => void;
}

const baseInfo = (over: Partial<BackupsListResult> = {}): BackupsListResult => ({
  backups: [],
  enabled: true,
  folder: '/kopie/stare',
  interval: 'daily',
  keep: 14,
  skipIfUnchanged: true,
  ...over,
});

describe('BackupsView schedule drafts are never clobbered by backupsInfo updates', () => {
  let pending: Deferred[];
  let saveBackupsConfig: ReturnType<typeof vi.fn>;

  const folderInput = () => screen.getByTestId('backups-folder-input') as HTMLInputElement;
  const keepInput = () => screen.getByTestId('backups-keep-input') as HTMLInputElement;

  const type = (input: HTMLInputElement, value: string) => {
    act(() => {
      fireEvent.change(input, { target: { value } });
    });
  };

  const advance = (ms: number) => {
    act(() => {
      vi.advanceTimersByTime(ms);
    });
  };

  const resolveSave = async (index: number) => {
    await act(async () => {
      pending[index]?.resolve();
      await Promise.resolve();
    });
  };

  /** An external update of `backupsInfo` (a background `loadBackups()` / `createBackup()`). */
  const externalUpdate = (over: Partial<BackupsListResult>) => {
    act(() => {
      useAppStore.setState({ backupsInfo: baseInfo(over) });
    });
  };

  beforeEach(() => {
    vi.useFakeTimers();
    pending = [];
    pickVaultDirectory.mockReset();
    saveBackupsConfig = vi.fn(
      (patch: BackupsSaveConfigParams) =>
        new Promise<BackupsListResult | null>((resolve) => {
          pending.push({
            patch,
            resolve: () => {
              const next = { ...(useAppStore.getState().backupsInfo ?? baseInfo()), ...patch };
              const list = next as BackupsListResult;
              useAppStore.setState({ backupsInfo: list });
              resolve(list);
            },
          });
        }),
    );
    useAppStore.setState({
      platform: 'linux',
      backupsInfo: baseInfo(),
      saveBackupsConfig: saveBackupsConfig as unknown as (
        p: BackupsSaveConfigParams,
      ) => Promise<BackupsListResult | null>,
      loadBackups: vi.fn(async () => {}),
      createBackup: vi.fn(async () => {}),
    });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('keeps typed text when a stale prefix save resolves, then saves the full Polish path', async () => {
    render(<BackupsView initialTab="backups" />);
    expect(folderInput().value).toBe('/kopie/stare');

    act(() => folderInput().focus());
    type(folderInput(), '/home/u');
    advance(400);
    expect(saveBackupsConfig).toHaveBeenCalledTimes(1);
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ folder: '/home/u' });

    type(folderInput(), '/home/user/Kopie — zażółć');
    await resolveSave(0);
    expect(useAppStore.getState().backupsInfo?.folder).toBe('/home/u');
    expect(folderInput().value).toBe('/home/user/Kopie — zażółć');

    advance(400);
    expect(saveBackupsConfig).toHaveBeenCalledTimes(2);
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ folder: '/home/user/Kopie — zażółć' });
    expect(folderInput().value).toBe('/home/user/Kopie — zażółć');
  });

  it('keeps typed text after blur while an older prefix save is still in flight', async () => {
    render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '/home/u');
    advance(400);
    type(folderInput(), '/home/user/Żółw');
    advance(400);
    act(() => folderInput().blur());
    expect(saveBackupsConfig).toHaveBeenCalledTimes(2);

    await resolveSave(0);
    expect(folderInput().value).toBe('/home/user/Żółw');
    await resolveSave(1);
    expect(folderInput().value).toBe('/home/user/Żółw');
  });

  it('does not overwrite an edited keep count while a background update arrives', () => {
    render(<BackupsView initialTab="backups" />);
    act(() => keepInput().focus());
    type(keepInput(), '42');

    externalUpdate({ keep: 14, backups: [] });
    expect(keepInput().value).toBe('42');

    act(() => {
      fireEvent.blur(keepInput());
    });
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ keep: 42 });
    expect(keepInput().value).toBe('42');
  });

  it('does not overwrite a dirty folder draft on a background update', () => {
    render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '/home/ąćęłńóśźż');
    externalUpdate({ folder: '/kopie/stare', keep: 20 });
    expect(folderInput().value).toBe('/home/ąćęłńóśźż');
    // The keep field is not being edited, so it follows the update.
    expect(keepInput().value).toBe('20');
  });

  it('flushes a pending folder save on unmount instead of dropping it', () => {
    const view = render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '/home/user/Zapas — żółw');
    advance(100);
    expect(saveBackupsConfig).not.toHaveBeenCalled();

    view.unmount();
    expect(saveBackupsConfig).toHaveBeenCalledTimes(1);
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ folder: '/home/user/Zapas — żółw' });

    advance(1000);
    expect(saveBackupsConfig).toHaveBeenCalledTimes(1);
  });

  it('flushes an uncommitted keep edit on unmount', () => {
    const view = render(<BackupsView initialTab="backups" />);
    act(() => keepInput().focus());
    type(keepInput(), '30');
    view.unmount();
    expect(saveBackupsConfig).toHaveBeenCalledWith({ keep: 30 });
  });

  it('does not save an invalid keep draft on unmount', () => {
    const view = render(<BackupsView initialTab="backups" />);
    act(() => keepInput().focus());
    type(keepInput(), '');
    view.unmount();
    expect(saveBackupsConfig).not.toHaveBeenCalled();
  });

  it('syncs both drafts from backupsInfo when nothing is being edited (vault switch)', () => {
    render(<BackupsView initialTab="backups" />);
    expect(keepInput().value).toBe('14');
    externalUpdate({ folder: '/inny/sejf — źdźbło', keep: 7 });
    expect(folderInput().value).toBe('/inny/sejf — źdźbło');
    expect(keepInput().value).toBe('7');
  });

  it('resyncs from backupsInfo once a folder edit is fully saved and the field is left', async () => {
    render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '/a');
    advance(400);
    act(() => folderInput().blur());
    await resolveSave(0);
    expect(folderInput().value).toBe('/a');
    externalUpdate({ folder: '/z/zewnątrz' });
    expect(folderInput().value).toBe('/z/zewnątrz');
  });

  it('picker choice updates the draft and cancels a pending typed save', async () => {
    pickVaultDirectory.mockResolvedValue('/wybrany/folder — ż');
    render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '/pisane');
    act(() => folderInput().blur());
    await act(async () => {
      fireEvent.click(screen.getByTestId('backups-folder-browse-btn'));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(folderInput().value).toBe('/wybrany/folder — ż');
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ folder: '/wybrany/folder — ż' });

    advance(1000);
    expect(saveBackupsConfig).toHaveBeenCalledTimes(1);
    await resolveSave(0);
    expect(folderInput().value).toBe('/wybrany/folder — ż');
  });

  it('reset button clears the folder and cancels a pending typed save', () => {
    render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '/pisane');
    act(() => {
      fireEvent.click(screen.getByTestId('backups-folder-reset-btn'));
    });
    expect(folderInput().value).toBe('');
    advance(1000);
    expect(saveBackupsConfig).toHaveBeenCalledTimes(1);
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ folder: '' });
  });

  it('whitespace folder and out-of-range keep do not crash or clobber', async () => {
    render(<BackupsView initialTab="backups" />);
    act(() => folderInput().focus());
    type(folderInput(), '   ');
    advance(400);
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ folder: '   ' });
    await resolveSave(0);
    expect(folderInput().value).toBe('   ');

    act(() => keepInput().focus());
    type(keepInput(), '500');
    externalUpdate({ folder: '   ', keep: 14 });
    expect(keepInput().value).toBe('500');
    act(() => {
      fireEvent.blur(keepInput());
    });
    expect(keepInput().value).toBe('100');
    expect(saveBackupsConfig).toHaveBeenLastCalledWith({ keep: 100 });
  });
});
