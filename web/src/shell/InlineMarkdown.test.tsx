import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { InlineMarkdown } from './InlineMarkdown';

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
});
