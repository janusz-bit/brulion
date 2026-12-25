import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { RemoteHostStateDto, RemoteThreadSummaryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { RemoteThreadCanvas } from './RemoteThreadCanvas';
import {
  REMOTE_PICTURE_MAX_BYTES,
  chatPictureName,
  clearRemotePictures,
  sniffPictureMime,
  splitChatPictures,
} from './remotePictures';

const THREAD = 'AI/thread--zakupy.md';
const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
const JPEG = [0xff, 0xd8, 0xff, 0xe0, 0, 16, 0x4a, 0x46, 0x49, 0x46, 0, 1];
const GIF = [0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 1, 0, 1, 0, 0, 0];
const WEBP = [0x52, 0x49, 0x46, 0x46, 0x24, 0, 0, 0, 0x57, 0x45, 0x42, 0x50];
const SVG = Array.from('<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>', (c) =>
  c.charCodeAt(0),
);

function base64(bytes: number[]): string {
  return btoa(String.fromCharCode(...bytes));
}

function file(name: string, bytes: number[] | Uint8Array, type: string): File {
  return new File([new Uint8Array(bytes)], name, { type });
}

function createHost(overrides: Partial<RemoteHostStateDto> = {}): RemoteHostStateDto {
  return {
    deviceId: 'dev_nixos',
    name: 'nixos',
    host: 'nixos.tail.ts.net',
    url: 'http://nixos.tail.ts.net:8790',
    online: true,
    appAvailable: true,
    features: ['chats', 'devices'],
    revision: 4,
    chats: [],
    agents: [],
    projects: [],
    ...overrides,
  };
}

function createSummary(overrides: Partial<RemoteThreadSummaryDto> = {}): RemoteThreadSummaryDto {
  return {
    path: THREAD,
    name: 'Zakupy',
    partner: '',
    partnerName: '',
    state: 'idle',
    status: '',
    question: '',
    failure: '',
    project: '',
    worktree: '',
    branch: '',
    messages: 1,
    waiting: 0,
    held: false,
    ended: '',
    changed: 0,
    ...overrides,
  };
}

interface Call {
  cmd: string;
  args: Record<string, unknown>;
}

/** The app's side of the commands: the thread's messages, and what `more` answers. */
function installTauri(
  messages: () => unknown[],
  more: (cmd: string, args: Record<string, unknown>) => unknown = () => undefined,
  summary: Partial<RemoteThreadSummaryDto> = {},
): Call[] {
  const calls: Call[] = [];
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === 'acp_remote_thread_read') {
      if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
      return {
        deviceId: 'dev_nixos',
        path: THREAD,
        revision: 4,
        chat: createSummary(summary),
        messages: messages(),
        pageLoaded: true,
      };
    }
    return more(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
  return calls;
}

function renderCanvas(host = createHost(), onNotify = vi.fn()) {
  render(
    <RemoteThreadCanvas
      host={host}
      path={THREAD}
      initialSummary={createSummary()}
      onBack={() => {}}
      onRefreshOverview={() => {}}
      onNotify={onNotify}
    />,
  );
  return onNotify;
}

async function attach(files: File[]) {
  const input = screen.getByTestId('remote-attach-input');
  await act(async () => {
    fireEvent.change(input, { target: { files } });
  });
}

beforeEach(async () => {
  window.localStorage.clear();
  clearRemotePictures();
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});

/** The composer's refusal, once it says `text` (a file is read before it is judged). */
async function expectRefusal(text: string) {
  await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent(text));
}

afterEach(() => {
  cleanup();
  delete window.__TAURI_INTERNALS__;
  useAppStore.setState({ language: 'en' });
  vi.restoreAllMocks();
});

