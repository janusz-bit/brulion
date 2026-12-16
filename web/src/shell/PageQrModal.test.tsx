import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { PageQrModal } from './PageQrModal';

// Receiving a note through QR codes. Brulion's own codes (`page.qr` → `brulion-qr`'s
// `split_text`) carry the bare text of each part, no header, cut right after a line break or a
// space: the parts are collected in the order they are scanned and joined back byte for byte.

type ReceiveParams = Parameters<ReturnType<typeof useAppStore.getState>['receiveQrText']>[0];

let receive: ReturnType<typeof vi.fn<(params: ReceiveParams) => Promise<unknown>>>;

beforeEach(() => {
  receive = vi.fn(async (params: ReceiveParams) => ({
    ok: true,
    pageId: 'page-received',
    title: params.title ?? 'Received',
  }));
  useAppStore.setState({
    language: 'en',
    pageQr: null,
    activePage: null,
    loadPageQr: vi.fn(async () => {}),
    clearPageQr: vi.fn(),
    encodeQrText: vi.fn(async () => null),
    receiveQrText: receive as unknown as ReturnType<typeof useAppStore.getState>['receiveQrText'],
  } as unknown as Partial<ReturnType<typeof useAppStore.getState>>);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function openScanTab() {
  render(<PageQrModal open pageId="page-a" pageTitle="Notatka" onClose={() => {}} />);
  fireEvent.click(screen.getByTestId('qr-mode-scan'));
  return screen.getByTestId('qr-scan-paste-input');
}

/** Pastes `text` into the receiving box, as the system clipboard would. */
function pasteText(target: HTMLElement, text: string) {
  fireEvent.paste(target, {
    clipboardData: { items: [], getData: (type: string) => (type === 'text/plain' ? text : '') },
  });
}

function chunkCount() {
  return screen.queryAllByTestId(/^qr-scan-chunk-\d+$/).length;
}

async function saveAsPage() {
  const save = screen.getByTestId('qr-scan-save-page-btn');
  expect(save).not.toBeDisabled();
  fireEvent.click(save);
  await waitFor(() => expect(receive).toHaveBeenCalledTimes(1));
  return receive.mock.calls[0]![0];
}

// The parts `split_text` makes of a Polish note: each cut right after "\n" or a space.
const POLISH_PARTS = ['Zażółć gęślą jaźń\n', '  - podpunkt z wcięciem\n', 'ostatnia linia '];
const POLISH_NOTE = POLISH_PARTS.join('');

describe('PageQrModal scan / receive', () => {
  it('collects headerless parts in scan order, ignores repeats and keeps every byte', async () => {
    const box = openScanTab();
    for (const part of POLISH_PARTS) {
      pasteText(box, part);
      pasteText(box, part); // the same code read again
    }
    expect(chunkCount()).toBe(3);
    expect(screen.getByTestId('qr-scan-progress')).toHaveTextContent('Parts: 3');
    expect(screen.getByTestId('qr-scan-preview').textContent).toBe(POLISH_NOTE);
    expect((screen.getByTestId('qr-scan-title-input') as HTMLInputElement).value).toBe(
      'Zażółć gęślą jaźń',
    );

    const params = await saveAsPage();
    expect(params.text).toBe(POLISH_NOTE);
    expect(params.target).toBe('page');
  });

  it('collects the parts the live camera reads again every 350 ms only once each', async () => {
    let current = '';
    class FakeDetector {
      detect() {
        return Promise.resolve(current ? [{ rawValue: current }] : []);
      }
    }
    vi.stubGlobal('BarcodeDetector', FakeDetector);
    vi.stubGlobal('navigator', {
      ...navigator,
      mediaDevices: {
        getUserMedia: vi.fn(async () => ({ getTracks: () => [] })),
        enumerateDevices: vi.fn(async () => []),
      },
    });
    vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
    vi.spyOn(HTMLMediaElement.prototype, 'readyState', 'get').mockReturnValue(4);
    vi.useFakeTimers({ shouldAdvanceTime: false, toFake: ['setInterval', 'clearInterval'] });
    try {
      openScanTab();
      fireEvent.click(screen.getByTestId('qr-scan-camera-btn'));
      await screen.findByTestId('qr-scan-video');
      for (const [i, part] of POLISH_PARTS.entries()) {
        current = part;
        // Four sweeps of the detector see the same code four times.
        for (let sweep = 0; sweep < 4; sweep += 1) {
          await act(async () => {
            await vi.advanceTimersByTimeAsync(350);
          });
        }
        expect(chunkCount()).toBe(i + 1);
      }
    } finally {
      vi.useRealTimers();
    }
    expect(screen.getByTestId('qr-scan-preview').textContent).toBe(POLISH_NOTE);
    const params = await saveAsPage();
    expect(params.text).toBe(POLISH_NOTE);
  });

  it('ignores empty and whitespace-only codes without touching the parts collected', () => {
    const box = openScanTab();
    pasteText(box, POLISH_PARTS[0]!);
    pasteText(box, '   \n\t ');
    pasteText(box, '');
    pasteText(box, POLISH_PARTS[1]!);
    expect(chunkCount()).toBe(2);
    expect(screen.getByTestId('qr-scan-preview').textContent).toBe(
      POLISH_PARTS[0]! + POLISH_PARTS[1]!,
    );
  });

  it('adds a typed part only when asked, not at every keystroke', () => {
    const box = openScanTab();
    const add = screen.getByTestId('qr-scan-add-btn');
    expect(add).toBeDisabled();
    for (const prefix of ['Z', 'Za', 'Zaż']) {
      fireEvent.change(box, { target: { value: prefix } });
    }
    expect(chunkCount()).toBe(0);
    fireEvent.change(box, { target: { value: 'Zażółć \n' } });
    fireEvent.click(add);
    expect(chunkCount()).toBe(1);
    expect(screen.getByTestId('qr-scan-preview').textContent).toBe('Zażółć \n');
    expect((box as HTMLTextAreaElement).value).toBe('');
  });

  it('joins BRULION:id:i/n parts scanned out of order, keeping their boundary whitespace', async () => {
    const box = openScanTab();
    pasteText(box, 'BRULION:abc:2/2\n  - drugi\r\n');
    expect(screen.getByTestId('qr-scan-save-page-btn')).toBeDisabled();
    expect(screen.getByTestId('qr-scan-progress')).toHaveTextContent('1 of 2 parts');
    pasteText(box, 'BRULION:abc:1/2\nZażółć gęślą jaźń\r\n');
    expect(screen.getByTestId('qr-scan-progress')).toHaveTextContent('2 of 2 parts');
    const params = await saveAsPage();
    expect(params.text).toBe('Zażółć gęślą jaźń\r\n  - drugi\r\n');
  });

  it('joins [i/n] parts keeping the whitespace after the separating space', async () => {
    const box = openScanTab();
    fireEvent.change(box, { target: { value: '[1/2] Hello from\n' } });
    fireEvent.change(box, { target: { value: '[2/2]   indented ' } });
    const params = await saveAsPage();
    expect(params.text).toBe('Hello from\n  indented ');
  });

  it('refuses a code of another kind mid-batch, and starts over on reset', () => {
    const box = openScanTab();
    pasteText(box, POLISH_PARTS[0]!);
    pasteText(box, 'BRULION:abc:1/2\nobcy\n');
    expect(screen.getByRole('alert')).toHaveTextContent('different note');
    expect(screen.getByTestId('qr-scan-preview').textContent).toBe(POLISH_PARTS[0]);

    fireEvent.click(screen.getAllByTestId('qr-scan-reset-btn')[0]!);
    expect(chunkCount()).toBe(0);
    pasteText(box, 'BRULION:abc:1/2\nobcy\n');
    expect(chunkCount()).toBe(2);
    expect(screen.getByTestId('qr-scan-progress')).toHaveTextContent('1 of 2 parts');

    fireEvent.click(screen.getAllByTestId('qr-scan-reset-btn')[0]!);
    // A part read before the reset is welcome again after it.
    pasteText(box, POLISH_PARTS[0]!);
    expect(screen.getByTestId('qr-scan-preview').textContent).toBe(POLISH_PARTS[0]);
  });
});
