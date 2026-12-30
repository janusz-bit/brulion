import { describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  createWasmTransport,
  NOCNY2_CSS_VARS,
  normalizeRpcError,
  PAPIER2_CSS_VARS,
  RpcCallError,
  type ShellEvent,
  type WasmBridge,
} from './index';
import { applyThemeCssVars } from '@/styles/theme';

describe('BrulionClient & RPC transports', () => {
  it('bootstraps with Nocny 2 dark palette and applies --brulion-* CSS variables to :root', async () => {
    const client = new BrulionClient(createMockTransport());
    const boot = await client.call('app.bootstrap', {});

    expect(boot.language).toBe('pl');
    expect(boot.dark).toBe(true);
    expect(boot.newLook).toBe(true);
    expect(boot.themeCssVars['--brulion-bg']).toBe('#000000');
    expect(boot.themeCssVars['--brulion-bg-rail']).toBe('#08080a');
    expect(boot.themeCssVars['--brulion-bg-pane']).toBe('#0e0e11');
    expect(boot.themeCssVars['--brulion-accent']).toBe('#ff7a66');
    expect(boot.themeCssVars['--brulion-focus-ring']).toBe('#9fc3e6');

    applyThemeCssVars(boot.themeCssVars, {
      dark: boot.dark,
      outlineStyle: boot.outlineStyle,
      reduceMotion: boot.reduceMotion,
    });

    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(document.documentElement.style.getPropertyValue('--brulion-bg')).toBe('#000000');
    expect(document.documentElement.style.getPropertyValue('--brulion-accent')).toBe('#ff7a66');
    expect(document.documentElement.style.getPropertyValue('--brulion-danger')).toBe('#ff5d7a');
  });

  it('switches appearance to Papier 2 light theme and emits theme.changed', async () => {
    const client = new BrulionClient(createMockTransport());
    const events: ShellEvent[] = [];
    const unsub = client.on('theme.changed', (ev) => events.push(ev));

    const res = await client.call('theme.setAppearance', {
      dark: false,
      outlineStyle: 'lines',
      accent: 'blue',
    });

    expect(res.dark).toBe(false);
    expect(res.outlineStyle).toBe('lines');
    expect(res.cssVars['--brulion-bg']).toBe(PAPIER2_CSS_VARS['--brulion-bg']);
    expect(res.cssVars['--brulion-accent']).toBe('#2a5fc0');
    expect(events).toHaveLength(1);

    applyThemeCssVars(res.cssVars, { dark: res.dark, outlineStyle: res.outlineStyle });
    expect(document.documentElement.dataset.theme).toBe('light');
    expect(document.documentElement.dataset.outlineStyle).toBe('lines');
    expect(document.documentElement.style.getPropertyValue('--brulion-bg')).toBe('#fbfcfd');
    unsub();
  });

  it('forwards calls and events cleanly across the WASM transport adapter seam', async () => {
    const holder: { fn: ((json: string) => void) | null } = { fn: null };
    const bridge: WasmBridge = {
      rpc: vi.fn((method: string, paramsJson: string) => {
        expect(method).toBe('theme.getCssVariables');
        expect(JSON.parse(paramsJson)).toEqual({ dark: true });
        return JSON.stringify({
          cssVars: NOCNY2_CSS_VARS,
          dark: true,
          newLook: true,
          accent: 'coral',
          outlineStyle: 'dots',
          reduceMotion: false,
        });
      }),
      subscribe: vi.fn((cb) => {
        holder.fn = cb;
        return () => {
          holder.fn = null;
        };
      }),
    };

    const client = new BrulionClient(createWasmTransport(bridge));
    expect(client.transportKind).toBe('wasm');

    const res = await client.call('theme.getCssVariables', { dark: true });
    expect(res.cssVars['--brulion-bg']).toBe('#000000');

    const received: ShellEvent[] = [];
    const unsub = client.on('toast', (ev) => received.push(ev));
    holder.fn?.(JSON.stringify({ type: 'toast', id: 't1', message: 'From WASM' }));
    expect(received).toEqual([{ type: 'toast', id: 't1', message: 'From WASM' }]);
    unsub();
  });

  it('normalizes Tauri error objects, Error instances, JSON strings, and unknown objects without [object Object]', () => {
    const existing = new RpcCallError('Already normalized', 'custom_code');
    expect(normalizeRpcError(existing)).toBe(existing);

    const fromTauriObj = normalizeRpcError({
      code: 'vault_not_open',
      message: 'No vault is currently open',
    });
    expect(fromTauriObj).toBeInstanceOf(Error);
    expect(fromTauriObj).toBeInstanceOf(RpcCallError);
    expect(fromTauriObj.code).toBe('vault_not_open');
    expect(fromTauriObj.message).toBe('No vault is currently open');

    const fromError = normalizeRpcError(new Error('Disk full'));
    expect(fromError).toBeInstanceOf(RpcCallError);
    expect(fromError.message).toBe('Disk full');
    expect(fromError.code).toBeUndefined();

    const fromJsonString = normalizeRpcError(
      JSON.stringify({ code: 'vault_not_found', message: 'Vault folder not found: /missing' }),
    );
    expect(fromJsonString).toBeInstanceOf(RpcCallError);
    expect(fromJsonString.code).toBe('vault_not_found');
    expect(fromJsonString.message).toBe('Vault folder not found: /missing');

    const fromPlainString = normalizeRpcError('Permission denied');
    expect(fromPlainString.message).toBe('Permission denied');

    const fromUnknownObj = normalizeRpcError({ status: 500, detail: 'unexpected' });
    expect(fromUnknownObj.message).toBe('{"status":500,"detail":"unexpected"}');
    expect(fromUnknownObj.message).not.toContain('[object Object]');

    const circular: Record<string, unknown> = { reason: 'loop' };
    circular.self = circular;
    const fromCircular = normalizeRpcError(circular);
    expect(fromCircular.message).not.toContain('[object Object]');
    expect(fromCircular.message.length).toBeGreaterThan(0);

    const fromEmptyObj = normalizeRpcError({});
    expect(fromEmptyObj.message).not.toContain('[object Object]');
    expect(fromEmptyObj.message.length).toBeGreaterThan(0);
  });
});
