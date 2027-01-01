import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, render } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, type IpcUiReplyPayload, type RpcTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  bridgeTimings,
  executeIpcUiRequest,
  IPC_UI_CONTROL_METHODS,
  IPC_UI_INTERNAL_METHODS,
  type UiItem,
} from './ipcDomBridge';
import { ViewErrorBoundary } from './ErrorBoundary';
import { stopFocusTracking } from './focusReturnTracker';
import { inputTimings, parseKeySequence, strokesForText } from './ipcDomInput';
import { startIpcToastLog } from './ipcToastLog';
import { installJsErrorLog, type JsErrorSnapshot } from './jsErrorLog';
import { clearInjectedRenderFaults } from './renderFaults';

let nextReqId = 1;

/** One request of the shell, as `brulion://ipc-ui-request` carries it. */
async function ask(method: string, params: Record<string, unknown> = {}, reqId = nextReqId++) {
  let reply: IpcUiReplyPayload | undefined;
  await act(async () => {
    reply = await executeIpcUiRequest({ reqId, method, params });
  });
  return reply!;
}

/** The result of a request that must succeed. */
async function ok<T = Record<string, unknown>>(method: string, params: Record<string, unknown> = {}) {
  const reply = await ask(method, params);
  expect(reply.errorMessage ?? '').toBe('');
  expect(reply.ok).toBe(true);
  return reply.result as T;
}

function mount(html: string): HTMLElement {
  const host = document.createElement('div');
  host.innerHTML = html;
  document.body.append(host);
  return host;
}

function byId<T extends HTMLElement = HTMLElement>(id: string): T {
  return document.querySelector<T>(`[data-testid="${id}"]`)!;
}

/** The names of the events an element hears, in order. */
function record(el: Element, types: string[]): string[] {
  const heard: string[] = [];
  for (const type of types) {
    el.addEventListener(type, (event) => {
      heard.push(event.type);
    });
  }
  return heard;
}

const POINTER_EVENTS = [
  'pointerdown',
  'mousedown',
  'pointerup',
  'mouseup',
  'click',
  'dblclick',
  'contextmenu',
  'auxclick',
];

beforeEach(() => {
  Object.assign(bridgeTimings, {
    settleQuiet: 4,
    settleMax: 60,
    idleQuiet: 30,
    reach: 1,
    poll: 5,
    betweenKeys: 1,
  });
  Object.assign(inputTimings, { press: 1, betweenClicks: 1, dragStep: 1, dragSteps: 3 });
});