describe('RemoteThreadCanvas pictures in the composer', () => {
  it('attaches pictures, shows and removes their thumbnails, and sends them with or without text', async () => {
    const sent: Array<Record<string, unknown>> = [];
    installTauri(
      () => [],
      (cmd, args) => {
        if (cmd === 'acp_remote_thread_send') {
          sent.push(args);
          return { ok: true, path: THREAD };
        }
        return undefined;
      },
    );
    renderCanvas();
    const send = await screen.findByTestId('remote-send-btn');
    expect(send).toBeDisabled();
    expect(screen.getByTestId('remote-attach-btn')).toHaveAccessibleName('Attach pictures');
    expect(screen.getByTestId('remote-attach-input')).toHaveAttribute(
      'accept',
      'image/png,image/jpeg,image/webp,image/gif',
    );

    await attach([
      file('Paragon żabki.jpg', JPEG, 'image/jpeg'),
      file('ekran.png', PNG, 'image/png'),
      file('kot.gif', GIF, 'image/gif'),
      file('zrzut.webp', WEBP, 'image/webp'),
    ]);
    const strip = await screen.findByTestId('remote-composer-pictures');
    expect(strip).toHaveAccessibleName('Attached pictures');
    const thumbs = within(strip).getAllByRole('img');
    expect(thumbs.map((img) => img.getAttribute('alt'))).toEqual([
      'Picture: Paragon żabki.jpg',
      'Picture: ekran.png',
      'Picture: kot.gif',
      'Picture: zrzut.webp',
    ]);
    expect(thumbs[0]).toHaveAttribute('src', `data:image/jpeg;base64,${base64(JPEG)}`);

    // One is taken off again: by its own, named button.
    fireEvent.click(within(strip).getByRole('button', { name: 'Remove kot.gif' }));
    expect(within(strip).getAllByRole('img')).toHaveLength(3);
    expect(within(strip).queryByAltText('Picture: kot.gif')).toBeNull();

    // Pictures alone are a message: Send is on with no text.
    expect(send).toBeEnabled();
    fireEvent.click(send);
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]).toEqual({
      deviceId: 'dev_nixos',
      path: THREAD,
      text: '',
      id: expect.any(String),
      pictures: [
        { name: 'Paragon żabki.jpg', data: base64(JPEG) },
        { name: 'ekran.png', data: base64(PNG) },
        { name: 'zrzut.webp', data: base64(WEBP) },
      ],
    });
    // Sent: the composer is empty again.
    await waitFor(() => expect(screen.queryByTestId('remote-composer-pictures')).toBeNull());
    expect(screen.getByTestId('remote-send-btn')).toBeDisabled();

    // With text, by Enter; a message without pictures names none.
    await attach([file('ekran.png', PNG, 'image/png')]);
    await screen.findByAltText('Picture: ekran.png');
    const input = screen.getByTestId('remote-composer-input');
    fireEvent.change(input, { target: { value: 'Co tu widać?' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(sent).toHaveLength(2));
    expect(sent[1]).toMatchObject({
      text: 'Co tu widać?',
      pictures: [{ name: 'ekran.png', data: base64(PNG) }],
    });
    await waitFor(() => expect(screen.getByTestId('remote-composer-input')).toHaveValue(''));
    fireEvent.change(screen.getByTestId('remote-composer-input'), {
      target: { value: 'Dzięki' },
    });
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    await waitFor(() => expect(sent).toHaveLength(3));
    expect(sent[2]).toEqual({
      deviceId: 'dev_nixos',
      path: THREAD,
      text: 'Dzięki',
      id: expect.any(String),
    });
  });

  it('attaches a pasted screenshot and leaves pasted text alone', async () => {
    installTauri(() => []);
    renderCanvas();
    const input = await screen.findByTestId('remote-composer-input');

    const text = fireEvent.paste(input, {
      clipboardData: { files: [], items: [], getData: () => 'tekst' },
    });
    expect(text).toBe(true);
    expect(screen.queryByTestId('remote-composer-pictures')).toBeNull();

    let handled = true;
    await act(async () => {
      handled = fireEvent.paste(input, {
        clipboardData: { files: [file('image.png', PNG, 'image/png')], items: [] },
      });
    });
    // (The picture is taken; nothing is typed into the message.)
    expect(handled).toBe(false);
    const strip = await screen.findByTestId('remote-composer-pictures');
    expect(within(strip).getByAltText('Picture: image.png')).toBeInTheDocument();
  });

  it('refuses what is no picture or too much, in the language of the interface', async () => {
    installTauri(() => []);
    renderCanvas();
    await screen.findByTestId('remote-send-btn');

    // A drawing called a picture: its bytes decide, not its name or its declared type.
    await attach([file('rysunek.png', SVG, 'image/png')]);
    await expectRefusal('rysunek.png is not a PNG, JPEG, WebP or GIF picture.');
    expect(screen.queryByTestId('remote-composer-pictures')).toBeNull();
    expect(screen.getByTestId('remote-send-btn')).toBeDisabled();

    await attach([file('skrypt.svg', SVG, 'image/svg+xml')]);
    await expectRefusal('skrypt.svg is not a PNG, JPEG, WebP or GIF picture.');

    // Too large a file is refused; the good one beside it is taken.
    const large = new Uint8Array(REMOTE_PICTURE_MAX_BYTES + 1).fill(0x78);
    large.set(PNG);
    await attach([file('wielki.png', large, 'image/png'), file('mały.png', PNG, 'image/png')]);
    await expectRefusal('wielki.png is larger than 4 MB.');
    expect(await screen.findByAltText('Picture: mały.png')).toBeInTheDocument();

    // A good picture after a refusal takes the refusal's words away.
    await attach([file('ekran.png', PNG, 'image/png')]);
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());

    // Eight at most.
    await attach(
      Array.from({ length: 8 }, (_, i) => file(`kolejny-${i}.png`, PNG, 'image/png')),
    );
    await expectRefusal('A message takes 8 pictures at most.');
    expect(within(screen.getByTestId('remote-composer-pictures')).getAllByRole('img')).toHaveLength(8);
  });

  it('says the limit of all pictures together, and everything in Polish and German too', async () => {
    await loadLanguage('pl');
    await loadLanguage('de');
    useAppStore.setState({ language: 'pl' });
    installTauri(() => []);
    renderCanvas();
    await screen.findByTestId('remote-send-btn');
    expect(screen.getByTestId('remote-attach-btn')).toHaveAccessibleName('Dołącz obrazy');

    const bytes = (fill: number) => {
      const data = new Uint8Array(REMOTE_PICTURE_MAX_BYTES - 1024).fill(fill);
      data.set(PNG);
      return data;
    };
    await attach([
      file('a.png', bytes(1), 'image/png'),
      file('b.png', bytes(2), 'image/png'),
      file('c.png', bytes(3), 'image/png'),
    ]);
    await expectRefusal('Obrazy jednej wiadomości mogą mieć razem najwyżej 8 MB.');
    const strip = screen.getByTestId('remote-composer-pictures');
    expect(strip).toHaveAccessibleName('Dołączone obrazy');
    expect(within(strip).getByAltText('Obraz: a.png')).toBeInTheDocument();
    expect(within(strip).getByRole('button', { name: 'Usuń b.png' })).toBeInTheDocument();

    await attach([file('zażółć.png', SVG, 'image/png')]);
    await expectRefusal('zażółć.png nie jest obrazem PNG, JPEG, WebP ani GIF.');

    act(() => {
      useAppStore.setState({ language: 'de' });
    });
    expect(screen.getByTestId('remote-attach-btn')).toHaveAccessibleName('Bilder anhängen');
    await attach([file('größe.png', SVG, 'image/png')]);
    await expectRefusal('größe.png ist kein PNG-, JPEG-, WebP- oder GIF-Bild.');
    expect(
      within(screen.getByTestId('remote-composer-pictures')).getByRole('button', {
        name: 'a.png entfernen',
      }),
    ).toBeInTheDocument();
  });

  it("says the host's refusal in the user's language and keeps the message to try again", async () => {
    installTauri(
      () => [],
      (cmd) => {
        if (cmd === 'acp_remote_thread_send') {
          throw new Error('bad_pictures: a picture is a PNG, JPEG, WebP or GIF file');
        }
        return undefined;
      },
    );
    const onNotify = renderCanvas();
    await screen.findByTestId('remote-send-btn');
    await attach([file('ekran.png', PNG, 'image/png')]);
    await screen.findByAltText('Picture: ekran.png');
    fireEvent.change(screen.getByTestId('remote-composer-input'), {
      target: { value: 'Co tu widać?' },
    });
    fireEvent.click(screen.getByTestId('remote-send-btn'));

    const refusal =
      'nixos refused the pictures: it takes PNG, JPEG, WebP and GIF pictures of up to 4 MB each.';
    expect(await screen.findByTestId('remote-picture-error')).toHaveTextContent(refusal);
    expect(onNotify).toHaveBeenCalledWith(refusal, 'danger');
    expect(screen.getByAltText('Picture: ekran.png')).toBeInTheDocument();
    expect(screen.getByTestId('remote-composer-input')).toHaveValue('Co tu widać?');
  });

  it('offers no pictures for a device that publishes through a host', async () => {
    installTauri(() => []);
    renderCanvas(createHost({ deviceId: 'dev_nixos~dev_phone', viaDeviceId: 'dev_nixos' }));
    await screen.findByTestId('remote-send-btn');
    expect(screen.queryByTestId('remote-attach-btn')).toBeNull();
    expect(screen.queryByTestId('remote-attach-input')).toBeNull();
  });
});

