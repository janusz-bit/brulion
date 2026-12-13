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
      <div onClick={onParentClick}>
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
      <div onClick={onParentClick}>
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
      <div onClick={onParentClick}>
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
    fireEvent.click(img);
    expect(onOpenImage).toHaveBeenCalledWith('/vault/plan.png', 'Plan');
  });
});