afterEach(() => {
  stopFocusTracking();
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

describe('the contract with the shell (src-tauri/src/ipc_server/mod.rs)', () => {
  it('answers every control method under the name the shell sends', async () => {
    expect(IPC_UI_CONTROL_METHODS.length).toBeGreaterThan(0);
    for (const method of [...IPC_UI_CONTROL_METHODS, ...IPC_UI_INTERNAL_METHODS]) {
      const reply = await ask(method, method === 'waitFor' ? { ms: 0, text: 'nic' } : {});
      // Whatever it says to empty parameters, it knows the method.
      expect(['unknown_method', 'unsupported_method'], method).not.toContain(reply.errorCode);
    }
    // What the bridge once expected instead: the shell never sent these.
    expect((await ask('ui.find', { text: 'x' })).errorCode).toBe('unknown_method');
    expect((await ask('app.ui.click', { text: 'x' })).errorCode).toBe('unknown_method');
  });

  it('knows the same methods as the Rust side', () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const rust = readFileSync(resolve(here, '../../../src-tauri/src/ipc_server/mod.rs'), 'utf8');
    const list = (name: string) => {
      const body = rust.match(new RegExp(`pub const ${name}: &\\[&str\\] = &\\[([^\\]]*)\\]`))?.[1];
      expect(body, name).toBeTruthy();
      return [...(body ?? '').matchAll(/"([A-Za-z]+)"/g)].map((m) => m[1]);
    };
    expect(list('UI_CONTROL_METHODS')).toEqual([...IPC_UI_CONTROL_METHODS]);
    const constant = (name: string) => rust.match(new RegExp(`const ${name}: &str = "([A-Za-z]+)"`))?.[1];
    expect(
      ['UI_STATE_METHOD', 'UI_SETTLE_METHOD', 'UI_CANCEL_METHOD', 'UI_DOCS_METHOD'].map(constant),
    ).toEqual([...IPC_UI_INTERNAL_METHODS]);
  });
});

describe('find', () => {
  it('finds items by text, whatever the letter case, and by all of it with exact', async () => {
    mount(`
      <h2>Zadania na dziś</h2>
      <button data-testid="save">Zapisz żółć</button>
      <p>Gęślą jaźń — zażółć <b>ZADANIA</b> jutro</p>
    `);
    const found = await ok<{ items: UiItem[]; total: number }>('find', { text: 'zadania' });
    expect(found.total).toBe(2);
    expect(found.items.map((i) => i.text)).toEqual(['Zadania na dziś', 'ZADANIA']);
    expect(found.items[0]!.type).toBe('heading');
    expect(found.items[0]!.handle).toMatch(/^h\d+$/);

    const exact = await ok<{ items: UiItem[] }>('find', { text: 'ZADANIA', exact: true });
    expect(exact.items.map((i) => i.tag)).toEqual(['b']);
    expect((await ok<{ total: number }>('find', { text: 'zadania', exact: true })).total).toBe(0);
  });

  it('gives a control for the caption inside it, once', async () => {
    mount(`<ul><li><button data-testid="tasks"><span class="icon"></span><span>Zadania</span></button></li></ul>`);
    const found = await ok<{ items: UiItem[] }>('find', { text: 'Zadania' });
    expect(found.items).toHaveLength(1);
    expect(found.items[0]).toMatchObject({ type: 'button', objectName: 'tasks', text: 'Zadania' });
  });

  it('finds by objectName (data-testid or id), type (role, tag, input type) and within', async () => {
    mount(`
      <div role="dialog" aria-label="Paleta" data-testid="palette">
        <input type="search" placeholder="Szukaj…" />
        <div role="option" id="opt-1">Kalendarz</div>
      </div>
      <a href="#x">Kalendarz</a>
      <input type="checkbox" aria-label="Zrobione" />
    `);
    const byName = await ok<{ items: UiItem[] }>('find', { objectName: 'palette' });
    expect(byName.items[0]).toMatchObject({ type: 'dialog', text: 'Paleta' });
    expect((await ok<{ items: UiItem[] }>('find', { objectName: 'opt-1' })).items[0]!.type).toBe('option');
    expect((await ok<{ total: number }>('find', { type: 'searchbox' })).total).toBe(1);
    expect((await ok<{ total: number }>('find', { type: 'INPUT' })).total).toBe(2);
    expect((await ok<{ total: number }>('find', { type: 'checkbox' })).total).toBe(1);
    expect((await ok<{ total: number }>('find', { type: 'link', text: 'kalendarz' })).total).toBe(1);

    const inside = await ok<{ items: UiItem[]; total: number }>('find', {
      text: 'Kalendarz',
      within: byName.items[0]!.handle,
    });
    expect(inside.items.map((i) => i.type)).toEqual(['option']);
    expect((await ask('find', { text: 'x', within: 'h99999' })).errorCode).toBe('not_found');
    expect((await ask('find', {})).errorCode).toBe('bad_params');
  });

  it('leaves out what is hidden unless asked, and cuts at the limit', async () => {
    mount(`
      <button>Widoczny</button>
      <div style="display: none"><button>Widoczny ukryty</button></div>
      <button style="visibility: hidden">Widoczny niewidzialny</button>
      <button hidden>Widoczny schowany</button>
    `);
    expect((await ok<{ total: number }>('find', { text: 'Widoczny' })).total).toBe(1);
    const all = await ok<{ items: UiItem[]; total: number }>('find', {
      text: 'Widoczny',
      visibleOnly: false,
      limit: 2,
    });
    expect(all.total).toBe(4);
    expect(all.items).toHaveLength(2);
    expect(all.items.map((i) => i.visible)).toEqual([true, false]);
  });

  it("never gives or matches a password field's text", async () => {
    mount(`
      <input type="password" data-testid="pin" value="tajne-hasło" />
      <div data-secret><span data-testid="key">klucz-odzyskiwania</span></div>
    `);
    expect((await ok<{ total: number }>('find', { text: 'tajne' })).total).toBe(0);
    expect((await ok<{ total: number }>('find', { text: 'klucz' })).total).toBe(0);
    const pin = (await ok<{ items: UiItem[] }>('find', { objectName: 'pin' })).items[0]!;
    expect(pin).toMatchObject({ secret: true, text: '' });
    const key = (await ok<{ items: UiItem[] }>('find', { objectName: 'key' })).items[0]!;
    expect(key).toMatchObject({ secret: true, text: '' });
    const tree = JSON.stringify(await ok('inspect', { properties: true, depth: 8 }));
    expect(tree).not.toContain('tajne');
    expect(tree).not.toContain('klucz-odzyskiwania');
  });
});

describe('handles', () => {
  it('stay the same while the item lives and go stale when it is gone', async () => {
    const host = mount(`<button data-testid="b">Dalej</button>`);
    const first = (await ok<{ items: UiItem[] }>('find', { text: 'Dalej' })).items[0]!.handle;
    const again = (await ok<{ items: UiItem[] }>('find', { objectName: 'b' })).items[0]!.handle;
    expect(again).toBe(first);
    host.remove();
    const gone = await ask('click', { handle: first });
    expect(gone).toMatchObject({ ok: false, errorCode: 'stale_handle' });
    expect((await ask('click', { handle: 'h424242' })).errorCode).toBe('not_found');
  });
});

describe('click', () => {
  it('plays a whole click on the item and reports where', async () => {
    mount(`<button data-testid="go">Dalej</button>`);
    const heard = record(byId('go'), POINTER_EVENTS);
    const result = await ok<{ device: string; item: UiItem; pressGrabbedBy: UiItem }>('click', {
      text: 'Dalej',
    });
    expect(heard).toEqual(['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']);
    expect(result.device).toBe('mouse');
    expect(result.item.objectName).toBe('go');
    expect(result.pressGrabbedBy.objectName).toBe('go');
    expect(document.activeElement).toBe(byId('go'));
  });

  it('reaches React handlers, with the button and modifiers asked for', async () => {
    const seen: string[] = [];
    function Probe() {
      const [count, setCount] = useState(0);
      return (
        <button
          data-testid="counter"
          onClick={(e) => {
            seen.push(`click ctrl=${e.ctrlKey} shift=${e.shiftKey} detail=${e.detail}`);
            setCount((c) => c + 1);
          }}
          onContextMenu={() => seen.push('menu')}
          onDoubleClick={() => seen.push('double')}
        >
          Kliknięto {count}
        </button>
      );
    }
    render(<Probe />);
    await ok('click', { objectName: 'counter', modifiers: 'ctrl+shift' });
    expect(byId('counter').textContent).toBe('Kliknięto 1');
    await ok('click', { objectName: 'counter', button: 'right' });
    await ok('doubleClick', { objectName: 'counter' });
    expect(seen).toEqual([
      'click ctrl=true shift=true detail=1',
      'menu',
      'click ctrl=false shift=false detail=1',
      'click ctrl=false shift=false detail=2',
      'double',
    ]);
    expect(byId('counter').textContent).toBe('Kliknięto 3');
  });

  it('does not click a disabled control, and moves the focus as a press does', async () => {
    mount(`
      <input data-testid="field" />
      <button data-testid="off" disabled>Wyłączony</button>
      <p data-testid="text">Zwykły tekst</p>
    `);
    const heard = record(byId('off'), POINTER_EVENTS);
    const result = await ok<{ item: UiItem }>('click', { objectName: 'off' });
    expect(heard).toEqual([]);
    expect(result.item.enabled).toBe(false);

    await ok('click', { objectName: 'field' });
    expect(document.activeElement).toBe(byId('field'));
    await ok('click', { objectName: 'text' });
    expect(document.activeElement).toBe(document.body);
  });

  it('holds a long press, and a finger opens the context menu without a click', async () => {
    vi.useFakeTimers();
    try {
      mount(`<div role="button" tabindex="0" data-testid="row">Wiersz</div>`);
      const heard = record(byId('row'), [...POINTER_EVENTS, 'touchstart', 'touchend']);
      const started = performance.now();
      await act(async () => {
        const pending = executeIpcUiRequest({
          reqId: nextReqId++,
          method: 'longPress',
          params: { objectName: 'row', ms: 120 },
        });
        await vi.runAllTimersAsync();
        const reply = await pending;
        expect(reply.ok).toBe(true);
      });
      expect(performance.now() - started).toBeGreaterThanOrEqual(110);
      expect(heard).toEqual(['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']);

      heard.length = 0;
      let touch!: { device: string };
      await act(async () => {
        const pending = executeIpcUiRequest({
          reqId: nextReqId++,
          method: 'longPress',
          params: { objectName: 'row', ms: 100, device: 'touch' },
        });
        await vi.runAllTimersAsync();
        const reply = await pending;
        expect(reply.ok).toBe(true);
        touch = reply.result as { device: string };
      });
      expect(touch.device).toBe('touch');
      expect(heard.filter((t) => t.startsWith('pointer') || t === 'contextmenu' || t === 'click')).toEqual([
        'pointerdown',
        'contextmenu',
        'pointerup',
      ]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('says why a target cannot be clicked', async () => {
    mount(`<button style="display: none" data-testid="hidden">Schowany</button>`);
    const missing = await ask('click', { text: 'Nie ma takiego' });
    expect(missing).toMatchObject({
      ok: false,
      errorCode: 'not_found',
      errorDetails: { selector: { text: 'Nie ma takiego' } },
    });
    expect((await ask('click', { text: 'Schowany' })).errorCode).toBe('not_found');
    expect((await ask('click', {})).errorCode).toBe('bad_params');
    expect((await ask('click', { x: -5, y: 10 })).errorCode).toBe('bad_params');
    const hidden = (await ok<{ items: UiItem[] }>('find', { objectName: 'hidden', visibleOnly: false }))
      .items[0]!;
    const byHandle = await ask('click', { handle: hidden.handle });
    expect(byHandle).toMatchObject({ errorCode: 'not_found', errorMessage: 'The item is not shown' });
  });
});

describe('a laid-out window', () => {
  /** Gives the test's DOM a window of 800×600 and each listed element a rectangle. */
  function layOut(rects: Map<Element, DOMRect>, top: (x: number, y: number) => Element | null) {
    vi.spyOn(document.documentElement, 'clientWidth', 'get').mockReturnValue(800);
    vi.spyOn(document.documentElement, 'clientHeight', 'get').mockReturnValue(600);
    vi.stubGlobal('innerWidth', 800);
    vi.stubGlobal('innerHeight', 600);
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      return rects.get(this) ?? new DOMRect(0, 0, 800, 600);
    });
    (document as unknown as { elementFromPoint: unknown }).elementFromPoint = top;
  }

  afterEach(() => {
    vi.unstubAllGlobals();
    delete (document as unknown as { elementFromPoint?: unknown }).elementFromPoint;
  });

  it('clicks the middle of the item, on whatever is drawn there', async () => {
    mount(`<button data-testid="under">Pod spodem</button><div data-testid="veil" role="dialog"></div>`);
    const under = byId('under');
    const veil = byId('veil');
    layOut(new Map([[under, new DOMRect(100, 200, 80, 40)]]), () => veil);
    const heardUnder = record(under, POINTER_EVENTS);
    const heardVeil = record(veil, POINTER_EVENTS);

    const found = (await ok<{ items: UiItem[] }>('find', { objectName: 'under' })).items[0]!;
    expect(found).toMatchObject({ onScreen: true, obscured: true, geometry: { x: 100, y: 200 } });

    const result = await ok<{ x: number; y: number; pressGrabbedBy: UiItem }>('click', {
      objectName: 'under',
    });
    expect([result.x, result.y]).toEqual([140, 220]);
    expect(result.pressGrabbedBy.objectName).toBe('veil');
    expect(heardUnder).toEqual([]);
    expect(heardVeil).toContain('click');
  });

  it('scrolls an item into view first and touches nothing when that cannot bring it in', async () => {
    mount(`<button data-testid="far">Daleko</button><button data-testid="lost">Poza oknem</button>`);
    const far = byId('far');
    const lost = byId('lost');
    const rects = new Map<Element, DOMRect>([
      [far, new DOMRect(10, 5000, 100, 30)],
      [lost, new DOMRect(10, 9000, 100, 30)],
    ]);
    layOut(rects, (x, y) => (y < 600 && x < 800 ? far : null));
    far.scrollIntoView = () => rects.set(far, new DOMRect(10, 285, 100, 30));
    lost.scrollIntoView = () => undefined;
    const heardLost = record(lost, POINTER_EVENTS);

    const reached = await ok<{ y: number }>('click', { objectName: 'far' });
    expect(reached.y).toBe(300);

    const refused = await ask('click', { objectName: 'lost' });
    expect(refused).toMatchObject({ ok: false, errorCode: 'off_screen' });
    expect(refused.errorDetails).toMatchObject({ window: { width: 800, height: 600 } });
    expect(heardLost).toEqual([]);
    expect((await ask('click', { x: 900, y: 10 })).errorCode).toBe('bad_params');
  });

  it('scrolls again to an item the page moved away after the first scroll', async () => {
    mount(`<button data-testid="moved">Zatwierdź żółwia</button>`);
    const moved = byId('moved');
    const at = (y: number) => new DOMRect(10, y, 100, 30);
    const rects = new Map<Element, DOMRect>([[moved, at(1020)]]);
    layOut(rects, () => moved);
    // The rows above it are filled right after the first scroll.
    moved.scrollIntoView = vi
      .fn(() => void rects.set(moved, at(285)))
      .mockImplementationOnce(() => void rects.set(moved, at(780)));

    expect((await ok<{ y: number }>('click', { objectName: 'moved' })).y).toBe(300);
    expect(moved.scrollIntoView).toHaveBeenCalledTimes(2);
  });

  it('scrolls an item out from under a fixed bar (the phone’s pill) before it touches it', async () => {
    mount(`<button data-testid="low">Nisko żółć</button><div data-testid="pill"></div>`);
    const low = byId('low');
    const pill = byId('pill');
    const rects = new Map<Element, DOMRect>([[low, new DOMRect(10, 560, 100, 30)]]);
    layOut(rects, (_x, y) => (y >= 540 ? pill : low));
    low.scrollIntoView = vi.fn(() => {
      rects.set(low, new DOMRect(10, 285, 100, 30));
    });

    const reached = await ok<{ y: number }>('click', { objectName: 'low' });
    expect(low.scrollIntoView).toHaveBeenCalledTimes(1);
    expect(reached.y).toBe(300);
  });

  it('scrolls an item out from under a scrolling ancestor’s classic scrollbar track before clicking', async () => {
    mount(
      `<main data-testid="pane" style="overflow: auto"><button data-testid="gear">Ustawienia żółwia</button></main>`,
    );
    const pane = byId('pane');
    const gear = byId('gear');
    const rects = new Map<Element, DOMRect>([
      [pane, new DOMRect(0, 0, 412, 600)],
      [gear, new DOMRect(200, 576, 32, 32)],
    ]);
    vi.spyOn(pane, 'clientWidth', 'get').mockReturnValue(395);
    vi.spyOn(pane, 'clientHeight', 'get').mockReturnValue(583);
    vi.spyOn(pane, 'scrollWidth', 'get').mockReturnValue(520);
    vi.spyOn(pane, 'scrollHeight', 'get').mockReturnValue(900);
    layOut(rects, (_x, y) => (y >= 583 ? pane : gear));
    gear.scrollIntoView = vi.fn(() => {
      rects.set(gear, new DOMRect(200, 284, 32, 32));
    });
    const heardGear = record(gear, POINTER_EVENTS);

    const reached = await ok<{ y: number; pressGrabbedBy: UiItem }>('click', { objectName: 'gear' });
    expect(gear.scrollIntoView).toHaveBeenCalledTimes(1);
    expect(reached.y).toBe(300);
    expect(reached.pressGrabbedBy.objectName).toBe('gear');
    expect(heardGear).toContain('click');
  });

  it('scrolls an item out from under a scrolling ancestor’s overlay scrollbar track before clicking', async () => {
    mount(
      `<main data-testid="pane" style="overflow: auto"><button data-testid="gear">Ustawienia żółwia</button></main>`,
    );
    const pane = byId('pane');
    const gear = byId('gear');
    const rects = new Map<Element, DOMRect>([
      [pane, new DOMRect(0, 0, 412, 600)],
      [gear, new DOMRect(200, 576, 32, 32)],
    ]);
    vi.spyOn(pane, 'clientWidth', 'get').mockReturnValue(412);
    vi.spyOn(pane, 'clientHeight', 'get').mockReturnValue(600);
    vi.spyOn(pane, 'scrollWidth', 'get').mockReturnValue(520);
    vi.spyOn(pane, 'scrollHeight', 'get').mockReturnValue(900);
    layOut(rects, (_x, y) => (y >= 582 ? pane : gear));
    gear.scrollIntoView = vi.fn(() => {
      rects.set(gear, new DOMRect(200, 284, 32, 32));
    });
    const heardGear = record(gear, POINTER_EVENTS);

    const reached = await ok<{ y: number; pressGrabbedBy: UiItem }>('click', { objectName: 'gear' });
    expect(gear.scrollIntoView).toHaveBeenCalledTimes(1);
    expect(reached.y).toBe(300);
    expect(reached.pressGrabbedBy.objectName).toBe('gear');
    expect(heardGear).toContain('click');
  });
});

describe('paste', () => {
  /** jsdom has neither: the engines the app runs in have both. */
  class FakeDataTransfer {
    private readonly data = new Map<string, string>();
    readonly files: File[] = [];
    readonly items: DataTransferItem[] = [];
    setData(type: string, value: string) {
      this.data.set(type, value);
    }
    getData(type: string) {
      return this.data.get(type) ?? '';
    }
    get types() {
      return [...this.data.keys()];
    }
  }
  class FakeClipboardEvent extends Event {
    readonly clipboardData: FakeDataTransfer | null;
    constructor(type: string, init: EventInit & { clipboardData?: FakeDataTransfer }) {
      super(type, init);
      this.clipboardData = init.clipboardData ?? null;
    }
  }

  beforeEach(() => {
    vi.stubGlobal('DataTransfer', FakeDataTransfer);
    vi.stubGlobal('ClipboardEvent', FakeClipboardEvent);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('hands the page a paste event with the HTML and text; a page that takes it inserts itself', async () => {
    mount(`<textarea data-testid="note">ab</textarea>`);
    const note = byId<HTMLTextAreaElement>('note');
    const seen: Array<{ html: string; text: string }> = [];
    note.addEventListener('paste', (event) => {
      const data = (event as ClipboardEvent).clipboardData!;
      seen.push({ html: data.getData('text/html'), text: data.getData('text/plain') });
      event.preventDefault();
    });
    note.focus();
    note.setSelectionRange(1, 1);
    const pasted = await ok<{ prevented: boolean; inserted: boolean }>('paste', {
      html: '<b>Zażółć</b>',
      text: 'Zażółć',
    });
    expect(pasted).toMatchObject({ prevented: true, inserted: false });
    expect(seen).toEqual([{ html: '<b>Zażółć</b>', text: 'Zażółć' }]);
    expect(note.value).toBe('ab');
  });

  it('pastes the text where the page leaves the paste to the browser; plain carries no HTML', async () => {
    mount(`<textarea data-testid="note">ab</textarea>`);
    const note = byId<HTMLTextAreaElement>('note');
    const types: string[][] = [];
    note.addEventListener('paste', (event) => {
      types.push([...((event as ClipboardEvent).clipboardData?.types ?? [])]);
    });
    note.focus();
    note.setSelectionRange(1, 1);
    const pasted = await ok<{ prevented: boolean; inserted: boolean }>('paste', {
      html: '<b>gęś</b>',
      text: 'gęś',
      plain: true,
    });
    expect(pasted).toMatchObject({ prevented: false, inserted: true });
    expect(types).toEqual([['text/plain']]);
    expect(note.value).toBe('agęśb');
  });

  it('refuses a paste of nothing, and a plain paste without text', async () => {
    const empty = await ask('paste', {});
    expect(empty.ok).toBe(false);
    expect(empty.errorCode).toBe('bad_params');
    const plain = await ask('paste', { html: '<b>ą</b>', plain: true });
    expect(plain.ok).toBe(false);
    expect(plain.errorCode).toBe('bad_params');
  });
});

describe('type', () => {
  it('types into a React field so that the app sees every character', async () => {
    const changes: string[] = [];
    function Field() {
      const [value, setValue] = useState('');
      return (
        <input
          data-testid="name"
          value={value}
          onChange={(e) => {
            changes.push(e.target.value);
            setValue(e.target.value);
          }}
        />
      );
    }
    render(<Field />);
    await ok('click', { objectName: 'name' });
    const typed = await ok<{ keys: number; focusedItem: UiItem }>('type', { text: 'Zażółć 🙂' });
    expect(typed.keys).toBe(8);
    expect(byId<HTMLInputElement>('name').value).toBe('Zażółć 🙂');
    expect(changes).toHaveLength(8);
    expect(changes.at(-1)).toBe('Zażółć 🙂');
    expect(typed.focusedItem).toMatchObject({ objectName: 'name', text: 'Zażółć 🙂', focus: true });
  });

  it('types at the caret, a line break as Enter, and leaves a key the page took alone', async () => {
    mount(`<textarea data-testid="note">ab</textarea><input data-testid="digits" />`);
    const note = byId<HTMLTextAreaElement>('note');
    note.focus();
    note.setSelectionRange(1, 1);
    const keys = record(note, ['keydown', 'beforeinput', 'input', 'keyup']);
    await ok('type', { text: 'X\nY' });
    expect(note.value).toBe('aX\nYb');
    expect(note.selectionStart).toBe(4);
    expect(keys.slice(0, 4)).toEqual(['keydown', 'beforeinput', 'input', 'keyup']);

    const digits = byId<HTMLInputElement>('digits');
    digits.addEventListener('keydown', (e) => {
      if (!/^\d$/.test(e.key)) {
        e.preventDefault();
      }
    });
    digits.focus();
    await ok('type', { text: 'a1b2ż3' });
    expect(digits.value).toBe('123');
  });

  it("types a password without giving it back, and refuses what is no text", async () => {
    mount(`<input type="password" data-testid="pin" />`);
    byId('pin').focus();
    const typed = await ok<{ focusedItem: UiItem }>('type', { text: 'hasło123' });
    expect(byId<HTMLInputElement>('pin').value).toBe('hasło123');
    expect(typed.focusedItem).toMatchObject({ secret: true, text: '' });
    expect((await ask('type', { text: '' })).errorCode).toBe('bad_params');
    expect((await ask('type', { text: 'x'.repeat(20_001) })).errorCode).toBe('bad_params');
  });

  it("uses the browser's own editing where there is one", async () => {
    mount(`<textarea data-testid="note"></textarea>`);
    const note = byId<HTMLTextAreaElement>('note');
    note.focus();
    const exec = vi.fn((command: string, _ui?: boolean, value?: string) => {
      if (command !== 'insertText') {
        return false;
      }
      note.value += value ?? '';
      return true;
    });
    (document as unknown as { execCommand: unknown }).execCommand = exec;
    try {
      await ok('type', { text: 'ąę' });
    } finally {
      delete (document as unknown as { execCommand?: unknown }).execCommand;
    }
    expect(exec.mock.calls.map((c) => [c[0], c[2]])).toEqual([
      ['insertText', 'ą'],
      ['insertText', 'ę'],
    ]);
    expect(note.value).toBe('ąę');
  });

  // The block editor's own way with brackets (`BlockItem.tsx`): the key is taken, React is given
  // the text with the pair closed, and the next frame puts the caret between the two.
  function PairingEditor() {
    const [draft, setDraft] = useState('');
    const field = useRef<HTMLTextAreaElement>(null);
    const pairs: Record<string, string> = { '(': ')', '[': ']', '"': '"', '`': '`' };
    return (
      <textarea
        data-testid="block"
        ref={field}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(event) => {
          const start = event.currentTarget.selectionStart;
          const end = event.currentTarget.selectionEnd;
          // The closing character that already stands at the caret is stepped over.
          if (Object.values(pairs).includes(event.key) && start === end && draft[start] === event.key) {
            event.preventDefault();
            event.currentTarget.setSelectionRange(start + 1, start + 1);
            return;
          }
          const quoteAfterWord = event.key === '"' && /[\p{L}\p{N}]/u.test(draft[start - 1] ?? '');
          if (event.key in pairs && !quoteAfterWord && !/[A-Za-z0-9]/.test(draft[end] ?? '')) {
            event.preventDefault();
            const inner = draft.slice(start, end);
            setDraft(`${draft.slice(0, start)}${event.key}${inner}${pairs[event.key]}${draft.slice(end)}`);
            requestAnimationFrame(() => {
              field.current?.setSelectionRange(start + 1, start + 1 + inner.length);
            });
          }
        }}
      />
    );
  }

  /** A request while React commits in its own time, as in the app (no `act` around it). */
  async function askLive(method: string, params: Record<string, unknown>) {
    const scope = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
    const before = scope.IS_REACT_ACT_ENVIRONMENT;
    scope.IS_REACT_ACT_ENVIRONMENT = false;
    try {
      const reply = await executeIpcUiRequest({ reqId: nextReqId++, method, params });
      expect(reply.errorMessage ?? '').toBe('');
      return reply.result as { keys: number; focusedItem: UiItem };
    } finally {
      scope.IS_REACT_ACT_ENVIRONMENT = before;
    }
  }

  it('waits for an editor that closes a bracket before it types on', async () => {
    render(<PairingEditor />);
    const block = byId<HTMLTextAreaElement>('block');
    const typedInto = async (text: string) => {
      block.focus();
      await askLive('key', { sequence: 'Ctrl+A, Delete' });
      return askLive('type', { text });
    };

    // One command, as a person types it: `[[` becomes `[[]]` and the name goes between.
    const typed = await typedInto('Shopping for [[Rec');
    expect(block.value).toBe('Shopping for [[Rec]]');
    expect([block.selectionStart, block.selectionEnd]).toEqual([18, 18]);
    expect(typed.keys).toBe(18);
    expect(typed.focusedItem.text).toBe('Shopping for [[Rec]]');

    // Polish letters between pairs, a closing character typed over the one that stands there.
    await typedInto('Zakupy (ąćę) [[łńó');
    expect(block.value).toBe('Zakupy (ąćę) [[łńó]]');
    await typedInto('"śźż" i `kod`, ((blok');
    expect(block.value).toBe('"śźż" i `kod`, ((blok))');
    // Nothing closes a star, or a quote after a letter.
    await typedInto('**Zażółć** 12" gęślą jaźń');
    expect(block.value).toBe('**Zażółć** 12" gęślą jaźń');
    // The last key of a command is waited for as well: the next command types between the pair.
    await typedInto('Przepis [[');
    expect(block.value).toBe('Przepis [[]]');
    await askLive('type', { text: 'Żurek' });
    expect(block.value).toBe('Przepis [[Żurek]]');
  });

  it('waits for what a key the page took asked of the backend, once when no answer comes', async () => {
    vi.useFakeTimers();
    const asked: ((value: unknown) => void)[] = [];
    let heard = () => {};
    const answer = () => asked.splice(0).forEach((resolve) => resolve({}));
    const client = new BrulionClient({
      kind: 'mock',
      call: () =>
        new Promise((resolve) => {
          asked.push(resolve);
          heard();
        }) as never,
      subscribe: () => () => undefined,
    });
    const calls: Promise<unknown>[] = [];
    // Enter in a line asks the backend for the next one, which then takes the keyboard.
    function Lines() {
      const [count, setCount] = useState(1);
      return (
        <>
          {Array.from({ length: count }, (_, index) => (
            <input
              key={index}
              data-testid={`line${index}`}
              // oxlint-disable-next-line jsx-a11y/no-autofocus -- a test fixture of inputs that take focus one after another
              autoFocus={index > 0}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  calls.push(client.call('vault.status', {}).then(() => setCount(index + 2)));
                }
              }}
            />
          ))}
        </>
      );
    }
    render(<Lines />);
    byId('line0').focus();
    try {
      bridgeTimings.settleMax = 5000;
      const enterAsked = new Promise<void>((resolve) => {
        heard = resolve;
      });
      const typing = askLive('type', { text: 'żółw\ngęś' });
      // Drive the synthetic keystrokes until Enter asks the backend.
      await vi.advanceTimersByTimeAsync(20);
      await enterAsked;
      // Nothing is typed on while no answer comes (deterministic virtual time, zero wall-clock sleep).
      await vi.advanceTimersByTimeAsync(150);
      expect(byId<HTMLInputElement>('line0').value).toBe('żółw');
      // The answer arrives right before the bridge's next poll tick, before React commits line1.
      window.setTimeout(answer, 19);
      await vi.runAllTimersAsync();
      const typed = await typing;
      expect(byId<HTMLInputElement>('line0').value).toBe('żółw');
      expect(byId<HTMLInputElement>('line1').value).toBe('gęś');
      expect(typed.focusedItem.objectName).toBe('line1');

      // A call that outlasts the wait is waited for once in a command, not after every key.
      const enters = 7;
      bridgeTimings.settleMax = 300;
      const started = performance.now();
      const timedOutTyping = askLive('type', { text: 'a\nb\nc\nd\ne\nf\ng\nh' });
      await vi.runAllTimersAsync();
      await timedOutTyping;
      expect(byId<HTMLInputElement>('line1').value).toBe('gęśabcdefgh');
      expect(performance.now() - started).toBeGreaterThanOrEqual(bridgeTimings.settleMax);
      expect(performance.now() - started).toBeLessThan(enters * bridgeTimings.settleMax);
    } finally {
      // (Unanswered, the calls would leave the page busy for the tests after this one.)
      answer();
      await act(() => Promise.all(calls));
      vi.useRealTimers();
    }
  });

  it('waits for no frame after keys the page left alone', async () => {
    mount(`<textarea data-testid="note"></textarea>`);
    const note = byId<HTMLTextAreaElement>('note');
    note.focus();
    const frames = vi.spyOn(window, 'requestAnimationFrame');
    const text = 'Zażółć gęślą jaźń [[bez]] (pary). '.repeat(20);
    await ok('type', { text });
    expect(note.value).toBe(text);
    expect(frames).not.toHaveBeenCalled();
  });
});

describe('key', () => {
  it('reads key sequences as the command line writes them', () => {
    expect(parseKeySequence('Ctrl+K')).toEqual([
      { key: 'k', code: 'KeyK', keyCode: 75, modifiers: { ctrl: true, shift: false, alt: false, meta: false } },
    ]);
    expect(parseKeySequence('Ctrl+Shift+K')[0]!.key).toBe('K');
    expect(parseKeySequence('Shift+Tab, Return').map((s) => [s.key, s.modifiers.shift])).toEqual([
      ['Tab', true],
      ['Enter', false],
    ]);
    expect(parseKeySequence('Backtab')[0]).toMatchObject({ key: 'Tab', modifiers: { shift: true } });
    expect(parseKeySequence('Ctrl++')[0]).toMatchObject({ key: '+', modifiers: { ctrl: true } });
    expect(parseKeySequence('Ctrl+,')[0]).toMatchObject({ key: ',', modifiers: { ctrl: true } });
    expect(parseKeySequence('Escape,F2,ż').map((s) => s.key)).toEqual(['Escape', 'F2', 'ż']);
    expect(() => parseKeySequence('Ctrl+Foo')).toThrow(/Unknown key "Foo"/);
    expect(() => parseKeySequence('Hyper+K')).toThrow(/Unknown modifier "Hyper"/);
    expect(() => parseKeySequence('  ')).toThrow(/empty/);
    expect(strokesForText('A\r\n\tb').map((s) => [s.key, s.modifiers.shift])).toEqual([
      ['A', true],
      ['Enter', false],
      ['Tab', false],
      ['b', false],
    ]);
  });

  it('tells which keys the page handled and what has the focus then', async () => {
    mount(`<input data-testid="a" /><button data-testid="b">Zapisz</button><input data-testid="c" />`);
    const shortcuts: string[] = [];
    document.addEventListener(
      'keydown',
      (e) => {
        if (e.ctrlKey && e.key === 'k') {
          shortcuts.push(`${e.code}/${e.keyCode}`);
          e.preventDefault();
        }
      },
      { once: true },
    );
    byId('a').focus();
    const result = await ok<{ keys: number; handled: boolean[]; focusedItem: UiItem }>('key', {
      sequence: 'Ctrl+K, Tab',
    });
    expect(shortcuts).toEqual(['KeyK/75']);
    expect(result.handled).toEqual([true, false]);
    expect(result.keys).toBe(2);
    expect(result.focusedItem.objectName).toBe('b');

    expect((await ok<{ focusedItem: UiItem }>('key', { sequence: 'Tab', count: 2 })).focusedItem.objectName).toBe('a');
    expect((await ok<{ focusedItem: UiItem }>('key', { sequence: 'Shift+Tab' })).focusedItem.objectName).toBe('c');
    expect((await ask('key', { sequence: 'Ctrl+Foo' })).errorDetails).toEqual({ param: 'sequence' });
    expect((await ask('key', { sequence: 'a, b', count: 501 })).errorCode).toBe('bad_params');
  });

  it('does what the browser would for keys the page left alone', async () => {
    mount(`
      <button data-testid="press">Naciśnij</button>
      <input type="checkbox" data-testid="tick" />
      <textarea data-testid="note"></textarea>
      <form data-testid="form"><input data-testid="q" /></form>
    `);
    let pressed = 0;
    byId('press').addEventListener('click', () => {
      pressed += 1;
    });
    byId('press').focus();
    await ok('key', { sequence: 'Return, Space' });
    expect(pressed).toBe(2);

    byId('tick').focus();
    await ok('key', { sequence: 'Space' });
    expect(byId<HTMLInputElement>('tick').checked).toBe(true);
    await ok('key', { sequence: 'Return' });
    expect(byId<HTMLInputElement>('tick').checked).toBe(true);

    const note = byId<HTMLTextAreaElement>('note');
    note.focus();
    await ok('type', { text: 'raz dwa\ntrzy 🙂' });
    await ok('key', { sequence: 'Backspace' });
    expect(note.value).toBe('raz dwa\ntrzy ');
    await ok('key', { sequence: 'Home, Delete' });
    expect(note.value).toBe('raz dwa\nrzy ');
    await ok('key', { sequence: 'Up, End, Ctrl+Backspace' });
    expect(note.value).toBe('raz \nrzy ');
    await ok('key', { sequence: 'Left', count: 2 });
    await ok('key', { sequence: 'Shift+Right, x' });
    expect(note.value).toBe('rax \nrzy ');
    await ok('key', { sequence: 'Ctrl+A, Delete' });
    expect(note.value).toBe('');

    let submitted = 0;
    byId('form').addEventListener('submit', (e) => {
      submitted += 1;
      e.preventDefault();
    });
    byId('q').focus();
    await ok('key', { sequence: 'Return' });
    expect(submitted).toBe(1);
  });
});

describe('scroll and drag', () => {
  it('moves what is under the point and says how far', async () => {
    mount(`<div data-testid="list" style="overflow-y: auto"><p data-testid="row">Wiersz</p></div>`);
    const list = byId('list');
    Object.defineProperty(list, 'scrollHeight', { value: 1000 });
    Object.defineProperty(list, 'clientHeight', { value: 200 });
    let top = 0;
    Object.defineProperty(list, 'scrollTop', {
      get: () => top,
      set: (value: number) => {
        top = Math.max(0, Math.min(800, value));
      },
    });
    const wheels: number[] = [];
    list.addEventListener('wheel', (e) => wheels.push((e as WheelEvent).deltaY));

    const down = await ok<{ scrolled: { dx: number; dy: number } }>('scroll', { objectName: 'row', dy: 300 });
    expect(down.scrolled).toEqual({ dx: 0, dy: 300 });
    const end = await ok<{ scrolled: { dy: number } }>('scroll', { objectName: 'row', dy: 900 });
    expect(end.scrolled.dy).toBe(500);
    expect(wheels).toEqual([300, 900]);
    // At its end nothing moves, and a finger there touches nothing.
    const stuck = await ok<{ scrolled: { dy: number }; touched: boolean }>('scroll', {
      objectName: 'row',
      dy: 50,
      device: 'touch',
    });
    expect(stuck).toMatchObject({ scrolled: { dx: 0, dy: 0 }, touched: false });
    const up = await ok<{ scrolled: { dy: number }; touched: boolean }>('scroll', {
      objectName: 'row',
      dy: -100,
      device: 'touch',
    });
    expect(up).toMatchObject({ scrolled: { dx: 0, dy: -100 }, touched: true });

    list.addEventListener('wheel', (e) => e.preventDefault());
    const taken = await ok<{ scrolled: { dy: number } }>('scroll', { objectName: 'row', dy: -200 });
    expect(taken.scrolled.dy).toBe(0);
  });

  it('drags with the pointer, or with drag-and-drop events for a draggable item', async () => {
    mount(`
      <div data-testid="knob">Suwak</div><div data-testid="track">Tor</div>
      <div data-testid="card" draggable="true">Karta</div><div data-testid="column">Kolumna</div>
    `);
    const moves = record(document.body, ['pointerdown', 'pointermove', 'pointerup']);
    const plain = await ok<{ device: string }>('drag', {
      from: { objectName: 'knob' },
      to: { objectName: 'track' },
    });
    expect(plain.device).toBe('mouse');
    // The pointer comes to the item, goes down, moves in steps and goes up.
    const pressedAt = moves.indexOf('pointerdown');
    expect(pressedAt).toBeGreaterThanOrEqual(0);
    expect(moves.slice(pressedAt + 1, -1)).toEqual(['pointermove', 'pointermove', 'pointermove']);
    expect(moves.at(-1)).toBe('pointerup');

    const cardEvents = record(byId('card'), ['dragstart', 'dragend']);
    const columnEvents = record(byId('column'), ['dragenter', 'dragover', 'drop']);
    await ok('drag', { from: { objectName: 'card' }, to: { objectName: 'column' } });
    expect(cardEvents).toEqual(['dragstart', 'dragend']);
    expect(columnEvents.at(-1)).toBe('drop');
    expect(columnEvents).toContain('dragover');

    const bad = await ask('drag', { from: { text: 'Nie ma' }, to: { objectName: 'column' } });
    expect(bad).toMatchObject({ errorCode: 'not_found', errorDetails: { param: 'from' } });
  });
});

describe('waitFor', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  async function askTimed(method: string, params: Record<string, unknown> = {}) {
    let reply!: IpcUiReplyPayload;
    await act(async () => {
      const pending = executeIpcUiRequest({ reqId: nextReqId++, method, params });
      await vi.runAllTimersAsync();
      reply = await pending;
    });
    return reply;
  }

  async function okTimed<T = Record<string, unknown>>(
    method: string,
    params: Record<string, unknown> = {},
  ) {
    const reply = await askTimed(method, params);
    expect(reply.errorMessage ?? '').toBe('');
    expect(reply.ok).toBe(true);
    return reply.result as T;
  }

  it('waits for an item to show up, and to be gone', async () => {
    const host = mount(`<p>Ładowanie…</p>`);
    window.setTimeout(() => {
      host.innerHTML = `<button data-testid="done">Gotowe</button>`;
    }, 30);
    const shown = await okTimed<{ waitedMs: number; item: UiItem; route: { view: string } }>(
      'waitFor',
      {
        text: 'Gotowe',
        ms: 1000,
      },
    );
    expect(shown.item.objectName).toBe('done');
    expect(shown.waitedMs).toBeGreaterThanOrEqual(20);
    expect(shown.route.view).toBe(useAppStore.getState().activeDestination);

    window.setTimeout(() => host.remove(), 30);
    const gone = await okTimed<{ item?: UiItem }>('waitFor', {
      handle: shown.item.handle,
      gone: true,
      ms: 1000,
    });
    expect(gone.item).toBeUndefined();
    // A gone item never shows up again; an unknown handle is no item at all.
    expect((await askTimed('waitFor', { handle: shown.item.handle, ms: 10 })).errorCode).toBe(
      'stale_handle',
    );
    expect((await askTimed('waitFor', { handle: 'h777777', gone: true, ms: 10 })).errorCode).toBe(
      'not_found',
    );
  });

  it('gives up with what it saw last', async () => {
    const reply = await askTimed('waitFor', { text: 'Nigdy', ms: 20 });
    expect(reply).toMatchObject({ ok: false, errorCode: 'timeout' });
    expect(reply.errorMessage).toBe('The condition did not hold within 20 ms');
    expect(reply.errorDetails).toMatchObject({ route: { view: 'journal' } });
  });

  it('waits for the route the main view shows', async () => {
    useAppStore.setState({ activeDestination: 'journal', activePageId: null });
    window.setTimeout(() => {
      useAppStore.setState({ activeDestination: 'page', activePageId: 'Projekty/Dom.md' });
    }, 20);
    const route = { destination: 'page', pageId: 'Projekty/Dom.md' };
    const reached = await okTimed<{ route: Record<string, string> }>('waitFor', {
      route,
      ms: 1000,
    });
    expect(reached.route).toEqual({ view: 'page', path: 'Projekty/Dom.md' });
    expect((await askTimed('waitFor', { route: { destination: 'calendar' }, ms: 10 })).errorCode).toBe(
      'timeout',
    );
    const other = { destination: 'page', pageId: 'Inna.md' };
    expect((await askTimed('waitFor', { route: other, ms: 10 })).errorCode).toBe('timeout');
  });

  it('says when it gives up whether the page has loaded its notebook', async () => {
    // Before that the page drops the shell's `open` and `navigate` (useNativeAppEvents), and a
    // route asked for never comes.
    useAppStore.setState({ ready: false, activeDestination: 'journal', activePageId: null });
    const early = await askTimed('waitFor', {
      route: { destination: 'page', pageId: 'Dom.md' },
      ms: 20,
    });
    expect(early).toMatchObject({
      errorCode: 'timeout',
      errorDetails: { ready: false, idle: false, route: { view: 'journal' } },
    });
    useAppStore.setState({ ready: true });
    const later = await askTimed('waitFor', {
      route: { destination: 'page', pageId: 'Dom.md' },
      ms: 20,
    });
    expect(later).toMatchObject({ errorCode: 'timeout', errorDetails: { ready: true } });
  });

  it("counts the page's quiet from its first request, not from the first question whether it is idle", async () => {
    // A page just loaded (a start of the app): the bridge is fetched with the first request.
    vi.resetModules();
    const fresh = await import('./ipcDomBridge');
    const { useAppStore: freshStore } = await import('@/store/appStore');
    Object.assign(fresh.bridgeTimings, { idleQuiet: 30, poll: 5 });
    freshStore.setState({ ready: true, activeDestination: 'journal', activePageId: null });
    // A route that never comes, on a page where nothing changes: it was idle all along.
    const pending = fresh.executeIpcUiRequest({
      reqId: 1,
      method: 'waitFor',
      params: { route: { destination: 'calendar' }, ms: 120 },
    });
    await vi.runAllTimersAsync();
    const reply = await pending;
    expect(reply).toMatchObject({
      ok: false,
      errorCode: 'timeout',
      errorDetails: { route: { view: 'journal' }, ready: true, idle: true },
    });
  });

  it('is idle only once the backend answered and the page stopped changing', async () => {
    useAppStore.setState({ ready: true });
    let answer: (value: unknown) => void = () => undefined;
    const transport: RpcTransport = {
      kind: 'mock',
      call: () => new Promise((resolve) => (answer = resolve)) as never,
      subscribe: () => () => undefined,
    };
    const pending = new BrulionClient(transport).call('vault.status', {});
    const busy = await askTimed('waitFor', { idle: true, ms: 80 });
    expect(busy).toMatchObject({ errorCode: 'timeout', errorDetails: { idle: false } });

    answer({});
    await pending;
    const host = mount(`<p>0</p>`);
    let ticks = 0;
    const timer = window.setInterval(() => {
      ticks += 1;
      host.firstElementChild!.textContent = String(ticks);
      if (ticks === 6) {
        window.clearInterval(timer);
      }
    }, 10);
    const idle = await okTimed<{ waitedMs: number }>('waitFor', { idle: true, ms: 2000 });
    expect(ticks).toBe(6);
    expect(idle.waitedMs).toBeGreaterThanOrEqual(60);
  });
});

