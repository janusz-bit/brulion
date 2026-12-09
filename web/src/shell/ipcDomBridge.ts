import { ipcUiReply, type IpcUiReplyPayload, type IpcUiRequestPayload } from '@/rpc';

interface UiElementSummary {
  tag: string;
  testId: string;
  id: string;
  role: string;
  text: string;
  ariaLabel: string;
  visible: boolean;
  enabled: boolean;
  bounds: { x: number; y: number; width: number; height: number };
}

function isElementVisible(el: HTMLElement): boolean {
  const style = window.getComputedStyle(el);
  if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') {
    return false;
  }
  const rect = el.getBoundingClientRect();
  return rect.width > 0 || rect.height > 0 || el.offsetParent !== null;
}

function summarizeElement(el: HTMLElement): UiElementSummary {
  const rect = el.getBoundingClientRect();
  const disabled =
    (el as HTMLButtonElement).disabled === true || el.getAttribute('aria-disabled') === 'true';
  return {
    tag: el.tagName.toLowerCase(),
    testId: el.dataset.testid ?? '',
    id: el.id ?? '',
    role: el.getAttribute('role') ?? '',
    text: (el.innerText ?? el.textContent ?? '').trim().slice(0, 240),
    ariaLabel: el.getAttribute('aria-label') ?? '',
    visible: isElementVisible(el),
    enabled: !disabled,
    bounds: {
      x: Math.round(rect.x),
      y: Math.round(rect.y),
      width: Math.round(rect.width),
      height: Math.round(rect.height),
    },
  };
}

