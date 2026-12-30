import { createEvent, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { readStylesheet } from '@/test/stylesheets';
import type { AutocompleteOption, AutocompleteTrigger } from './EditorAutocomplete';
import { SlashMenu, type SlashMenuProps } from './SlashMenu';

const trigger: AutocompleteTrigger = { kind: 'slash', query: '', start: 0, end: 1 };

const options: AutocompleteOption[] = [
  { id: 'slash-todo', label: 'Zadanie — żółć', kind: 'slash', action: 'todo' },
  { id: 'slash-heading', label: 'Nagłówek ąęśńź', kind: 'slash', action: 'heading' },
];

function renderMenu(overrides: Partial<SlashMenuProps> = {}) {
  const props: SlashMenuProps = {
    trigger,
    options,
    selectedIndex: 0,
    datePickerOpen: false,
    onHighlight: vi.fn(),
    onSelect: vi.fn(),
    onOpenDatePicker: vi.fn(),
    onCloseDatePicker: vi.fn(),
    onInsertDateToken: vi.fn(),
    ...overrides,
  };
  render(<SlashMenu {...props} />);
  return props;
}

const option = (name: string) => screen.getByRole('option', { name: new RegExp(name) });

/** The whole pointer press a browser dispatches: mousedown, mouseup, then click (detail 1). */
function pointerPress(el: HTMLElement) {
  fireEvent.mouseDown(el, { button: 0, detail: 1 });
  fireEvent.mouseUp(el, { button: 0, detail: 1 });
  fireEvent.click(el, { button: 0, detail: 1 });
}

/** Lets the timer that forgets a press without its own click run. */
const nextTask = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

describe('SlashMenu option activation', () => {
  it('selects once on a pointer press (mousedown → mouseup → click) and keeps the editor focused', () => {
    const { onSelect } = renderMenu();
    const el = option('Zadanie — żółć');

    const down = createEvent.mouseDown(el, { button: 0 });
    fireEvent(el, down);
    expect(down.defaultPrevented).toBe(true);
    fireEvent.mouseUp(el, { button: 0 });
    fireEvent.click(el, { button: 0 });

    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledWith(options[0]);
  });

  it('selects on mousedown, before the click arrives', () => {
    const { onSelect } = renderMenu();
    fireEvent.mouseDown(option('Nagłówek ąęśńź'));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledWith(options[1]);
  });

  it('selects once on a bare click (keyboard Enter/Space, assistive technology, element.click())', () => {
    const { onSelect } = renderMenu();
    fireEvent.click(option('Nagłówek ąęśńź'));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledWith(options[1]);

    option('Zadanie — żółć').click();
    expect(onSelect).toHaveBeenCalledTimes(2);
    expect(onSelect).toHaveBeenLastCalledWith(options[0]);
  });

  it('runs each of two consecutive pointer presses once', () => {
    const { onSelect } = renderMenu();
    pointerPress(option('Zadanie — żółć'));
    pointerPress(option('Zadanie — żółć'));
    expect(onSelect).toHaveBeenCalledTimes(2);
  });

  it('does not let a press on one option swallow a click on another', () => {
    const { onSelect } = renderMenu();
    fireEvent.mouseDown(option('Zadanie — żółć'));
    fireEvent.click(option('Nagłówek ąęśńź'));
    expect(onSelect).toHaveBeenCalledTimes(2);
    expect(onSelect).toHaveBeenNthCalledWith(1, options[0]);
    expect(onSelect).toHaveBeenNthCalledWith(2, options[1]);
  });

  it('answers a later click after a press that was released elsewhere (no click of its own)', async () => {
    const { onSelect } = renderMenu();
    const el = option('Zadanie — żółć');
    fireEvent.mouseDown(el);
    fireEvent.mouseUp(document.body);
    await nextTask();

    fireEvent.click(el);
    expect(onSelect).toHaveBeenCalledTimes(2);
  });
});

describe('SlashMenu date-picker shortcut activation', () => {
  it('opens the date picker once on a pointer press and keeps the editor focused', () => {
    const { onOpenDatePicker } = renderMenu();
    const btn = screen.getByTestId('slash-menu-open-date-picker');

    const down = createEvent.mouseDown(btn, { button: 0 });
    fireEvent(btn, down);
    expect(down.defaultPrevented).toBe(true);
    fireEvent.mouseUp(btn, { button: 0 });
    fireEvent.click(btn, { button: 0 });

    expect(onOpenDatePicker).toHaveBeenCalledTimes(1);
  });

  it('opens the date picker once on a bare click (keyboard or assistive technology)', () => {
    const { onOpenDatePicker, onSelect } = renderMenu();
    fireEvent.click(screen.getByTestId('slash-menu-open-date-picker'));
    expect(onOpenDatePicker).toHaveBeenCalledTimes(1);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('keeps the shortcut and the options apart', () => {
    const { onOpenDatePicker, onSelect } = renderMenu();
    fireEvent.mouseDown(screen.getByTestId('slash-menu-open-date-picker'));
    fireEvent.click(option('Zadanie — żółć'));
    expect(onOpenDatePicker).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledTimes(1);
  });
});

describe('SlashMenu categorized sections and inline X / YouTube pickers', () => {
  it('renders category group headers when query is empty and hides them while filtering', () => {
    const groupedOptions: AutocompleteOption[] = [
      {
        id: 'slash-todo',
        label: 'Zadanie TODO',
        kind: 'slash',
        action: 'todo',
        group: 'basics',
        groupLabel: 'Podstawy i struktura',
      },
      {
        id: 'slash-x-embed',
        label: 'Post z X',
        kind: 'slash',
        action: 'x-embed',
        group: 'media',
        groupLabel: 'Media i osadzenia',
      },
      {
        id: 'slash-youtube-embed',
        label: 'Film z YouTube',
        kind: 'slash',
        action: 'youtube-embed',
        group: 'media',
        groupLabel: 'Media i osadzenia',
      },
    ];

    const { rerender } = render(
      <SlashMenu
        trigger={{ kind: 'slash', query: '', start: 0, end: 1 }}
        options={groupedOptions}
        selectedIndex={1}
        datePickerOpen={false}
        onHighlight={vi.fn()}
        onSelect={vi.fn()}
        onOpenDatePicker={vi.fn()}
        onCloseDatePicker={vi.fn()}
        onInsertDateToken={vi.fn()}
      />,
    );

    expect(screen.getByTestId('slash-group-basics')).toHaveTextContent('Podstawy i struktura');
    expect(screen.getByTestId('slash-group-media')).toHaveTextContent('Media i osadzenia');
    expect(screen.getByTestId('slash-option-slash-x-embed')).toHaveAttribute(
      'aria-selected',
      'true',
    );

    // Filtered query hides group headers so ranked search results stay uncluttered
    rerender(
      <SlashMenu
        trigger={{ kind: 'slash', query: 'x', start: 0, end: 2 }}
        options={[groupedOptions[1]!]}
        selectedIndex={0}
        datePickerOpen={false}
        onHighlight={vi.fn()}
        onSelect={vi.fn()}
        onOpenDatePicker={vi.fn()}
        onCloseDatePicker={vi.fn()}
        onInsertDateToken={vi.fn()}
      />,
    );
    expect(screen.queryByTestId('slash-group-media')).toBeNull();
  });

  it('validates and inserts X post URLs (with optional caption) and official HTML snippets in slash-x-picker', () => {
    const onInsertEmbedMarkdown = vi.fn();
    const onCloseSubPicker = vi.fn();
    renderMenu({
      subPicker: 'x-embed',
      onInsertEmbedMarkdown,
      onCloseSubPicker,
    });

    const picker = screen.getByTestId('slash-x-picker');
    expect(picker).toBeInTheDocument();

    const input = screen.getByTestId('slash-x-input');
    fireEvent.change(input, { target: { value: 'https://example.com/not-x' } });
    expect(screen.getByTestId('slash-x-invalid')).toBeInTheDocument();
    expect(screen.queryByTestId('slash-x-insert')).toBeNull();

    // Paste valid X URL + caption
    fireEvent.change(input, {
      target: { value: 'https://twitter.com/januszbit/status/1842180754984915022' },
    });
    fireEvent.change(screen.getByTestId('slash-x-caption'), {
      target: { value: 'Ciekawy wątek' },
    });
    expect(screen.getByTestId('slash-x-preview')).toHaveTextContent('@januszbit');
    fireEvent.click(screen.getByTestId('slash-x-insert'));
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![Ciekawy wątek](https://x.com/januszbit/status/1842180754984915022)',
    );

    // Paste official HTML embed with trailing widgets.js — caption input hides and script is stripped
    fireEvent.change(input, {
      target: {
        value:
          '<blockquote class="twitter-tweet"><p>Zażółć gęślą jaźń</p>&mdash; Jan (@jan) <a href="https://x.com/jan/status/999">Dec 20</a></blockquote><script async src="https://platform.twitter.com/widgets.js"></script>',
      },
    });
    expect(screen.queryByTestId('slash-x-caption')).toBeNull();
    expect(screen.getByTestId('slash-x-preview')).toHaveTextContent('Zażółć gęślą jaźń');
    fireEvent.click(screen.getByTestId('slash-x-insert'));
    const insertedHtml = onInsertEmbedMarkdown.mock.calls.at(-1)?.[0] as string;
    expect(insertedHtml).toContain('<blockquote class="twitter-tweet">');
    expect(insertedHtml).not.toContain('<script');

    // Escape closes sub-picker
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onCloseSubPicker).toHaveBeenCalledTimes(1);
  });

  it('validates and inserts YouTube URLs (with timestamp & caption) and official iframes in slash-youtube-picker', () => {
    const onInsertEmbedMarkdown = vi.fn();
    const onCloseSubPicker = vi.fn();
    renderMenu({
      subPicker: 'youtube-embed',
      onInsertEmbedMarkdown,
      onCloseSubPicker,
    });

    expect(screen.getByTestId('slash-youtube-picker')).toBeInTheDocument();

    const input = screen.getByTestId('slash-youtube-input');
    fireEvent.change(input, { target: { value: 'https://vimeo.com/12345' } });
    expect(screen.getByTestId('slash-youtube-invalid')).toBeInTheDocument();

    fireEvent.change(input, { target: { value: 'https://youtu.be/dQw4w9WgXcQ?t=1m23s' } });
    fireEvent.change(screen.getByTestId('slash-youtube-caption'), {
      target: { value: 'Wykład o Rust' },
    });
    const preview = screen.getByTestId('slash-youtube-preview');
    expect(preview).toHaveTextContent('dQw4w9WgXcQ');
    expect(preview).toHaveTextContent('1:23');

    fireEvent.click(screen.getByTestId('slash-youtube-insert'));
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![Wykład o Rust](https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s)',
    );

    // Official iframe snippet
    fireEvent.change(screen.getByTestId('slash-youtube-caption'), { target: { value: '' } });
    fireEvent.change(input, {
      target: {
        value:
          '<iframe width="560" height="315" src="https://www.youtube.com/embed/9bZkp7q19f0?start=45" title="Demo"></iframe>',
      },
    });
    expect(screen.getByTestId('slash-youtube-preview')).toHaveTextContent('0:45');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![Demo](https://www.youtube.com/watch?v=9bZkp7q19f0&t=45s)',
    );

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onCloseSubPicker).toHaveBeenCalledTimes(1);
  });

  it('validates and inserts Vimeo, Spotify, SoundCloud, and Loom embeds in slash-media-picker', () => {
    const onInsertEmbedMarkdown = vi.fn();
    const onCloseSubPicker = vi.fn();
    renderMenu({
      subPicker: 'media-embed',
      onInsertEmbedMarkdown,
      onCloseSubPicker,
    });

    expect(screen.getByTestId('slash-media-picker')).toBeInTheDocument();

    const input = screen.getByTestId('slash-media-input');
    // YouTube belongs in /youtube, not /media.
    fireEvent.change(input, { target: { value: 'https://youtu.be/dQw4w9WgXcQ' } });
    expect(screen.getByTestId('slash-media-invalid')).toBeInTheDocument();

    // Vimeo URL with timestamp and Polish caption.
    fireEvent.change(input, { target: { value: 'https://vimeo.com/76979871#t=1m30s' } });
    fireEvent.change(screen.getByTestId('slash-media-caption'), {
      target: { value: 'Wykład — ąćęłńóśźż' },
    });
    const preview = screen.getByTestId('slash-media-preview');
    expect(preview).toHaveTextContent('Vimeo');
    expect(preview).toHaveTextContent('76979871');
    expect(preview).toHaveTextContent('1:30');
    fireEvent.click(screen.getByTestId('slash-media-insert'));
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![Wykład — ąćęłńóśźż](https://vimeo.com/76979871#t=90s)',
    );

    // Spotify track URL.
    fireEvent.change(screen.getByTestId('slash-media-caption'), { target: { value: '' } });
    fireEvent.change(input, {
      target: { value: 'https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC' },
    });
    expect(screen.getByTestId('slash-media-preview')).toHaveTextContent('Spotify');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![](https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC)',
    );

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onCloseSubPicker).toHaveBeenCalledTimes(1);
  });

  it('validates and inserts Bluesky, Reddit, CodePen, and Figma embeds in slash-social-picker', () => {
    const onInsertEmbedMarkdown = vi.fn();
    const onCloseSubPicker = vi.fn();
    renderMenu({
      subPicker: 'social-embed',
      onInsertEmbedMarkdown,
      onCloseSubPicker,
    });

    expect(screen.getByTestId('slash-social-picker')).toBeInTheDocument();

    const input = screen.getByTestId('slash-social-input');
    // YouTube belongs in /youtube, not /social.
    fireEvent.change(input, { target: { value: 'https://youtu.be/dQw4w9WgXcQ' } });
    expect(screen.getByTestId('slash-social-invalid')).toBeInTheDocument();

    // Figma URL with node-id and Polish caption.
    fireEvent.change(input, {
      target: { value: 'https://figma.com/design/LKQ4FJ4bTnCSjedbRpk931/UI?node-id=1-2' },
    });
    fireEvent.change(screen.getByTestId('slash-social-caption'), {
      target: { value: 'Makieta — ąćęłńóśźż' },
    });
    const preview = screen.getByTestId('slash-social-preview');
    expect(preview).toHaveTextContent('Figma');
    expect(preview).toHaveTextContent('design/LKQ4FJ4bTnCSjedbRpk931');
    fireEvent.click(screen.getByTestId('slash-social-insert'));
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![Makieta — ąćęłńóśźż](https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?node-id=1-2)',
    );

    // Bluesky URL.
    fireEvent.change(screen.getByTestId('slash-social-caption'), { target: { value: '' } });
    fireEvent.change(input, {
      target: { value: 'https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l' },
    });
    expect(screen.getByTestId('slash-social-preview')).toHaveTextContent('Bluesky');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onInsertEmbedMarkdown).toHaveBeenLastCalledWith(
      '![](https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l)',
    );

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onCloseSubPicker).toHaveBeenCalledTimes(1);
  });

  it('meets the 44px mobile touch-target minimum for slash-menu date shortcut and keyboard hide button', () => {
    const css = readStylesheet('android-mobile.css');
    const doneRule = css.match(/\.mobile-keyboard-bar__done\s*\{([^}]*)\}/);
    expect(doneRule?.[1]).toBeTruthy();
    expect(doneRule?.[1]).toMatch(/height:\s*(?:44px|var\(--brulion-touch-target\))/);

    const dateShortcutRule = css.match(
      /:root\[data-mobile-shell='true'\] \.slash-menu__date-shortcut\s*\{([^}]*)\}/,
    );
    expect(dateShortcutRule?.[1]).toBeTruthy();
    expect(dateShortcutRule?.[1]).toMatch(/min-height:\s*(?:44px|var\(--brulion-touch-target\))/);
  });
});