describe('RemoteThreadCanvas pictures in the transcript', () => {
  const PICTURE = 'assets/chat-0123456789abcdef-Paragon żabki.jpg';
  const MISSING = 'assets/chat-fedcba9876543210-brak.png';

  it("shows a message's pictures, loaded from the thread's host once", async () => {
    const calls = installTauri(
      () => [
        {
          id: 'm1',
          role: 'user',
          text: 'Co tu widać?',
          timestamp: '12:00',
          pictures: [
            { path: PICTURE, name: 'Paragon żabki.jpg' },
            { path: MISSING, name: 'brak.png' },
          ],
        },
        { id: 'm2', role: 'assistant', text: 'Paragon z Żabki.', timestamp: '12:01' },
        {
          id: 'm3',
          role: 'user',
          text: '',
          timestamp: '12:02',
          pictures: [{ path: PICTURE, name: 'Paragon żabki.jpg' }],
        },
      ],
      (cmd, args) => {
        if (cmd === 'acp_remote_thread_picture') {
          if (args.picturePath === MISSING) throw new Error('No such picture of a conversation here');
          return { path: args.picturePath, mimeType: 'image/jpeg', data: base64(JPEG) };
        }
        return undefined;
      },
    );
    renderCanvas();

    const users = await screen.findAllByTestId('remote-msg-user');
    expect(users).toHaveLength(2);
    // The message's text stays its text; the picture is beside it, named for who cannot see it.
    expect(users[0]).toHaveTextContent('Co tu widać?');
    const shown = await within(users[0]!).findByRole('img', { name: 'Picture: Paragon żabki.jpg' });
    expect(shown).toHaveAttribute('src', `data:image/jpeg;base64,${base64(JPEG)}`);
    // One that the host does not give says so, by its name.
    expect(
      await within(users[0]!).findByRole('img', { name: 'Could not load brak.png' }),
    ).toHaveTextContent('brak.png');
    // A message of a picture alone.
    expect(
      await within(users[1]!).findByRole('img', { name: 'Picture: Paragon żabki.jpg' }),
    ).toBeInTheDocument();

    const asked = calls.filter((c) => c.cmd === 'acp_remote_thread_picture');
    expect(asked.filter((c) => c.args.picturePath === PICTURE)).toEqual([
      { cmd: 'acp_remote_thread_picture', args: { deviceId: 'dev_nixos', picturePath: PICTURE } },
    ]);
  });

  it('takes nothing but a picture for one', async () => {
    installTauri(
      () => [
        {
          id: 'm1',
          role: 'user',
          text: 'Zobacz',
          timestamp: '12:00',
          pictures: [{ path: PICTURE, name: 'Paragon żabki.jpg' }],
        },
      ],
      (cmd, args) =>
        cmd === 'acp_remote_thread_picture'
          ? { path: args.picturePath, mimeType: 'text/html', data: base64(SVG) }
          : undefined,
    );
    renderCanvas();
    expect(
      await screen.findByRole('img', { name: 'Could not load Paragon żabki.jpg' }),
    ).toBeInTheDocument();
    expect(screen.queryByTestId('chat-picture')).toBeNull();
  });
});