describe('inspect and setProperty', () => {
  it("gives the window's items as a tree, as deep and as many as asked", async () => {
    mount(`
      <section data-testid="panel">
        <h2>Tytuł</h2>
        <ul><li>jeden</li><li>dwa</li><li>trzy</li></ul>
        <svg data-testid="icon"><path d="M0 0" /></svg>
        <script>ignored()</script>
      </section>
    `);
    const panel = (await ok<{ items: UiItem[] }>('find', { objectName: 'panel' })).items[0]!;
    type Node = UiItem & { childCount: number; children?: Node[]; properties?: Record<string, unknown> };
    const shallow = await ok<{ root: Node; items: number; truncated: boolean }>('inspect', {
      handle: panel.handle,
      depth: 1,
    });
    expect(shallow.root.childCount).toBe(3);
    expect(shallow.root.children!.map((c) => c.tag)).toEqual(['h2', 'ul', 'svg']);
    expect(shallow.root.children![1]).toMatchObject({ childCount: 3 });
    expect(shallow.root.children![1]!.children).toBeUndefined();
    expect(shallow.root.children![2]!.childCount).toBe(0);
    expect(shallow).toMatchObject({ items: 4, truncated: false });

    const cut = await ok<{ items: number; truncated: boolean }>('inspect', {
      handle: panel.handle,
      depth: 5,
      limit: 3,
    });
    expect(cut).toMatchObject({ items: 3, truncated: true });

    const withProperties = await ok<{ root: Node }>('inspect', { handle: panel.handle, depth: 0, properties: true });
    expect(withProperties.root.properties).toMatchObject({ attributes: { 'data-testid': 'panel' } });
  });

  it('writes a style, an attribute or a value and answers before and after', async () => {
    const changes: string[] = [];
    function Field() {
      const [value, setValue] = useState('stare');
      return (
        <input
          data-testid="field"
          aria-label="Pole"
          value={value}
          onChange={(e) => {
            changes.push(e.target.value);
            setValue(e.target.value);
          }}
        />
      );
    }
    render(<Field />);
    mount(`<input type="password" data-testid="pin" value="tajne" /><input type="checkbox" data-testid="tick" />`);
    const handle = async (name: string) =>
      (await ok<{ items: UiItem[] }>('find', { objectName: name })).items[0]!.handle;
    const field = await handle('field');

    const opacity = await ok('setProperty', { handle: field, name: 'opacity', value: 0.5 });
    expect(opacity).toEqual({ handle: field, name: 'opacity', before: '', after: '0.5' });
    expect(byId('field').style.opacity).toBe('0.5');
    expect((await ok<{ after: string }>('setProperty', { handle: field, name: 'style.fontSize', value: '20px' })).after).toBe('20px');
    expect((await ok<{ after: string }>('setProperty', { handle: field, name: '--brulion-accent', value: '#3a7' })).after).toBe('#3a7');

    const label = await ok('setProperty', { handle: field, name: 'aria-label', value: 'Nazwa' });
    expect(label).toMatchObject({ before: 'Pole', after: 'Nazwa' });
    expect((await ok<{ after: unknown }>('setProperty', { handle: field, name: 'attr.title', value: null })).after).toBeNull();

    const value = await ok('setProperty', { handle: field, name: 'value', value: 'nowe ąę' });
    expect(value).toMatchObject({ before: 'stare', after: 'nowe ąę' });
    expect(changes).toEqual(['nowe ąę']);

    const tick = await handle('tick');
    expect(await ok('setProperty', { handle: tick, name: 'checked', value: true })).toMatchObject({
      before: false,
      after: true,
    });

    const pin = await handle('pin');
    expect((await ask('setProperty', { handle: pin, name: 'value', value: 'x' })).errorCode).toBe('refused');
    expect(byId<HTMLInputElement>('pin').value).toBe('tajne');
    expect((await ask('setProperty', { handle: field, name: 'noSuchThing', value: 1 })).errorCode).toBe('bad_params');
    for (const name of ['attr.onclick', 'attr.OnFocus', 'attr.href', 'attr.src', 'attr.srcdoc', 'attr.formaction']) {
      expect((await ask('setProperty', { handle: field, name, value: 'x' })).errorCode, name).toBe('refused');
    }
    expect(byId('field').getAttributeNames()).not.toContain('onclick');
    expect((await ask('setProperty', { handle: 'h888888', name: 'opacity', value: 1 })).errorCode).toBe('not_found');
  });
});

