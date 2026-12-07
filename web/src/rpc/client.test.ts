import { describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  createWasmTransport,
  NOCNY2_CSS_VARS,
  PAPIER2_CSS_VARS,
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

  it('handles vault, page, editor, tasks, calendar, search, tags, graph, sync, and tabs RPCs', async () => {
    const client = new BrulionClient(createMockTransport());

    const vault = await client.call('vault.status', {});
    expect(vault.open).toBe(true);
    expect(vault.pageCount).toBeGreaterThan(4);

    const created = await client.call('page.create', { title: 'Testowa notatka' });
    expect(created.title).toBe('Testowa notatka');

    const written = await client.call('page.write', {
      pageId: created.id,
      content: '- ## Nagłówek\n- [ ] Sprawdzić [[Architektura Tauri]] #rust',
    });
    expect(written.blocks).toHaveLength(2);

    const outline = await client.call('page.outline', { pageId: created.id });
    expect(outline.items[0]?.text).toBe('Nagłówek');

    const editor = await client.call('editor.command', {
      pageId: created.id,
      command: { type: 'appendBlock', text: 'Dodatkowy punkt' },
    });
    expect(editor.blocks).toHaveLength(3);

    const search = await client.call('search.query', { query: 'zalozenia' });
    expect(search.results.some((r) => r.pageId === 'page-nocny2')).toBe(true);

    const tags = await client.call('tags.list', {});
    expect(tags.tags.some((t) => t.name === 'rust')).toBe(true);

    const graph = await client.call('graph.data', {});
    expect(graph.nodes.length).toBeGreaterThan(0);
    expect(graph.edges.length).toBeGreaterThan(0);

    const cal = await client.call('calendar.range', { start: '2026-12-01', end: '2026-12-31' });
    expect(cal.items.length).toBeGreaterThan(0);

    const syncEvents: ShellEvent[] = [];
    client.on('sync.status', (ev) => syncEvents.push(ev));
    const sync = await client.call('sync.trigger', {});
    expect(sync.state).toBe('synced');
    expect(syncEvents).toHaveLength(1);

    const tabs = await client.call('tabs.open', {
      target: { destination: 'page', pageId: created.id },
      title: created.title,
    });
    expect(tabs.tabs.some((tab) => tab.target.pageId === created.id)).toBe(true);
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
});
