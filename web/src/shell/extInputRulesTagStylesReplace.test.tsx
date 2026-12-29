import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  EditorBlock,
  EditorInputRuleResult,
  ExtensionAppOverlayDto,
  ExtensionSummary,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ExtensionHostView } from '@/views/ExtensionHostView';
import { BlockItem } from './BlockItem';
import { findViewReplacement } from './destinations';

const EXT_ID = 'page:Extensions/Helper.md';

const extSummary: ExtensionSummary = {
  id: EXT_ID,
  name: 'Helper',
  description: 'Test helper',
  enabled: true,
  builtIn: false,
  trusted: true,
  commands: [],
  views: [{ id: 'board', title: 'Board', icon: 'puzzle' }],
};

function makeOverlay(overrides: Partial<ExtensionAppOverlayDto> = {}): ExtensionAppOverlayDto {
  return {
    revision: 1,
    contributions: [],
    themeVars: {},
    inputRules: [],
    tagStyles: [],
    viewReplacements: [],
    destinations: [],
    commands: [],
    live: [],
    replaced: [],
    ...overrides,
  };
}

function makeBlock(text: string): EditorBlock {
  return { id: 'blk-1', indent: 0, text, hasChildren: false };
}

describe('Extension input rules, tag styles, and replaceView', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({
      extensions: [extSummary],
      restrictedMode: false,
      extensionOverlay: makeOverlay(),
      activePageId: null,
      activeTag: null,
      searchQuery: '',
      selectedCalendarDate: undefined,
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({
      client: initialState.client,
      extensions: initialState.extensions,
      restrictedMode: initialState.restrictedMode,
      extensionOverlay: initialState.extensionOverlay,
      evaluateInputRule: initialState.evaluateInputRule,
      activePageId: initialState.activePageId,
      activeTag: initialState.activeTag,
      searchQuery: initialState.searchQuery,
      selectedCalendarDate: initialState.selectedCalendarDate,
    });
    vi.restoreAllMocks();
  });

  it('replaceView("journals", ...) replaces DestinationKind "journal" and never replaces settings/extensions', () => {
    const names = [
      ['journals', 'journal'],
      ['tasks', 'tasks'],
      ['calendar', 'calendar'],
      ['habits', 'habits'],
      ['graph', 'graph'],
      ['allPages', 'allPages'],
      ['tags', 'tags'],
      ['search', 'search'],
    ] as const;

    const overlay = makeOverlay({
      viewReplacements: [
        ...names.map(([builtin], i) => ({
          extension: EXT_ID,
          extensionTitle: 'Helper',
          builtin,
          view: 'board',
          params: { x: i + 1 },
        })),
        {
          extension: EXT_ID,
          extensionTitle: 'Helper',
          builtin: 'settings',
          view: 'evil',
        },
        {
          extension: EXT_ID,
          extensionTitle: 'Helper',
          builtin: 'extensions',
          view: 'evil',
        },
      ],
    });

    for (const [builtin, destination] of names) {
      const hit = findViewReplacement({
        destination,
        overlay,
        extensions: [extSummary],
        restrictedMode: false,
      });
      expect(hit, `expected ${builtin} -> ${destination} to match`).not.toBeNull();
      expect(hit?.builtin).toBe(builtin);
      expect(hit?.extension).toBe(EXT_ID);
    }

    expect(
      findViewReplacement({
        destination: 'settings',
        overlay,
        extensions: [extSummary],
        restrictedMode: false,
      }),
    ).toBeNull();
    expect(
      findViewReplacement({
        destination: 'extensions',
        overlay,
        extensions: [extSummary],
        restrictedMode: false,
      }),
    ).toBeNull();
  });

  it('ExtensionHostView forwards configured replaceView params merged with route params', async () => {
    const callMock = vi.fn().mockResolvedValue({
      extensionId: EXT_ID,
      viewId: 'board',
      title: 'Board',
      root: { kind: 'text', text: 'ok' },
      logs: [],
      durationMs: 1,
    });
    useAppStore.setState({
      client: { call: callMock } as never,
      activePageId: 'journal:2026-12-29',
      extensionOverlay: makeOverlay({
        viewReplacements: [
          {
            extension: EXT_ID,
            extensionTitle: 'Helper',
            builtin: 'journals',
            view: 'board',
            params: { x: 2, date: '2020-01-01', mode: 'compact' },
          },
        ],
      }),
    });

    render(
      <ExtensionHostView
        extensionId={EXT_ID}
        viewId="board"
        title="Journal"
        replacedBuiltin="journal"
        onUseBuiltin={() => {}}
      />,
    );

    await waitFor(() => {
      expect(callMock).toHaveBeenCalledWith(
        'extensions.sandboxRenderView',
        expect.objectContaining({
          extensionId: EXT_ID,
          viewId: 'board',
          payload: expect.objectContaining({
            x: 2,
            mode: 'compact',
            date: '2026-12-29',
            replaces: 'journals',
          }),
        }),
      );
    });
    expect(screen.getByTestId('ext-replace-use-builtin')).toBeTruthy();
  });

  it('BlockItem applies tagStyle tint for named theme tokens, parent tags, and hex colors while editing and resting', () => {
    useAppStore.setState({
      extensionOverlay: makeOverlay({
        tagStyles: [
          { extension: EXT_ID, tag: 'pilne', tint: 'danger', fill: true, bar: true },
          { extension: EXT_ID, tag: 'projekt', tint: '#8e6cd8', fill: true, bar: false },
          { extension: EXT_ID, tag: 'czeka', tint: 'warning', fill: false, bar: true },
        ],
      }),
    });

    const { container, rerender } = render(
      <BlockItem block={makeBlock('Zapłacić czynsz #pilne')} editable isFocused={false} />,
    );
    const body = container.querySelector('.block-body') as HTMLElement;
    expect(body.getAttribute('data-tag-style')).toBe('danger');
    expect(body.style.backgroundColor).toContain('--brulion-danger-bg');
    expect(body.style.borderLeft).toContain('--brulion-danger');

    // Editing mode updates live from draft
    rerender(<BlockItem block={makeBlock('Remont #projekt/kuchnia')} editable isFocused />);
    const editedBody = container.querySelector('.block-body') as HTMLElement;
    expect(editedBody.getAttribute('data-tag-style')).toBe('#8e6cd8');
    expect(editedBody.style.backgroundColor).toContain(
      'color-mix(in srgb, rgb(142, 108, 216) 14%, transparent)',
    );
    expect(editedBody.style.borderLeft).toBe('');

    // Inline code tag must NOT tint
    rerender(<BlockItem block={makeBlock('Zobacz `#pilne`')} editable isFocused={false} />);
    const codeBody = container.querySelector('.block-body') as HTMLElement;
    expect(codeBody.getAttribute('data-tag-style')).toBeNull();
  });

  it('BlockItem triggers extension word inputRule and supports single Ctrl+Z undo', async () => {
    const evalMock = vi.fn(
      async (text: string, cursor: number): Promise<EditorInputRuleResult> => {
        if (text.slice(0, cursor).endsWith('zolw ')) {
          return { matched: true, from: cursor - 5, to: cursor - 1, replace: 'żółw' };
        }
        return { matched: false, from: 0, to: 0, replace: '' };
      },
    );
    useAppStore.setState({
      evaluateInputRule: evalMock,
      extensionOverlay: makeOverlay({
        inputRules: [{ extension: EXT_ID, match: 'zolw', replace: 'żółw', word: true }],
      }),
    });

    render(<BlockItem block={makeBlock('')} editable isFocused />);
    const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    for (const ch of 'zolw ') {
      const start = input.selectionStart;
      const val = `${input.value.slice(0, start)}${ch}${input.value.slice(input.selectionEnd)}`;
      const caret = start + ch.length;
      await act(async () => {
        fireEvent.change(input, { target: { value: val, selectionStart: caret, selectionEnd: caret } });
        await Promise.resolve();
      });
    }

    await waitFor(() => {
      expect(input).toHaveValue('żółw ');
    });
    expect(evalMock).toHaveBeenCalledWith('zolw ', 5, false);

    // One Ctrl+Z restores the pre-rule text
    fireEvent.keyDown(input, { key: 'z', ctrlKey: true });
    expect(input).toHaveValue('zolw ');
  });

  it('BlockItem never triggers inputRule on paste and drops stale rule undo after further typing', async () => {
    const evalMock = vi.fn(
      async (text: string, cursor: number): Promise<EditorInputRuleResult> => {
        if (text.slice(0, cursor).endsWith('a ->')) {
          return { matched: true, from: cursor - 2, to: cursor, replace: '→' };
        }
        return { matched: false, from: 0, to: 0, replace: '' };
      },
    );
    useAppStore.setState({
      evaluateInputRule: evalMock,
      extensionOverlay: makeOverlay({
        inputRules: [{ extension: EXT_ID, match: 'zolw', replace: 'żółw', word: true }],
      }),
    });

    render(<BlockItem block={makeBlock('a -')} editable isFocused />);
    const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    input.setSelectionRange(3, 3);

    // Even a single-character pasted '>' must not trigger an input rule.
    await act(async () => {
      fireEvent.paste(input, { clipboardData: { getData: () => '>' } });
      fireEvent.change(input, { target: { value: 'a ->', selectionStart: 4, selectionEnd: 4 } });
      await Promise.resolve();
    });
    expect(evalMock).not.toHaveBeenCalled();

    // Typing '>' normally fires the rule, then typing 'x' clears the rule-undo snapshot.
    await act(async () => {
      fireEvent.change(input, { target: { value: 'a -', selectionStart: 3, selectionEnd: 3 } });
      await Promise.resolve();
    });
    await act(async () => {
      fireEvent.change(input, { target: { value: 'a ->', selectionStart: 4, selectionEnd: 4 } });
      await Promise.resolve();
    });
    await waitFor(() => expect(input).toHaveValue('a →'));

    await act(async () => {
      fireEvent.change(input, { target: { value: 'a →x', selectionStart: 4, selectionEnd: 4 } });
      await Promise.resolve();
    });
    const ev = new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, cancelable: true });
    input.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(false);
    expect(input).toHaveValue('a →x');
  });

  it('tagStyleCss validates tints strictly, supports warning/neutral/fill-only/bar-only, and matches Polish tags', async () => {
    const { resolveBlockTagStyle, tagStyleCss, shouldCheckInputRule } = await import('./BlockItem');
    const styles = [
      { extension: EXT_ID, tag: 'zażółć', tint: 'warning', fill: false, bar: true },
      { extension: EXT_ID, tag: 'Jan Kowalski', tint: 'neutral', fill: true, bar: true },
      { extension: EXT_ID, tag: 'evil', tint: 'red;background-image:url(x)', fill: true, bar: true },
      { extension: EXT_ID, tag: 'bothoff', tint: 'danger', fill: false, bar: false },
      { extension: EXT_ID, tag: 'short', tint: '#f0a', fill: true, bar: true },
    ];

    const plMatch = resolveBlockTagStyle('Test #ZAŻÓŁĆ', styles);
    expect(plMatch?.tint).toBe('warning');
    expect(tagStyleCss(plMatch)).toEqual({ borderLeft: '3px solid var(--brulion-warning-text)', paddingLeft: '8px' });

    const spaced = resolveBlockTagStyle('Spotkanie #[[Jan Kowalski]]', styles);
    expect(spaced?.tint).toBe('neutral');
    expect(tagStyleCss(spaced)?.backgroundColor).toBe('var(--brulion-bg-hover)');

    const evil = resolveBlockTagStyle('Nie #evil', styles);
    expect(tagStyleCss(evil)).toBeUndefined();

    expect(resolveBlockTagStyle('Nic #bothoff', styles)).toBeNull();
    expect(resolveBlockTagStyle('Kod', styles, 'code')).toBeNull();
    expect(resolveBlockTagStyle('```#ZAŻÓŁĆ```', styles)).toBeNull();

    const shortHex = resolveBlockTagStyle('Kolor #short', styles);
    expect(tagStyleCss(shortHex)).toEqual({
      backgroundColor: 'color-mix(in srgb, #ff00aa 14%, transparent)',
      borderRadius: 'var(--brulion-radius-xs, 4px)',
      borderLeft: '3px solid #ff00aa',
      paddingLeft: '8px',
    });

    // shouldCheckInputRule avoids unnecessary IPC on unrelated typing
    const extRules = [
      { extension: EXT_ID, match: 'zolw', replace: 'żółw', word: true },
      { extension: EXT_ID, match: ':ok', replace: '✓', word: false },
    ];
    expect(shouldCheckInputRule('a', 'ala', 3, extRules)).toBe(false);
    expect(shouldCheckInputRule(' ', 'zolw ', 5, extRules)).toBe(true);
    expect(shouldCheckInputRule('k', 'to :ok', 6, extRules)).toBe(true);
    expect(shouldCheckInputRule('>', 'a ->', 4, [])).toBe(true);
  });

  it('ExtensionHostView forwards route params for tags, search, calendar, and graph', async () => {
    const callMock = vi.fn().mockResolvedValue({
      extensionId: EXT_ID,
      viewId: 'board',
      title: 'Board',
      root: { kind: 'text', text: 'ok' },
      logs: [],
      durationMs: 1,
    });
    useAppStore.setState({
      client: { call: callMock } as never,
      activeTag: 'pilne',
      searchQuery: 'gęślą',
      selectedCalendarDate: '2026-12-30',
      extensionOverlay: makeOverlay({
        viewReplacements: [
          { extension: EXT_ID, extensionTitle: 'Helper', builtin: 'tags', view: 'board', params: { x: 1 } },
          { extension: EXT_ID, extensionTitle: 'Helper', builtin: 'search', view: 'board', params: { x: 2 } },
          { extension: EXT_ID, extensionTitle: 'Helper', builtin: 'calendar', view: 'board', params: { x: 3 } },
          { extension: EXT_ID, extensionTitle: 'Helper', builtin: 'graph', view: 'board', params: { x: 4 } },
        ],
      }),
    });

    const { rerender } = render(
      <ExtensionHostView extensionId={EXT_ID} viewId="board" replacedBuiltin="tags" onUseBuiltin={() => {}} />,
    );
    await waitFor(() =>
      expect(callMock).toHaveBeenCalledWith(
        'extensions.sandboxRenderView',
        expect.objectContaining({ payload: { x: 1, tag: 'pilne', replaces: 'tags' } }),
      ),
    );

    rerender(
      <ExtensionHostView extensionId={EXT_ID} viewId="board" replacedBuiltin="search" onUseBuiltin={() => {}} />,
    );
    await waitFor(() =>
      expect(callMock).toHaveBeenCalledWith(
        'extensions.sandboxRenderView',
        expect.objectContaining({ payload: { x: 2, query: 'gęślą', replaces: 'search' } }),
      ),
    );

    rerender(
      <ExtensionHostView extensionId={EXT_ID} viewId="board" replacedBuiltin="calendar" onUseBuiltin={() => {}} />,
    );
    await waitFor(() =>
      expect(callMock).toHaveBeenCalledWith(
        'extensions.sandboxRenderView',
        expect.objectContaining({ payload: { x: 3, date: '2026-12-30', replaces: 'calendar' } }),
      ),
    );

    rerender(
      <ExtensionHostView extensionId={EXT_ID} viewId="board" replacedBuiltin="graph" onUseBuiltin={() => {}} />,
    );
    await waitFor(() =>
      expect(callMock).toHaveBeenCalledWith(
        'extensions.sandboxRenderView',
        expect.objectContaining({ payload: { x: 4, replaces: 'graph' } }),
      ),
    );
  });
});