describe('setProperty on a list', () => {
  it('chooses one of its options as a user would, so the page hears of it, and refuses one it lacks', async () => {
    const heard: string[] = [];
    function Language() {
      const [value, setValue] = useState('English');
      return (
        <select
          data-testid="language"
          aria-label="Język docelowy"
          value={value}
          onChange={(e) => {
            heard.push(e.target.value);
            setValue(e.target.value);
          }}
        >
          <option value="English">English</option>
          <option value="German">Deutsch</option>
          <option value="Polish">Polski</option>
        </select>
      );
    }
    render(<Language />);
    const list = (await ok<{ items: UiItem[] }>('find', { objectName: 'language' })).items[0]!;
    const chosen = await ok('setProperty', { handle: list.handle, name: 'value', value: 'German' });
    expect(chosen).toMatchObject({ before: 'English', after: 'German' });
    expect(heard).toEqual(['German']);
    expect(byId<HTMLSelectElement>('language').value).toBe('German');

    const refused = await ask('setProperty', { handle: list.handle, name: 'value', value: 'Klingon' });
    expect(refused.errorCode).toBe('bad_params');
    expect(heard).toEqual(['German']);
    expect(byId<HTMLSelectElement>('language').value).toBe('German');
  });

  it('refuses a disabled list, a disabled option, an option of a disabled group and a list of several', async () => {
    const heard: string[] = [];
    render(
      <div>
        <select data-testid="off" disabled defaultValue="a" onChange={(e) => heard.push(e.target.value)}>
          <option value="a">A</option>
          <option value="b">B</option>
        </select>
        <fieldset disabled>
          <select data-testid="in-fieldset" defaultValue="a" onChange={(e) => heard.push(e.target.value)}>
            <option value="a">A</option>
            <option value="b">B</option>
          </select>
        </fieldset>
        <select data-testid="mixed" defaultValue="a" onChange={(e) => heard.push(e.target.value)}>
          <option value="a">A</option>
          <option value="b" disabled>
            B
          </option>
          <optgroup label="Zablokowane" disabled>
            <option value="c">C</option>
          </optgroup>
          <optgroup label="Dostępne">
            <option value="d">D</option>
          </optgroup>
        </select>
        <select data-testid="many" multiple>
          <option value="a">A</option>
          <option value="b">B</option>
        </select>
      </div>,
    );
    const handle = async (name: string) =>
      (await ok<{ items: UiItem[] }>('find', { objectName: name, visibleOnly: false })).items[0]!.handle;
    const set = (h: string, value: string) => ask('setProperty', { handle: h, name: 'value', value });

    expect((await set(await handle('off'), 'b')).errorCode).toBe('refused');
    expect((await set(await handle('in-fieldset'), 'b')).errorCode).toBe('refused');
    const mixed = await handle('mixed');
    expect((await set(mixed, 'b')).errorCode).toBe('refused');
    expect((await set(mixed, 'c')).errorCode).toBe('refused');
    expect((await set(await handle('many'), 'b')).errorCode).toBe('refused');
    expect(heard).toEqual([]);
    expect(byId<HTMLSelectElement>('off').value).toBe('a');
    expect(byId<HTMLSelectElement>('mixed').value).toBe('a');

    // An enabled option beside the disabled ones still works.
    expect(await ok('setProperty', { handle: mixed, name: 'value', value: 'd' })).toMatchObject({ after: 'd' });
    expect(heard).toEqual(['d']);
  });
});

