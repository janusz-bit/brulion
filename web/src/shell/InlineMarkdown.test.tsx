import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { InlineMarkdown } from './InlineMarkdown';

afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

describe('InlineMarkdown', () => {
  it('renders bold, italic, bold-italic, inline code, and strikethrough spans', () => {
    const { container } = render(
      <InlineMarkdown text="Check **bold**, *italic*, ***both***, `code()`, and ~~old~~ text." />,
    );

    expect(container.querySelector('strong.inline-bold')?.textContent).toBe('bold');
    expect(container.querySelector('em.inline-italic')?.textContent).toBe('italic');
    expect(container.querySelector('code.inline-code')?.textContent).toBe('code()');
    expect(container.querySelector('del.inline-strike')?.textContent).toBe('old');
    expect(screen.getByText('both').closest('strong')).not.toBeNull();
    expect(screen.getByText('both').closest('em')).not.toBeNull();
  });

  it('renders clickable [[Wikilink]] and [[Page|Alias]] buttons and stops click propagation', () => {
    const onOpenLink = vi.fn();
    const onParentClick = vi.fn();

    render(
      <div role="presentation" onClick={onParentClick}>
        <InlineMarkdown
          text="See [[Architektura Tauri]] and [[Nocny 2 — założenia|Nocny 2]]."
          onOpenLink={onOpenLink}
        />
      </div>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Architektura Tauri' }));
    fireEvent.click(screen.getByRole('button', { name: 'Nocny 2' }));

    expect(onOpenLink).toHaveBeenNthCalledWith(1, 'Architektura Tauri');
    expect(onOpenLink).toHaveBeenNthCalledWith(2, 'Nocny 2 — założenia');
    expect(onParentClick).not.toHaveBeenCalled();
  });

  it('renders clickable #tag chips (including nested tags) and fires onClickTag', () => {
    const onClickTag = vi.fn();
    const onParentClick = vi.fn();

    render(
      <div role="presentation" onClick={onParentClick}>
        <InlineMarkdown
          text="Working on #design and #design/nocny2 today"
          onClickTag={onClickTag}
        />
      </div>,
    );

    fireEvent.click(screen.getByRole('button', { name: '#design' }));
    fireEvent.click(screen.getByRole('button', { name: '#design/nocny2' }));

    expect(onClickTag).toHaveBeenNthCalledWith(1, 'design');
    expect(onClickTag).toHaveBeenNthCalledWith(2, 'design/nocny2');
    expect(onParentClick).not.toHaveBeenCalled();
  });

  it('renders external Markdown and bare URLs safely and refuses javascript: links', () => {
    render(
      <InlineMarkdown text="Docs: [Brulion](https://brulion.app), https://example.org/docs. Bad: [x](javascript:alert(1))" />,
    );

    const mdLink = screen.getByRole('link', { name: 'Brulion' });
    expect(mdLink).toHaveAttribute('href', 'https://brulion.app');
    expect(mdLink).toHaveAttribute('rel', 'noopener noreferrer');

    const bareLink = screen.getByRole('link', { name: 'https://example.org/docs' });
    expect(bareLink).toHaveAttribute('href', 'https://example.org/docs');

    expect(screen.queryByRole('link', { name: 'x' })).toBeNull();
  });

  it('intercepts external link clicks in Tauri runtime and launches plugin:opener|open_url', () => {
    const invoke = vi.fn().mockResolvedValue(undefined);
    window.__TAURI_INTERNALS__ = { invoke };
    const onParentClick = vi.fn();

    render(
      <div role="presentation" onClick={onParentClick}>
        <InlineMarkdown text="See [Brulion](https://brulion.app) and https://example.org/help." />
      </div>,
    );

    const mdLink = screen.getByRole('link', { name: 'Brulion' });
    const bareLink = screen.getByRole('link', { name: 'https://example.org/help' });

    const mdCancelled = !fireEvent.click(mdLink);
    const bareCancelled = !fireEvent.click(bareLink);

    expect(mdCancelled).toBe(true);
    expect(bareCancelled).toBe(true);
    expect(onParentClick).not.toHaveBeenCalled();
    expect(invoke).toHaveBeenNthCalledWith(
      1,
      'plugin:opener|open_url',
      { url: 'https://brulion.app' },
      undefined,
    );
    expect(invoke).toHaveBeenNthCalledWith(
      2,
      'plugin:opener|open_url',
      { url: 'https://example.org/help' },
      undefined,
    );
  });

  it('renders full OFM syntax: _italic_, __bold__, ==highlight==, colored <mark>, %%comments%%, escapes, math, footnotes, safe HTML, and sized image embeds', () => {
    const onOpenImage = vi.fn();
    const onClickFootnote = vi.fn();
    const fnMap = new Map([
      ['1', { id: '1', index: 1, text: 'Treść przypisu', line: 10, inline: false }],
    ]);
    const refLinks = new Map([['obs', 'https://obsidian.md']]);

    const { container } = render(
      <InlineMarkdown
        text="Check __uBold__, _uItalic_, ~~tilde~~, ==yellow==, <mark data-color='green'>zielony</mark>, %%hidden%%, \*escaped\*, $\frac{a}{b}$, [^1], <u>under</u>, <kbd>Ctrl+K</kbd>, [Obs][obs], www.obsidian.md, ![[plan.png|Plan|300x200]]."
        onOpenImage={onOpenImage}
        onClickFootnote={onClickFootnote}
        footnotes={fnMap}
        refLinks={refLinks}
        resolveAssetUrl={(t) => `/vault/${t}`}
      />,
    );

    expect(container.textContent).not.toContain('hidden');
    expect(container.textContent).toContain('*escaped*');
    expect(container.querySelector('strong.inline-bold')?.textContent).toBe('uBold');
    expect(container.querySelector('em.inline-italic')?.textContent).toBe('uItalic');
    expect(container.querySelector('del.inline-strike')?.textContent).toBe('tilde');
    expect(container.querySelector('mark.inline-highlight--yellow')?.textContent).toBe('yellow');
    expect(container.querySelector('mark.inline-highlight--green')?.textContent).toBe('zielony');
    expect(container.querySelector('[data-testid="ofm-math-inline"] .math-frac')).not.toBeNull();
    expect(container.querySelector('u')?.textContent).toBe('under');
    expect(container.querySelector('kbd.inline-kbd')?.textContent).toBe('Ctrl+K');
    expect(screen.getByRole('link', { name: 'Obs' })).toHaveAttribute('href', 'https://obsidian.md');
    expect(screen.getByRole('link', { name: 'www.obsidian.md' })).toHaveAttribute(
      'href',
      'https://www.obsidian.md',
    );

    const fnBtn = screen.getByTestId('inline-footnote-ref');
    fireEvent.click(fnBtn);
    expect(onClickFootnote).toHaveBeenCalledWith('1');

    const img = container.querySelector('img.ofm-embed__img') as HTMLImageElement;
    expect(img).not.toBeNull();
    expect(img.getAttribute('width')).toBe('300');
    expect(img.getAttribute('height')).toBe('200');
    expect(img.getAttribute('alt')).toBe('Plan');
    expect(img.getAttribute('data-vault-path')).toBe('plan.png');
    fireEvent.click(img);
    expect(onOpenImage).toHaveBeenCalledWith('/vault/plan.png', 'Plan', 'plan.png');
  });

  describe('audio and video embeds', () => {
    const resolveAssetUrl = (target: string) => `/vault/${target}`;

    it('embeds a .webm as a video: ![[klip.webm]] gets a <video>, never an <audio> without a picture', () => {
      render(
        <InlineMarkdown
          text="Film: ![[clip.webm]] i ![[assets/klip-żółw.WEBM#t=1:23|Żółw na łące]]"
          resolveAssetUrl={resolveAssetUrl}
        />,
      );

      const embeds = screen.getAllByTestId('ofm-embed-video');
      expect(embeds).toHaveLength(2);
      expect(screen.queryByTestId('ofm-embed-audio')).toBeNull();
      expect(document.querySelector('audio')).toBeNull();

      const first = embeds[0]!.querySelector('video');
      expect(first).toHaveAttribute('src', '/vault/clip.webm');
      expect(embeds[0]!.querySelector('.met-media')).toHaveAttribute('data-kind', 'video');
      expect(embeds[0]!.querySelector('.met-media')).toHaveAccessibleName('Wideo: clip.webm');

      const second = embeds[1]!.querySelector('video');
      expect(second).toHaveAttribute('src', '/vault/assets/klip-żółw.WEBM#t=1:23');
      expect(embeds[1]!.querySelector('.met-media')).toHaveAccessibleName('Wideo: Żółw na łące');
    });

    it('shows a .webm without a picture as a sound once the player has read it', () => {
      render(<InlineMarkdown text="![[wykład-żółwie.webm]]" resolveAssetUrl={resolveAssetUrl} />);
      const tile = screen.getByTestId('media-embed-0');
      // (jsdom's player knows no picture: 0 × 0.)
      fireEvent.loadedMetadata(tile.querySelector('video')!);
      expect(tile.querySelector('video')).toBeNull();
      expect(tile.querySelector('audio')).toHaveAttribute('src', '/vault/wykład-żółwie.webm');
      expect(tile).toHaveAttribute('data-kind', 'audio');
    });

    it("embeds the app's own voice note as a sound from the start although its file is a .webm", () => {
      render(
        <InlineMarkdown
          text="![[recording-2026-12-14T09-05-00.webm]]"
          resolveAssetUrl={resolveAssetUrl}
        />,
      );
      const embed = screen.getByTestId('ofm-embed-audio');
      expect(embed.querySelector('audio')).toHaveAttribute(
        'src',
        '/vault/recording-2026-12-14T09-05-00.webm',
      );
      expect(document.querySelector('video')).toBeNull();
      expect(screen.queryByTestId('ofm-embed-video')).toBeNull();
    });

    it('keeps sounds in <audio> and other videos in <video>, which never turn into a sound', () => {
      render(
        <InlineMarkdown
          text="![[Wykład.MP3]] ![[ptaki.ogg]] ![[łąka.mp4]]"
          resolveAssetUrl={resolveAssetUrl}
        />,
      );
      expect(
        screen.getAllByTestId('ofm-embed-audio').map((el) => el.querySelector('audio')?.getAttribute('src')),
      ).toEqual(['/vault/Wykład.MP3', '/vault/ptaki.ogg']);
      const video = screen.getByTestId('ofm-embed-video').querySelector('video')!;
      expect(video).toHaveAttribute('src', '/vault/łąka.mp4');
      fireEvent.loadedMetadata(video);
      expect(screen.getByTestId('ofm-embed-video').querySelector('video')).toBe(video);
    });
  });

  describe('formatted link labels and file:// links', () => {
    it('renders inline formatting inside Markdown link labels and handles balanced parens & angle brackets', () => {
      const { container } = render(
        <InlineMarkdown text="See [`brulion-cli`](https://github.com/janusz-bit/brulion), [**Rust**](https://en.wikipedia.org/wiki/Rust_(programming_language)), and [Docs](<https://example.org/my docs>)." />,
      );

      const cliLink = screen.getByRole('link', { name: 'brulion-cli' });
      expect(cliLink).toHaveAttribute('href', 'https://github.com/janusz-bit/brulion');
      expect(cliLink.querySelector('code.inline-code')?.textContent).toBe('brulion-cli');
      expect(container.textContent).not.toContain('`');

      const rustLink = screen.getByRole('link', { name: 'Rust' });
      expect(rustLink).toHaveAttribute(
        'href',
        'https://en.wikipedia.org/wiki/Rust_(programming_language)',
      );
      expect(rustLink.querySelector('strong.inline-bold')?.textContent).toBe('Rust');

      const docsLink = screen.getByRole('link', { name: 'Docs' });
      expect(docsLink).toHaveAttribute('href', 'https://example.org/my docs');
    });

    it('invokes onOpenFileLink for accepted project file:// links and renders out-of-vault file:// paths inertly without href="file://"', () => {
      const onOpenFileLink = vi.fn();
      const { container } = render(
        <InlineMarkdown
          text="Code: [`AcpMarkdownBody`](file:///repo/web/src/views/AgentsView.tsx#L399). System: [passwd](file:///etc/passwd). Remote host: [bad](file://evil.example/a.md)."
          canOpenFileLink={(link) => link.path.startsWith('/repo/')}
          onOpenFileLink={onOpenFileLink}
        />,
      );

      const codeBtn = screen.getByTestId('inline-file-link');
      expect(codeBtn.querySelector('code.inline-code')?.textContent).toBe('AcpMarkdownBody');
      fireEvent.click(codeBtn);
      expect(onOpenFileLink).toHaveBeenCalledWith(
        expect.objectContaining({
          path: '/repo/web/src/views/AgentsView.tsx',
          line: 399,
        }),
      );

      // Out-of-vault local file:// renders inertly with zero interactive roles and zero file:// anchors
      const inert = screen.getByTestId('inline-file-ref');
      expect(inert.textContent).toBe('passwd');
      expect(inert.closest('a, button')).toBeNull();
      expect(screen.queryByRole('link', { name: 'passwd' })).toBeNull();
      expect(screen.queryByRole('button', { name: 'passwd' })).toBeNull();
      expect(container.querySelector('a[href^="file:"]')).toBeNull();

      // Non-local file:// host is refused altogether
      expect(screen.queryByRole('link', { name: 'bad' })).toBeNull();
      expect(screen.queryByRole('button', { name: 'bad' })).toBeNull();
    });
  });
});