describe('pictures of a conversation', () => {
  it('tells a picture by its bytes', () => {
    expect(sniffPictureMime(new Uint8Array(PNG))).toBe('image/png');
    expect(sniffPictureMime(new Uint8Array(JPEG))).toBe('image/jpeg');
    expect(sniffPictureMime(new Uint8Array(GIF))).toBe('image/gif');
    expect(sniffPictureMime(new Uint8Array(WEBP))).toBe('image/webp');
    expect(sniffPictureMime(new Uint8Array(SVG))).toBeNull();
    expect(sniffPictureMime(new Uint8Array([0x42, 0x4d, 0x46, 0, 0, 0]))).toBeNull();
    expect(sniffPictureMime(new Uint8Array([0x89, 0x50, 0x4e, 0x47]))).toBeNull();
    expect(sniffPictureMime(new Uint8Array())).toBeNull();
  });

  it("tells a message's pictures from its text", () => {
    const a = 'assets/chat-0123456789abcdef-Paragon żabki.jpg';
    const b = 'Załączniki/2026/chat-fedcba9876543210-ekran.PNG';
    expect(splitChatPictures(`Co tu widać?\n\n![[${a}]]\n![[${b}]]`)).toEqual({
      text: 'Co tu widać?',
      pictures: [
        { path: a, name: 'Paragon żabki.jpg' },
        { path: b, name: 'ekran.PNG' },
      ],
    });
    expect(splitChatPictures(`![[${a}]]`)).toEqual({
      text: '',
      pictures: [{ path: a, name: 'Paragon żabki.jpg' }],
    });
    for (const text of [
      'Zwykły tekst',
      '![[assets/photo.png]]',
      '![[Notatka]]',
      `Zobacz ![[${a}]] w tekście`,
      '![[assets/chat-0123456789abcdef-a.svg]]',
      '![[assets/chat-0123456789ABCDEF-a.png]]',
      '![[../chat-0123456789abcdef-a.png]]',
      '![[.brulion/chat-0123456789abcdef-a.png]]',
    ]) {
      expect(splitChatPictures(text)).toEqual({ text, pictures: [] });
    }
    expect(chatPictureName('assets/chat-0123456789abcdef-.png')).toBeNull();
    expect(chatPictureName('assets/chat-0123456789abcdef-a|b.png')).toBeNull();
  });
});
