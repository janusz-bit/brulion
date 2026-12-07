import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { buildSuggestedVaultPath } from './VaultSwitcherModal';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Responsive AppShell', () => {
  it('renders desktop shell chrome, keeps rail narrow on focus, toggles inspector (Ctrl+\\) and focus mode (F8)', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    expect(screen.getByTestId('page-tree')).toBeInTheDocument();
    expect(screen.getByTestId('tab-strip')).toBeInTheDocument();
    expect(screen.getByTestId('inspector')).toBeInTheDocument();
    expect(screen.getByTestId('status-bar')).toBeInTheDocument();

    // Rail expands on pointer hover, NOT on keyboard focus
    const tasksNavBtn = screen.getByRole('button', { name: 'Zadania' });
    fireEvent.focus(tasksNavBtn);
    expect(rail).toHaveAttribute('data-expanded', 'false');
    expect(screen.getByRole('tooltip')).toHaveTextContent('Zadania');

    fireEvent.pointerEnter(rail);
    expect(rail).toHaveAttribute('data-expanded', 'true');
    fireEvent.pointerLeave(rail);
    expect(rail).toHaveAttribute('data-expanded', 'false');

    // Toggle inspector via Ctrl+\
    fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    expect(screen.queryByTestId('inspector')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    expect(screen.getByTestId('inspector')).toBeInTheDocument();

    // Switch destination to Tasks via rail
    fireEvent.click(tasksNavBtn);
    await screen.findByTestId('tasks-view');

    // Focus mode via F8 hides chrome and exits with Escape
    fireEvent.keyDown(window, { key: 'F8' });
    expect(screen.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'true');
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'false');
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();
  });

  it('switches tabs cleanly and hides page tree in Settings (two-column Settings rule)', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    // Second seeded tab is "Nocny 2 — założenia"
    const tabStrip = screen.getByTestId('tab-strip');
    fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
    await screen.findByTestId('page-view');

    // Navigating to Settings hides the desktop Page Tree so there are not two side columns
    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    await screen.findByTestId('settings-view');
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
  });

  it('renders phone layout (<600px) with App Bar, floating 4-destination Pill, Left Drawer, and Right Inspector Drawer', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    expect(screen.getByTestId('mobile-appbar')).toBeInTheDocument();
    const pill = screen.getByTestId('mobile-pill');
    expect(pill).toBeInTheDocument();
    expect(pill.querySelectorAll('button')).toHaveLength(4);
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    // Open single-column Left Drawer and navigate to Calendar
    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    expect(screen.getByTestId('mobile-drawer')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Kalendarz' }));

    await screen.findByTestId('calendar-view');
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-drawer')).not.toBeInTheDocument();
    });

    // Open Right Inspector Drawer
    const inspectorTriggers = screen.getAllByRole('button', { name: 'Otwórz inspektor' });
    fireEvent.click(inspectorTriggers[0]!);
    expect(screen.getByTestId('mobile-inspector')).toBeInTheDocument();
  });

  it('shows a readable error message (never [object Object]) with a Retry button that re-runs bootstrap', async () => {
    setViewportWidth(1280);
    const baseTransport = createMockTransport();
    let bootstrapAttempts = 0;

    const flakyTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'app.bootstrap') {
          bootstrapAttempts += 1;
          if (bootstrapAttempts === 1) {
            throw {
              code: 'vault_not_open',
              message: 'No vault is currently open',
            };
          }
        }
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(flakyTransport);
    render(<App client={client} />);

    const errorScreen = await screen.findByTestId('app-shell-error');
    expect(errorScreen).toHaveTextContent('No vault is currently open');
    expect(errorScreen).not.toHaveTextContent('[object Object]');

    const retryBtn = screen.getByTestId('app-shell-retry-btn');
    fireEvent.click(retryBtn);

    await screen.findByTestId('journal-view');
    expect(bootstrapAttempts).toBe(2);
    expect(screen.queryByTestId('app-shell-error')).not.toBeInTheDocument();
  });

  it('derives VaultSwitcherModal suggested paths from active vault parent dir and shows error toasts on failure', async () => {
    expect(buildSuggestedVaultPath('/storage/emulated/0/Brulion', 'projekty')).toBe(
      '/storage/emulated/0/projekty',
    );
    expect(
      buildSuggestedVaultPath('/data/user/0/io.github.januszbit.brulion/files/vault', 'notes'),
    ).toBe('/data/user/0/io.github.januszbit.brulion/files/notes');
    expect(buildSuggestedVaultPath('C:\\Users\\jan\\Brulion', 'work')).toBe('C:/Users/jan/work');
    expect(buildSuggestedVaultPath('~/Brulion', 'projekty-2027')).toBe('~/Brulion/projekty-2027');

    setViewportWidth(1280);
    const baseTransport = createMockTransport();
    const failingVaultTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'app.bootstrap') {
          const boot = await baseTransport.call('app.bootstrap', {});
          return {
            ...boot,
            vaultPath: '/storage/emulated/0/Brulion',
          } as RpcResult<M>;
        }
        if (method === 'vault.create') {
          throw {
            code: 'io_error',
            message: 'Permission denied creating vault folder',
          };
        }
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(failingVaultTransport);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const modal = await screen.findByTestId('vault-switcher-modal');
    const nameInput = within(modal).getByLabelText('Nazwa brulionu');
    const pathInput = within(modal).getByLabelText('Ścieżka folderu');

    fireEvent.change(nameInput, { target: { value: 'Notatki Android' } });
    expect(pathInput).toHaveValue('/storage/emulated/0/notatki-android');

    fireEvent.submit(within(modal).getByTestId('vault-create-form'));

    await waitFor(() => {
      expect(screen.getByText('Permission denied creating vault folder')).toBeInTheDocument();
    });
    expect(screen.queryByText('[object Object]')).not.toBeInTheDocument();
  });
});