describe('the documentation (command open-docs)', () => {
  const OWN = '/home/jan/Notatki żółwia';
  const DOCS = '/home/jan/.local/share/brulion/Dokumentacja Brulionu';
  const toggleDocsVault = vi.fn(async () => {});

  beforeEach(() => {
    toggleDocsVault.mockReset();
    useAppStore.setState({ vaultPath: OWN, activeDestination: 'journal', toggleDocsVault });
  });

  afterEach(() => {
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it('is opened the way the palette does it, and answered once the window shows it', async () => {
    toggleDocsVault.mockImplementation(async () => {
      await new Promise((resolve) => setTimeout(resolve, 5));
      useAppStore.setState({
        vaultPath: DOCS,
        activeDestination: 'page',
        activePageId: 'Spis treści.md',
      });
    });
    expect(await ok('toggleDocs')).toEqual({ route: { view: 'page', path: 'Spis treści.md' } });
    expect(toggleDocsVault).toHaveBeenCalledTimes(1);
  });

  it('is a failure while the notebook that is open was not left', async () => {
    const reply = await ask('toggleDocs');
    expect(toggleDocsVault).toHaveBeenCalledTimes(1);
    expect(reply).toMatchObject({ ok: false, errorCode: 'failed' });
  });
});

describe('what the window shows (state)', () => {
  it('names the focused item, the open popups, the toasts and the window', async () => {
    const stop = startIpcToastLog();
    try {
      mount(`
        <div role="dialog" aria-label="Paleta poleceń" data-testid="palette"><input data-testid="q" /></div>
        <div role="menu" style="display: none"></div>
      `);
      byId('q').focus();
      act(() => {
        useAppStore.getState().pushToast({ id: 't-ipc-1', message: 'Zapisano żółć', tone: 'success' });
      });
      const state = await ok<{
        focusedItem: UiItem;
        openPopups: { type: string; objectName: string; text: string }[];
        lastToasts: { text: string; kind: string; at: string }[];
        window: { width: number; height: number; devicePixelRatio: number };
        currentRoute: { view: string };
        qaCoverage: { destinations: string[]; settingsSections: string[]; overlays: string[] };
        layoutHealth: { overflow: boolean; renderError: string | null; bodyLength: number };
      }>('uiState');
      expect(state.focusedItem.objectName).toBe('q');
      expect(state.openPopups).toHaveLength(1);
      expect(state.openPopups[0]).toMatchObject({ type: 'dialog', objectName: 'palette', text: 'Paleta poleceń' });
      expect(state.lastToasts.at(-1)).toMatchObject({ text: 'Zapisano żółć', kind: 'success' });
      expect(state.window.width).toBe(window.innerWidth);
      expect(state.currentRoute.view).toBe(useAppStore.getState().activeDestination);
      expect(Array.isArray(state.qaCoverage.destinations)).toBe(true);
      expect(state.layoutHealth.renderError).toBeNull();
      expect(state.layoutHealth.overflow).toBe(false);
    } finally {
      stop();
    }
  });

  it('serves the layout probe through uiState.layoutHealth and starts watching the focus', async () => {
    mount(`<div style="background-color: #ffffff"><p data-testid="faded" style="color: #aaaaaa">Zażółć {name}</p></div>`);
    const state = await ok<{
      layoutHealth: {
        findings: { kind: string; objectName: string }[];
        thresholds: { touchTargetPx: number; textContrast: number };
        checks: { focusReturn: { tracking: boolean }; contrast: { scanned: number } };
        probeMs: number;
      };
    }>('uiState');
    expect(state.layoutHealth.thresholds).toMatchObject({ touchTargetPx: 44, textContrast: 4.5 });
    expect(state.layoutHealth.checks.focusReturn.tracking).toBe(true);
    expect(state.layoutHealth.checks.contrast.scanned).toBeGreaterThan(0);
    expect(state.layoutHealth.findings.map((f) => f.kind)).toEqual(['contrast', 'placeholder']);
    expect(state.layoutHealth.probeMs).toBeGreaterThanOrEqual(0);
  });

  it('reports a render-error banner through uiState.layoutHealth', async () => {
    mount('<div data-testid="render-error">Błąd renderowania: zażółć</div>');
    const state = await ok<{
      layoutHealth: { overflow: boolean; renderError: string | null; bodyLength: number };
    }>('uiState');
    expect(state.layoutHealth.renderError).toContain('Błąd renderowania: zażółć');
    expect(state.layoutHealth.bodyLength).toBeGreaterThan(0);
  });

  it('includes the in-memory jsErrors snapshot in uiState', async () => {
    const initial = await ok<{ jsErrors: JsErrorSnapshot }>('uiState');
    expect(initial.jsErrors).toEqual({
      since: null,
      count: 0,
      entries: [],
      ignored: 0,
    });

    const stop = installJsErrorLog();
    try {
      window.dispatchEvent(new ErrorEvent('error', { message: 'Błąd: zażółć' }));
      const after = await ok<{ jsErrors: JsErrorSnapshot }>('uiState');
      expect(after.jsErrors.since).not.toBeNull();
      expect(after.jsErrors.count).toBe(1);
      expect(after.jsErrors.entries).toHaveLength(1);
      expect(after.jsErrors.entries[0]).toMatchObject({
        kind: 'error',
        message: 'Błąd: zażółć',
      });
    } finally {
      stop();
    }
  });
});

describe('the selection of a text field', () => {
  it('gives the focused field its selection in UTF-16 units, in state and find', async () => {
    mount(`
      <textarea data-testid="note">Zażółć 🙂 gęślą</textarea>
      <input data-testid="title" value="Jaźń" />
    `);
    const note = byId<HTMLTextAreaElement>('note');
    note.focus();
    // After "Zażółć 🙂 " (the emoji is two UTF-16 units) up to the end of "gęś".
    note.setSelectionRange(10, 13);
    const state = await ok<{ focusedItem: UiItem }>('uiState');
    expect(state.focusedItem).toMatchObject({ objectName: 'note', selection: { start: 10, end: 13 } });
    expect(note.value.slice(10, 13)).toBe('gęś');

    // find describes a field without the focus too: its caret is where it was left.
    const title = byId<HTMLInputElement>('title');
    title.setSelectionRange(2, 2);
    const found = await ok<{ items: UiItem[] }>('find', { objectName: 'title' });
    expect(found.items[0]).toMatchObject({ focus: false, selection: { start: 2, end: 2 } });
  });

  it('follows the caret as type and key move it', async () => {
    mount(`<textarea data-testid="note">ąę</textarea>`);
    const note = byId<HTMLTextAreaElement>('note');
    note.focus();
    note.setSelectionRange(1, 1);
    const typed = await ok<{ focusedItem: UiItem }>('type', { text: 'ż🙂' });
    expect(note.value).toBe('ąż🙂ę');
    expect(typed.focusedItem.selection).toEqual({ start: 4, end: 4 });
    const moved = await ok<{ focusedItem: UiItem }>('key', { sequence: 'Home' });
    expect(moved.focusedItem.selection).toEqual({ start: 0, end: 0 });
  });

  it('gives none for what has no text selection, nor for a password', async () => {
    mount(`
      <input type="checkbox" data-testid="done" />
      <input type="number" data-testid="count" value="12" />
      <input type="password" data-testid="pin" value="tajne-hasło" />
      <button data-testid="save">Zapisz</button>
      <div contenteditable="true" data-testid="rich">żółw</div>
    `);
    for (const objectName of ['done', 'count', 'pin', 'save', 'rich']) {
      const item = (await ok<{ items: UiItem[] }>('find', { objectName })).items[0]!;
      expect(item, objectName).not.toHaveProperty('selection');
    }
  });
});

describe('one gesture at a time', () => {
  it('plays gestures in the order asked and drops the one whose client left', async () => {
    mount(`<input data-testid="a" /><input data-testid="b" />`);
    byId('a').focus();
    let replies: IpcUiReplyPayload[] = [];
    await act(async () => {
      const first = executeIpcUiRequest({ reqId: 9001, method: 'type', params: { text: 'raz' } });
      const dropped = executeIpcUiRequest({ reqId: 9002, method: 'type', params: { text: 'XXX' } });
      const moved = executeIpcUiRequest({ reqId: 9003, method: 'click', params: { objectName: 'b' } });
      const last = executeIpcUiRequest({ reqId: 9004, method: 'type', params: { text: 'dwa' } });
      const cancel = executeIpcUiRequest({ reqId: 9005, method: 'cancel', params: { reqId: 9002 } });
      replies = await Promise.all([first, dropped, moved, last, cancel]);
    });
    expect(replies.map((r) => r.ok)).toEqual([true, false, true, true, true]);
    expect(replies[1]!.errorMessage).toMatch(/client left/);
    expect(byId<HTMLInputElement>('a').value).toBe('raz');
    expect(byId<HTMLInputElement>('b').value).toBe('dwa');
  });
});

describe('a render fault made on purpose (setProperty of data-render-fault)', () => {
  afterEach(() => {
    clearInjectedRenderFaults();
  });

  it('fails the boundary the attribute names until the attribute is written again', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <div data-testid="shell">
        <nav data-testid="rail">szyna</nav>
        <ViewErrorBoundary scope="view" name="tasks">
          <p data-testid="view">zadania: żółw</p>
        </ViewErrorBoundary>
      </div>,
    );
    const shell = (await ok<{ items: UiItem[] }>('find', { objectName: 'shell' })).items[0]!;

    let reply!: Record<string, unknown>;
    await act(async () => {
      reply = await ok('setProperty', { handle: shell.handle, name: 'data-render-fault', value: 'view' });
    });
    expect(reply).toMatchObject({ name: 'data-render-fault', before: null, after: 'view' });
    expect(document.querySelector('[data-testid="view"]')).toBeNull();
    const failed = (await ok<{ items: UiItem[] }>('find', { objectName: 'render-error' })).items;
    expect(failed).toHaveLength(1);
    // Beside the failed view the window is found and answers as before.
    expect((await ok<{ items: UiItem[] }>('find', { text: 'szyna' })).items).toHaveLength(1);

    // What `revert` does: the old value written back ends the fault.
    await act(async () => {
      reply = await ok('setProperty', { handle: shell.handle, name: 'data-render-fault', value: null });
    });
    expect(reply).toMatchObject({ before: 'view', after: null });
    await act(async () => {
      await ok('click', { objectName: 'render-error-retry' });
    });
    expect(byId('view')).toHaveTextContent('zadania: żółw');
  });
});