function findMatchingElements(params: Record<string, unknown>): HTMLElement[] {
  const selector = typeof params.selector === 'string' ? params.selector.trim() : '';
  const testId =
    typeof params.testId === 'string'
      ? params.testId.trim()
      : typeof params.objectName === 'string'
        ? params.objectName.trim()
        : '';
  const text = typeof params.text === 'string' ? params.text.trim().toLowerCase() : '';
  const role = typeof params.role === 'string' ? params.role.trim().toLowerCase() : '';
  const visibleOnly = params.visibleOnly === true;

  let candidates: HTMLElement[] = [];
  if (selector) {
    try {
      candidates = Array.from(document.querySelectorAll<HTMLElement>(selector));
    } catch {
      return [];
    }
  } else if (testId) {
    const escaped = typeof CSS !== 'undefined' && typeof CSS.escape === 'function' ? CSS.escape(testId) : testId.replace(/"/g, '\\"');
    candidates = Array.from(
      document.querySelectorAll<HTMLElement>(`[data-testid="${escaped}"], #${escaped}`),
    );
  } else {
    candidates = Array.from(
      document.querySelectorAll<HTMLElement>(
        'button, a, input, textarea, select, [role], [data-testid], h1, h2, h3, article, main',
      ),
    );
  }

  return candidates.filter((el) => {
    if (visibleOnly && !isElementVisible(el)) return false;
    if (role && (el.getAttribute('role') ?? '').toLowerCase() !== role) return false;
    if (text) {
      const hay = `${el.textContent ?? ''} ${el.getAttribute('aria-label') ?? ''} ${el.getAttribute('placeholder') ?? ''}`.toLowerCase();
      if (!hay.includes(text)) return false;
    }
    return true;
  });
}

function setNativeInputValue(el: HTMLInputElement | HTMLTextAreaElement, value: string): void {
  const proto =
    el instanceof HTMLTextAreaElement
      ? window.HTMLTextAreaElement.prototype
      : window.HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
  if (setter) {
    setter.call(el, value);
  } else {
    el.value = value;
  }
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
}

export async function executeIpcUiRequest(
  req: IpcUiRequestPayload,
): Promise<IpcUiReplyPayload> {
  const params = req.params ?? {};
  try {
    switch (req.method) {
      case 'ui.find':
      case 'app.ui.find': {
        const matches = findMatchingElements(params).slice(0, 60).map(summarizeElement);
        return { reqId: req.reqId, ok: true, result: { count: matches.length, items: matches } };
      }

      case 'ui.inspect':
      case 'app.ui.inspect': {
        const target = findMatchingElements(params)[0] ?? (document.activeElement as HTMLElement | null);
        if (!target) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'not_found',
            errorMessage: 'No matching UI element found',
          };
        }
        return { reqId: req.reqId, ok: true, result: summarizeElement(target) };
      }

      case 'ui.click':
      case 'app.ui.click': {
        const target = findMatchingElements(params)[0];
        if (!target) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'not_found',
            errorMessage: 'Click target not found',
          };
        }
        target.focus();
        target.click();
        return { reqId: req.reqId, ok: true, result: { clicked: true, target: summarizeElement(target) } };
      }

      case 'ui.doubleClick':
      case 'app.ui.doubleClick': {
        const target = findMatchingElements(params)[0];
        if (!target) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'not_found',
            errorMessage: 'Double-click target not found',
          };
        }
        target.focus();
        target.dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }));
        return { reqId: req.reqId, ok: true, result: { doubleClicked: true } };
      }

      case 'ui.longPress':
      case 'app.ui.longPress': {
        const target = findMatchingElements(params)[0];
        if (!target) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'not_found',
            errorMessage: 'Long-press target not found',
          };
        }
        target.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
        target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
        target.dispatchEvent(new MouseEvent('mouseup', { bubbles: true }));
        return { reqId: req.reqId, ok: true, result: { longPressed: true } };
      }

      case 'ui.type':
      case 'app.ui.type': {
        const text = typeof params.text === 'string' ? params.text : '';
        const clear = params.clear === true;
        const locator: Record<string, unknown> = {
          selector: params.selector,
          testId: params.testId,
          objectName: params.objectName,
          role: params.role,
          visibleOnly: params.visibleOnly,
        };
        const hasLocator = Boolean(
          locator.selector || locator.testId || locator.objectName || locator.role,
        );
        const target =
          (hasLocator ? findMatchingElements(locator)[0] : undefined) ??
          (document.activeElement instanceof HTMLElement ? document.activeElement : null);
        if (!target) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'not_found',
            errorMessage: 'Type target not found',
          };
        }
        target.focus();
        if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
          const nextValue = clear ? text : `${target.value}${text}`;
          setNativeInputValue(target, nextValue);
          return { reqId: req.reqId, ok: true, result: { value: nextValue } };
        }
        if (target.isContentEditable) {
          target.textContent = clear ? text : `${target.textContent ?? ''}${text}`;
          target.dispatchEvent(new Event('input', { bubbles: true }));
          return { reqId: req.reqId, ok: true, result: { value: target.textContent } };
        }
        return {
          reqId: req.reqId,
          ok: false,
          errorCode: 'invalid_target',
          errorMessage: 'Target element is not editable',
        };
      }

      case 'ui.key':
      case 'app.ui.key': {
        const key = typeof params.key === 'string' ? params.key : 'Enter';
        const target =
          findMatchingElements(params)[0] ??
          (document.activeElement instanceof HTMLElement ? document.activeElement : document.body);
        const init: KeyboardEventInit = {
          key,
          bubbles: true,
          cancelable: true,
          ctrlKey: params.ctrl === true,
          altKey: params.alt === true,
          shiftKey: params.shift === true,
          metaKey: params.meta === true,
        };
        target.dispatchEvent(new KeyboardEvent('keydown', init));
        target.dispatchEvent(new KeyboardEvent('keyup', init));
        return { reqId: req.reqId, ok: true, result: { key } };
      }

      case 'ui.scroll':
      case 'app.ui.scroll': {
        const dx = typeof params.dx === 'number' ? params.dx : 0;
        const dy = typeof params.dy === 'number' ? params.dy : 240;
        const target = findMatchingElements(params)[0];
        if (target && typeof target.scrollBy === 'function') {
          target.scrollBy({ left: dx, top: dy });
        } else {
          window.scrollBy({ left: dx, top: dy });
        }
        return { reqId: req.reqId, ok: true, result: { dx, dy } };
      }

      case 'ui.drag':
      case 'app.ui.drag': {
        const from = findMatchingElements({
          selector: params.fromSelector,
          testId: params.fromTestId,
        })[0];
        const to = findMatchingElements({
          selector: params.toSelector,
          testId: params.toTestId,
        })[0];
        if (!from || !to) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'not_found',
            errorMessage: 'Drag source or destination not found',
          };
        }
        from.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
        to.dispatchEvent(new MouseEvent('mousemove', { bubbles: true }));
        to.dispatchEvent(new MouseEvent('mouseup', { bubbles: true }));
        return { reqId: req.reqId, ok: true, result: { dragged: true } };
      }

      case 'ui.waitFor':
      case 'app.ui.waitFor': {
        const timeoutMs =
          typeof params.timeoutMs === 'number' && params.timeoutMs > 0
            ? Math.min(params.timeoutMs, 10_000)
            : 2500;
        const deadline = Date.now() + timeoutMs;
        while (Date.now() <= deadline) {
          const found = findMatchingElements(params)[0];
          if (found) {
            return { reqId: req.reqId, ok: true, result: { found: true, target: summarizeElement(found) } };
          }
          await new Promise((resolve) => window.setTimeout(resolve, 60));
        }
        return {
          reqId: req.reqId,
          ok: false,
          errorCode: 'timeout',
          errorMessage: 'Timed out waiting for UI element',
        };
      }

      case 'ui.setProperty':
      case 'app.ui.setProperty': {
        const target = findMatchingElements({
          selector: params.selector,
          testId: params.testId,
          objectName: params.objectName,
          role: params.role,
        })[0];
        const prop = typeof params.property === 'string' ? params.property : '';
        if (!target || !prop) {
          return {
            reqId: req.reqId,
            ok: false,
            errorCode: 'invalid_params',
            errorMessage: 'Target and property are required',
          };
        }
        if (prop === 'value' && (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) {
          setNativeInputValue(target, String(params.value ?? ''));
        } else if (prop === 'checked' && target instanceof HTMLInputElement) {
          target.checked = Boolean(params.value);
          target.dispatchEvent(new Event('change', { bubbles: true }));
        } else {
          target.setAttribute(prop, String(params.value ?? ''));
        }
        return { reqId: req.reqId, ok: true, result: { updated: prop } };
      }

      case 'ui.screenshot':
      case 'app.ui.screenshot': {
        return {
          reqId: req.reqId,
          ok: true,
          result: {
            width: window.innerWidth,
            height: window.innerHeight,
            title: document.title,
            url: window.location.href,
          },
        };
      }

      default:
        return {
          reqId: req.reqId,
          ok: false,
          errorCode: 'unsupported_method',
          errorMessage: `Unsupported UI method: ${req.method}`,
        };
    }
  } catch (err) {
    return {
      reqId: req.reqId,
      ok: false,
      errorCode: 'execution_error',
      errorMessage: err instanceof Error ? err.message : String(err),
    };
  }
}

export function handleIncomingIpcUiRequest(req: IpcUiRequestPayload): void {
  void executeIpcUiRequest(req).then((reply) => ipcUiReply(reply));
}
